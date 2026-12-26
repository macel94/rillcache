//! Command routing, authorization ordering and RESP3 reply adaptation.

use crate::engine::Execution;
use std::io::Write;

use crate::engine::{
    Access, Action, DeferredCommand, WatchState, XReadGroupStart, parse_xreadgroup,
};
use crate::protocol::encode_bulk;

use super::Protocol;
use super::ReplyMode;
use super::Session;
use super::client::select;
use super::command::{allows_subscriber_command, arity, command_name, is_auth_exempt};
use super::reply::{convert_hash_pairs, convert_resp2_reply, uses_hash_pairs};

/// Commands whose reply or connection state is produced by the session itself,
/// plus blocking/pub-sub operations. They always keep the synchronous path so a
/// deferred batch can never reorder or swallow a local effect.
fn is_connection_command(command: &[u8]) -> bool {
    [
        b"RESET".as_slice(),
        b"MULTI",
        b"EXEC",
        b"DISCARD",
        b"WATCH",
        b"UNWATCH",
        b"QUIT",
        b"MONITOR",
        b"WAITAOF",
        b"RREPLSYNC",
        b"SHUTDOWN",
        b"SUBSCRIBE",
        b"PSUBSCRIBE",
        b"UNSUBSCRIBE",
        b"PUNSUBSCRIBE",
        b"SSUBSCRIBE",
        b"SUNSUBSCRIBE",
        b"BLPOP",
        b"BRPOP",
        b"BLMPOP",
        b"BLMOVE",
        b"BRPOPLPUSH",
        b"BZPOPMIN",
        b"BZPOPMAX",
        b"BZMPOP",
        b"XREAD",
        b"XREADGROUP",
        b"PUBLISH",
        b"SPUBLISH",
        b"PUBSUB",
        b"PING",
        b"HELLO",
        b"CLIENT",
        b"SELECT",
        b"AUTH",
        b"ACL",
    ]
    .iter()
    .any(|name| command.eq_ignore_ascii_case(name))
}

/// Result of one command offered to a deferred execution boundary.
pub(crate) enum DeferredOutcome {
    /// The command used the ordinary local/blocking path and already wrote its reply.
    Complete(Action),
    /// The command was copied for an owner batch and has not produced a reply yet.
    Deferred {
        command: DeferredCommand,
        action: Action,
    },
}

impl Session {
    /// True when this command may be handed to an owner worker without changing
    /// reply order, observer accounting or connection-local state. Callers that
    /// still need the exact reply must use [`Self::execute_deferred_on`].
    pub(crate) fn may_defer<E: Execution>(&self, store: &E, arguments: &[&[u8]]) -> bool {
        if self.multi.is_some()
            || self.is_subscribed()
            || self.monitoring
            || self.is_blocked()
            || self.is_paused()
            || store.latency_enabled()
            || store.commandstats_enabled()
        {
            return false;
        }
        let Some(command) = arguments.first() else {
            return false;
        };
        !is_connection_command(command) && store.can_defer(arguments)
    }

    /// Execute one parsed command, allowing `store.defer` to hand ordinary
    /// single-owner work to a worker. The caller owns completion ordering.
    pub(crate) fn execute_deferred_on<E: Execution>(
        &mut self,
        store: &E,
        arguments: &[&[u8]],
        output: &mut Vec<u8>,
    ) -> DeferredOutcome {
        debug_assert!(!self.defer_enabled);
        self.defer_enabled = true;
        self.deferred = None;
        let action = self.execute_on(store, arguments, output);
        self.defer_enabled = false;
        match self.deferred.take() {
            Some(command) => DeferredOutcome::Deferred { command, action },
            None => DeferredOutcome::Complete(action),
        }
    }

    /// Append an owner reply in its original pipeline position, applying the
    /// session's RESP3 conversion. Returns the reply start for error accounting.
    pub(crate) fn append_deferred_reply(
        &self,
        output: &mut Vec<u8>,
        reply: &[u8],
        arguments: Option<&[Vec<u8>]>,
    ) -> usize {
        let start = output.len();
        output.extend_from_slice(reply);
        self.convert_command_reply(start, output, arguments);
        start
    }

    /// Record the original command once its deferred reply arrives. The start
    /// time is captured by the socket loop, so queue/hop time is included.
    pub(crate) fn record_deferred_slowlog<E: Execution>(
        &self,
        store: &E,
        arguments: &[&[u8]],
        started: std::time::Instant,
    ) {
        self.record_slowlog(store, arguments, started);
    }

    pub(super) fn execute_inner<E: Execution>(
        &mut self,
        store: &E,
        arguments: &[&[u8]],
        output: &mut Vec<u8>,
    ) -> Action {
        let Some(command) = arguments.first() else {
            output.extend_from_slice(b"-ERR empty command\r\n");
            return Action::Continue;
        };
        store.record_command(self.id);
        if store.observers().monitor {
            store.monitor_command(self.id, arguments);
        }
        if command.eq_ignore_ascii_case(b"RESET") {
            return self.reset(store, arguments, output);
        }
        if !is_auth_exempt(command) {
            let (authentication_required, acl_restricted) = store.security();
            if authentication_required && self.authenticated_user.is_none() {
                self.log_denial(store, "noauth", "toplevel", command);
                output.extend_from_slice(b"-NOAUTH Authentication required.\r\n");
                return Action::Continue;
            }
            if authentication_required || acl_restricted || self.authenticated_user.is_some() {
                match store.authorize(self.authenticated_user.as_deref(), arguments) {
                    Access::Allowed => {}
                    Access::NoAuth => {
                        self.log_denial(store, "noauth", "toplevel", command);
                        output.extend_from_slice(b"-NOAUTH Authentication required.\r\n");
                        return Action::Continue;
                    }
                    Access::DeniedCommand => {
                        let name = command_name(command);
                        self.log_denial(store, "command", "toplevel", name.as_bytes());
                        let _ = write!(
                            output,
                            "-NOPERM this user has no permissions to run the '{name}' command\r\n"
                        );
                        if let Some(multi) = self.multi.as_mut() {
                            multi.dirty = true;
                        }
                        return Action::Continue;
                    }
                    Access::DeniedKey(key) => {
                        self.log_denial(store, "key", "toplevel", &key);
                        output.extend_from_slice(
                            b"-NOPERM this user has no permissions to access one of the keys used as arguments\r\n",
                        );
                        if let Some(multi) = self.multi.as_mut() {
                            multi.dirty = true;
                        }
                        return Action::Continue;
                    }
                    Access::DeniedKeyspace(command) => {
                        self.log_denial(store, "key", "toplevel", &command);
                        output.extend_from_slice(
                            b"-NOPERM keyspace-wide commands require an all-key ACL grant with the required access\r\n",
                        );
                        if let Some(multi) = self.multi.as_mut() {
                            multi.dirty = true;
                        }
                        return Action::Continue;
                    }
                    Access::DeniedChannel(channel) => {
                        self.log_denial(store, "channel", "toplevel", &channel);
                        output.extend_from_slice(
                            b"-NOPERM this user has no permissions to access one of the channels used as arguments\r\n",
                        );
                        if let Some(multi) = self.multi.as_mut() {
                            multi.dirty = true;
                        }
                        return Action::Continue;
                    }
                }
            }
        }
        let subscribed = self.is_subscribed();
        if subscribed && self.protocol == Protocol::Resp2 && !allows_subscriber_command(command) {
            let name = command_name(command);
            let _ = write!(
                output,
                "-ERR Can't execute '{name}': only (P|S)SUBSCRIBE / (P|S)UNSUBSCRIBE / PING / QUIT / RESET are allowed in this context\r\n"
            );
            return Action::Continue;
        }
        // Ordinary data requests need none of the cold connection-control
        // probes below. Authorization/subscriber restrictions still run first;
        // MULTI queueing and RESP2 subscriber PING keep their original paths.
        if self.multi.is_none()
            && (!subscribed || self.protocol != Protocol::Resp2)
            && (command.eq_ignore_ascii_case(b"PING")
                || command.eq_ignore_ascii_case(b"GET")
                || command.eq_ignore_ascii_case(b"SET")
                || command.eq_ignore_ascii_case(b"ECHO"))
        {
            if command.eq_ignore_ascii_case(b"PING") {
                match arguments.len() {
                    1 => output.extend_from_slice(b"+PONG\r\n"),
                    2 => encode_bulk(Some(arguments[1]), output),
                    _ => arity("ping", output),
                }
                return Action::Continue;
            }
            return self.execute_store(store, arguments, output);
        }
        if command.eq_ignore_ascii_case(b"MULTI") {
            self.multi(arguments, output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"EXEC") {
            return self.exec(store, arguments, output);
        }
        if command.eq_ignore_ascii_case(b"DISCARD") {
            self.discard(arguments, output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"WATCH") {
            self.watch(store, arguments, output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"UNWATCH") {
            self.unwatch(arguments, output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"QUIT") {
            // QUIT executes immediately even inside MULTI, as in Redis.
            self.multi = None;
            self.watched = WatchState::default();
            self.pubsub_channels.clear();
            self.pubsub_patterns.clear();
            self.pubsub_shard_channels.clear();
            self.blocked = None;
            self.sync_blocked(store);
        } else if self.multi.is_some() {
            self.queue(arguments, output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"MONITOR") {
            self.monitor(store, arguments, output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"WAITAOF") {
            self.waitaof(store, arguments, output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(crate::engine::RESYNC_COMMAND) {
            self.replication_sync(store, &arguments[1..], output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"SHUTDOWN") {
            store.shutdown_command(arguments, output);
            return if store.shutdown_requested() {
                Action::Close
            } else {
                Action::Continue
            };
        }
        if command.eq_ignore_ascii_case(b"SUBSCRIBE") {
            self.subscribe(store, &arguments[1..], false, output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"PSUBSCRIBE") {
            self.subscribe(store, &arguments[1..], true, output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"UNSUBSCRIBE") {
            self.unsubscribe(store, &arguments[1..], false, output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"PUNSUBSCRIBE") {
            self.unsubscribe(store, &arguments[1..], true, output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"SSUBSCRIBE") {
            self.subscribe_shard(store, &arguments[1..], output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"SUNSUBSCRIBE") {
            self.unsubscribe_shard(store, &arguments[1..], output);
            return Action::Continue;
        }
        // A read-only replica rejects client writes here as well: the blocking
        // and turn-based paths below mutate data without passing through the
        // dispatch gate. Queued MULTI writes are rejected at EXEC time instead,
        // so queueing keeps its standard `+QUEUED` reply.
        if self.multi.is_none()
            && store.replica_read_only()
            && crate::engine::is_write_command(command)
        {
            output.extend_from_slice(crate::engine::READONLY_REPLY);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"BLPOP") || command.eq_ignore_ascii_case(b"BRPOP") {
            let left = command.eq_ignore_ascii_case(b"BLPOP");
            self.blocking(store, &arguments[1..], left, output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"BLMPOP") {
            self.blocking_lmpop(store, &arguments[1..], output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"BLMOVE") || command.eq_ignore_ascii_case(b"BRPOPLPUSH") {
            self.blocking_list_move(store, arguments, output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"BZPOPMIN") || command.eq_ignore_ascii_case(b"BZPOPMAX") {
            let max = command.eq_ignore_ascii_case(b"BZPOPMAX");
            self.blocking_zset_single(store, &arguments[1..], max, output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"BZMPOP") {
            self.blocking_zpop(store, &arguments[1..], output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"XREAD") {
            self.xread(store, arguments, output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"XREADGROUP")
            && let Ok(options) = parse_xreadgroup(arguments)
            && options.block.is_some()
            && options
                .starts
                .iter()
                .all(|start| matches!(start, XReadGroupStart::New))
        {
            self.blocking_xreadgroup(store, &options, output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"PUBLISH") {
            self.publish(store, arguments, output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"SPUBLISH") {
            self.spublish(store, arguments, output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"PUBSUB") {
            self.pubsub(store, &arguments[1..], output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"PING")
            && self.is_subscribed()
            && self.protocol == Protocol::Resp2
        {
            self.subscriber_ping(&arguments[1..], output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"HELLO") {
            self.hello(store, &arguments[1..], output);
            self.refresh_pubsub_protocol(store);
            self.sync_client_metadata(store);
            return if self.close_requested {
                Action::Close
            } else {
                Action::Continue
            };
        }
        if command.eq_ignore_ascii_case(b"CLIENT") {
            self.client(store, &arguments[1..], output);
            self.sync_client_metadata(store);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"SELECT") {
            select(&arguments[1..], output);
            return Action::Continue;
        }
        if command.eq_ignore_ascii_case(b"AUTH") {
            self.auth(store, &arguments[1..], output);
            self.sync_client_metadata(store);
            return if self.close_requested {
                Action::Close
            } else {
                Action::Continue
            };
        }
        if command.eq_ignore_ascii_case(b"ACL") {
            self.acl(store, &arguments[1..], output);
            return Action::Continue;
        }

        self.execute_store(store, arguments, output)
    }

    pub(super) fn execute_store<E: Execution>(
        &mut self,
        store: &E,
        arguments: &[&[u8]],
        output: &mut Vec<u8>,
    ) -> Action {
        if self.defer_enabled
            && self.reply_mode == ReplyMode::On
            && self.multi.is_none()
            && !self.is_subscribed()
            && !self.monitoring
            && !self.is_blocked()
            && !self.is_paused()
            && !store.latency_enabled()
            && !store.commandstats_enabled()
            && let Some(mut command) = store.defer(arguments)
        {
            command.no_touch = self.no_touch;
            self.deferred = Some(command);
            return Action::Continue;
        }
        let start = output.len();
        let action = store.execute_with_no_touch(arguments, output, self.no_touch);
        self.convert_command_reply(start, output, Some(arguments));
        action
    }

    fn convert_command_reply<B: AsRef<[u8]>>(
        &self,
        start: usize,
        output: &mut Vec<u8>,
        arguments: Option<&[B]>,
    ) {
        if self.protocol == Protocol::Resp3 && arguments.is_some_and(uses_hash_pairs) {
            let converted = convert_hash_pairs(&output[start..]);
            output.truncate(start);
            output.extend_from_slice(&converted);
        } else {
            self.convert_reply(start, output);
        }
    }

    pub(super) fn convert_reply(&self, start: usize, output: &mut Vec<u8>) {
        if self.protocol == Protocol::Resp3 {
            let converted = convert_resp2_reply(&output[start..]);
            output.truncate(start);
            output.extend_from_slice(&converted);
        }
    }
}
