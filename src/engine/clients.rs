//! Bounded process-local client registry for CLIENT LIST/KILL and INFO clients.

#[cfg(test)]
use super::ShardExecutor;
use std::net::{SocketAddr, TcpStream};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::sync::atomic::Ordering;
use std::time::Instant;

/// Shutdown handle for one admitted client socket. TCP and Unix-domain peers use
/// the same registry, admission budget and `CLIENT KILL` path.
#[derive(Debug)]
pub enum ControlSocket {
    Tcp(TcpStream),
    #[cfg(unix)]
    Unix(UnixStream),
}

impl ControlSocket {
    pub(crate) fn try_clone(&self) -> std::io::Result<Self> {
        match self {
            Self::Tcp(stream) => stream.try_clone().map(Self::Tcp),
            #[cfg(unix)]
            Self::Unix(stream) => stream.try_clone().map(Self::Unix),
        }
    }

    pub(crate) fn shutdown(&self, how: std::net::Shutdown) -> std::io::Result<()> {
        match self {
            Self::Tcp(stream) => stream.shutdown(how),
            #[cfg(unix)]
            Self::Unix(stream) => stream.shutdown(how),
        }
    }

    fn fd(&self) -> i32 {
        match self {
            Self::Tcp(stream) => stream_fd(stream),
            #[cfg(unix)]
            Self::Unix(stream) => stream_fd(stream),
        }
    }
}

#[derive(Debug)]
pub struct ClientRecord {
    pub(super) id: u64,
    pub(super) addr: String,
    pub(super) laddr: String,
    pub(super) name: Option<Vec<u8>>,
    pub(super) library_name: Option<Vec<u8>>,
    pub(super) library_version: Option<Vec<u8>>,
    pub(super) resp3: bool,
    pub(super) no_touch: bool,
    pub(super) user: Option<Vec<u8>>,
    pub(super) created: Instant,
    /// Monotonic milliseconds since `created` at the client's last command.
    pub(super) last_command_ms: std::sync::atomic::AtomicU64,
    /// Server-side socket descriptor, `-1` when the transport cannot report one.
    pub(super) fd: i32,
    pub(super) blocked: std::sync::atomic::AtomicBool,
    pub(super) control: Option<ControlSocket>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnblockMode {
    Timeout,
    Error,
}

#[derive(Clone, Debug)]
pub struct ClientSnapshot {
    pub id: u64,
    pub addr: String,
    pub laddr: String,
    pub name: Option<Vec<u8>>,
    pub library_name: Option<Vec<u8>>,
    pub library_version: Option<Vec<u8>>,
    pub resp3: bool,
    pub no_touch: bool,
    pub user: Vec<u8>,
    pub age_seconds: u64,
    pub age_ms: u64,
    /// Seconds since this client's last command (updated once per command).
    pub idle_seconds: u64,
    /// Server-side socket descriptor, `-1` when unknown.
    pub fd: i64,
    pub blocked: bool,
    pub sub: usize,
    pub psub: usize,
    pub ssub: usize,
}

const PAUSE_WRITE_ONLY: u64 = 1 << 63;

impl super::ServerServices {
    /// Pause client command processing until `timeout_ms` milliseconds from the
    /// current clock. A later deadline wins; an ALL pause is not downgraded by a
    /// later WRITE pause. The deadline and mode live in one atomic word so a
    /// command observes one coherent pause decision.
    pub(crate) fn pause_clients(&self, timeout_ms: i64, writes_only: bool) {
        let now = u64::try_from(self.clock.now_ms().max(0)).unwrap_or(0);
        let end = now.saturating_add(u64::try_from(timeout_ms).unwrap_or(0));
        let mut current = self.client_pause.load(Ordering::Relaxed);
        loop {
            let deadline = current & !PAUSE_WRITE_ONLY;
            let active = deadline > now;
            let mode = if writes_only && (!active || current & PAUSE_WRITE_ONLY != 0) {
                PAUSE_WRITE_ONLY
            } else {
                0
            };
            let deadline = if active && deadline > end {
                deadline
            } else {
                end
            };
            let candidate = deadline | mode;
            match self.client_pause.compare_exchange_weak(
                current,
                candidate,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => {
                    self.refresh_observers();
                    return;
                }
                Err(observed) => current = observed,
            }
        }
    }

    pub(crate) fn unpause_clients(&self) {
        self.client_pause.store(0, Ordering::Relaxed);
        self.refresh_observers();
    }

    /// Returns `Some(writes_only)` while a pause is active.
    pub(crate) fn client_pause_mode(&self) -> Option<bool> {
        let current = self.client_pause.load(Ordering::Relaxed);
        let deadline = current & !PAUSE_WRITE_ONLY;
        // Zero can never be active, regardless of the wall clock. Avoid a
        // dynamic clock call on ordinary dispatch; nonzero pause semantics
        // and the coherent atomic deadline/mode snapshot remain unchanged.
        if deadline == 0 {
            return None;
        }
        let now = u64::try_from(self.clock.now_ms().max(0)).unwrap_or(0);
        (deadline > now).then_some(current & PAUSE_WRITE_ONLY != 0)
    }

    pub(crate) fn client_address(&self, id: u64) -> Option<String> {
        self.clients
            .read()
            .ok()?
            .get(&id)
            .map(|client| client.addr.clone())
    }

    pub fn register_client(
        &self,
        id: u64,
        addr: SocketAddr,
        laddr: SocketAddr,
        control: TcpStream,
    ) {
        self.register_client_with(
            id,
            addr.to_string(),
            laddr.to_string(),
            ControlSocket::Tcp(control),
        );
    }

    /// Register a Unix-domain-socket client. Its `addr`/`laddr` strings are the
    /// socket path with `:0`, matching the Redis `CLIENT LIST` convention for a
    /// filesystem peer, and `CLIENT KILL`/`ADDR` filters compare those strings.
    #[cfg(unix)]
    pub fn register_unix_client(&self, id: u64, path: &str, control: UnixStream) {
        let address = format!("{path}:0");
        self.register_client_with(id, address.clone(), address, ControlSocket::Unix(control));
    }

    fn register_client_with(&self, id: u64, addr: String, laddr: String, control: ControlSocket) {
        if let Ok(mut clients) = self.clients.write() {
            clients.insert(
                id,
                ClientRecord {
                    id,
                    addr,
                    laddr,
                    name: None,
                    library_name: None,
                    library_version: None,
                    resp3: false,
                    no_touch: false,
                    user: None,
                    created: Instant::now(),
                    last_command_ms: std::sync::atomic::AtomicU64::new(0),
                    fd: control.fd(),
                    blocked: std::sync::atomic::AtomicBool::new(false),
                    control: Some(control),
                },
            );
        }
    }

    pub fn unregister_client(&self, id: u64) {
        self.remove_monitor(id);
        // A closed replica connection drops its bounded stream sink and any
        // snapshot job it owned, so a later replica can resynchronise.
        self.remove_replication_link(id);
        if let Ok(mut requests) = self.unblock_requests.lock() {
            requests.remove(&id);
        }
        if let Ok(mut clients) = self.clients.write() {
            clients.remove(&id);
        }
    }

    /// Request a wake-up for a blocked connection. Returns false when the target
    /// is unknown or not currently blocked.
    pub fn request_unblock(&self, id: u64, mode: UnblockMode) -> bool {
        let blocked = self
            .client_snapshot(id)
            .is_some_and(|client| client.blocked);
        if !blocked {
            return false;
        }
        if let Ok(mut requests) = self.unblock_requests.lock() {
            requests.insert(id, mode);
            true
        } else {
            false
        }
    }

    pub fn take_unblock(&self, id: u64) -> Option<UnblockMode> {
        self.unblock_requests
            .lock()
            .ok()
            .and_then(|mut requests| requests.remove(&id))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_client_metadata(
        &self,
        id: u64,
        name: Option<&[u8]>,
        library_name: Option<&[u8]>,
        library_version: Option<&[u8]>,
        resp3: bool,
        no_touch: bool,
        user: Option<&[u8]>,
    ) {
        if let Ok(mut clients) = self.clients.write()
            && let Some(record) = clients.get_mut(&id)
        {
            record.name = name.map(<[u8]>::to_vec);
            record.library_name = library_name.map(<[u8]>::to_vec);
            record.library_version = library_version.map(<[u8]>::to_vec);
            record.resp3 = resp3;
            record.no_touch = no_touch;
            record.user = user.map(<[u8]>::to_vec);
        }
    }

    pub fn connected_clients(&self) -> usize {
        self.clients.read().map_or(0, |clients| clients.len())
    }

    pub fn client_snapshots(&self, type_filter: Option<bool>) -> Vec<ClientSnapshot> {
        let Ok(clients) = self.clients.read() else {
            return Vec::new();
        };
        let mut snapshots = Vec::with_capacity(clients.len());
        for record in clients.values() {
            let (sub, psub, ssub) = self.pubsub_counts(record.id);
            let pubsub = sub + psub + ssub > 0;
            if type_filter.is_some_and(|wanted| wanted != pubsub) {
                continue;
            }
            snapshots.push(ClientSnapshot {
                id: record.id,
                addr: record.addr.clone(),
                laddr: record.laddr.clone(),
                name: record.name.clone(),
                library_name: record.library_name.clone(),
                library_version: record.library_version.clone(),
                resp3: record.resp3,
                no_touch: record.no_touch,
                user: record.user.clone().unwrap_or_else(|| b"default".to_vec()),
                age_seconds: record.created.elapsed().as_secs(),
                age_ms: u64::try_from(record.created.elapsed().as_millis()).unwrap_or(u64::MAX),
                idle_seconds: record.created.elapsed().as_secs().saturating_sub(
                    record
                        .last_command_ms
                        .load(std::sync::atomic::Ordering::Relaxed)
                        / 1_000,
                ),
                fd: i64::from(record.fd),
                blocked: record.blocked.load(std::sync::atomic::Ordering::Relaxed),
                sub,
                psub,
                ssub,
            });
        }
        snapshots.sort_unstable_by_key(|snapshot| snapshot.id);
        snapshots
    }

    pub fn set_client_blocked(&self, id: u64, blocked: bool) {
        if let Ok(clients) = self.clients.read()
            && let Some(record) = clients.get(&id)
        {
            record
                .blocked
                .store(blocked, std::sync::atomic::Ordering::Relaxed);
        }
        if !blocked && let Ok(mut requests) = self.unblock_requests.lock() {
            requests.remove(&id);
        }
    }

    /// Record that this client just ran a command. One relaxed store per command.
    pub fn touch_client(&self, id: u64) {
        if let Ok(clients) = self.clients.read()
            && let Some(record) = clients.get(&id)
        {
            record.last_command_ms.store(
                u64::try_from(record.created.elapsed().as_millis()).unwrap_or(u64::MAX),
                std::sync::atomic::Ordering::Relaxed,
            );
        }
    }

    pub fn blocked_clients(&self) -> usize {
        self.clients.read().map_or(0, |clients| {
            clients
                .values()
                .filter(|record| record.blocked.load(std::sync::atomic::Ordering::Relaxed))
                .count()
        })
    }

    pub fn client_snapshot(&self, id: u64) -> Option<ClientSnapshot> {
        self.client_snapshots(None)
            .into_iter()
            .find(|snapshot| snapshot.id == id)
    }

    /// Close every listed client except `skip`. Controls are cloned under the
    /// registry lock and shut down after it is released.
    pub fn client_kill_ids(&self, ids: &[u64], skip: u64) -> usize {
        let controls = {
            let Ok(mut clients) = self.clients.write() else {
                return 0;
            };
            let mut controls = Vec::new();
            for id in ids {
                if *id == skip {
                    continue;
                }
                if let Some(record) = clients.remove(id)
                    && let Some(control) = record.control
                    && let Ok(clone) = control.try_clone()
                {
                    controls.push(clone);
                }
            }
            controls
        };
        for control in &controls {
            let _ = control.shutdown(std::net::Shutdown::Both);
        }
        controls.len()
    }

    pub(super) fn pubsub_counts(&self, id: u64) -> (usize, usize, usize) {
        self.pubsub
            .read()
            .map_or((0, 0, 0), |pubsub| pubsub.counts_for(id))
    }
}

/// Server-side socket descriptor for CLIENT INFO/LIST, or -1 when the platform
/// cannot report it. This is the accepted socket, not the client's address.
#[cfg(unix)]
fn stream_fd(stream: &impl std::os::fd::AsRawFd) -> i32 {
    stream.as_raw_fd()
}

#[cfg(test)]
mod pause_tests {
    use super::*;

    #[test]
    fn pause_deadline_mode_and_unpause_are_coherent() {
        let store = ShardExecutor::new(1024);
        assert_eq!(store.client_pause_mode(), None);
        store.pause_clients(30, true);
        assert_eq!(store.client_pause_mode(), Some(true));
        store.pause_clients(1000, false);
        assert_eq!(store.client_pause_mode(), Some(false));
        store.pause_clients(1000, true);
        assert_eq!(store.client_pause_mode(), Some(false));
        store.unpause_clients();
        assert_eq!(store.client_pause_mode(), None);
        store.pause_clients(0, false);
        assert_eq!(store.client_pause_mode(), None);
        std::thread::sleep(std::time::Duration::from_millis(20));
        store.pause_clients(10, true);
        assert_eq!(store.client_pause_mode(), Some(true));
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert_eq!(store.client_pause_mode(), None);
    }
}
