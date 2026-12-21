//! Default Unix Tokio networking, portable managed-client fallback and fixed workers.

use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, sync_channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::engine::{
    Action, Auth, ErrorDialect, EvictionPolicy, FsyncPolicy, JournalAuth, NotifyFlags, Store,
};
use crate::protocol::{Limits, dispatch_request};
use crate::session::Session;
use std::path::PathBuf;

mod accept;
mod handoff;
mod metrics;
#[cfg(unix)]
mod multi;
mod ocsp;
mod pool;
#[cfg(unix)]
mod reactor;
#[cfg(test)]
mod storage_ownership_tests;
mod tls;
#[cfg(unix)]
mod tokio_io;
mod topology;
#[cfg(unix)]
mod unix;

/// One-CPU busy clients may briefly lend I/O to an existing managed client thread.
pub const CLIENT_HANDOFF_IDLE_US: u64 = 50;
/// Small-multicore leases stay held across the longer pipeline-1 request
/// interval so a busy client does not rebuild its lease for every reply.
pub const CLIENT_HANDOFF_MULTICORE_IDLE_US: u64 = 100;
/// Bound sharing to small CPU budgets; larger/unknown machines keep blocking I/O.
pub const CLIENT_HANDOFF_MAX_CPUS: usize = 4;
/// Small multicore budgets share busy I/O without one-CPU reply-yield hints.
pub const CLIENT_HANDOFF_MULTICORE_POLICY_VERSION: u64 = 8;
/// Continuous traffic cannot retain a coordinator/admission slot indefinitely.
pub const CLIENT_HANDOFF_MAX_EPOCH_MS: u64 = 100;
/// v2 requires recent reply activity before creating a new handoff epoch.
pub const CLIENT_HANDOFF_POLICY_VERSION: u64 = 2;

/// Fixed workers keep polling briefly after progress, then return to idle parking.
/// This is bounded active polling, not readiness notification or free CPU work.
pub const FIXED_WORKER_ACTIVE_POLL_US: u64 = 50;
/// A cooperative hint between bounded passes, not a hard real-time deadline.
pub const FIXED_WORKER_RUN_QUANTUM_US: u64 = 100;
/// v2 starts a fresh run interval after a voluntary yield/park returns.
pub const FIXED_WORKER_RUN_POLICY_VERSION: u64 = 2;

/// Maximum time each transport spends draining replies before forcing sockets closed.
pub(super) const CLIENT_DRAIN_TIMEOUT: Duration = Duration::from_secs(1);

/// Plain-TCP engine selected at bind time. The proven readiness reactor is the
/// plain-only default; TLS may select the Tokio-local owner path when its
/// persistence and authorization configuration permits it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IoMode {
    /// Mio readiness reactor with the published owner-local executor (default).
    #[default]
    Mio,
    /// Current-thread Tokio sockets, opted into with `--io-mode tokio`.
    Tokio,
}

/// Immutable bind-time scheduling decisions. Capacity is a hint, not a CPU budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SchedulingPolicy {
    /// Default Unix plain-TCP sockets use a readiness-based engine; compatible
    /// TLS configurations use the async owner-local transport.
    pub readiness_io: bool,
    /// Tokio is the selected readiness engine instead of the Mio reactor.
    pub tokio_transport: bool,
    /// Total network runtimes, including the accept/runtime-zero thread.
    /// One additional bounded cold-I/O service thread is accounted separately.
    pub tokio_worker_threads: usize,
    /// Tokio networking may colocate ordinary and TLS sockets with the local Data owner.
    pub tokio_compatibility_owner: bool,
    /// Plain-TCP connection-owning reactors; 0 means not applicable. One reactor
    /// owns data locally; additional workers migrate connections on first data use.
    pub socket_workers: usize,
    pub active_poll_us: u64,
    pub run_quantum_us: u64,
    pub single_reply_yield: bool,
    pub client_handoff_idle_us: u64,
    /// Independent temporary coordinators, not additional server threads.
    pub client_handoff_lanes: usize,
}
impl SchedulingPolicy {
    /// Version of this binary's multi-lane run policy; zero means no run budget.
    pub fn run_policy_version(self) -> u64 {
        if self.run_quantum_us == 0 {
            0
        } else {
            FIXED_WORKER_RUN_POLICY_VERSION
        }
    }

    /// Version of the captured client I/O policy; zero means disabled.
    pub fn client_handoff_policy_version(self) -> u64 {
        if self.client_handoff_idle_us == 0 {
            0
        } else if self.single_reply_yield {
            CLIENT_HANDOFF_POLICY_VERSION
        } else {
            CLIENT_HANDOFF_MULTICORE_POLICY_VERSION
        }
    }

    /// Captured policy's maximum epoch; checked between bounded passes.
    pub fn client_handoff_max_epoch_ms(self) -> u64 {
        if self.client_handoff_idle_us == 0 {
            0
        } else {
            CLIENT_HANDOFF_MAX_EPOCH_MS
        }
    }

    fn new(workers: Option<usize>, capacity: Option<usize>) -> Self {
        let handoff = workers.is_none()
            && capacity.is_some_and(|cpus| (1..=CLIENT_HANDOFF_MAX_CPUS).contains(&cpus));
        Self {
            readiness_io: false,
            tokio_transport: false,
            tokio_worker_threads: 0,
            tokio_compatibility_owner: false,
            socket_workers: 0,
            active_poll_us: if workers.is_some() {
                FIXED_WORKER_ACTIVE_POLL_US
            } else {
                0
            },
            run_quantum_us: if workers.is_some_and(|n| n > 1) {
                FIXED_WORKER_RUN_QUANTUM_US
            } else {
                0
            },
            single_reply_yield: workers.is_none() && capacity == Some(1),
            client_handoff_idle_us: if !handoff {
                0
            } else if capacity == Some(1) {
                CLIENT_HANDOFF_IDLE_US
            } else {
                CLIENT_HANDOFF_MULTICORE_IDLE_US
            },
            // Retain one coordinator at 1–3 CPUs; four CPUs can service two
            // independent groups without funneling every socket through one.
            client_handoff_lanes: if handoff {
                (capacity.unwrap_or(1) / 2).max(1)
            } else {
                0
            },
        }
    }
    fn with_smt_disabled(mut self, known_disabled: bool) -> Self {
        // Logical CPUs may be siblings on the same core. Extra busy pollers
        // must not assume independent execution resources when SMT is active
        // or the optional host hint is unavailable.
        if self.client_handoff_lanes > 1 && !known_disabled {
            self.client_handoff_lanes = 1;
        }
        self
    }

    fn yield_reply(self, commands: usize, permit: &Permit) -> bool {
        self.single_reply_yield && commands == 1 && permit.has_peers()
    }
}

// Also serves as a scheduling hint in blocking mode; admission there remains
// bounded by managed workers. Construct before spawn so failure drops the permit.
struct Permit(Arc<AtomicUsize>);
impl Permit {
    fn acquire(counter: &Arc<AtomicUsize>) -> Self {
        counter.fetch_add(1, Ordering::AcqRel);
        Self(Arc::clone(counter))
    }
    fn has_peers(&self) -> bool {
        self.0.load(Ordering::Relaxed) > 1
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

#[derive(Clone)]
pub struct Config {
    pub bind_addr: SocketAddr,
    pub max_clients: usize,
    /// Consecutive failed AUTH/HELLO AUTH attempts before the connection closes.
    /// Zero disables the per-connection budget.
    pub auth_failure_limit: usize,
    /// Failed authentication attempts per peer IP before a temporary lockout.
    /// Zero disables the per-source budget.
    pub auth_source_limit: usize,
    /// Failed authentication attempts across all clients in this process before
    /// a temporary global lockout. Zero disables the process-local budget.
    pub auth_global_limit: usize,
    /// Per-source and process-global failure window/lockout duration in milliseconds.
    pub auth_source_window_ms: u64,
    /// None: Unix readiness plain-TCP engine (Mio by default, Tokio when
    /// `io_mode` is `Tokio`); cold configurations and non-Unix retain managed
    /// blocking clients. Some(1..=64): fixed I/O/execution lanes.
    pub worker_threads: Option<usize>,
    /// Explicit plain-TCP engine opt-in; `IoMode::Mio` is the default.
    pub io_mode: IoMode,
    /// Opt-in multi-owner data execution. `None` or `Some(1)` keeps the proven
    /// one-owner path; `Some(2..=64)` starts that many owned data workers.
    pub storage_owners: Option<usize>,
    /// Plain-TCP readiness reactors. `None` keeps the owner-local reactor, which
    /// is the measured latency optimum at pipeline 1 (one reactor batches more
    /// connection-local commands per readiness wake): `Some(2..=16)` opts into
    /// shared-store connection-owning workers for PING-heavy fan-out.
    pub socket_workers: Option<usize>,
    /// Key and value bytes only, not allocator, map, thread or network overhead.
    /// When a declared memory bound is configured this is capped by the derived
    /// payload budget at bind time.
    pub max_data_bytes: usize,
    /// Declared resident-memory bound. Requires `memory_bound_headroom_bytes`;
    /// the derived payload limit caps `max_data_bytes` at bind time.
    pub memory_bound_bytes: Option<u64>,
    /// Headroom reserved for stacks, allocator metadata, socket buffers and
    /// fragmentation between the declared bound and the payload budget.
    pub memory_bound_headroom_bytes: Option<u64>,
    pub limits: Limits,
    pub idle_timeout: Duration,
    /// Owner maintenance tick: expire due keys, evict to the payload bound and
    /// sync the journal. Defaults to 100 ms.
    pub maintenance_interval: Duration,
    /// Supervisor grace period for a signal-driven shutdown to join workers
    /// before forcing termination. Defaults to 25 seconds.
    pub shutdown_deadline: Duration,
    /// Monotonic deadline for assembling an incomplete plaintext request; None disables it.
    pub frame_assembly_timeout: Option<Duration>,
    /// Deadline for a connection whose pending reply bytes make no write
    /// progress. It is independent of `idle_timeout` so operators can keep
    /// long-lived idle clients while still shedding non-reading writers; the
    /// shorter of the two deadlines applies. None disables the separate stall
    /// deadline (the idle timeout still closes the socket).
    pub write_stall_timeout: Option<Duration>,
    /// Fixed-window process-wide command budget in commands per second; 0 off.
    pub global_command_budget: u32,
    /// Fixed-window per-authenticated-user command budget per second; 0 off.
    pub user_command_budget: u32,
    /// Default-user password. `None` or empty disables authentication.
    /// Never include this value in Debug output or logs.
    pub requirepass: Option<Vec<u8>>,
    /// Path used to load `requirepass`, retained only for optional permission
    /// validation. The password value itself is never stored here.
    pub requirepass_file: Option<PathBuf>,
    /// Refuse group/other-readable secret files. Unix-only; off by default.
    pub secure_secret_files: bool,
    /// Optional Redis-style ACL file. Mutually exclusive with `requirepass`.
    pub aclfile: Option<PathBuf>,
    /// Optional append-only ACL denial audit file.
    pub audit_log: Option<PathBuf>,
    /// One-generation audit rotation bound in bytes.
    pub audit_log_max_bytes: u64,
    /// Optional best-effort UDP destination for the same denial lines.
    pub audit_syslog: Option<SocketAddr>,
    /// Optional file containing the per-line audit HMAC key.
    pub audit_hmac_key_file: Option<PathBuf>,
    /// Optional hex keyring; the first key signs, all keys may verify.
    pub audit_hmac_keyring_file: Option<PathBuf>,
    /// Optional key file for HMAC-SHA256 authentication of journal transactions.
    pub aof_hmac_key_file: Option<PathBuf>,
    /// One-time startup migration that seals an existing journal prefix.
    pub aof_hmac_migrate: bool,
    /// Optional read-only external rollback anchor required at startup.
    pub aof_anchor_file: Option<PathBuf>,
    /// Enable the append-only command journal.
    pub appendonly: bool,
    /// Journal basename inside `dir`; no path separators.
    pub appendfilename: String,
    /// RDB snapshot basename inside `dir`; no path separators.
    pub dbfilename: String,
    /// Journal fsync policy.
    pub appendfsync: FsyncPolicy,
    /// Directory containing the journal.
    pub dir: PathBuf,
    /// Policy used when payload admission would otherwise fail.
    pub maxmemory_policy: EvictionPolicy,
    /// Keyspace/keyevent notification classes; empty disables publication.
    pub notify_keyspace_events: NotifyFlags,
    /// Verified vendor-specific error wording; defaults to Valkey for compatibility.
    pub error_dialect: ErrorDialect,
    /// Optional loopback-only OpenMetrics listener. Disabled by default.
    pub metrics_bind_addr: Option<SocketAddr>,
    /// Optional native TLS 1.3 listener. Plaintext remains on `bind_addr`.
    pub tls_bind_addr: Option<SocketAddr>,
    pub tls_cert_file: Option<PathBuf>,
    pub tls_key_file: Option<PathBuf>,
    /// Optional DER-encoded OCSP response stapled with the default server identity.
    pub tls_ocsp_file: Option<PathBuf>,
    /// Require a configured OCSP staple for the default and every SNI identity.
    pub tls_require_ocsp: bool,
    /// Opt-in bounded OCSP responder URL refreshed with the default identity.
    pub tls_ocsp_fetch: Option<String>,
    /// Per-attempt connect/read/write deadline for an OCSP fetch.
    pub tls_ocsp_fetch_timeout_ms: u64,
    /// Bounded attempts per OCSP fetch pass.
    pub tls_ocsp_fetch_attempts: u32,
    /// Refresh once the cached staple expires within this margin.
    pub tls_ocsp_refresh_margin_seconds: u64,
    /// Optional client CA. Setting it requires client certificates.
    pub tls_client_ca_file: Option<PathBuf>,
    /// Optional DER CRL bundle; requires a client CA and rejects unknown/expired status.
    pub tls_client_crl_file: Option<PathBuf>,
    /// SHA-256 fingerprints of verified client leaf certificates mapped to ACL usernames.
    pub tls_client_cert_users: BTreeMap<[u8; 32], Vec<u8>>,
    /// Optional bounded, reloadable fingerprint-to-user mapping file (requires mTLS and reload trigger).
    pub tls_client_cert_users_file: Option<PathBuf>,
    /// Optional operator-controlled generation file; changing its bounded token reloads TLS files.
    pub tls_reload_trigger: Option<PathBuf>,
    /// Additional exact DNS-name certificates selected from ClientHello SNI.
    pub tls_sni_certificates: Vec<TlsSniCertificate>,
    pub tls_handshake_timeout: Duration,
    /// Default-user password used for the outbound replica `AUTH`; never logged.
    pub masterauth: Option<Vec<u8>>,
    /// Optional ACL user used for the outbound replica `AUTH`.
    pub masteruser: Option<Vec<u8>>,
    /// Declared maximum encoded snapshot transfer. Zero derives four times the
    /// payload budget plus 16 MiB of protocol overhead.
    pub replica_snapshot_max_bytes: usize,
    /// Opt-in outbound replica TLS 1.3 trust roots (bounded PEM CA bundle).
    pub replica_tls_ca_file: Option<PathBuf>,
    /// Optional expected replica TLS identity; defaults to the `REPLICAOF` host.
    pub replica_tls_server_name: Option<String>,
    /// Optional plaintext Unix-domain-socket listener path. Unix only; binds in
    /// addition to the TCP listener and never replaces it. Existing paths are
    /// refused rather than unlinked.
    pub unixsocket: Option<PathBuf>,
    /// Exact octal mode for the created `--unixsocket` file (default `0700`).
    pub unixsocketperm: u32,
}

/// Startup-only certificate identity selected for one exact SNI DNS name.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TlsSniCertificate {
    pub server_name: String,
    pub cert_file: PathBuf,
    pub key_file: PathBuf,
    /// Optional DER-encoded OCSP response for this exact SNI identity.
    pub ocsp_file: Option<PathBuf>,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Config")
            .field("bind_addr", &self.bind_addr)
            .field("max_clients", &self.max_clients)
            .field("auth_failure_limit", &self.auth_failure_limit)
            .field("auth_source_limit", &self.auth_source_limit)
            .field("auth_global_limit", &self.auth_global_limit)
            .field("auth_source_window_ms", &self.auth_source_window_ms)
            .field("worker_threads", &self.worker_threads)
            .field("io_mode", &self.io_mode)
            .field("storage_owners", &self.storage_owners)
            .field("socket_workers", &self.socket_workers)
            .field("max_data_bytes", &self.max_data_bytes)
            .field("memory_bound_bytes", &self.memory_bound_bytes)
            .field(
                "memory_bound_headroom_bytes",
                &self.memory_bound_headroom_bytes,
            )
            .field("limits", &self.limits)
            .field("idle_timeout", &self.idle_timeout)
            .field("frame_assembly_timeout", &self.frame_assembly_timeout)
            .field("write_stall_timeout", &self.write_stall_timeout)
            .field("global_command_budget", &self.global_command_budget)
            .field("user_command_budget", &self.user_command_budget)
            .field(
                "requirepass",
                &self.requirepass.as_ref().map(|_| "<redacted>"),
            )
            .field(
                "requirepass_file",
                &self.requirepass_file.as_ref().map(|_| "<redacted-path>"),
            )
            .field("secure_secret_files", &self.secure_secret_files)
            .field("aclfile", &self.aclfile)
            .field("audit_log", &self.audit_log)
            .field("audit_log_max_bytes", &self.audit_log_max_bytes)
            .field("audit_syslog", &self.audit_syslog)
            .field("audit_hmac_key_file", &self.audit_hmac_key_file)
            .field("audit_hmac_keyring_file", &self.audit_hmac_keyring_file)
            .field("aof_hmac_key_file", &self.aof_hmac_key_file)
            .field("aof_hmac_migrate", &self.aof_hmac_migrate)
            .field("appendonly", &self.appendonly)
            .field("appendfilename", &self.appendfilename)
            .field("dbfilename", &self.dbfilename)
            .field("appendfsync", &self.appendfsync)
            .field("dir", &self.dir)
            .field("maxmemory_policy", &self.maxmemory_policy)
            .field("error_dialect", &self.error_dialect.as_str())
            .field(
                "notify_keyspace_events",
                &self.notify_keyspace_events.as_string(),
            )
            .field("tls_bind_addr", &self.tls_bind_addr)
            .field("tls_cert_file", &self.tls_cert_file)
            .field("tls_key_file", &self.tls_key_file)
            .field("tls_ocsp_file", &self.tls_ocsp_file)
            .field("tls_require_ocsp", &self.tls_require_ocsp)
            .field("tls_client_ca_file", &self.tls_client_ca_file)
            .field("tls_client_crl_file", &self.tls_client_crl_file)
            .field("tls_client_cert_users", &self.tls_client_cert_users)
            .field(
                "tls_client_cert_users_file",
                &self.tls_client_cert_users_file,
            )
            .field("tls_reload_trigger", &self.tls_reload_trigger)
            .field("tls_ocsp_fetch", &self.tls_ocsp_fetch)
            .field("tls_ocsp_fetch_timeout_ms", &self.tls_ocsp_fetch_timeout_ms)
            .field("tls_ocsp_fetch_attempts", &self.tls_ocsp_fetch_attempts)
            .field(
                "tls_ocsp_refresh_margin_seconds",
                &self.tls_ocsp_refresh_margin_seconds,
            )
            .field("tls_sni_certificates", &self.tls_sni_certificates)
            .field("tls_handshake_timeout", &self.tls_handshake_timeout)
            .field(
                "masterauth",
                &self.masterauth.as_ref().map(|_| "<redacted>"),
            )
            .field("masteruser", &self.masteruser)
            .field(
                "replica_snapshot_max_bytes",
                &self.replica_snapshot_max_bytes,
            )
            .field("replica_tls_ca_file", &self.replica_tls_ca_file)
            .field("replica_tls_server_name", &self.replica_tls_server_name)
            .field("unixsocket", &self.unixsocket)
            .field("unixsocketperm", &format!("{:04o}", self.unixsocketperm))
            .finish()
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            bind_addr: SocketAddr::from(([127, 0, 0, 1], 6379)),
            max_clients: 128,
            auth_failure_limit: 10,
            auth_source_limit: 0,
            auth_global_limit: 0,
            auth_source_window_ms: 60_000,
            worker_threads: None,
            io_mode: IoMode::default(),
            storage_owners: None,
            socket_workers: None,
            max_data_bytes: 64 * 1024 * 1024,
            memory_bound_bytes: None,
            memory_bound_headroom_bytes: None,
            limits: Limits::default(),
            idle_timeout: Duration::from_secs(30),
            maintenance_interval: Duration::from_millis(100),
            shutdown_deadline: Duration::from_secs(25),
            frame_assembly_timeout: Some(Duration::from_secs(60)),
            write_stall_timeout: Some(Duration::from_secs(30)),
            global_command_budget: 0,
            user_command_budget: 0,
            requirepass: None,
            requirepass_file: None,
            secure_secret_files: false,
            aclfile: None,
            audit_log: None,
            audit_log_max_bytes: 8 * 1024 * 1024,
            audit_syslog: None,
            audit_hmac_key_file: None,
            audit_hmac_keyring_file: None,
            aof_hmac_key_file: None,
            aof_hmac_migrate: false,
            aof_anchor_file: None,
            appendonly: false,
            appendfilename: "appendonly.aof".into(),
            dbfilename: "dump.rdb".into(),
            appendfsync: FsyncPolicy::EverySec,
            dir: PathBuf::from("."),
            maxmemory_policy: EvictionPolicy::NoEviction,
            notify_keyspace_events: NotifyFlags::default(),
            error_dialect: ErrorDialect::default(),
            metrics_bind_addr: None,
            tls_bind_addr: None,
            tls_cert_file: None,
            tls_key_file: None,
            tls_ocsp_file: None,
            tls_require_ocsp: false,
            tls_client_ca_file: None,
            tls_client_crl_file: None,
            tls_client_cert_users: BTreeMap::new(),
            tls_client_cert_users_file: None,
            tls_reload_trigger: None,
            tls_ocsp_fetch: None,
            tls_ocsp_fetch_timeout_ms: 2000,
            tls_ocsp_fetch_attempts: 3,
            tls_ocsp_refresh_margin_seconds: 300,
            tls_sni_certificates: Vec::new(),
            tls_handshake_timeout: Duration::from_secs(5),
            masterauth: None,
            masteruser: None,
            replica_snapshot_max_bytes: 0,
            replica_tls_ca_file: None,
            replica_tls_server_name: None,
            unixsocket: None,
            unixsocketperm: 0o700,
        }
    }
}

fn valid_tls_server_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 253 || !name.is_ascii() {
        return false;
    }
    name.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && label.as_bytes()[0].is_ascii_alphanumeric()
            && label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    })
}

impl Config {
    /// Check startup option constraints and, when enabled, secret-file metadata.
    /// This does not bind sockets or check whether server resources can be opened.
    pub fn validate(&self) -> io::Result<()> {
        self.resolve_memory_bound()?;
        if self.tls_require_ocsp
            && (self.tls_bind_addr.is_none()
                || self.tls_ocsp_file.is_none()
                || self
                    .tls_sni_certificates
                    .iter()
                    .any(|identity| identity.ocsp_file.is_none()))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "tls-require-ocsp requires a TLS listener and an OCSP file for the default and every SNI identity",
            ));
        }
        if self
            .worker_threads
            .is_some_and(|count| !(1..=64).contains(&count))
            || self
                .socket_workers
                .is_some_and(|count| !(1..=16).contains(&count))
            || self.max_clients == 0
            || self.auth_failure_limit > 10_000
            || self.auth_source_limit > 10_000
            || self.auth_global_limit > 10_000
            || self.auth_source_window_ms == 0
            || self.max_data_bytes == 0
            || self.limits.max_arguments == 0
            || self.limits.max_bulk_bytes == 0
            || self.limits.max_frame_bytes < 8
            || self.limits.max_bulk_bytes > self.limits.max_frame_bytes
            || self.limits.max_frame_bytes > 512 * 1024 * 1024
            || self.idle_timeout.is_zero()
            || self.maintenance_interval < Duration::from_millis(10)
            || self.maintenance_interval > Duration::from_secs(600)
            || self.shutdown_deadline.is_zero()
            || self.shutdown_deadline > Duration::from_secs(600)
            || self
                .frame_assembly_timeout
                .is_some_and(|timeout| timeout.is_zero() || timeout > Duration::from_secs(600))
            || self
                .write_stall_timeout
                .is_some_and(|timeout| timeout.is_zero() || timeout > Duration::from_secs(600))
            || self.global_command_budget > 1_000_000
            || self.user_command_budget > 1_000_000
            || self
                .requirepass
                .as_ref()
                .is_some_and(|password| password.is_empty() || password.len() > 1024)
            || (self.requirepass.is_some() && self.aclfile.is_some())
            || self
                .audit_log
                .as_ref()
                .is_some_and(|path| path.as_os_str().is_empty())
            || !(1024..=1024 * 1024 * 1024).contains(&self.audit_log_max_bytes)
            || self
                .audit_syslog
                .is_some_and(|destination| destination.port() == 0)
            || self
                .audit_hmac_key_file
                .as_ref()
                .is_some_and(|path| path.as_os_str().is_empty())
            || self
                .audit_hmac_keyring_file
                .as_ref()
                .is_some_and(|path| path.as_os_str().is_empty())
            || (self.audit_hmac_key_file.is_some() && self.audit_hmac_keyring_file.is_some())
            || self
                .aof_hmac_key_file
                .as_ref()
                .is_some_and(|path| path.as_os_str().is_empty())
            || self
                .aof_anchor_file
                .as_ref()
                .is_some_and(|path| path.as_os_str().is_empty())
            || (self.aof_anchor_file.is_some() && self.aof_hmac_key_file.is_none())
            || (self.aof_hmac_migrate && self.aof_anchor_file.is_some())
            || (self.aof_hmac_migrate && self.aof_hmac_key_file.is_none())
            || ((self.aof_hmac_key_file.is_some()
                || self.aof_hmac_migrate
                || self.aof_anchor_file.is_some())
                && !self.appendonly)
            || self
                .storage_owners
                .is_some_and(|count| !(1..=64).contains(&count))
            || self
                .metrics_bind_addr
                .is_some_and(|address| !address.ip().is_loopback())
            || self.tls_handshake_timeout.is_zero()
            || self.tls_sni_certificates.len() > 128
            || self.tls_sni_certificates.iter().any(|identity| {
                !valid_tls_server_name(&identity.server_name)
                    || identity.cert_file.as_os_str().is_empty()
                    || identity.key_file.as_os_str().is_empty()
                    || identity
                        .ocsp_file
                        .as_ref()
                        .is_some_and(|path| path.as_os_str().is_empty())
            })
            || self
                .tls_sni_certificates
                .iter()
                .enumerate()
                .any(|(index, identity)| {
                    self.tls_sni_certificates[..index].iter().any(|previous| {
                        previous
                            .server_name
                            .eq_ignore_ascii_case(&identity.server_name)
                    })
                })
            || self
                .tls_ocsp_file
                .as_ref()
                .is_some_and(|path| path.as_os_str().is_empty())
            || (self.tls_bind_addr.is_none()
                && (self.tls_cert_file.is_some()
                    || self.tls_key_file.is_some()
                    || self.tls_ocsp_file.is_some()
                    || self.tls_client_ca_file.is_some()
                    || self.tls_client_crl_file.is_some()
                    || !self.tls_client_cert_users.is_empty()
                    || self.tls_client_cert_users_file.is_some()
                    || self.tls_reload_trigger.is_some()
                    || !self.tls_sni_certificates.is_empty()))
            || self
                .tls_reload_trigger
                .as_ref()
                .is_some_and(|path| path.as_os_str().is_empty())
            || (self.tls_ocsp_fetch.is_some()
                && (self.tls_bind_addr.is_none()
                    || self.tls_ocsp_file.is_none()
                    || self.tls_reload_trigger.is_none()))
            || self
                .tls_ocsp_fetch
                .as_ref()
                .is_some_and(|url| url.is_empty() || url.len() > 2048)
            || !(100..=10_000).contains(&self.tls_ocsp_fetch_timeout_ms)
            || !(1..=5).contains(&self.tls_ocsp_fetch_attempts)
            || self.tls_ocsp_refresh_margin_seconds > 86_400
            || (self.tls_client_crl_file.is_some() && self.tls_client_ca_file.is_none())
            || self
                .tls_client_crl_file
                .as_ref()
                .is_some_and(|path| path.as_os_str().is_empty())
            || (!self.tls_client_cert_users.is_empty() && self.tls_client_ca_file.is_none())
            || (self.tls_client_cert_users_file.is_some()
                && (self.tls_client_ca_file.is_none()
                    || self.tls_reload_trigger.is_none()
                    || !self.tls_client_cert_users.is_empty()))
            || self
                .tls_client_cert_users_file
                .as_ref()
                .is_some_and(|path| path.as_os_str().is_empty())
            || self.tls_client_cert_users.values().any(|name| {
                name.is_empty()
                    || name.len() > 128
                    || !name
                        .iter()
                        .all(|byte| (b'!'..=b'~').contains(byte) && *byte != b'|')
            })
            || (self.tls_bind_addr.is_some()
                && (self.tls_cert_file.is_none() || self.tls_key_file.is_none()))
            || self
                .tls_bind_addr
                .is_some_and(|tls| tls == self.bind_addr && tls.port() != 0)
            || self.appendfilename.is_empty()
            || self.appendfilename == "."
            || self.appendfilename == ".."
            || self.appendfilename.contains(['/', '\\'])
            || self.dbfilename.is_empty()
            || self.dbfilename == "."
            || self.dbfilename == ".."
            || self.dbfilename.contains(['/', '\\'])
            || self.dir.as_os_str().is_empty()
            || self
                .masterauth
                .as_ref()
                .is_some_and(|password| password.is_empty() || password.len() > 1024)
            || (self.masteruser.is_some() && self.masterauth.is_none())
            || self.masteruser.as_ref().is_some_and(|user| {
                user.is_empty()
                    || user.len() > 128
                    || !user.iter().all(|byte| (b'!'..=b'~').contains(byte))
            })
            || self.replica_snapshot_max_bytes > 1024 * 1024 * 1024
            || (self.replica_snapshot_max_bytes != 0
                && self.replica_snapshot_max_bytes < 1024 * 1024)
            || self
                .replica_tls_ca_file
                .as_ref()
                .is_some_and(|path| path.as_os_str().is_empty())
            || (self.replica_tls_server_name.is_some() && self.replica_tls_ca_file.is_none())
            || self
                .replica_tls_server_name
                .as_deref()
                .is_some_and(|name| !crate::engine::valid_replica_tls_server_name(name))
            || self
                .unixsocket
                .as_ref()
                .is_some_and(|path| path.as_os_str().is_empty())
            || self.unixsocketperm > 0o777
            || (!cfg!(unix) && self.unixsocket.is_some())
            // Multi-owner storage keeps its data inside the router owners, not
            // the compatibility Store bridge a Unix peer would execute against;
            // fail closed instead of serving a second, divergent dataset.
            || (self.unixsocket.is_some()
                && self.storage_owners.is_some_and(|owners| owners > 1))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "idle timeout must be positive and frame assembly timeout absent or 1 ms..=600 s; frame limit must be at most 512 MiB, bulk limit must fit within frame limit, requirepass must be 1..=1024 bytes, requirepass and aclfile are mutually exclusive, the audit log needs a nonempty path and a 1 KiB..=1 GiB bound, AOF authentication needs a nonempty key path, --appendonly yes and no migration flag without a key, and a rollback anchor needs both authentication and the journal, TLS needs a distinct bind address plus certificate and key, client-certificate ACL mappings require an mTLS CA and valid enabled ACL users, a mapping file requires the mTLS CA and reload trigger and cannot be combined with inline mappings, SNI names must be unique valid DNS names with at most 128 identities, OCSP fetching needs a TLS listener, an OCSP staple file and a reload trigger, an http:// identifier, a 100..=10000 ms timeout, 1..=5 attempts and a refresh margin of at most one day, the journal needs a basename without path separators in a nonempty directory, replica TLS needs a nonempty CA file and a valid DNS or IP server name (server name requires the CA file), --unixsocket needs a nonempty path with a mode in 000..=777 on Unix and cannot be combined with --storage-owners above 1",
            ));
        }
        if let Some(path) = &self.replica_tls_ca_file {
            crate::engine::validate_replica_tls_ca(path).map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "replica TLS CA file must be a readable PEM bundle of 1..=128 certificates (max 1 MiB)",
                )
            })?;
        }
        if self.secure_secret_files {
            if self
                .requirepass
                .as_ref()
                .is_some_and(|password| password.len() < 16)
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "--secure-secret-files requires a requirepass of at least 16 bytes (32 random bytes recommended)",
                ));
            }
            self.validate_secret_file_modes()?;
        }
        Ok(())
    }

    /// Resolve the declared resident-memory bound into its derived payload
    /// budget. Fail-closed: an unbounded or unsupported declaration is an error.
    pub fn resolve_memory_bound(&self) -> io::Result<Option<crate::memory_bound::MemoryBound>> {
        crate::memory_bound::resolve(
            crate::memory_bound::MemoryBoundRequest {
                bound_bytes: self.memory_bound_bytes,
                headroom_bytes: self.memory_bound_headroom_bytes,
                payload_limit_bytes: u64::try_from(self.max_data_bytes).map_err(|_| {
                    io::Error::new(io::ErrorKind::InvalidInput, "payload budget too large")
                })?,
            },
            crate::memory_bound::observe(),
        )
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))
    }

    /// Optional Unix-only hardening: secret files must not be readable or
    /// writable by group/other. Missing or non-regular paths fail here with a
    /// clear error instead of surfacing later during credential loading.
    fn validate_secret_file_modes(&self) -> io::Result<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for path in [
                &self.requirepass_file,
                &self.aclfile,
                &self.audit_hmac_key_file,
                &self.audit_hmac_keyring_file,
                &self.aof_hmac_key_file,
                &self.aof_anchor_file,
                &self.tls_key_file,
                &self.tls_reload_trigger,
                &self.tls_client_cert_users_file,
            ]
            .into_iter()
            .flatten()
            .chain(
                self.tls_sni_certificates
                    .iter()
                    .map(|identity| &identity.key_file),
            ) {
                let metadata = std::fs::metadata(path).map_err(|error| {
                    io::Error::new(
                        error.kind(),
                        format!(
                            "--secure-secret-files cannot inspect {}: {error}",
                            path.display()
                        ),
                    )
                })?;
                if !metadata.is_file() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!(
                            "--secure-secret-files requires a regular file: {}",
                            path.display()
                        ),
                    ));
                }
                let mode = metadata.permissions().mode() & 0o777;
                if mode & 0o077 != 0 {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        format!(
                            "--secure-secret-files rejects {} mode {mode:03o}; remove group/other permissions (for example chmod 600)",
                            path.display()
                        ),
                    ));
                }
            }
            Ok(())
        }
        #[cfg(not(unix))]
        {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "--secure-secret-files is supported on Unix only",
            ))
        }
    }
}

pub struct Server {
    listener: TcpListener,
    metrics_listener: Option<TcpListener>,
    metrics_addr: Option<SocketAddr>,
    tls_listener: Option<TcpListener>,
    tls_acceptor: Option<Arc<tls::TlsAcceptor>>,
    #[cfg(unix)]
    unix_socket: Option<unix::UnixSocket>,
    config: Config,
    policy: SchedulingPolicy,
    store: Arc<Store>,
}

impl Config {
    /// Load the immutable bind-time ACL before accepting clients.
    fn load_auth(&self) -> io::Result<Auth> {
        match &self.aclfile {
            Some(path) => Auth::from_acl_file_with_secret_policy(path, self.secure_secret_files)
                .map_err(|error| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("cannot load ACL file {}: {error:?}", path.display()),
                    )
                }),
            None => Ok(Auth::from_password(self.requirepass.as_deref())),
        }
    }

    fn load_aof_hmac_key(&self) -> io::Result<Option<Vec<u8>>> {
        self.aof_hmac_key_file
            .as_ref()
            .map(|path| crate::engine::read_auth_key_file(path))
            .transpose()
    }

    /// Read the bounded, key-authenticated rollback anchor. It is never written
    /// by the server: the operator pins it outside the data directory.
    fn load_aof_anchor(&self, key: &[u8]) -> io::Result<Option<crate::engine::JournalAnchor>> {
        self.aof_anchor_file
            .as_ref()
            .map(|path| crate::engine::JournalAnchor::load(key, path))
            .transpose()
            .map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!("invalid AOF rollback anchor: {error}"),
                )
            })
    }

    fn load_audit_hmac_key(&self) -> io::Result<Option<Vec<u8>>> {
        if let Some(path) = &self.audit_hmac_keyring_file {
            let keys = crate::engine::read_audit_keyring(path).map_err(|error| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("invalid audit HMAC keyring {}: {error}", path.display()),
                )
            })?;
            return Ok(keys.into_iter().next());
        }
        let Some(path) = &self.audit_hmac_key_file else {
            return Ok(None);
        };
        crate::engine::read_audit_hmac_key(path)
            .map(Some)
            .map_err(|error| {
                if error.kind() == io::ErrorKind::InvalidInput {
                    error
                } else {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!(
                            "cannot read audit HMAC key file {}: {error:?}",
                            path.display()
                        ),
                    )
                }
            })
    }
}

impl Config {
    fn journal_path(&self) -> PathBuf {
        self.dir.join(&self.appendfilename)
    }
}

fn tokio_plain_transport_enabled(config: &Config) -> bool {
    cfg!(unix)
        && config.worker_threads.is_none()
        && (config.io_mode == IoMode::Tokio || config.tls_bind_addr.is_some())
        && !config.appendonly
        // ACL SAVE/LOAD hold the auth write lock during filesystem I/O;
        // offloading the syscall alone would still stall runtime authorization.
        && config.aclfile.is_none()
        && config.audit_log.is_none()
        && config.audit_syslog.is_none()
}

impl Server {
    pub fn bind(config: Config) -> io::Result<Self> {
        let mut config = config;
        config.validate()?;
        let memory_bound = config.resolve_memory_bound()?;
        if let Some(bound) = memory_bound {
            config.max_data_bytes = usize::try_from(bound.payload_limit_bytes).map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "derived payload budget too large",
                )
            })?;
        }
        let auth = config.load_auth()?;
        let mut tls_client_cert_users = if let Some(path) = &config.tls_client_cert_users_file {
            Some(tls::read_client_cert_users_file(path)?)
        } else if config.tls_client_cert_users.is_empty() {
            None
        } else {
            Some(config.tls_client_cert_users.clone())
        };
        if let Some(users) = &mut tls_client_cert_users {
            for username in users.values_mut() {
                *username = auth.verify_client_certificate_user(username).map_err(|_| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "TLS client certificate mapping must reference enabled ACL users",
                    )
                })?;
            }
        }
        let audit_hmac_key = config.load_audit_hmac_key()?;
        let aof_hmac_key = config.load_aof_hmac_key()?;
        let mut store = if config.appendonly {
            let journal_auth = match aof_hmac_key {
                Some(key) => {
                    let anchor = config.load_aof_anchor(&key)?;
                    let auth = JournalAuth::new(key, config.aof_hmac_migrate)?;
                    Some(match anchor {
                        Some(anchor) => auth.with_anchor(anchor),
                        None => auth,
                    })
                }
                None => None,
            };
            Store::with_auth_and_journal(
                config.max_data_bytes,
                auth,
                &config.journal_path(),
                config.appendfsync,
                config.limits,
                journal_auth,
            )?
        } else {
            Store::with_auth(config.max_data_bytes, auth)
        }
        .with_error_dialect(config.error_dialect);
        if let Some(bound) = memory_bound {
            store.services_handle().set_memory_bound(bound);
        }
        if let Some(path) = &config.audit_log {
            store.attach_audit_log(path, config.audit_log_max_bytes)?;
        }
        if let Some(destination) = config.audit_syslog {
            store.attach_audit_syslog(destination)?;
        }
        if let Some(key) = audit_hmac_key {
            store.set_audit_hmac_key(key);
        }
        store.set_aof_config(
            config.appendonly,
            &config.appendfilename,
            config.appendfsync,
        );
        store.set_rdb_config(&config.dir, &config.dbfilename);
        store.set_max_clients(config.max_clients);
        store.set_auth_failure_limit(config.auth_failure_limit);
        store.set_auth_source_limit(
            config.auth_source_limit,
            config.auth_global_limit,
            config.auth_source_window_ms,
        );
        store.set_eviction_policy(config.maxmemory_policy);
        store.set_notify_flags(config.notify_keyspace_events);
        store.set_command_budget(config.global_command_budget, config.user_command_budget);
        if let Some(path) = &config.replica_tls_ca_file {
            store.set_replication_tls(path, config.replica_tls_server_name.clone())?;
        }
        let listener = TcpListener::bind(config.bind_addr)?;
        listener.set_nonblocking(true)?;
        // The optional Unix-domain listener is bound beside TCP and owns the
        // socket file it creates: an existing path is refused (never unlinked)
        // and the file is removed when this process stops or fails to start.
        #[cfg(unix)]
        let unix_socket = match &config.unixsocket {
            Some(path) => Some(unix::UnixSocket::bind(path.clone(), config.unixsocketperm)?),
            None => None,
        };
        // Replication identity is fixed at bind time; the announced port is the
        // plaintext listener that an upstream replica connects back to.
        store.set_replication_listen_port(listener.local_addr()?.port());
        if let Some(password) = config.masterauth.clone() {
            store.set_master_auth(config.masteruser.clone(), password);
        }
        if config.replica_snapshot_max_bytes != 0 {
            store.set_replication_snapshot_limit(config.replica_snapshot_max_bytes);
        }
        let (metrics_listener, metrics_addr) = match config.metrics_bind_addr {
            Some(address) => {
                let metrics_listener = TcpListener::bind(address)?;
                metrics_listener.set_nonblocking(true)?;
                let metrics_addr = metrics_listener.local_addr()?;
                store.set_metrics_enabled(true);
                (Some(metrics_listener), Some(metrics_addr))
            }
            None => (None, None),
        };
        let ocsp_refresh = config
            .tls_ocsp_fetch
            .as_ref()
            .map(|url| tls::OcspRefreshPlan {
                url: url.clone(),
                timeout: std::time::Duration::from_millis(config.tls_ocsp_fetch_timeout_ms),
                attempts: config.tls_ocsp_fetch_attempts,
                refresh_margin: std::time::Duration::from_secs(
                    config.tls_ocsp_refresh_margin_seconds,
                ),
            });
        let (tls_listener, tls_acceptor) = match config.tls_bind_addr {
            Some(addr) => {
                let acceptor = tls::TlsAcceptor::from_files(tls::TlsSettings {
                    cert_file: config
                        .tls_cert_file
                        .as_deref()
                        .expect("validated certificate"),
                    key_file: config.tls_key_file.as_deref().expect("validated key"),
                    ocsp_file: config.tls_ocsp_file.as_deref(),
                    client_ca_file: config.tls_client_ca_file.as_deref(),
                    client_crl_file: config.tls_client_crl_file.as_deref(),
                    sni_certificates: &config.tls_sni_certificates,
                    reload_trigger: config.tls_reload_trigger.as_deref(),
                    ocsp_refresh: ocsp_refresh.as_ref(),
                    client_cert_users: tls_client_cert_users.as_ref(),
                    client_cert_users_file: config.tls_client_cert_users_file.as_deref(),
                    services: store.services_handle(),
                    handshake_timeout: config.tls_handshake_timeout,
                    idle_timeout: config.idle_timeout,
                    write_stall_timeout: config.write_stall_timeout,
                })?;
                let listener = TcpListener::bind(addr)?;
                listener.set_nonblocking(true)?;
                (Some(listener), Some(Arc::new(acceptor)))
            }
            None => (None, None),
        };
        let capacity = thread::available_parallelism().ok().map(usize::from);
        let mut policy = SchedulingPolicy::new(config.worker_threads, capacity);
        if cfg!(unix) && config.worker_threads.is_none() {
            // Both engines are readiness based; Tokio is opted into explicitly.
            policy = SchedulingPolicy {
                readiness_io: true,
                tokio_transport: false,
                tokio_worker_threads: 0,
                tokio_compatibility_owner: false,
                socket_workers: if config.appendonly
                    || config.aclfile.is_some()
                    || config.audit_log.is_some()
                    || config.audit_syslog.is_some()
                    || config.tls_bind_addr.is_some()
                {
                    // These paths need the external/bridge owner or cold setup;
                    // keep the single reactor and report it accurately.
                    1
                } else {
                    config.socket_workers.unwrap_or(1)
                },
                active_poll_us: 0,
                run_quantum_us: 0,
                single_reply_yield: false,
                client_handoff_idle_us: 0,
                client_handoff_lanes: 0,
            };
        } else if policy.client_handoff_lanes > 1 {
            policy = policy.with_smt_disabled(topology::smt_disabled());
        }
        if tokio_plain_transport_enabled(&config) {
            policy.tokio_transport = true;
            // Keep the published single Data owner on runtime zero. Native TLS
            // sessions are routed into this same local runtime after handshake;
            // other runtimes would reintroduce a per-command Store bridge.
            policy.tokio_worker_threads = 1;
            policy.tokio_compatibility_owner = false;
            policy.socket_workers = 0;
        }
        Ok(Self {
            listener,
            metrics_listener,
            metrics_addr,
            tls_listener,
            tls_acceptor,
            #[cfg(unix)]
            unix_socket,
            config,
            policy,
            store: Arc::new(store),
        })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    pub fn tls_local_addr(&self) -> io::Result<Option<SocketAddr>> {
        match &self.tls_listener {
            Some(listener) => listener.local_addr().map(Some),
            None => Ok(None),
        }
    }

    pub fn metrics_local_addr(&self) -> Option<SocketAddr> {
        self.metrics_addr
    }

    /// Run synchronously until protocol shutdown or an unrecoverable server error.
    pub fn run(self) -> io::Result<()> {
        self.run_until(Arc::new(AtomicBool::new(false)))
    }

    /// Run synchronously until protocol shutdown, an unrecoverable error, or the
    /// caller sets `stopping`. An enabled journal is explicitly flushed on exit.
    pub fn run_until(self, stopping: Arc<AtomicBool>) -> io::Result<()> {
        let flush_journal = self.config.appendonly;
        let store = Arc::clone(&self.store);
        let server_result = self.serve(stopping);
        let flush_result = if flush_journal {
            store.journal_flush()
        } else {
            Ok(())
        };
        server_result.and(flush_result)
    }

    /// Run in a managed background thread, useful for tests and local benchmarks.
    pub fn spawn(self) -> io::Result<ServerHandle> {
        let addr = self.local_addr()?;
        let tls_addr = self.tls_local_addr()?;
        let metrics_addr = self.metrics_addr;
        let stopping = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&stopping);
        let policy = self.policy;
        let flush_journal = self.config.appendonly;
        let shutdown_store = Arc::clone(&self.store);
        let thread = thread::Builder::new()
            .name("rillcache-accept".into())
            .spawn(move || self.serve(stop))?;
        Ok(ServerHandle {
            addr,
            tls_addr,
            metrics_addr,
            stopping,
            policy,
            store: shutdown_store,
            flush_journal,
            thread: Some(thread),
        })
    }

    fn serve(self, stopping: Arc<AtomicBool>) -> io::Result<()> {
        let Server {
            listener,
            metrics_listener,
            metrics_addr: _,
            mut tls_listener,
            mut tls_acceptor,
            #[cfg(unix)]
            unix_socket,
            config,
            policy,
            store,
        } = self;
        let metrics_stop = Arc::new(AtomicBool::new(false));
        let metrics_thread = metrics_listener
            .map(|listener| {
                let store = Arc::clone(&store);
                let stop = Arc::clone(&metrics_stop);
                let outer = Arc::clone(&stopping);
                thread::Builder::new()
                    .name("rillcache-metrics".into())
                    .spawn(move || metrics::serve(listener, store, stop, outer))
                    .map_err(|error| {
                        io::Error::other(format!("cannot start metrics listener: {error}"))
                    })
            })
            .transpose();
        let metrics_thread = metrics_thread?;
        let _metrics_guard = MetricsGuard {
            stop: Arc::clone(&metrics_stop),
            thread: metrics_thread,
        };

        // The replica link is driven by one joined worker thread; it exits when
        // `stopping` is set and never holds the data owner across socket I/O.
        let replication_thread = match crate::engine::spawn_replication_worker(
            Arc::clone(&store),
            store.services_handle(),
            Arc::clone(&stopping),
            config.limits,
        ) {
            Ok(thread) => Some(thread),
            Err(error) => {
                stopping.store(true, Ordering::Release);
                return Err(error);
            }
        };
        #[cfg(unix)]
        let integrated_tls = policy.tokio_transport
            && tls_listener.is_some()
            && config.storage_owners.unwrap_or(1) <= 1;
        #[cfg(not(unix))]
        let integrated_tls = false;

        // Legacy blocking TLS and worker/multi-owner modes retain the external
        // Store owner. The integrated Tokio TLS path installs Data on runtime 0.
        // A configured Unix listener also uses that shared external owner so
        // TCP and Unix peers observe one command order without an inbox race.
        #[cfg(unix)]
        let unix_enabled = unix_socket.is_some();
        #[cfg(not(unix))]
        let unix_enabled = false;
        if (tls_listener.is_some() && !integrated_tls) || unix_enabled {
            store.ensure_external_owner();
        }

        // The optional Unix-domain listener is served by its own joined accept
        // thread with bounded per-connection workers in every execution mode.
        #[cfg(unix)]
        let unix_thread = match unix_socket {
            Some(socket) => {
                let unix_config = config.clone();
                let unix_store = Arc::clone(&store);
                let unix_stopping = Arc::clone(&stopping);
                Some(
                    thread::Builder::new()
                        .name("rillcache-unix-accept".into())
                        .spawn(move || {
                            unix::serve(socket, unix_config, unix_store, unix_stopping, policy)
                        })?,
                )
            }
            None => None,
        };

        let tls_thread = if integrated_tls {
            None
        } else {
            match (tls_listener.take(), tls_acceptor.take()) {
                (Some(listener), Some(acceptor)) => {
                    let config = config.clone();
                    let store = Arc::clone(&store);
                    let stop = Arc::clone(&stopping);
                    Some(
                        thread::Builder::new()
                            .name("rillcache-tls-accept".into())
                            .spawn(move || {
                                serve_tls(listener, acceptor, config, store, stop, policy)
                            })?,
                    )
                }
                _ => None,
            }
        };
        #[cfg(unix)]
        let result = if integrated_tls {
            tokio_io::serve_with_tls(
                listener,
                tls_listener.expect("integrated TLS listener"),
                tls_acceptor.expect("integrated TLS acceptor"),
                config,
                Arc::clone(&store),
                Arc::clone(&stopping),
            )
        } else {
            serve_selected_plain(
                listener,
                config,
                Arc::clone(&store),
                Arc::clone(&stopping),
                policy,
            )
        };
        #[cfg(not(unix))]
        let result = serve_selected_plain(
            listener,
            config,
            Arc::clone(&store),
            Arc::clone(&stopping),
            policy,
        );
        stopping.store(true, Ordering::Release);
        let tls_result = match tls_thread {
            Some(thread) => join_result(thread),
            None => Ok(()),
        };
        #[cfg(unix)]
        let unix_result = match unix_thread {
            Some(thread) => join_result(thread),
            None => Ok(()),
        };
        #[cfg(not(unix))]
        let unix_result: io::Result<()> = Ok(());
        let replication_result = match replication_thread {
            Some(thread) => thread
                .join()
                .map_err(|_| io::Error::other("replication worker panicked")),
            None => Ok(()),
        };
        result
            .and(tls_result)
            .and(unix_result)
            .and(replication_result)
            .and(store.owner_status())
    }
}

fn serve_selected_plain(
    listener: TcpListener,
    config: Config,
    store: Arc<Store>,
    stopping: Arc<AtomicBool>,
    policy: SchedulingPolicy,
) -> io::Result<()> {
    if config.worker_threads.is_some() {
        pool::serve(listener, config, stopping, policy, store)
    } else {
        serve_plain(listener, config, store, stopping, policy)
    }
}

fn serve_plain(
    listener: TcpListener,
    config: Config,
    store: Arc<Store>,
    stopping: Arc<AtomicBool>,
    policy: SchedulingPolicy,
) -> io::Result<()> {
    #[cfg(unix)]
    if let Some(owners) = config.storage_owners.filter(|owners| *owners > 1) {
        let sizing = crate::engine::RouterSizing::for_limits(
            store.max_clients(),
            config.limits.max_frame_bytes,
        );
        let router = crate::engine::MultiOwner::start(store.services_handle(), owners, sizing)
            .map_err(|error| io::Error::other(format!("multi-owner start failed: {error}")))?;
        router
            .seed(store.take_initial_entries())
            .map_err(|error| io::Error::other(format!("multi-owner seed failed: {error}")))?;
        return multi::serve(listener, config, router, stopping);
    }
    #[cfg(unix)]
    if policy.tokio_transport {
        return tokio_io::serve(
            listener,
            config,
            store,
            stopping,
            policy.tokio_worker_threads,
        );
    }
    #[cfg(unix)]
    if policy.readiness_io {
        if policy.socket_workers > 1 {
            return reactor::serve_shared(listener, config, store, stopping, policy.socket_workers);
        }
        return reactor::serve(listener, config, store, stopping);
    }
    // A failed/unsupported setup leaves the original nonblocking fallback.
    // Keep the existing idle backoff, maintenance checks and joined shutdown.
    let _ = accept::enable_timeout(&listener);
    let admitted = Arc::new(AtomicUsize::new(0));
    let mut sharing = handoff::Lanes::new(&config, &stopping, policy);
    let mut workers: Vec<Worker> = Vec::new();
    let mut maintenance = Instant::now();
    let result = (|| {
        while !stopping.load(Ordering::Acquire) && !store.shutdown_requested() {
            if maintenance.elapsed() >= config.maintenance_interval {
                let _ = store.journal_sync();
                store.purge_expired(128);
                store.evict_over_budget();
                store.auto_rewrite_if_due();
                maintenance = Instant::now();
            }
            let mut index = 0;
            while index < workers.len() {
                if workers[index].thread.is_finished() {
                    join(workers.swap_remove(index).thread)?;
                } else {
                    index += 1;
                }
            }
            let (stream, peer) = match listener.accept() {
                Ok(connection) => connection,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            stream.set_nonblocking(false)?;
            stream.set_nodelay(true)?;
            store.record_connection();
            stream.set_read_timeout(Some(config.idle_timeout))?;
            stream.set_write_timeout(Some(
                config
                    .write_stall_timeout
                    .map_or(config.idle_timeout, |stall| stall.min(config.idle_timeout)),
            ))?;
            if store.connected_clients() >= store.max_clients() {
                store.record_rejected_connection();
                let _ = tls::write_stream_counted(
                    &mut &stream,
                    b"-ERR max number of clients reached\r\n",
                    &store,
                );
                let _ = stream.shutdown(Shutdown::Both);
                continue;
            }
            let control = stream.try_clone()?;
            let store = Arc::clone(&store);
            let limits = config.limits;
            let idle_timeout = config.idle_timeout;
            let frame_assembly_timeout = config.frame_assembly_timeout;
            let permit = Permit::acquire(&admitted);
            let sharing = sharing.assign();
            let (sender, receiver) = sync_channel(Store::pubsub_queue_capacity());
            let mut session = Session::new();
            session.set_peer(peer);
            session.set_pubsub_sender(sender);
            store.register_client(
                session.id(),
                peer,
                stream.local_addr()?,
                control.try_clone()?,
            );
            let client_stopping = Arc::clone(&stopping);
            let thread = thread::Builder::new()
                .name("rillcache-client".into())
                .stack_size(256 * 1024)
                .spawn(move || {
                    let mut connection = tls::Connection::plain(stream);
                    let context = ClientContext {
                        limits,
                        idle_timeout,
                        frame_assembly_timeout,
                        policy,
                        stopping: client_stopping,
                        permit: &permit,
                        sharing: sharing.as_deref(),
                    };
                    let _ = serve_client(&mut connection, session, &store, &context, receiver);
                    let _ = connection.shutdown(Shutdown::Both);
                })?;
            workers.push(Worker { control, thread });
        }
        Ok(())
    })();
    stop_workers(&workers, stopping.load(Ordering::Acquire));
    let mut result = result;
    for worker in workers {
        if let Err(error) = join(worker.thread) {
            result = result.and(Err(error));
        }
    }
    result
}

fn serve_tls(
    listener: TcpListener,
    acceptor: Arc<tls::TlsAcceptor>,
    config: Config,
    store: Arc<Store>,
    stopping: Arc<AtomicBool>,
    policy: SchedulingPolicy,
) -> io::Result<()> {
    let admitted = Arc::new(AtomicUsize::new(0));
    let mut workers: Vec<Worker> = Vec::new();
    let result = (|| {
        while !stopping.load(Ordering::Acquire) && !store.shutdown_requested() {
            let mut index = 0;
            while index < workers.len() {
                if workers[index].thread.is_finished() {
                    join(workers.swap_remove(index).thread)?;
                } else {
                    index += 1;
                }
            }
            let (stream, peer) = match listener.accept() {
                Ok(connection) => connection,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    stopping.store(true, Ordering::Release);
                    return Err(error);
                }
            };
            stream.set_nonblocking(false)?;
            stream.set_nodelay(true)?;
            store.record_connection();
            if store.connected_clients() >= store.max_clients() {
                store.record_rejected_connection();
                let _ = stream.shutdown(Shutdown::Both);
                continue;
            }
            let control = stream.try_clone()?;
            let local_addr = stream.local_addr()?;
            let store = Arc::clone(&store);
            let acceptor = Arc::clone(&acceptor);
            let limits = config.limits;
            let idle_timeout = config.idle_timeout;
            let frame_assembly_timeout = config.frame_assembly_timeout;
            let permit = Permit::acquire(&admitted);
            let (sender, receiver) = sync_channel(Store::pubsub_queue_capacity());
            let mut session = Session::new();
            session.set_peer(peer);
            session.set_pubsub_sender(sender);
            let client_id = session.id();
            store.register_client(client_id, peer, local_addr, control.try_clone()?);
            let client_stopping = Arc::clone(&stopping);
            let thread = thread::Builder::new()
                .name("rillcache-tls-client".into())
                .stack_size(256 * 1024)
                .spawn(move || {
                    let (mut connection, mapped_user) = match acceptor.accept(stream) {
                        Ok(connection) => connection,
                        Err(_) => {
                            store.pubsub_remove_client(client_id);
                            store.unregister_client(client_id);
                            return;
                        }
                    };
                    if let Some(username) = mapped_user {
                        match store.authenticate_client_certificate_user(client_id, &username) {
                            Ok(canonical) => session.set_tls_client_user(canonical),
                            Err(_) => {
                                store.pubsub_remove_client(client_id);
                                store.unregister_client(client_id);
                                return;
                            }
                        }
                    }
                    let context = ClientContext {
                        limits,
                        idle_timeout,
                        frame_assembly_timeout,
                        policy,
                        stopping: client_stopping,
                        permit: &permit,
                        sharing: None,
                    };
                    let _ = serve_client(&mut connection, session, &store, &context, receiver);
                    let _ = connection.shutdown(Shutdown::Both);
                })?;
            workers.push(Worker { control, thread });
        }
        Ok(())
    })();
    stop_workers(&workers, stopping.load(Ordering::Acquire));
    let mut result = result;
    for worker in workers {
        if let Err(error) = join(worker.thread) {
            result = result.and(Err(error));
        }
    }
    result
}

fn stop_workers(workers: &[Worker], drain: bool) {
    let mode = if drain {
        Shutdown::Read
    } else {
        Shutdown::Both
    };
    for worker in workers {
        let _ = worker.control.shutdown(mode);
    }
    if drain {
        let deadline = Instant::now() + CLIENT_DRAIN_TIMEOUT;
        while workers.iter().any(|worker| !worker.thread.is_finished()) && Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(1));
        }
        for worker in workers.iter().filter(|worker| !worker.thread.is_finished()) {
            let _ = worker.control.shutdown(Shutdown::Both);
        }
    }
}

struct Worker {
    control: TcpStream,
    thread: JoinHandle<()>,
}

fn join(thread: JoinHandle<()>) -> io::Result<()> {
    thread
        .join()
        .map_err(|_| io::Error::other("client worker panicked"))
}

fn join_result(thread: JoinHandle<io::Result<()>>) -> io::Result<()> {
    thread
        .join()
        .map_err(|_| io::Error::other("server worker panicked"))?
}

struct MetricsGuard {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<io::Result<()>>>,
}

impl Drop for MetricsGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub struct ServerHandle {
    addr: SocketAddr,
    tls_addr: Option<SocketAddr>,
    metrics_addr: Option<SocketAddr>,
    stopping: Arc<AtomicBool>,
    policy: SchedulingPolicy,
    store: Arc<Store>,
    flush_journal: bool,
    thread: Option<JoinHandle<io::Result<()>>>,
}

impl ServerHandle {
    /// The policy captured at bind time and used by these workers.
    pub fn scheduling_policy(&self) -> SchedulingPolicy {
        self.policy
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn tls_local_addr(&self) -> Option<SocketAddr> {
        self.tls_addr
    }

    pub fn metrics_local_addr(&self) -> Option<SocketAddr> {
        self.metrics_addr
    }

    pub fn shutdown(mut self) -> io::Result<()> {
        self.stop()
    }

    fn stop(&mut self) -> io::Result<()> {
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };
        self.stopping.store(true, Ordering::Release);
        let server_result = match thread.join() {
            Ok(result) => result,
            Err(_) => Err(io::Error::other("accept worker panicked")),
        };
        self.store.join_rdb_workers();
        let flush_result = if self.flush_journal {
            self.store.journal_flush()
        } else {
            Ok(())
        };
        server_result.and(flush_result)
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

struct ClientContext<'a> {
    limits: Limits,
    idle_timeout: Duration,
    frame_assembly_timeout: Option<Duration>,
    policy: SchedulingPolicy,
    stopping: Arc<AtomicBool>,
    permit: &'a Permit,
    sharing: Option<&'a handoff::Sharing>,
}

fn serve_client(
    stream: &mut tls::Connection,
    mut session: Session,
    store: &Store,
    context: &ClientContext<'_>,
    mut receiver: Receiver<Vec<u8>>,
) -> io::Result<()> {
    let ClientContext {
        limits,
        idle_timeout,
        policy,
        permit,
        sharing,
        ..
    } = context;
    let limits = *limits;
    let idle_timeout = *idle_timeout;
    let policy = *policy;
    let client_id = session.id();
    let mut input = Vec::with_capacity(8192.min(limits.max_frame_bytes));
    let mut output = Vec::with_capacity(8192);
    let mut chunk = [0u8; 16 * 1024];
    let mut frame_deadline = crate::frame_deadline::FrameDeadline::default();
    let mut lease_channel = handoff::LeaseChannel::new();
    let result = (|| {
        let mut subscriber_timeout = false;
        let mut installed_read_timeout = idle_timeout;
        loop {
            // Subscribers poll their bounded message queue and the socket. The short
            // read timeout is a delivery-latency bound, not a busy-poll guarantee.
            let polling = session.is_subscribed()
                || session.is_monitoring()
                || session.is_replicating()
                || session.is_blocked()
                || session.is_paused();
            if polling != subscriber_timeout {
                stream.set_read_timeout(Some(if polling {
                    Duration::from_millis(10)
                } else {
                    idle_timeout
                }))?;
                subscriber_timeout = polling;
            }
            let mut pushed = 0;
            while pushed < 64 {
                match receiver.try_recv() {
                    Ok(frame) => {
                        stream.write_all_bounded(&frame, store)?;
                        pushed += 1;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected)
                        if session.is_replicating() =>
                    {
                        return Ok(());
                    }
                    Err(_) => break,
                }
            }
            if session.is_replicating() {
                let mut snapshot = std::mem::take(&mut output);
                if session.pump_replication(store, &mut snapshot) {
                    stream.write_all_bounded(&snapshot, store)?;
                    snapshot.clear();
                }
                output = snapshot;
            }
            if session.is_blocked() {
                if let Some(reply) = session.poll_blocked(store) {
                    output.extend_from_slice(&reply);
                }
                if !output.is_empty() {
                    stream.write_all_bounded(&output, store)?;
                    output.clear();
                }
                if session.is_blocked() {
                    let room = (limits.max_frame_bytes - input.len()).min(chunk.len());
                    if room > 0 {
                        match stream.read_counted(&mut chunk[..room], store) {
                            Ok(0) => return Ok(()),
                            Ok(size) => input.extend_from_slice(&chunk[..size]),
                            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                            Err(error)
                                if matches!(
                                    error.kind(),
                                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                                ) => {}
                            Err(error) => return Err(error),
                        }
                    } else {
                        thread::sleep(Duration::from_millis(1));
                    }
                    continue;
                }
            }
            if session.is_paused() {
                if let Some((reply, action)) = session.poll_paused(store) {
                    output.extend_from_slice(&reply);
                    if !output.is_empty() {
                        stream.write_all_bounded(&output, store)?;
                        output.clear();
                    }
                    if action == Action::Close {
                        return Ok(());
                    }
                }
                if session.is_paused() || session.is_blocked() {
                    let room = (limits.max_frame_bytes - input.len()).min(chunk.len());
                    if room > 0 {
                        match stream.read_counted(&mut chunk[..room], store) {
                            Ok(0) => return Ok(()),
                            Ok(size) => input.extend_from_slice(&chunk[..size]),
                            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                            Err(error)
                                if matches!(
                                    error.kind(),
                                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                                ) => {}
                            Err(error) => return Err(error),
                        }
                    } else {
                        thread::sleep(Duration::from_millis(1));
                    }
                    continue;
                }
            }
            let mut consumed = 0;
            let mut commands = 0;
            loop {
                let (action, used) = match dispatch_request(&input[consumed..], limits, |args| {
                    if args.is_empty() {
                        Action::Continue // Redis ignores an empty inline line.
                    } else {
                        session.execute(store, args, &mut output)
                    }
                }) {
                    Ok(Some(result)) => result,
                    Ok(None) => break,
                    Err(error) => {
                        write!(output, "-ERR Protocol error: {error}\r\n")?;
                        stream.write_all_bounded(&output, store)?;
                        return Ok(());
                    }
                };
                consumed += used;
                commands += 1;
                if output.len() >= 64 * 1024 || action == Action::Close {
                    stream.write_all_bounded(&output, store)?;
                    output.clear();
                    if action != Action::Close && policy.yield_reply(commands, permit) {
                        thread::yield_now();
                    }
                    commands = 0;
                }
                if action == Action::Close {
                    return Ok(());
                }
                if session.is_blocked() || session.is_paused() {
                    break;
                }
            }
            if consumed == input.len() {
                input.clear();
            } else if consumed > 0 {
                input.drain(..consumed);
            }
            if input.is_empty() {
                frame_deadline.clear();
            } else {
                let incomplete = matches!(dispatch_request(&input, limits, |_| ()), Ok(None));
                if incomplete {
                    let now = Instant::now();
                    frame_deadline.observe_incomplete(true, now);
                    if frame_deadline.expired_at(context.frame_assembly_timeout, now) {
                        return Ok(());
                    }
                } else {
                    frame_deadline.clear();
                }
            }
            stream.set_frame_assembly_deadline(
                frame_deadline.deadline(context.frame_assembly_timeout),
            );
            if session.is_replicating() && !polling {
                // The handshake flips this flag during dispatch; loop back so the
                // polling read timeout is installed before pumping snapshot slices.
                if !output.is_empty() {
                    stream.write_all_bounded(&output, store)?;
                    output.clear();
                }
                continue;
            }
            if !output.is_empty() {
                stream.write_all_bounded(&output, store)?;
                output.clear();
                if let Some(sharing) = sharing.as_ref().filter(|sharing| {
                    // Several clients can form a busy burst even when each
                    // request has one command. The recent-progress/active-epoch
                    // guard, not pipeline depth, decides whether to lend.
                    !session.is_subscribed() && permit.has_peers() && sharing.should_lend()
                }) {
                    let Some(raw) = stream.plain_mut() else {
                        return Err(io::Error::other(
                            "client handoff is not supported for TLS connections",
                        ));
                    };
                    if sharing.exchange(
                        raw,
                        &mut input,
                        &mut output,
                        &mut session,
                        &mut handoff::LeaseIO {
                            pubsub: &mut receiver,
                            channel: &mut lease_channel,
                        },
                        store,
                    )? {
                        return Ok(());
                    }
                    // A lease may return ready/partial input. Parse before reading again.
                    continue;
                } else if policy.yield_reply(commands, permit) {
                    thread::yield_now();
                }
            }
            let room = (limits.max_frame_bytes - input.len()).min(chunk.len());
            let polling = session.is_subscribed()
                || session.is_monitoring()
                || session.is_replicating()
                || session.is_blocked()
                || session.is_paused();
            if polling != subscriber_timeout {
                stream.set_read_timeout(Some(if polling {
                    Duration::from_millis(10)
                } else {
                    idle_timeout
                }))?;
                subscriber_timeout = polling;
            }
            if room == 0 {
                stream.write_all_bounded(
                    b"-ERR Protocol error: request frame limit exceeded\r\n",
                    store,
                )?;
                return Ok(());
            }
            let desired_read_timeout = if polling {
                Duration::from_millis(10)
            } else {
                frame_deadline
                    .remaining_now(context.frame_assembly_timeout)
                    .map_or(idle_timeout, |remaining| idle_timeout.min(remaining))
            };
            if desired_read_timeout != installed_read_timeout {
                stream.set_read_timeout(Some(desired_read_timeout))?;
                installed_read_timeout = desired_read_timeout;
            }
            match stream.read_counted(&mut chunk[..room], store) {
                Ok(0) => {
                    if !input.is_empty() && !context.stopping.load(Ordering::Acquire) {
                        stream.write_all_bounded(
                            b"-ERR Protocol error: unexpected end of stream\r\n",
                            store,
                        )?;
                    }
                    return Ok(());
                }
                Ok(size) => input.extend_from_slice(&chunk[..size]),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(_error) if frame_deadline.expired_now(context.frame_assembly_timeout) => {
                    return Ok(());
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) && (session.is_subscribed()
                        || session.is_monitoring()
                        || session.is_replicating()
                        || session.is_blocked()
                        || session.is_paused()) =>
                {
                    continue;
                }
                Err(error) => return Err(error),
            }
        }
    })();
    store.pubsub_remove_client(client_id);
    store.unregister_client(client_id);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheduling_hints_are_guarded_and_permits_release_on_drop() {
        let one_cpu = SchedulingPolicy::new(None, Some(1));
        let many_cpu = SchedulingPolicy::new(None, Some(8));
        assert!(!SchedulingPolicy::new(None, None).single_reply_yield);
        assert_eq!(SchedulingPolicy::new(None, None).client_handoff_idle_us, 0);
        assert_eq!(many_cpu.client_handoff_idle_us, 0);
        assert_eq!(one_cpu.client_handoff_idle_us, CLIENT_HANDOFF_IDLE_US);
        assert_eq!(one_cpu.client_handoff_policy_version(), 2);
        assert_eq!(one_cpu.client_handoff_lanes, 1);
        assert_eq!(many_cpu.client_handoff_lanes, 0);
        assert_eq!(many_cpu.client_handoff_policy_version(), 0);
        assert_eq!((one_cpu.active_poll_us, one_cpu.run_quantum_us), (0, 0));
        assert_eq!((one_cpu.socket_workers, many_cpu.socket_workers), (0, 0));
        let counter = Arc::new(AtomicUsize::new(0));
        let first = Permit::acquire(&counter);
        assert!(!one_cpu.yield_reply(1, &first));
        {
            let _second = Permit::acquire(&counter);
            assert!(one_cpu.yield_reply(1, &first));
            for commands in [0, 2, 16, 64] {
                assert!(!one_cpu.yield_reply(commands, &first));
            }
            assert!(!many_cpu.yield_reply(1, &first));
        }
        assert_eq!(counter.load(Ordering::Acquire), 1);
        assert!(!one_cpu.yield_reply(1, &first));
        drop(first);
        assert_eq!(counter.load(Ordering::Acquire), 0);
        for workers in [1, 4, 64] {
            let policy = SchedulingPolicy::new(Some(workers), Some(1));
            assert!(!policy.single_reply_yield);
            assert_eq!(policy.client_handoff_idle_us, 0);
            assert_eq!(policy.client_handoff_policy_version(), 0);
            assert_eq!(policy.active_poll_us, FIXED_WORKER_ACTIVE_POLL_US);
            assert_eq!(
                policy.run_quantum_us,
                if workers > 1 {
                    FIXED_WORKER_RUN_QUANTUM_US
                } else {
                    0
                }
            );
        }
    }

    #[test]
    fn small_multicore_handoffs_preserve_single_cpu_and_fixed_mode_boundaries() {
        for capacity in [Some(0), None, Some(5), Some(8), Some(64)] {
            let policy = SchedulingPolicy::new(None, capacity);
            assert_eq!(policy.client_handoff_idle_us, 0);
            assert_eq!(policy.client_handoff_lanes, 0);
            assert_eq!(policy.client_handoff_policy_version(), 0);
            assert!(!policy.single_reply_yield);
        }
        for cpus in 2..=CLIENT_HANDOFF_MAX_CPUS {
            let policy = SchedulingPolicy::new(None, Some(cpus));
            assert_eq!(
                policy.client_handoff_idle_us,
                CLIENT_HANDOFF_MULTICORE_IDLE_US
            );
            assert_eq!(policy.client_handoff_policy_version(), 8);
            assert_eq!(policy.client_handoff_lanes, (cpus / 2).max(1));
            assert_eq!(policy.client_handoff_max_epoch_ms(), 100);
            assert!(!policy.single_reply_yield);
            assert_eq!((policy.active_poll_us, policy.run_quantum_us), (0, 0));
            for workers in [1, 4, 64] {
                let fixed = SchedulingPolicy::new(Some(workers), Some(cpus));
                assert_eq!(fixed.client_handoff_idle_us, 0);
                assert_eq!(fixed.client_handoff_policy_version(), 0);
                assert_eq!(fixed.client_handoff_lanes, 0);
            }
        }
        assert_eq!(
            SchedulingPolicy::new(None, Some(1)).client_handoff_policy_version(),
            2
        );
    }

    #[test]
    fn smt_or_unknown_topology_keeps_one_coordinator_without_changing_other_policies() {
        for cpus in 1..=8 {
            let original = SchedulingPolicy::new(None, Some(cpus));
            for known_disabled in [false, true] {
                let selected = original.with_smt_disabled(known_disabled);
                let expected = if original.client_handoff_lanes > 1 && !known_disabled {
                    1
                } else {
                    original.client_handoff_lanes
                };
                assert_eq!(selected.client_handoff_lanes, expected);
                assert_eq!(selected.single_reply_yield, original.single_reply_yield);
                assert_eq!(
                    selected.client_handoff_idle_us,
                    original.client_handoff_idle_us
                );
                assert_eq!(
                    selected.client_handoff_policy_version(),
                    original.client_handoff_policy_version()
                );
            }
            for workers in [1, 4] {
                let fixed = SchedulingPolicy::new(Some(workers), Some(cpus));
                assert_eq!(fixed.with_smt_disabled(false), fixed);
                assert_eq!(fixed.with_smt_disabled(true), fixed);
            }
        }
    }

    #[test]
    fn tokio_plain_transport_is_opt_in_and_off_for_cold_configurations() {
        let default = Config::default();
        assert_eq!(default.io_mode, IoMode::Mio);
        assert!(!tokio_plain_transport_enabled(&default));

        let tokio = Config {
            io_mode: IoMode::Tokio,
            ..Config::default()
        };
        assert_eq!(tokio_plain_transport_enabled(&tokio), cfg!(unix));

        let fixed_workers = Config {
            io_mode: IoMode::Tokio,
            worker_threads: Some(1),
            ..Config::default()
        };
        assert!(!tokio_plain_transport_enabled(&fixed_workers));

        let append_only = Config {
            io_mode: IoMode::Tokio,
            appendonly: true,
            ..Config::default()
        };
        assert!(!tokio_plain_transport_enabled(&append_only));

        let acl_file = Config {
            io_mode: IoMode::Tokio,
            aclfile: Some(std::env::temp_dir().join("rillcache-acl-test.conf")),
            ..Config::default()
        };
        assert!(!tokio_plain_transport_enabled(&acl_file));

        let audit_file = Config {
            io_mode: IoMode::Tokio,
            audit_log: Some(std::env::temp_dir().join("rillcache-audit-test.log")),
            ..Config::default()
        };
        assert!(!tokio_plain_transport_enabled(&audit_file));

        let audit_syslog = Config {
            io_mode: IoMode::Tokio,
            audit_syslog: Some("127.0.0.1:5514".parse().unwrap()),
            ..Config::default()
        };
        assert!(!tokio_plain_transport_enabled(&audit_syslog));
    }

    #[test]
    fn handle_reports_the_immutable_policy_used_by_its_workers() {
        let server = Server::bind(Config {
            bind_addr: "127.0.0.1:0".parse().unwrap(),
            worker_threads: Some(4),
            ..Config::default()
        })
        .unwrap();
        let expected = server.policy;
        let handle = server.spawn().unwrap();
        assert_eq!(handle.scheduling_policy(), expected);
        let mut copy = handle.scheduling_policy();
        copy.run_quantum_us = 0;
        assert_ne!(copy, handle.scheduling_policy());
        handle.shutdown().unwrap();
    }

    #[test]
    fn constrained_reply_hints_preserve_wire_order_quit_and_shutdown() {
        for capacity in 1..=CLIENT_HANDOFF_MAX_CPUS {
            let mut server = Server::bind(Config {
                bind_addr: "127.0.0.1:0".parse().unwrap(),
                ..Config::default()
            })
            .unwrap();
            server.policy = SchedulingPolicy::new(None, Some(capacity));
            let handle = server.spawn().unwrap();
            assert_eq!(handle.scheduling_policy().single_reply_yield, capacity == 1);
            let mut first = TcpStream::connect(handle.local_addr()).unwrap();
            let mut second = TcpStream::connect(handle.local_addr()).unwrap();
            for stream in [&mut first, &mut second] {
                stream.set_nodelay(true).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                stream.write_all(b"*1\r\n$4\r\nPING\r\n").unwrap();
                let mut reply = [0; 7];
                stream.read_exact(&mut reply).unwrap();
                assert_eq!(&reply, b"+PONG\r\n");
            }
            first
                .write_all(&b"*1\r\n$4\r\nPING\r\n".repeat(16))
                .unwrap();
            let mut replies = vec![0; 7 * 16];
            first.read_exact(&mut replies).unwrap();
            assert_eq!(replies, b"+PONG\r\n".repeat(16));
            first
                .write_all(b"*1\r\n$4\r\nQUIT\r\n*3\r\n$3\r\nSET\r\n$1\r\nk\r\n$1\r\nv\r\n")
                .unwrap();
            let mut reply = Vec::new();
            first.read_to_end(&mut reply).unwrap();
            assert_eq!(reply, b"+OK\r\n");
            second.write_all(b"*2\r\n$3\r\nGET\r\n$1\r\nk\r\n").unwrap();
            let mut reply = [0; 5];
            second.read_exact(&mut reply).unwrap();
            assert_eq!(&reply, b"$-1\r\n");
            handle.shutdown().unwrap();
            assert_eq!(second.read(&mut [0]).unwrap(), 0);
        }
    }

    #[test]
    fn dual_handoff_lanes_execute_once_preserve_quit_and_join_shutdown() {
        use std::io::{BufRead, BufReader};
        let mut server = Server::bind(Config {
            bind_addr: "127.0.0.1:0".parse().unwrap(),
            ..Config::default()
        })
        .unwrap();
        server.policy = SchedulingPolicy::new(None, Some(4));
        let handle = server.spawn().unwrap();
        assert_eq!(handle.scheduling_policy().client_handoff_lanes, 2);
        let mut increments = thread::scope(|scope| {
            let mut workers = Vec::new();
            let mut starts = Vec::new();
            for _ in 0..8 {
                let mut stream = TcpStream::connect(handle.local_addr()).unwrap();
                stream.set_nodelay(true).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(10)))
                    .unwrap();
                stream
                    .set_write_timeout(Some(Duration::from_secs(10)))
                    .unwrap();
                let (start, started) = std::sync::mpsc::channel();
                starts.push(start);
                workers.push(scope.spawn(move || {
                    let mut stream = BufReader::new(&mut stream);
                    stream.get_mut().write_all(b"PING\r\n").unwrap();
                    let mut line = String::new();
                    stream.read_line(&mut line).unwrap();
                    assert_eq!(line, "+PONG\r\n");
                    started.recv_timeout(Duration::from_secs(10)).unwrap();
                    let mut increments = Vec::new();
                    for pipeline in [1, 16, 1, 16] {
                        stream
                            .get_mut()
                            .write_all(&b"INCR counter\r\n".repeat(pipeline))
                            .unwrap();
                        for _ in 0..pipeline {
                            line.clear();
                            stream.read_line(&mut line).unwrap();
                            increments.push(
                                line.strip_prefix(':')
                                    .unwrap()
                                    .trim()
                                    .parse::<usize>()
                                    .unwrap(),
                            );
                        }
                    }
                    stream
                        .get_mut()
                        .write_all(b"QUIT\r\nINCR counter\r\n")
                        .unwrap();
                    line.clear();
                    stream.read_line(&mut line).unwrap();
                    assert_eq!(line, "+OK\r\n");
                    assert_eq!(stream.read(&mut [0]).unwrap(), 0);
                    increments
                }));
            }
            for start in starts {
                // A failed client must not strand the other test workers.
                let _ = start.send(());
            }
            workers
                .into_iter()
                .flat_map(|worker| worker.join().unwrap())
                .collect::<Vec<_>>()
        });
        increments.sort_unstable();
        assert_eq!(increments, (1..=8 * 34).collect::<Vec<_>>());
        let mut idle = Vec::new();
        for _ in 0..4 {
            let mut stream = TcpStream::connect(handle.local_addr()).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            stream.write_all(b"GET counter\r\n").unwrap();
            let mut reply = [0; 9];
            stream.read_exact(&mut reply).unwrap();
            assert_eq!(&reply, b"$3\r\n272\r\n");
            idle.push(stream);
        }
        handle.shutdown().unwrap();
        for mut stream in idle {
            assert_eq!(stream.read(&mut [0]).unwrap(), 0);
        }
    }

    #[test]
    fn rejects_invalid_configuration_before_binding() {
        for config in [
            Config {
                worker_threads: Some(0),
                ..Config::default()
            },
            Config {
                worker_threads: Some(65),
                ..Config::default()
            },
            Config {
                max_clients: 0,
                ..Config::default()
            },
            Config {
                max_data_bytes: 0,
                ..Config::default()
            },
            Config {
                idle_timeout: Duration::ZERO,
                ..Config::default()
            },
            Config {
                frame_assembly_timeout: Some(Duration::ZERO),
                ..Config::default()
            },
            Config {
                frame_assembly_timeout: Some(Duration::from_secs(601)),
                ..Config::default()
            },
            Config {
                limits: Limits {
                    max_arguments: 0,
                    ..Limits::default()
                },
                ..Config::default()
            },
            Config {
                limits: Limits {
                    max_frame_bytes: 7,
                    ..Limits::default()
                },
                ..Config::default()
            },
            Config {
                limits: Limits {
                    max_frame_bytes: 512 * 1024 * 1024 + 1,
                    ..Limits::default()
                },
                ..Config::default()
            },
            Config {
                limits: Limits {
                    max_bulk_bytes: 4 * 1024 * 1024,
                    max_frame_bytes: 2 * 1024 * 1024,
                    ..Limits::default()
                },
                ..Config::default()
            },
            Config {
                requirepass: Some(Vec::new()),
                ..Config::default()
            },
            Config {
                requirepass: Some(vec![b'x'; 1025]),
                ..Config::default()
            },
            Config {
                auth_global_limit: 10_001,
                ..Config::default()
            },
            Config {
                aof_hmac_migrate: true,
                ..Config::default()
            },
            Config {
                aof_hmac_key_file: Some(PathBuf::new()),
                ..Config::default()
            },
            Config {
                aof_hmac_key_file: Some(PathBuf::from("/run/secrets/aof.key")),
                ..Config::default()
            },
        ] {
            assert_eq!(
                Server::bind(config).err().unwrap().kind(),
                io::ErrorKind::InvalidInput
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn secure_secret_files_requires_owner_only_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let path = std::env::temp_dir().join(format!(
            "rillcache-secure-secret-{}-{:?}.acl",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::write(&path, b"user default on nopass ~* &* +@all\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let mut config = Config {
            aclfile: Some(path.clone()),
            secure_secret_files: true,
            ..Config::default()
        };
        assert_eq!(
            config.validate().err().unwrap().kind(),
            io::ErrorKind::PermissionDenied
        );
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(config.validate().is_ok());
        let sni_key = path.with_extension("sni-key");
        std::fs::write(&sni_key, b"test key").unwrap();
        std::fs::set_permissions(&sni_key, std::fs::Permissions::from_mode(0o644)).unwrap();
        let sni_config = Config {
            tls_bind_addr: Some("127.0.0.1:6380".parse().unwrap()),
            tls_cert_file: Some(path.clone()),
            tls_key_file: Some(path.clone()),
            tls_sni_certificates: vec![TlsSniCertificate {
                server_name: "example.test".into(),
                cert_file: path.clone(),
                key_file: sni_key.clone(),
                ocsp_file: None,
            }],
            secure_secret_files: true,
            ..Config::default()
        };
        assert_eq!(
            sni_config.validate().err().unwrap().kind(),
            io::ErrorKind::PermissionDenied
        );
        std::fs::set_permissions(&sni_key, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(sni_config.validate().is_ok());
        config.secure_secret_files = false;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(config.validate().is_ok(), "default stays permissive");

        let short = Config {
            requirepass: Some(b"short".to_vec()),
            secure_secret_files: true,
            ..Config::default()
        };
        assert_eq!(
            short.validate().err().unwrap().kind(),
            io::ErrorKind::InvalidInput
        );
        let long = Config {
            requirepass: Some(b"0123456789abcdef".to_vec()),
            secure_secret_files: true,
            ..Config::default()
        };
        assert!(long.validate().is_ok());
        let _ = std::fs::remove_file(sni_key);
        let _ = std::fs::remove_file(path);
    }
}
