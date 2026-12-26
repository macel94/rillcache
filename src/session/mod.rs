//! Per-connection protocol negotiation and bounded client metadata.
//!
//! RESP3 support is deliberately limited to the reply types emitted by the
//! current command set: strings, integers, errors, arrays and nulls.
//!
//! The implementation is split by concern: `dispatch` routes commands,
//! `transaction` owns MULTI/EXEC/WATCH state, `auth` owns AUTH/ACL, `pubsub`
//! owns subscriptions and delivery, `blocking` owns deferred blocking commands
//! and wakeups, `pause` defers commands during CLIENT PAUSE, `client` owns
//! HELLO and CLIENT metadata/replies, `reply` converts replies to RESP3, and
//! `command` holds shared classification helpers.

mod auth;
mod blocking;
mod client;
mod command;
mod dispatch;
mod pause;
mod pubsub;
mod replication;
mod reply;
mod transaction;

#[cfg(test)]
mod observability_tests;
#[cfg(test)]
mod tests;

use crate::engine::{DeferredCommand, Execution};
pub(crate) use dispatch::DeferredOutcome;
use std::collections::BTreeSet;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use std::time::Instant;

use crate::engine::{Action, AuthError, Store, WatchState};

use blocking::Blocked;
use command::arity;
use pause::PausedCommand;
use transaction::Multi;

const MAX_NAME_BYTES: usize = 256;
const MAX_LIBRARY_FIELD_BYTES: usize = 128;
static NEXT_CLIENT_ID: AtomicU64 = AtomicU64::new(1);

/// State belonging to one socket. Move this together with any borrowed client
/// lease; it contains no socket handles and is never shared across clients.
#[derive(Debug)]
pub struct Session {
    protocol: Protocol,
    reply_mode: ReplyMode,
    id: u64,
    name: Option<Vec<u8>>,
    library_name: Option<Vec<u8>>,
    library_version: Option<Vec<u8>>,
    multi: Option<Multi>,
    watched: WatchState,
    authenticated_user: Option<Vec<u8>>,
    tls_client_user: Option<Vec<u8>>,
    peer_ip: Option<IpAddr>,
    failed_auth: usize,
    close_requested: bool,
    pubsub_sender: Option<SyncSender<Vec<u8>>>,
    monitoring: bool,
    /// Per-connection `CLIENT NO-TOUCH ON`: suppress implicit read-side LFU
    /// refreshes only; writes, expiry, hit/miss statistics and other clients
    /// are unchanged.
    no_touch: bool,
    /// This connection streams the replication snapshot and live stream.
    replication_link: bool,
    /// Open primary-side snapshot job, cleared once `RREPLEND` is written.
    snapshot_job: Option<u64>,
    pubsub_channels: BTreeSet<Vec<u8>>,
    pubsub_patterns: BTreeSet<Vec<u8>>,
    pubsub_shard_channels: BTreeSet<Vec<u8>>,
    blocked: Option<Blocked>,
    paused: Option<PausedCommand>,
    /// True only while the multi-owner reactor offers commands for deferral.
    defer_enabled: bool,
    /// Set by `execute_store` when the current command was handed to an owner.
    deferred: Option<DeferredCommand>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Protocol {
    Resp2,
    Resp3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReplyMode {
    On,
    Off,
    Skip,
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    pub fn new() -> Self {
        Self {
            protocol: Protocol::Resp2,
            reply_mode: ReplyMode::On,
            id: NEXT_CLIENT_ID.fetch_add(1, Ordering::Relaxed),
            name: None,
            library_name: None,
            library_version: None,
            multi: None,
            watched: WatchState::default(),
            authenticated_user: None,
            tls_client_user: None,
            peer_ip: None,
            failed_auth: 0,
            close_requested: false,
            pubsub_sender: None,
            monitoring: false,
            no_touch: false,
            replication_link: false,
            snapshot_job: None,
            pubsub_channels: BTreeSet::new(),
            pubsub_patterns: BTreeSet::new(),
            pubsub_shard_channels: BTreeSet::new(),
            blocked: None,
            paused: None,
            defer_enabled: false,
            deferred: None,
        }
    }
    /// Install the ACL identity established by a verified and fingerprint-mapped TLS certificate.
    pub(crate) fn set_tls_client_user(&mut self, username: Vec<u8>) {
        self.authenticated_user = Some(username.clone());
        self.tls_client_user = Some(username);
    }

    /// Record the accepted peer's IP for per-source authentication throttling.
    pub fn set_peer(&mut self, peer: SocketAddr) {
        self.peer_ip = Some(peer.ip());
    }

    /// Dispatch connection commands locally and all data commands through the
    /// stable public RESP2 Store API, adapting only this session's reply.
    pub fn execute(&mut self, store: &Store, arguments: &[&[u8]], output: &mut Vec<u8>) -> Action {
        // One relaxed store per command feeds the documented per-client `idle`
        // sampling: seconds since the last accepted command.
        store.touch_client(self.id);
        self.execute_on(store, arguments, output)
    }

    pub fn poll_blocked(&mut self, store: &Store) -> Option<Vec<u8>> {
        self.poll_blocked_on(store).map(|mut reply| {
            self.suppress_owned_reply(&mut reply);
            reply
        })
    }
    pub fn poll_paused(&mut self, store: &Store) -> Option<(Vec<u8>, Action)> {
        self.poll_paused_on(store).map(|(mut reply, action)| {
            self.suppress_owned_reply(&mut reply);
            (reply, action)
        })
    }

    pub(crate) fn has_transaction(&self) -> bool {
        self.multi.is_some()
    }

    /// Commands a connection-owning worker reactor may execute without the
    /// owner-local data executor. Everything else migrates to the owner.
    pub(crate) fn is_local_command<E: Execution>(&self, store: &E, arguments: &[&[u8]]) -> bool {
        let Some(command) = arguments.first() else {
            return false;
        };
        (command.eq_ignore_ascii_case(b"PING")
            || command.eq_ignore_ascii_case(b"ECHO")
            || command.eq_ignore_ascii_case(b"QUIT"))
            && self.reply_mode == ReplyMode::On
            && self.multi.is_none()
            && !self.is_subscribed()
            && !self.monitoring
            && !self.is_blocked()
            && !self.is_paused()
            && store.security() == (false, false)
            && {
                let observers = store.observers();
                !observers.slowlog
                    && !observers.latency
                    && !observers.commandstats
                    && !observers.paused
                    && !observers.monitor
                    && !observers.budget
            }
            && !self.command_paused(store, arguments)
    }

    pub(crate) fn execute_on<E: Execution>(
        &mut self,
        store: &E,
        arguments: &[&[u8]],
        output: &mut Vec<u8>,
    ) -> Action {
        let start = output.len();
        let reply_mode_before = self.reply_mode;
        // Bare PING in a plain RESP session is the hottest command. Keep the
        // exact authorization, pause, monitor, budget and observer behavior,
        // but skip the generic dispatcher and its connection-control probes.
        // Budget presence is part of the same security-word load; an enabled
        // budget sends PING through the generic path below, where the already
        // loaded observer word gates admission without a second load.
        if arguments.len() == 1
            && arguments[0].eq_ignore_ascii_case(b"PING")
            && self.reply_mode == ReplyMode::On
            && self.multi.is_none()
            && !self.is_subscribed()
            && !self.monitoring
            && !self.is_blocked()
            && !self.is_paused()
            && store.hot_path_clear()
            && !self.command_paused(store, arguments)
        {
            store.record_command(self.id);
            store.monitor_command(self.id, arguments);
            let slowlog = store.slowlog_enabled();
            let latency = store.latency_enabled();
            let commandstats = store.commandstats_enabled();
            let metrics = store.metrics_enabled();
            let started = (slowlog || latency || commandstats || metrics).then(Instant::now);
            let reply_start = output.len();
            output.extend_from_slice(b"+PONG\r\n");
            if let Some(started) = started {
                let reply = &output[reply_start..];
                if latency || commandstats || metrics {
                    let elapsed = started.elapsed();
                    if commandstats || metrics {
                        store.record_command_stats(arguments.first().copied(), elapsed, reply);
                    }
                    if latency {
                        store.record_command_latency(elapsed);
                    }
                }
                if slowlog {
                    self.record_slowlog(store, arguments, started);
                }
            }
            return Action::Continue;
        }
        // Use the common observation/error-accounting epilogue in every
        // collector configuration. execute_inner already specializes ordinary
        // commands after the normal authorization and subscriber checks.
        // One load covers every hot-path gate: pause, collectors and monitor.
        let observers = store.observers();
        // Overload admission precedes execution: a rejected command is not
        // executed, recorded or observed, and the client may retry in the next
        // window. Reply suppression still applies so CLIENT REPLY OFF/SKIP
        // callers see an unchanged stream. AUTH/HELLO/QUIT are exempt so an
        // exhausted budget can never lock a client out of its handshake.
        if observers.budget {
            let handshake = arguments.first().is_some_and(|name| {
                name.eq_ignore_ascii_case(b"AUTH")
                    || name.eq_ignore_ascii_case(b"HELLO")
                    || name.eq_ignore_ascii_case(b"QUIT")
            });
            let admission = if handshake {
                crate::engine::CommandAdmission::Allowed
            } else {
                store.admit_command(self.authenticated_user.as_deref())
            };
            if admission != crate::engine::CommandAdmission::Allowed {
                store.record_command_budget_rejection();
                output.extend_from_slice(match admission {
                    crate::engine::CommandAdmission::UserExceeded => {
                        b"-ERR overload: user command budget exhausted\r\n"
                    }
                    _ => b"-ERR overload: global command budget exhausted\r\n",
                });
                self.suppress_reply_at(output, start, reply_mode_before, arguments);
                return Action::Continue;
            }
        }
        if observers.paused && self.pause_command(store, arguments) {
            return Action::Continue;
        }
        let (slowlog, latency) = arguments.first().map_or((false, false), |command| {
            let queued = self.multi.is_some() && !command.eq_ignore_ascii_case(b"EXEC");
            (!queued && observers.slowlog, !queued && observers.latency)
        });
        // CONFIG, or EXEC containing a queued CONFIG, can enable commandstats
        // during this dispatch. Check these cold exceptions only if no observer
        // already needs a timer; an individually queued CONFIG changes nothing.
        let observed = slowlog || latency || observers.commandstats || store.metrics_enabled();
        let may_enable = !observed
            && arguments.first().is_some_and(|name| {
                name.eq_ignore_ascii_case(b"EXEC")
                    || (self.multi.is_none() && name.eq_ignore_ascii_case(b"CONFIG"))
            });
        let started = (observed || may_enable).then(Instant::now);
        let reply_start = output.len();
        let action = self.execute_inner(store, arguments, output);
        // A deferred command produces no reply yet; the socket loop records its
        // slowlog entry and error from the owner reply in pipeline order.
        if self.deferred.is_some() {
            return action;
        }
        if let Some(started) = started {
            let reply = &output[reply_start..];
            if latency
                || store.metrics_enabled()
                || (store.commandstats_enabled() && reply != b"+QUEUED\r\n")
            {
                let elapsed = started.elapsed();
                if reply != b"+QUEUED\r\n" {
                    store.record_command_stats(arguments.first().copied(), elapsed, reply);
                }
                if latency {
                    store.record_command_latency(elapsed);
                }
            }
            if slowlog {
                if let Some(blocked) = self.blocked.as_mut() {
                    blocked.slowlog = Some((
                        started,
                        arguments.iter().map(|argument| argument.to_vec()).collect(),
                    ));
                } else {
                    self.record_slowlog(store, arguments, started);
                }
            }
        }
        if output.get(start) == Some(&b'-') {
            store.record_error(&output[start..]);
        }
        self.suppress_reply_at(output, start, reply_mode_before, arguments);
        action
    }

    fn suppress_reply_at(
        &mut self,
        output: &mut Vec<u8>,
        start: usize,
        mode_before: ReplyMode,
        arguments: &[&[u8]],
    ) {
        let arms_skip = arguments.len() == 3
            && arguments[0].eq_ignore_ascii_case(b"CLIENT")
            && arguments[1].eq_ignore_ascii_case(b"REPLY")
            && arguments[2].eq_ignore_ascii_case(b"SKIP");
        let suppress = match mode_before {
            ReplyMode::Off => self.reply_mode != ReplyMode::On,
            ReplyMode::Skip => true,
            ReplyMode::On => false,
        };
        if mode_before == ReplyMode::Skip && !arms_skip {
            self.reply_mode = ReplyMode::On;
        }
        if suppress {
            output.truncate(start);
        }
    }

    fn suppress_owned_reply(&mut self, reply: &mut Vec<u8>) {
        let suppress = self.reply_mode != ReplyMode::On;
        if self.reply_mode == ReplyMode::Skip {
            self.reply_mode = ReplyMode::On;
        }
        if suppress {
            reply.clear();
        }
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    /// Disconnect-equivalent server-side context reset (Redis RESET).
    pub(super) fn reset<E: Execution>(
        &mut self,
        store: &E,
        arguments: &[&[u8]],
        output: &mut Vec<u8>,
    ) -> Action {
        if arguments.len() != 1 {
            arity("reset", output);
            return Action::Continue;
        }
        if let Some(tls_user) = self.tls_client_user.as_deref()
            && let Err(error) = store.restore_tls_client_identity(self.id, tls_user)
        {
            match error {
                AuthError::ConnectionLimit => {
                    output.extend_from_slice(b"-ERR max connections reached for user\r\n")
                }
                _ => output.extend_from_slice(b"-ERR internal authentication error\r\n"),
            }
            return Action::Continue;
        }
        self.multi = None;
        self.watched = WatchState::default();
        self.blocked = None;
        self.sync_blocked(store);
        self.monitoring = false;
        store.remove_monitor(self.id);
        if self.replication_link {
            self.replication_link = false;
            self.snapshot_job = None;
            store.remove_replication_link(self.id);
        }
        for channel in std::mem::take(&mut self.pubsub_channels) {
            store.pubsub_unsubscribe(false, &channel, self.id);
        }
        for pattern in std::mem::take(&mut self.pubsub_patterns) {
            store.pubsub_unsubscribe(true, &pattern, self.id);
        }
        for channel in std::mem::take(&mut self.pubsub_shard_channels) {
            store.pubsub_unsubscribe_shard(&channel, self.id);
        }
        self.protocol = Protocol::Resp2;
        self.reply_mode = ReplyMode::On;
        self.no_touch = false;
        self.authenticated_user = self.tls_client_user.clone();
        self.failed_auth = 0;
        self.close_requested = false;
        self.sync_client_metadata(store);
        output.extend_from_slice(b"+RESET\r\n");
        Action::Continue
    }
}
