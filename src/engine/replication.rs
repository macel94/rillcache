//! Single-primary, one-level read-only replica replication.
//!
//! This is deliberately **not** Redis `PSYNC`. Both ends are Rillcache
//! processes and use a private, versioned handshake:
//!
//! 1. The replica connects, optionally `AUTH`s and sends `RREPLSYNC <port>`.
//! 2. The primary registers a bounded per-replica sink and replies
//!    `+FULLRESYNC <replid> <offset>`.
//! 3. The primary streams state-based RESP commands (the same encoding a
//!    journal rewrite produces: whole-key `DEL`/`SET`/`RPUSH`/`HSET`/... plus
//!    absolute `PEXPIREAT`) for a consistent snapshot of its dataset.
//! 4. `RREPLEND` terminates the snapshot. Every command after it is the live
//!    stream, produced from the same changed-key capture the append-only
//!    journal uses, so acknowledged writes apply on the replica in commit
//!    order.
//!
//! State-based propagation makes replay idempotent: a replica that attaches
//! while writes are in flight may see a key twice, and the last record for
//! that key is still the primary's current value or deletion.
//!
//! Non-goals of this increment: `PSYNC`/`SYNC`/RDB transfer, partial
//! resynchronisation and a backlog, promotion/failover (`REPLICAOF NO ONE`
//! only detaches), Sentinel, cluster, chained replicas and mixed Redis/Valkey
//! peers. A replica that falls behind its bounded sink is disconnected and must
//! full-resynchronise again. Outbound TLS 1.3 is an opt-in transport with
//! explicit trust roots and verified identity; plaintext remains the default.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName};

use super::data::Data;
use super::{ServerServices, ShardExecutor, Store, journal};
use crate::protocol::{Limits, encode_request, parse_request};

/// Private handshake command sent by a replica.
pub(crate) const RESYNC_COMMAND: &[u8] = b"RREPLSYNC";
/// Private marker that terminates the snapshot command stream.
pub(crate) const SNAPSHOT_END_COMMAND: &[u8] = b"RREPLEND";
/// Standard read-only replica write rejection.
pub(crate) const READONLY_REPLY: &[u8] =
    b"-READONLY You can't write against a read only replica.\r\n";
/// Reply used when a resync cannot be served (busy job, chained replica).
pub(crate) const RESYNC_BUSY_REPLY: &[u8] =
    b"-ERR replication snapshot already in progress or chained replicas are unsupported\r\n";
/// Reply used when a snapshot exceeds the declared encoding limit.
pub(crate) const SNAPSHOT_LIMIT_REPLY: &[u8] =
    b"-ERR replication snapshot exceeds the declared snapshot limit\r\n";

/// Largest stream slice pushed into one replica sink queue slot.
const STREAM_CHUNK_BYTES: usize = 16 * 1024;
/// Snapshot bytes encoded per socket-poll pump turn.
pub(crate) const SNAPSHOT_PUMP_BYTES: usize = 1024 * 1024;
/// Snapshot keys encoded per owner turn (the byte budget is checked after each).
const SNAPSHOT_KEYS_PER_CHUNK: usize = 64;
/// Outbound connection and I/O deadlines.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const TLS_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(2);
const TLS_POLL_SLICE: Duration = Duration::from_millis(20);
const IO_TIMEOUT: Duration = Duration::from_millis(20);
/// Bound on one owner round trip made by the replica applier.
const APPLY_TIMEOUT: Duration = Duration::from_secs(5);
/// Reconnect backoff bounds after a link failure.
const BACKOFF_MIN_MS: u64 = 100;
const BACKOFF_MAX_MS: u64 = 2_000;
/// Replication commands applied per owner round trip.
const APPLY_BATCH_COMMANDS: usize = 64;
/// Protocol bytes accepted from an upstream between apply round trips.
const APPLY_BATCH_BYTES: usize = 256 * 1024;

/// One snapshot slice or a terminal state.
pub(crate) enum SnapshotChunk {
    Data(Vec<u8>),
    Done,
    Error,
}

/// Identity reported for one attached replica.
#[derive(Clone, Debug)]
pub(crate) struct ReplicaInfo {
    pub peer: String,
    pub port: u16,
    pub offset: u64,
}

/// Handshake result returned to the session that accepted `RREPLSYNC`.
pub(crate) struct ResyncStart {
    pub replid: String,
    pub offset: u64,
    pub job: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UpstreamState {
    Down,
    Connecting,
    Syncing,
    Connected,
}

#[derive(Clone, Debug)]
pub(crate) struct UpstreamRequest {
    pub id: u64,
    pub host: String,
    pub port: u16,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct UpstreamStatus {
    pub host: Option<String>,
    pub port: u16,
    pub state: Option<UpstreamState>,
    pub replid: Option<String>,
    pub offset: u64,
    pub last_error: Option<String>,
    pub last_io: Option<Instant>,
}

#[derive(Clone)]
struct MasterAuth {
    user: Option<Vec<u8>>,
    password: Vec<u8>,
}

#[derive(Clone)]
struct ReplicaTls {
    config: Arc<rustls::ClientConfig>,
    server_name: Option<String>,
}

struct Link {
    sender: SyncSender<Vec<u8>>,
    port: u16,
    peer: String,
    offset: Arc<AtomicU64>,
}

struct SnapshotJob {
    id: u64,
    owner: u64,
    keys: Vec<Vec<u8>>,
    cursor: usize,
    encoded: usize,
}

/// Shared replication control plane: one primary replid/offset, the attached
/// replica sinks and (when this process is a replica) the requested upstream.
pub(crate) struct Replication {
    replid: String,
    offset: AtomicU64,
    capture: AtomicBool,
    read_only: AtomicBool,
    listening_port: AtomicU64,
    links: RwLock<BTreeMap<u64, Link>>,
    job: Mutex<Option<SnapshotJob>>,
    request: Mutex<Option<UpstreamRequest>>,
    next_id: AtomicU64,
    status: Mutex<UpstreamStatus>,
    master_auth: RwLock<Option<MasterAuth>>,
    tls: RwLock<Option<ReplicaTls>>,
    needs_auth: AtomicBool,
    snapshot_max_bytes: AtomicUsize,
    worker_attached: AtomicBool,
}

impl Replication {
    pub(crate) fn new(snapshot_max_bytes: usize) -> Self {
        let seed = {
            let mut seed = Vec::with_capacity(40);
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            seed.extend_from_slice(&now.as_nanos().to_le_bytes());
            seed.extend_from_slice(&std::process::id().to_le_bytes());
            static COUNTER: AtomicU64 = AtomicU64::new(1);
            seed.extend_from_slice(&COUNTER.fetch_add(1, Ordering::Relaxed).to_le_bytes());
            seed
        };
        let digest = super::sha256::digest(&seed);
        let mut replid = String::with_capacity(40);
        for byte in &digest[..20] {
            use std::fmt::Write as _;
            let _ = write!(replid, "{byte:02x}");
        }
        Self {
            replid,
            offset: AtomicU64::new(0),
            capture: AtomicBool::new(false),
            read_only: AtomicBool::new(false),
            listening_port: AtomicU64::new(6379),
            links: RwLock::new(BTreeMap::new()),
            job: Mutex::new(None),
            request: Mutex::new(None),
            next_id: AtomicU64::new(1),
            status: Mutex::new(UpstreamStatus::default()),
            master_auth: RwLock::new(None),
            tls: RwLock::new(None),
            needs_auth: AtomicBool::new(false),
            snapshot_max_bytes: AtomicUsize::new(snapshot_max_bytes),
            worker_attached: AtomicBool::new(false),
        }
    }

    pub(crate) fn replid(&self) -> String {
        self.replid.clone()
    }

    pub(crate) fn offset(&self) -> u64 {
        self.offset.load(Ordering::Acquire)
    }

    pub(crate) fn capture(&self) -> bool {
        self.capture.load(Ordering::Acquire)
    }

    pub(crate) fn read_only(&self) -> bool {
        self.read_only.load(Ordering::Acquire)
    }

    pub(crate) fn snapshot_max_bytes(&self) -> usize {
        self.snapshot_max_bytes.load(Ordering::Acquire)
    }

    pub(crate) fn set_snapshot_max_bytes(&self, bytes: usize) {
        self.snapshot_max_bytes.store(bytes, Ordering::Release);
    }

    pub(crate) fn worker_attached(&self) -> bool {
        self.worker_attached.load(Ordering::Acquire)
    }

    pub(crate) fn mark_worker_attached(&self) {
        self.worker_attached.store(true, Ordering::Release);
    }

    pub(crate) fn set_listening_port(&self, port: u16) {
        self.listening_port
            .store(u64::from(port), Ordering::Release);
    }

    fn listening_port(&self) -> u16 {
        self.listening_port
            .load(Ordering::Acquire)
            .min(u64::from(u16::MAX)) as u16
    }

    /// Install the bind-time replica credential. Never logged or exposed.
    pub(crate) fn set_master_auth(&self, user: Option<Vec<u8>>, password: Vec<u8>) {
        if let Ok(mut auth) = self.master_auth.write() {
            *auth = Some(MasterAuth { user, password });
            self.needs_auth.store(true, Ordering::Release);
        }
    }

    fn master_auth(&self) -> Option<MasterAuth> {
        self.master_auth.read().ok().and_then(|auth| auth.clone())
    }

    fn set_tls(&self, config: Arc<rustls::ClientConfig>, server_name: Option<String>) {
        if let Ok(mut tls) = self.tls.write() {
            *tls = Some(ReplicaTls {
                config,
                server_name,
            });
        }
    }

    fn tls_config(&self) -> Option<ReplicaTls> {
        self.tls.read().ok().and_then(|tls| tls.clone())
    }

    pub(crate) fn needs_auth(&self) -> bool {
        self.needs_auth.load(Ordering::Acquire)
    }

    /// The requested upstream, cloned so the worker can act outside the lock.
    pub(crate) fn upstream_request(&self) -> Option<UpstreamRequest> {
        self.request.lock().ok().and_then(|request| request.clone())
    }

    pub(crate) fn request_matches(&self, id: u64) -> bool {
        self.request
            .lock()
            .is_ok_and(|request| request.as_ref().is_some_and(|current| current.id == id))
    }

    pub(crate) fn status(&self) -> UpstreamStatus {
        self.status
            .lock()
            .map(|status| status.clone())
            .unwrap_or_default()
    }

    fn set_status(&self, update: impl FnOnce(&mut UpstreamStatus)) {
        if let Ok(mut status) = self.status.lock() {
            update(&mut status);
        }
    }

    /// Register a replica sink and open one snapshot job. The caller runs on
    /// the data owner, so no write can interleave between key enumeration, the
    /// offset capture and sink registration.
    pub(crate) fn attach(
        &self,
        id: u64,
        sender: SyncSender<Vec<u8>>,
        port: u16,
        peer: String,
        keys: Vec<Vec<u8>>,
    ) -> Option<ResyncStart> {
        if self.read_only() {
            return None;
        }
        let mut job = self.job.lock().ok()?;
        if job.is_some() {
            return None;
        }
        let job_id = self.next_id.fetch_add(1, Ordering::AcqRel);
        *job = Some(SnapshotJob {
            id: job_id,
            owner: id,
            keys,
            cursor: 0,
            encoded: 0,
        });
        let offset = self.offset();
        let Ok(mut links) = self.links.write() else {
            *job = None;
            return None;
        };
        links.insert(
            id,
            Link {
                sender,
                port,
                peer,
                offset: Arc::new(AtomicU64::new(offset)),
            },
        );
        drop(links);
        drop(job);
        self.capture.store(true, Ordering::Release);
        Some(ResyncStart {
            replid: self.replid.clone(),
            offset,
            job: job_id,
        })
    }

    /// Next bounded snapshot key slice and whether the job is now complete.
    pub(crate) fn take_snapshot_keys(&self, job: u64) -> Option<(Vec<Vec<u8>>, bool)> {
        let mut guard = self.job.lock().ok()?;
        let current = guard.as_mut().filter(|current| current.id == job)?;
        let take = current
            .keys
            .len()
            .saturating_sub(current.cursor)
            .min(SNAPSHOT_KEYS_PER_CHUNK);
        let slice = current.keys[current.cursor..current.cursor + take].to_vec();
        current.cursor += take;
        Some((slice, current.cursor >= current.keys.len()))
    }

    /// Accumulate encoded snapshot bytes; `false` means the declared limit or a
    /// cancelled job must abort this resync.
    pub(crate) fn add_snapshot_bytes(&self, job: u64, bytes: usize) -> bool {
        let Ok(mut guard) = self.job.lock() else {
            return false;
        };
        let Some(current) = guard.as_mut().filter(|current| current.id == job) else {
            return false;
        };
        current.encoded = current.encoded.saturating_add(bytes);
        current.encoded <= self.snapshot_max_bytes()
    }

    /// Release a snapshot job whether it completed, exceeded its limit or the
    /// owning connection went away.
    pub(crate) fn finish_snapshot(&self, job: u64) {
        if let Ok(mut guard) = self.job.lock()
            && guard.as_ref().is_some_and(|current| current.id == job)
        {
            *guard = None;
        }
    }

    /// Drop a replica sink. A queued-but-undrained sender is dropped with it,
    /// which surfaces as a closed channel on that connection.
    pub(crate) fn remove_link(&self, id: u64) {
        if let Ok(mut links) = self.links.write() {
            links.remove(&id);
        }
        if let Ok(mut job) = self.job.lock()
            && job.as_ref().is_some_and(|job| job.owner == id)
        {
            *job = None;
        }
    }

    pub(crate) fn replicas(&self) -> Vec<ReplicaInfo> {
        let Ok(links) = self.links.read() else {
            return Vec::new();
        };
        links
            .values()
            .map(|link| ReplicaInfo {
                peer: link.peer.clone(),
                port: link.port,
                offset: link.offset.load(Ordering::Relaxed),
            })
            .collect()
    }

    pub(crate) fn replica_count(&self) -> usize {
        self.links.read().map(|links| links.len()).unwrap_or(0)
    }

    /// Append one acknowledged mutation to every attached replica sink.
    /// A sink that cannot accept the bounded chunk is disconnected instead of
    /// blocking the owner or quietly skipping data.
    pub(crate) fn publish(&self, records: &[u8]) {
        if records.is_empty() {
            return;
        }
        let Ok(links) = self.links.read() else {
            return;
        };
        if links.is_empty() {
            return;
        }
        let start = self
            .offset
            .fetch_add(records.len() as u64, Ordering::AcqRel);
        let end = start + records.len() as u64;
        let mut overflowed = Vec::new();
        for (id, link) in links.iter() {
            let mut accepted = true;
            for chunk in records.chunks(STREAM_CHUNK_BYTES) {
                if link.sender.try_send(chunk.to_vec()).is_err() {
                    accepted = false;
                    break;
                }
            }
            if accepted {
                link.offset.store(end, Ordering::Release);
            } else {
                overflowed.push(*id);
            }
        }
        drop(links);
        if overflowed.is_empty() {
            return;
        }
        if let Ok(mut links) = self.links.write() {
            for id in overflowed {
                links.remove(&id);
            }
        }
    }

    /// Configure this process as a replica of `host:port`.
    pub(crate) fn request_upstream(&self, host: String, port: u16) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut request) = self.request.lock() {
            *request = Some(UpstreamRequest { id, host, port });
        }
        self.read_only.store(true, Ordering::Release);
        self.set_status(|status| {
            status.host = None;
            status.port = port;
            status.state = Some(UpstreamState::Connecting);
            status.last_error = None;
            status.replid = None;
            status.offset = 0;
        });
        id
    }

    /// Detach from the upstream and become a writable standalone master again.
    pub(crate) fn detach_upstream(&self) {
        if let Ok(mut request) = self.request.lock() {
            *request = None;
        }
        self.read_only.store(false, Ordering::Release);
        self.set_status(|status| {
            status.host = None;
            status.port = 0;
            status.state = Some(UpstreamState::Down);
            status.replid = None;
            status.last_error = None;
        });
    }

    fn note_state(&self, request: &UpstreamRequest, state: UpstreamState) {
        self.set_status(|status| {
            status.host = Some(request.host.clone());
            status.port = request.port;
            status.state = Some(state);
        });
    }

    fn note_synced(&self, replid: String, offset: u64) {
        self.set_status(|status| {
            status.state = Some(UpstreamState::Connected);
            status.replid = Some(replid);
            status.offset = offset;
            status.last_error = None;
            status.last_io = Some(Instant::now());
        });
    }

    fn note_error(&self, request: &UpstreamRequest, error: &str) {
        self.set_status(|status| {
            status.host = Some(request.host.clone());
            status.port = request.port;
            status.state = Some(UpstreamState::Down);
            status.last_error = Some(error.to_string());
        });
    }

    fn note_progress(&self, offset: u64) {
        self.set_status(|status| {
            status.offset = offset;
            status.last_io = Some(Instant::now());
        });
    }

    fn auth_required(&self, services: &ServerServices) -> bool {
        self.needs_auth() || services.authentication_required()
    }
}

/// Normalize the port announced by a replica before registration.
pub(crate) fn valid_announced_port(value: &[u8]) -> Option<u16> {
    let text = std::str::from_utf8(value).ok()?;
    text.parse::<u16>().ok().filter(|port| *port != 0)
}

enum UpstreamStream {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

impl Read for UpstreamStream {
    fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.read(bytes),
            Self::Tls(stream) => stream.read(bytes),
        }
    }
}

impl Write for UpstreamStream {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.write(bytes),
            Self::Tls(stream) => stream.write(bytes),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Plain(stream) => stream.flush(),
            Self::Tls(stream) => stream.flush(),
        }
    }
}

/// Read and parse an explicit PEM trust-root bundle for outbound replication.
/// The file is bounded and must contain at least one CA certificate.
fn load_tls_client_config(path: &Path) -> std::io::Result<Arc<rustls::ClientConfig>> {
    let file = std::fs::File::open(path).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "could not open replica TLS CA file",
        )
    })?;
    let mut bytes = Vec::new();
    file.take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "could not read replica TLS CA file",
            )
        })?;
    if bytes.len() > 1024 * 1024 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "replica TLS CA file exceeds 1 MiB",
        ));
    }
    let mut roots = rustls::RootCertStore::empty();
    for certificate in CertificateDer::pem_slice_iter(&bytes) {
        if roots.len() >= 128 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "replica TLS CA file exceeds 128 certificates",
            ));
        }
        roots
            .add(certificate.map_err(|_| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "invalid replica TLS CA certificate",
                )
            })?)
            .map_err(|_| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "invalid replica TLS CA certificate",
                )
            })?;
    }
    if roots.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "replica TLS CA file contains no certificates",
        ));
    }
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])
    .map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "could not configure replica TLS",
        )
    })?
    .with_root_certificates(roots)
    .with_no_client_auth();
    Ok(Arc::new(config))
}

fn parse_server_name(name: &str) -> Result<ServerName<'static>, String> {
    if let Ok(address) = name.parse::<IpAddr>() {
        return Ok(ServerName::IpAddress(address.into()));
    }
    ServerName::try_from(name.to_owned()).map_err(|_| "invalid replica TLS server name".to_string())
}

pub(crate) fn validate_tls_ca_file(path: &Path) -> std::io::Result<()> {
    load_tls_client_config(path).map(|_| ())
}

pub(crate) fn valid_tls_server_name(name: &str) -> bool {
    parse_server_name(name).is_ok()
}

fn read_status(stream: &mut impl Read, buffer: &mut Vec<u8>) -> Result<String, String> {
    loop {
        if let Some(position) = buffer.windows(2).position(|window| window == b"\r\n") {
            let line = buffer[..position].to_vec();
            buffer.drain(..position + 2);
            return String::from_utf8(line).map_err(|_| "upstream reply was not UTF-8".to_string());
        }
        if buffer.len() > 64 * 1024 {
            return Err("upstream reply line too long".into());
        }
        let mut chunk = [0u8; 4096];
        match stream.read(&mut chunk) {
            Ok(0) => return Err("upstream closed the connection".into()),
            Ok(size) => buffer.extend_from_slice(&chunk[..size]),
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                ) => {}
            Err(error) => return Err(format!("upstream read failed: {error}")),
        }
    }
}

fn write_request(stream: &mut impl Write, arguments: &[&[u8]]) -> Result<(), String> {
    let mut frame = Vec::new();
    encode_request(arguments, &mut frame);
    stream
        .write_all(&frame)
        .map_err(|error| format!("upstream write failed: {error}"))
}

/// One parsed upstream request and the protocol bytes it consumed.
type UpstreamFrame = (Vec<Vec<u8>>, usize);

/// Read one request from the upstream stream. `Ok(None)` means no complete
/// frame was available before the read timeout; callers re-check shutdown and
/// the requested upstream before retrying.
fn next_request(
    stream: &mut impl Read,
    buffer: &mut Vec<u8>,
    limits: Limits,
) -> Result<Option<UpstreamFrame>, String> {
    loop {
        match parse_request(buffer, limits) {
            Ok(Some(request)) => {
                let arguments = request.arguments.iter().map(|arg| arg.to_vec()).collect();
                let consumed = request.consumed;
                buffer.drain(..consumed);
                return Ok(Some((arguments, consumed)));
            }
            Ok(None) => {}
            Err(error) => return Err(format!("upstream protocol error: {error:?}")),
        }
        let cap = limits.max_frame_bytes.saturating_add(64);
        if buffer.len() >= cap {
            return Err("upstream frame exceeds the local protocol limits".into());
        }
        let mut chunk = [0u8; 64 * 1024];
        let room = (cap - buffer.len()).min(chunk.len());
        match stream.read(&mut chunk[..room.max(1)]) {
            Ok(0) => return Err("upstream closed the connection".into()),
            Ok(size) => buffer.extend_from_slice(&chunk[..size]),
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                ) =>
            {
                return Ok(None);
            }
            Err(error) => return Err(format!("upstream read failed: {error}")),
        }
    }
}

fn is_snapshot_end(arguments: &[Vec<u8>]) -> bool {
    arguments.len() == 1 && arguments[0].eq_ignore_ascii_case(SNAPSHOT_END_COMMAND)
}

/// Spawn the joined replication worker. It is the only thread that owns the
/// outbound replica link; it never holds the data owner across socket I/O.
pub(crate) fn spawn_worker(
    store: Arc<Store>,
    services: Arc<ServerServices>,
    stopping: Arc<AtomicBool>,
    limits: Limits,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    services.replication.mark_worker_attached();
    std::thread::Builder::new()
        .name("rillcache-replication".into())
        .spawn(move || run_worker(store, services, stopping, limits))
}

fn run_worker(
    store: Arc<Store>,
    services: Arc<ServerServices>,
    stopping: Arc<AtomicBool>,
    limits: Limits,
) {
    let mut backoff_ms = BACKOFF_MIN_MS;
    loop {
        if stopping.load(Ordering::Acquire) || services.shutdown_requested() {
            return;
        }
        let Some(request) = services.replication.upstream_request() else {
            backoff_ms = BACKOFF_MIN_MS;
            std::thread::sleep(Duration::from_millis(5));
            continue;
        };
        match run_link(&store, &services, &request, &stopping, limits) {
            Ok(()) => backoff_ms = BACKOFF_MIN_MS,
            Err(error) => services.replication.note_error(&request, &error),
        }
        if !services.replication.request_matches(request.id) {
            backoff_ms = BACKOFF_MIN_MS;
            continue;
        }
        let deadline = Instant::now() + Duration::from_millis(backoff_ms);
        while Instant::now() < deadline {
            if stopping.load(Ordering::Acquire) || services.shutdown_requested() {
                return;
            }
            if !services.replication.request_matches(request.id) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        backoff_ms = (backoff_ms * 2).min(BACKOFF_MAX_MS);
    }
}

fn resolve(host: &str, port: u16) -> Result<std::net::SocketAddr, String> {
    let mut addresses = (host, port)
        .to_socket_addrs()
        .map_err(|error| format!("cannot resolve upstream {host}:{port}: {error}"))?;
    addresses
        .next()
        .ok_or_else(|| format!("upstream {host}:{port} resolved to no address"))
}

fn run_link(
    store: &Arc<Store>,
    services: &Arc<ServerServices>,
    request: &UpstreamRequest,
    stopping: &Arc<AtomicBool>,
    limits: Limits,
) -> Result<(), String> {
    let replication = &services.replication;
    replication.note_state(request, UpstreamState::Connecting);
    let tls = replication.tls_config();
    let server_name = match &tls {
        Some(tls) => {
            let name = tls.server_name.as_deref().unwrap_or(&request.host);
            Some(parse_server_name(name)?)
        }
        None => None,
    };
    let address = resolve(&request.host, request.port)?;
    let tcp = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT)
        .map_err(|error| format!("cannot connect to upstream {address}: {error}"))?;
    tcp.set_nodelay(true)
        .map_err(|error| format!("cannot configure upstream socket: {error}"))?;
    tcp.set_read_timeout(Some(IO_TIMEOUT))
        .map_err(|error| format!("cannot configure upstream timeout: {error}"))?;
    tcp.set_write_timeout(Some(APPLY_TIMEOUT))
        .map_err(|error| format!("cannot configure upstream timeout: {error}"))?;

    let mut stream = match (tls, server_name) {
        (Some(tls), Some(server_name)) => {
            let connection = rustls::ClientConnection::new(tls.config, server_name)
                .map_err(|_| "could not configure upstream TLS".to_string())?;
            let mut tls_stream = rustls::StreamOwned::new(connection, tcp);
            let deadline = Instant::now() + TLS_HANDSHAKE_TIMEOUT;
            while tls_stream.conn.is_handshaking() {
                if stopping.load(Ordering::Acquire) || services.shutdown_requested() {
                    return Ok(());
                }
                if !replication.request_matches(request.id) {
                    return Ok(());
                }
                let now = Instant::now();
                let Some(remaining) = deadline.checked_duration_since(now) else {
                    return Err("upstream TLS handshake timed out".into());
                };
                let slice = remaining.min(TLS_POLL_SLICE);
                tls_stream
                    .sock
                    .set_read_timeout(Some(slice))
                    .map_err(|error| format!("cannot configure upstream timeout: {error}"))?;
                tls_stream
                    .sock
                    .set_write_timeout(Some(slice))
                    .map_err(|error| format!("cannot configure upstream timeout: {error}"))?;
                match tls_stream.conn.complete_io(&mut tls_stream.sock) {
                    Ok(_) => {}
                    Err(error)
                        if matches!(
                            error.kind(),
                            ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                        ) =>
                    {
                        continue;
                    }
                    Err(error) => {
                        return Err(format!("upstream TLS handshake failed: {error}"));
                    }
                }
            }
            tls_stream
                .sock
                .set_read_timeout(Some(IO_TIMEOUT))
                .map_err(|error| format!("cannot configure upstream timeout: {error}"))?;
            tls_stream
                .sock
                .set_write_timeout(Some(APPLY_TIMEOUT))
                .map_err(|error| format!("cannot configure upstream timeout: {error}"))?;
            UpstreamStream::Tls(Box::new(tls_stream))
        }
        (None, None) => UpstreamStream::Plain(tcp),
        _ => return Err("replica TLS configuration is incomplete".into()),
    };

    let mut buffer = Vec::new();
    if replication.auth_required(services) {
        let Some(auth) = replication.master_auth() else {
            return Err(
                "the upstream requires authentication but no masterauth is configured".into(),
            );
        };
        let reply = match auth.user {
            Some(user) => {
                write_request(&mut stream, &[b"AUTH", &user, &auth.password])?;
                read_status(&mut stream, &mut buffer)?
            }
            None => {
                write_request(&mut stream, &[b"AUTH", &auth.password])?;
                read_status(&mut stream, &mut buffer)?
            }
        };
        if !reply.starts_with('+') {
            return Err(format!("upstream AUTH failed: {}", reply.trim()));
        }
    }

    let announced_port = replication.listening_port().to_string();
    write_request(&mut stream, &[RESYNC_COMMAND, announced_port.as_bytes()])?;
    let header = read_status(&mut stream, &mut buffer)?;
    let Some(rest) = header.strip_prefix("+FULLRESYNC ") else {
        return Err(format!("upstream refused the handshake: {}", header.trim()));
    };
    let mut fields = rest.split_whitespace();
    let replid = fields.next().unwrap_or_default().to_string();
    let offset = fields
        .next()
        .and_then(|value| value.parse::<u64>().ok())
        .ok_or_else(|| format!("invalid upstream FULLRESYNC reply: {}", header.trim()))?;
    if replid.len() != 40 || !replid.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("upstream sent an invalid replication id".into());
    }
    replication.note_state(request, UpstreamState::Syncing);

    let snapshot_limit = replication.snapshot_max_bytes();
    let mut staging: Option<ShardExecutor> = None;
    let mut snapshot_bytes = 0usize;
    let mut synced = false;
    let mut applied_offset = offset;
    let mut staged: Vec<Vec<Vec<u8>>> = Vec::new();
    let mut live: Vec<Vec<Vec<u8>>> = Vec::new();
    let mut live_bytes = 0usize;
    loop {
        if stopping.load(Ordering::Acquire) || services.shutdown_requested() {
            return Ok(());
        }
        if !replication.request_matches(request.id) {
            return Ok(());
        }
        let Some((arguments, consumed)) = next_request(&mut stream, &mut buffer, limits)? else {
            // No complete frame within the read slice: apply what is pending so
            // a low-rate writer is not held until the batch bounds fill.
            if synced && !live.is_empty() {
                let batch = std::mem::take(&mut live);
                live_bytes = 0;
                let applied = store.call_timeout(
                    move |executor| executor.apply_replication_batch(&batch),
                    APPLY_TIMEOUT,
                );
                if !applied {
                    return Err("the upstream command stream was rejected".into());
                }
                replication.note_progress(applied_offset);
            }
            continue;
        };
        applied_offset = applied_offset.saturating_add(consumed as u64);
        if !synced {
            if is_snapshot_end(&arguments) {
                if staging.is_none() {
                    staging = Some(ShardExecutor::with_data(
                        Arc::clone(services),
                        Data::default(),
                    ));
                }
                let executor = staging.as_mut().expect("staging executor");
                drain_staging(executor, &mut staged)?;
                let data = executor.take_data();
                let installed = store.call_timeout(
                    move |executor| executor.install_replica_data(data),
                    APPLY_TIMEOUT,
                );
                if !installed {
                    return Err("cannot install the replicated snapshot".into());
                }
                staging = None;
                synced = true;
                replication.note_synced(replid.clone(), applied_offset);
            } else {
                snapshot_bytes = snapshot_bytes.saturating_add(consumed);
                if snapshot_bytes > snapshot_limit {
                    return Err("upstream snapshot exceeds the declared snapshot limit".into());
                }
                if staging.is_none() {
                    staging = Some(ShardExecutor::with_data(
                        Arc::clone(services),
                        Data::default(),
                    ));
                }
                staged.push(arguments);
                if staged.len() >= APPLY_BATCH_COMMANDS {
                    drain_staging(staging.as_mut().expect("staging executor"), &mut staged)?;
                }
            }
            continue;
        }
        // Snapshot already installed: apply the live stream in bounded batches.
        live_bytes = live_bytes.saturating_add(consumed);
        live.push(arguments);
        if live.len() >= APPLY_BATCH_COMMANDS || live_bytes >= APPLY_BATCH_BYTES {
            let batch = std::mem::take(&mut live);
            live_bytes = 0;
            let applied = store.call_timeout(
                move |executor| executor.apply_replication_batch(&batch),
                APPLY_TIMEOUT,
            );
            if !applied {
                return Err("the upstream command stream was rejected".into());
            }
            replication.note_progress(applied_offset);
        }
    }
}

fn drain_staging(
    executor: &mut ShardExecutor,
    commands: &mut Vec<Vec<Vec<u8>>>,
) -> Result<(), String> {
    if commands.is_empty() {
        return Ok(());
    }
    let batch = std::mem::take(commands);
    if executor.apply_replication_batch(&batch) {
        Ok(())
    } else {
        Err("the upstream snapshot was rejected".into())
    }
}

/// Derived snapshot encoding limit: four times the admitted key/value payload
/// plus 16 MiB of protocol overhead, capped at 1 GiB. Operators can override
/// it with an explicit byte count.
pub(crate) const SNAPSHOT_LIMIT_OVERHEAD: usize = 16 * 1024 * 1024;
pub(crate) const SNAPSHOT_LIMIT_CEILING: usize = 1024 * 1024 * 1024;

pub(crate) fn default_snapshot_limit(max_payload_bytes: usize) -> usize {
    max_payload_bytes
        .saturating_mul(4)
        .saturating_add(SNAPSHOT_LIMIT_OVERHEAD)
        .min(SNAPSHOT_LIMIT_CEILING)
}

pub(crate) const NO_REPLICATION_WORKER_REPLY: &[u8] =
    b"-ERR replication requires the server runtime; this store has no replication worker\r\n";
pub(crate) const MULTI_OWNER_REPLICATION_REPLY: &[u8] =
    b"-ERR replication is not available with multi-owner storage\r\n";

impl ServerServices {
    pub(crate) fn replication_capture(&self) -> bool {
        self.replication.capture()
    }

    pub(crate) fn replica_read_only(&self) -> bool {
        self.replication.read_only()
    }

    pub(crate) fn replication_publish(&self, records: &[u8]) {
        self.replication.publish(records);
    }

    pub(crate) fn replication_replica_count(&self) -> usize {
        self.replication.replica_count()
    }

    pub(crate) fn set_replica_of(&self, host: &[u8], port: u16) -> Result<(), &'static [u8]> {
        if self.multi_owner.load(Ordering::Acquire) {
            return Err(MULTI_OWNER_REPLICATION_REPLY);
        }
        if !self.replication.worker_attached() {
            return Err(NO_REPLICATION_WORKER_REPLY);
        }
        let host = std::str::from_utf8(host)
            .map_err(|_| b"-ERR replica master host must be valid UTF-8\r\n".as_slice())?;
        if host.is_empty() || host.len() > 253 {
            return Err(b"-ERR replica master host must be 1..=253 bytes\r\n");
        }
        self.replication.request_upstream(host.to_string(), port);
        Ok(())
    }

    pub(crate) fn detach_replica_of(&self) {
        self.replication.detach_upstream();
    }

    pub(crate) fn remove_replication_link(&self, id: u64) {
        self.replication.remove_link(id);
    }

    pub(crate) fn set_replication_listen_port(&self, port: u16) {
        self.replication.set_listening_port(port);
    }

    pub(crate) fn set_replication_snapshot_limit(&self, bytes: usize) {
        self.replication.set_snapshot_max_bytes(bytes);
    }

    pub(crate) fn set_master_auth(&self, user: Option<Vec<u8>>, password: Vec<u8>) {
        self.replication.set_master_auth(user, password);
    }

    pub(crate) fn set_replication_tls(
        &self,
        ca_file: &Path,
        server_name: Option<String>,
    ) -> std::io::Result<()> {
        let config = load_tls_client_config(ca_file)?;
        self.replication.set_tls(config, server_name);
        Ok(())
    }
}

impl ShardExecutor {
    /// Owner-side implementation of the private replica handshake.
    pub(crate) fn open_replication(
        &self,
        client_id: u64,
        sender: SyncSender<Vec<u8>>,
        port: u16,
        peer: String,
    ) -> Option<ResyncStart> {
        let keys = {
            let data = self.data.borrow();
            let mut keys: Vec<Vec<u8>> = data.entries.keys().cloned().collect();
            keys.sort_unstable();
            keys
        };
        let start = self
            .services
            .replication
            .attach(client_id, sender, port, peer, keys)?;
        // The next owner turn must start capturing changed keys.
        self.services.bump_config();
        Some(start)
    }

    /// Encode the next bounded snapshot slice for `job`.
    pub(crate) fn replication_snapshot_chunk(
        &self,
        job: u64,
        budget: usize,
    ) -> Option<SnapshotChunk> {
        let (keys, _finished) = self
            .services
            .replication
            .take_snapshot_keys(job)
            .unwrap_or_default();
        if keys.is_empty() {
            self.services.replication.finish_snapshot(job);
            return Some(SnapshotChunk::Done);
        }
        let mut output = Vec::new();
        {
            let data = self.data.borrow();
            let now = self.clock.now_ms().max(0);
            let key_budget = self
                .journal_limits
                .max_frame_bytes
                .saturating_sub(4096)
                .clamp(1024, journal::CHUNK_BUDGET);
            for key in &keys {
                journal::encode_key(&data, key, now, key_budget, &mut output);
                if output.len() >= budget {
                    break;
                }
            }
        }
        if !self
            .services
            .replication
            .add_snapshot_bytes(job, output.len())
        {
            self.services.replication.finish_snapshot(job);
            return Some(SnapshotChunk::Error);
        }
        Some(SnapshotChunk::Data(output))
    }

    /// Apply one upstream command batch on the data owner. Effects (journal,
    /// notifications) are intentionally not produced for replicated writes: a
    /// replica's dataset is restored by full resynchronisation.
    pub(crate) fn apply_replication_batch(&self, commands: &[Vec<Vec<u8>>]) -> bool {
        let previous = self.replica_apply.replace(true);
        let mut accepted = true;
        for command in commands {
            let arguments: Vec<&[u8]> = command.iter().map(Vec::as_slice).collect();
            let mut output = Vec::new();
            let _ = self.execute_command(&arguments, &mut output);
            if output.first() == Some(&b'-') {
                accepted = false;
                break;
            }
        }
        self.replica_apply.set(previous);
        accepted
    }

    /// Swap a fully validated staging dataset in at one owner turn. A snapshot
    /// larger than this process's payload budget is refused so local eviction can
    /// never silently drop replicated keys.
    pub(crate) fn install_replica_data(&self, mut data: Data) -> bool {
        let limit = self.max_payload_bytes.load(Ordering::Relaxed);
        if limit > 0 && data.payload_bytes > limit {
            return false;
        }
        data.eviction = self.eviction_policy();
        let collect = self.journal.is_some()
            || self.notifications_enabled()
            || self.services.replication_capture();
        data.set_collect_events(collect);
        let Ok(mut current) = self.data.try_borrow_mut() else {
            return false;
        };
        *current = data;
        drop(current);
        self.published_payload.set(0);
        self.sync_payload_credit();
        true
    }
}

impl ServerServices {
    /// `ROLE` reply. A configured upstream reports the replica form; a
    /// standalone master reports its offset and any attached replicas.
    pub(crate) fn write_role(&self, output: &mut Vec<u8>) {
        let status = self.replication.status();
        if self.replica_read_only() {
            output.extend_from_slice(b"*5\r\n$5\r\nslave\r\n");
            crate::protocol::encode_bulk(
                Some(status.host.as_deref().unwrap_or_default().as_bytes()),
                output,
            );
            let _ = std::io::Write::write_fmt(output, format_args!(":{}\r\n", status.port));
            let state = match status.state {
                Some(UpstreamState::Connected) => "connected",
                Some(UpstreamState::Connecting) => "connecting",
                Some(UpstreamState::Syncing) => "sync",
                _ => "down",
            };
            crate::protocol::encode_bulk(Some(state.as_bytes()), output);
            let _ = std::io::Write::write_fmt(output, format_args!(":{}\r\n", status.offset));
            return;
        }
        let replicas = self.replication.replicas();
        let _ = std::io::Write::write_fmt(
            output,
            format_args!(
                "*3\r\n$6\r\nmaster\r\n:{}\r\n*{}\r\n",
                self.replication.offset(),
                replicas.len()
            ),
        );
        for replica in replicas {
            let mut host = replica.peer.clone();
            if let Some((address, _port)) = replica.peer.rsplit_once(':') {
                host = address.to_string();
            }
            let _ = std::io::Write::write_fmt(output, format_args!("*3\r\n"));
            crate::protocol::encode_bulk(Some(host.as_bytes()), output);
            let _ = std::io::Write::write_fmt(
                output,
                format_args!(":{}\r\n:{}\r\n", replica.port, replica.offset),
            );
        }
    }

    /// `INFO replication` section. Every reported field is documented in
    /// `docs/replication.md`; no backlog, ACK or failover field is invented.
    pub(crate) fn write_replication_info(&self, text: &mut String) {
        use std::fmt::Write as _;
        let status = self.replication.status();
        text.push_str("# Replication\r\n");
        if self.replica_read_only() {
            let link_up = status.state == Some(UpstreamState::Connected);
            let _ = write!(text, "role:slave\r\n");
            let _ = write!(
                text,
                "master_host:{}\r\nmaster_port:{}\r\n",
                status.host.as_deref().unwrap_or_default(),
                status.port
            );
            let _ = write!(
                text,
                "master_link_status:{}\r\n",
                if link_up { "up" } else { "down" }
            );
            let last_io = status
                .last_io
                .map(|instant| instant.elapsed().as_secs())
                .unwrap_or(0);
            let _ = write!(
                text,
                "master_last_io_seconds_ago:{}\r\nmaster_sync_in_progress:{}\r\n",
                if link_up { last_io } else { 0 },
                u8::from(status.state == Some(UpstreamState::Syncing))
            );
            let _ = write!(
                text,
                "slave_read_only:1\r\nslave_priority:100\r\nslave_repl_offset:{}\r\n",
                status.offset
            );
            let _ = write!(
                text,
                "master_replid:{}\r\nmaster_repl_offset:{}\r\n",
                status.replid.as_deref().unwrap_or(""),
                status.offset
            );
            if let Some(error) = &status.last_error {
                let _ = write!(text, "master_sync_last_error:{}\r\n", sanitize_info(error));
            }
        } else {
            let replicas = self.replication.replicas();
            let _ = write!(
                text,
                "role:master\r\nconnected_slaves:{}\r\n",
                replicas.len()
            );
            for (index, replica) in replicas.iter().enumerate() {
                let host = replica
                    .peer
                    .rsplit_once(':')
                    .map(|(address, _)| address)
                    .unwrap_or(replica.peer.as_str());
                let _ = write!(
                    text,
                    "slave{index}:ip={host},port={},state=online,offset={},lag=0\r\n",
                    replica.port, replica.offset
                );
            }
            let _ = write!(
                text,
                "master_failover_state:no-failover\r\nmaster_replid:{}\r\nmaster_repl_offset:{}\r\n",
                self.replication.replid(),
                self.replication.offset()
            );
            text.push_str(
                "repl_backlog_active:0\r\nrepl_backlog_size:0\r\nrepl_backlog_first_byte_offset:0\r\nrepl_backlog_histlen:0\r\n",
            );
        }
    }
}

/// Keep a bounded, single-line reason for `INFO replication`.
fn sanitize_info(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_graphic() || character == ' ' {
                character
            } else {
                ' '
            }
        })
        .take(200)
        .collect()
}
