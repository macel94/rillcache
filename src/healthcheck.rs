//! Read-only application probe using safe std I/O and the reviewed rustls client.
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};

static NEXT_AOF_PROBE_ID: AtomicU64 = AtomicU64::new(0);

const MAX_CLIENT_CERTIFICATE_FILE_BYTES: usize = 1024 * 1024;
const MAX_CLIENT_CERTIFICATES: usize = 16;
const MAX_CLIENT_KEY_FILE_BYTES: usize = 64 * 1024;

pub struct TlsSettings {
    config: Arc<rustls::ClientConfig>,
    server_name: rustls::pki_types::ServerName<'static>,
}

/// Paths of a PEM client certificate chain and its private key, presented only
/// when a TLS listener requests a client certificate (mTLS).
pub struct ClientIdentityFiles<'a> {
    pub certificate_file: &'a str,
    pub key_file: &'a str,
}

/// Read at most `limit` bytes from `path`; errors are fixed strings that never
/// include the path, OS error text or file contents.
fn read_bounded_file(
    path: &str,
    limit: usize,
    open_error: &'static str,
    read_error: &'static str,
    size_error: &'static str,
) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path).map_err(|_| open_error)?;
    let mut bytes = Vec::new();
    if file.take(limit as u64 + 1).read_to_end(&mut bytes).is_err() {
        bytes.fill(0);
        return Err(read_error.into());
    }
    if bytes.len() > limit {
        bytes.fill(0);
        return Err(size_error.into());
    }
    Ok(bytes)
}

fn read_client_certificates(path: &str) -> Result<Vec<CertificateDer<'static>>, String> {
    let mut bytes = read_bounded_file(
        path,
        MAX_CLIENT_CERTIFICATE_FILE_BYTES,
        "could not open healthcheck client certificate file",
        "could not read healthcheck client certificate file",
        "healthcheck client certificate file exceeds 1 MiB",
    )?;
    let mut chain = Vec::new();
    let mut error = None;
    for certificate in CertificateDer::pem_slice_iter(&bytes) {
        if chain.len() >= MAX_CLIENT_CERTIFICATES {
            error = Some("healthcheck client certificate file exceeds 16 certificates");
            break;
        }
        match certificate {
            Ok(certificate) => chain.push(certificate),
            Err(_) => {
                error = Some("invalid healthcheck client certificate");
                break;
            }
        }
    }
    // Best effort: a combined PEM file may contain a private key alongside the chain.
    bytes.fill(0);
    if let Some(message) = error {
        return Err(message.into());
    }
    if chain.is_empty() {
        return Err("healthcheck client certificate file contains no certificates".into());
    }
    Ok(chain)
}

fn read_client_key(path: &str) -> Result<PrivateKeyDer<'static>, String> {
    let mut bytes = read_bounded_file(
        path,
        MAX_CLIENT_KEY_FILE_BYTES,
        "could not open healthcheck client key file",
        "could not read healthcheck client key file",
        "healthcheck client key file exceeds 64 KiB",
    )?;
    let mut keys = PrivateKeyDer::pem_slice_iter(&bytes);
    let result = match (keys.next(), keys.next()) {
        (Some(Ok(key)), None) => Ok(key),
        (None, _) => Err("healthcheck client key file contains no private key"),
        (Some(Ok(_)), Some(_)) => {
            Err("healthcheck client key file contains more than one private key")
        }
        (Some(Err(_)), _) => Err("invalid healthcheck client private key"),
    };
    drop(keys);
    // Best effort: do not leave the PEM copy of the key in the freed buffer.
    bytes.fill(0);
    result.map_err(Into::into)
}

impl TlsSettings {
    pub fn from_ca_file(
        path: &str,
        name: Option<String>,
        address: SocketAddr,
        client_identity: Option<ClientIdentityFiles<'_>>,
    ) -> Result<Self, String> {
        let server_name = match name {
            Some(name) => rustls::pki_types::ServerName::try_from(name)
                .map_err(|_| "--healthcheck-server-name is not a valid DNS name or IP address")?,
            None => rustls::pki_types::ServerName::IpAddress(address.ip().into()),
        };
        let file = std::fs::File::open(path).map_err(|_| "could not open healthcheck CA file")?;
        let mut bytes = Vec::new();
        file.take(1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "could not read healthcheck CA file")?;
        if bytes.len() > 1024 * 1024 {
            return Err("healthcheck CA file exceeds 1 MiB".into());
        }
        let mut roots = rustls::RootCertStore::empty();
        for certificate in CertificateDer::pem_slice_iter(&bytes) {
            if roots.len() >= 128 {
                return Err("healthcheck CA file exceeds 128 certificates".into());
            }
            roots
                .add(certificate.map_err(|_| "invalid healthcheck CA certificate")?)
                .map_err(|_| "invalid healthcheck CA certificate")?;
        }
        if roots.is_empty() {
            return Err("healthcheck CA file contains no certificates".into());
        }
        let builder = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|_| "could not configure healthcheck TLS")?
        .with_root_certificates(roots);
        let config = match client_identity {
            None => builder.with_no_client_auth(),
            Some(identity) => {
                let chain = read_client_certificates(identity.certificate_file)?;
                let key = read_client_key(identity.key_file)?;
                builder
                    .with_client_auth_cert(chain, key)
                    .map_err(|error| match error {
                        rustls::Error::InconsistentKeys(_) => {
                            "healthcheck client certificate and key do not match"
                        }
                        _ => "unsupported healthcheck client certificate or key",
                    })?
            }
        };
        Ok(Self {
            config: Arc::new(config),
            server_name,
        })
    }
}

/// Plain TCP or Unix-domain probe socket. TLS is only supported over TCP.
enum PlainSocket {
    Tcp(TcpStream),
    #[cfg(unix)]
    Unix(UnixStream),
}

impl PlainSocket {
    fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            Self::Tcp(socket) => socket.set_read_timeout(timeout),
            #[cfg(unix)]
            Self::Unix(socket) => socket.set_read_timeout(timeout),
        }
    }

    fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            Self::Tcp(socket) => socket.set_write_timeout(timeout),
            #[cfg(unix)]
            Self::Unix(socket) => socket.set_write_timeout(timeout),
        }
    }

    fn read(&self, bytes: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Tcp(socket) => (&*socket).read(bytes),
            #[cfg(unix)]
            Self::Unix(socket) => (&*socket).read(bytes),
        }
    }

    fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        match self {
            Self::Tcp(socket) => (&*socket).write(bytes),
            #[cfg(unix)]
            Self::Unix(socket) => (&*socket).write(bytes),
        }
    }

    fn flush(&self) -> io::Result<()> {
        match self {
            Self::Tcp(socket) => (&*socket).flush(),
            #[cfg(unix)]
            Self::Unix(socket) => (&*socket).flush(),
        }
    }
}

// Enforce the remaining budget on every underlying syscall, including calls
// made inside rustls handshake/record loops rather than only application I/O.
struct DeadlineSocket {
    socket: PlainSocket,
    deadline: Instant,
}

impl Read for DeadlineSocket {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.socket
            .set_read_timeout(Some(remaining(self.deadline)?))?;
        self.socket.read(bytes)
    }
}
impl Write for DeadlineSocket {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.socket
            .set_write_timeout(Some(remaining(self.deadline)?))?;
        self.socket.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        remaining(self.deadline)?;
        self.socket.flush()
    }
}

enum ProbeStream {
    Plain(DeadlineSocket),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, DeadlineSocket>>),
}
impl Read for ProbeStream {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.read(bytes),
            Self::Tls(stream) => stream.read(bytes),
        }
    }
}
impl Write for ProbeStream {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.write(bytes),
            Self::Tls(stream) => stream.write(bytes),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(stream) => stream.flush(),
            Self::Tls(stream) => stream.flush(),
        }
    }
}

#[cfg(test)]
pub fn check(
    address: SocketAddr,
    username: Option<&[u8]>,
    password: Option<&[u8]>,
    require_aof: bool,
    tls: Option<TlsSettings>,
) -> io::Result<()> {
    check_with_timeout(
        address,
        username,
        password,
        require_aof,
        tls,
        Duration::from_secs(1),
    )
}

#[derive(Default)]
pub struct StatusChecks<'a> {
    pub require_aof: bool,
    pub require_replica: bool,
    pub aof_write_probe_directory: Option<&'a Path>,
    pub min_payload_headroom: Option<u64>,
}

pub fn check_with_status(
    address: SocketAddr,
    username: Option<&[u8]>,
    password: Option<&[u8]>,
    status: StatusChecks<'_>,
    tls: Option<TlsSettings>,
) -> io::Result<()> {
    validate_status(&status)?;
    probe(
        Target::Tcp(address),
        username,
        password,
        status,
        tls,
        Duration::from_secs(1),
    )
}

/// Probe a plaintext Unix-domain socket with the same PING/AUTH/headroom/journal
/// deadline as the TCP probe. TLS is not supported over a Unix socket.
#[cfg(unix)]
pub fn check_unix_with_status(
    path: &Path,
    username: Option<&[u8]>,
    password: Option<&[u8]>,
    status: StatusChecks<'_>,
) -> io::Result<()> {
    validate_status(&status)?;
    if path.as_os_str().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "health check requires a nonempty Unix socket path",
        ));
    }
    probe(
        Target::Unix(path.to_path_buf()),
        username,
        password,
        status,
        None,
        Duration::from_secs(1),
    )
}

fn validate_status(status: &StatusChecks<'_>) -> io::Result<()> {
    if status.aof_write_probe_directory.is_some() && !status.require_aof {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "AOF write probe requires the journal-status check",
        ));
    }
    Ok(())
}

enum Target {
    Tcp(SocketAddr),
    #[cfg(unix)]
    Unix(PathBuf),
}

fn remaining(deadline: Instant) -> io::Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|duration| !duration.is_zero())
        .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "health probe deadline exceeded"))
}

#[cfg(test)]
fn check_with_timeout(
    address: SocketAddr,
    username: Option<&[u8]>,
    password: Option<&[u8]>,
    require_aof: bool,
    tls: Option<TlsSettings>,
    timeout: Duration,
) -> io::Result<()> {
    let status = StatusChecks {
        require_aof,
        ..StatusChecks::default()
    };
    probe(
        Target::Tcp(address),
        username,
        password,
        status,
        tls,
        timeout,
    )
}

fn probe(
    target: Target,
    username: Option<&[u8]>,
    password: Option<&[u8]>,
    status: StatusChecks<'_>,
    tls: Option<TlsSettings>,
    timeout: Duration,
) -> io::Result<()> {
    let deadline = Instant::now() + timeout;
    let socket = match target {
        Target::Tcp(address) => {
            let socket = TcpStream::connect_timeout(&address, remaining(deadline)?)?;
            socket.set_nodelay(true)?;
            PlainSocket::Tcp(socket)
        }
        #[cfg(unix)]
        Target::Unix(path) => {
            if tls.is_some() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "health check TLS is not supported over a Unix socket",
                ));
            }
            let socket = UnixStream::connect(&path)?;
            socket.set_read_timeout(Some(remaining(deadline)?))?;
            socket.set_write_timeout(Some(remaining(deadline)?))?;
            PlainSocket::Unix(socket)
        }
    };
    let socket = DeadlineSocket { socket, deadline };
    let mut stream = match tls {
        None => ProbeStream::Plain(socket),
        Some(tls) => {
            let connection =
                rustls::ClientConnection::new(tls.config, tls.server_name).map_err(|_| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "could not initialize healthcheck TLS",
                    )
                })?;
            let mut stream = rustls::StreamOwned::new(connection, socket);
            stream.conn.complete_io(&mut stream.sock)?;
            ProbeStream::Tls(Box::new(stream))
        }
    };
    if let Some(password) = password {
        let mut request = Vec::new();
        if let Some(username) = username {
            rillcache::protocol::encode_request(&[b"AUTH", username, password], &mut request);
        } else {
            rillcache::protocol::encode_request(&[b"AUTH", password], &mut request);
        }
        exchange(&mut stream, &request, b"+OK\r\n", deadline)?;
    }
    exchange(&mut stream, b"*1\r\n$4\r\nPING\r\n", b"+PONG\r\n", deadline)?;
    if status.require_aof {
        check_persistence(&mut stream, deadline)?;
    }
    if status.require_replica {
        check_replica_readiness(&mut stream, deadline)?;
    }
    if let Some(minimum) = status.min_payload_headroom {
        let body = read_info(
            &mut stream,
            b"*2\r\n$4\r\nINFO\r\n$6\r\nmemory\r\n",
            deadline,
            invalid_payload_headroom,
        )?;
        validate_payload_headroom(&body, minimum)?;
    }
    if let Some(directory) = status.aof_write_probe_directory {
        check_aof_write_probe(directory)?;
    }
    Ok(())
}

fn check_aof_write_probe(directory: &Path) -> io::Result<()> {
    for _ in 0..8 {
        let id = NEXT_AOF_PROBE_ID.fetch_add(1, Ordering::Relaxed);
        let path = directory.join(format!(
            ".rillcache-aof-healthcheck-{}-{id}",
            std::process::id()
        ));
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(aof_probe_error(error)),
        };
        let mut cleanup = RemoveAofProbe(Some(path.clone()));
        let write_result = file.write_all(b"r").and_then(|()| file.sync_all());
        drop(file);
        let remove_result = fs::remove_file(&path);
        if let Err(error) = write_result {
            return Err(aof_probe_error(error));
        }
        remove_result.map_err(aof_probe_error)?;
        cleanup.0 = None;
        drop(cleanup);
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "AOF write probe could not reserve a temporary file",
    ))
}

fn aof_probe_error(error: io::Error) -> io::Error {
    io::Error::new(error.kind(), "AOF write probe failed")
}

struct RemoveAofProbe(Option<PathBuf>);

impl Drop for RemoveAofProbe {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = fs::remove_file(path);
        }
    }
}

fn send_request(stream: &mut ProbeStream, mut request: &[u8], deadline: Instant) -> io::Result<()> {
    while !request.is_empty() {
        remaining(deadline)?;
        match stream.write(request) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(size) => request = &request[size..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    stream.flush()?;
    remaining(deadline)?;
    Ok(())
}

fn read_exact(stream: &mut ProbeStream, reply: &mut [u8], deadline: Instant) -> io::Result<()> {
    let mut received = 0;
    while received < reply.len() {
        remaining(deadline)?;
        match stream.read(&mut reply[received..]) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(size) => received += size,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    remaining(deadline)?;
    Ok(())
}

fn exchange(
    stream: &mut ProbeStream,
    request: &[u8],
    expected: &[u8],
    deadline: Instant,
) -> io::Result<()> {
    send_request(stream, request, deadline)?;
    let mut reply = [0; 7];
    read_exact(stream, &mut reply[..expected.len()], deadline)?;
    if &reply[..expected.len()] != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unexpected health probe reply",
        ));
    }
    Ok(())
}

fn invalid_persistence() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid or unhealthy journal status",
    )
}

fn check_persistence(stream: &mut ProbeStream, deadline: Instant) -> io::Result<()> {
    let body = read_info(
        stream,
        b"*2\r\n$4\r\nINFO\r\n$11\r\npersistence\r\n",
        deadline,
        invalid_persistence,
    )?;
    validate_persistence(&body)
}

fn read_info(
    stream: &mut ProbeStream,
    request: &[u8],
    deadline: Instant,
    invalid: fn() -> io::Error,
) -> io::Result<Vec<u8>> {
    send_request(stream, request, deadline)?;
    // A bounded RESP2 bulk only: never allocate from an unchecked peer length.
    let mut header = Vec::new();
    while header.len() < 32 {
        let mut byte = [0];
        read_exact(stream, &mut byte, deadline)?;
        header.push(byte[0]);
        if header.ends_with(b"\r\n") {
            break;
        }
    }
    let length = header
        .strip_prefix(b"$")
        .and_then(|value| value.strip_suffix(b"\r\n"))
        .filter(|value| !value.is_empty() && value.iter().all(u8::is_ascii_digit))
        .and_then(|value| std::str::from_utf8(value).ok())
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|length| *length <= 16 * 1024)
        .ok_or_else(invalid)?;
    let mut body = vec![0; length + 2];
    read_exact(stream, &mut body, deadline)?;
    if !body.ends_with(b"\r\n") {
        return Err(invalid());
    }
    body.truncate(length);
    Ok(body)
}

fn invalid_replica_status() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid or unavailable replication status; the probe needs a read-only replica and a user allowed INFO replication",
    )
}

/// Require the bounded `INFO replication` reply to describe a connected,
/// read-only replica whose initial full synchronization has completed. Extra
/// unrelated fields are ignored; only the three readiness fields are required.
fn check_replica_readiness(stream: &mut ProbeStream, deadline: Instant) -> io::Result<()> {
    let body = match read_info(
        stream,
        b"*2\r\n$4\r\nINFO\r\n$11\r\nreplication\r\n",
        deadline,
        invalid_replica_status,
    ) {
        Ok(body) => body,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof
            ) =>
        {
            return Err(invalid_replica_status());
        }
        Err(error) => return Err(error),
    };
    validate_replica_readiness(&body)
}

fn validate_replica_readiness(body: &[u8]) -> io::Result<()> {
    let text = std::str::from_utf8(body).map_err(|_| invalid_replica_status())?;
    let mut role = None;
    let mut link = None;
    let mut sync = None;
    for line in text.split("\r\n") {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (name, value) = line.split_once(':').ok_or_else(invalid_replica_status)?;
        let field = match name {
            "role" => &mut role,
            "master_link_status" => &mut link,
            "master_sync_in_progress" => &mut sync,
            _ => continue,
        };
        if field.replace(value).is_some() {
            return Err(invalid_replica_status());
        }
    }
    match role {
        Some("slave") => {}
        Some(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "health probe target is not a read-only replica",
            ));
        }
        None => return Err(invalid_replica_status()),
    }
    match sync {
        Some("0") => {}
        Some(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "replica full synchronization is still in progress",
            ));
        }
        None => return Err(invalid_replica_status()),
    }
    match link {
        Some("up") => {}
        Some(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "replica link to the primary is not up",
            ));
        }
        None => return Err(invalid_replica_status()),
    }
    Ok(())
}

fn invalid_payload_headroom() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid logical payload headroom",
    )
}

fn validate_payload_headroom(body: &[u8], minimum: u64) -> io::Result<()> {
    let text = std::str::from_utf8(body).map_err(|_| invalid_payload_headroom())?;
    let mut headroom = None;
    let mut scope = None;
    for line in text.split("\r\n") {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (name, value) = line.split_once(':').ok_or_else(invalid_payload_headroom)?;
        let field = match name {
            "rillcache_payload_headroom_bytes" => &mut headroom,
            "rillcache_payload_scope" => &mut scope,
            _ => continue,
        };
        if field.replace(value).is_some() {
            return Err(invalid_payload_headroom());
        }
    }
    if scope != Some("key_and_value_bytes_not_RSS") {
        return Err(invalid_payload_headroom());
    }
    let value = headroom
        .filter(|value| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()))
        .and_then(|value| value.parse::<u64>().ok())
        .ok_or_else(invalid_payload_headroom)?;
    if value < minimum {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "logical payload headroom is below the configured minimum",
        ));
    }
    Ok(())
}

fn validate_persistence(body: &[u8]) -> io::Result<()> {
    let text = std::str::from_utf8(body).map_err(|_| invalid_persistence())?;
    let fields = [
        "loading",
        "aof_enabled",
        "aof_last_write_status",
        "aof_last_bgrewrite_status",
    ];
    let mut reported = [None; 4];
    for line in text.split("\r\n") {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (name, value) = line.split_once(':').ok_or_else(invalid_persistence)?;
        if let Some(index) = fields.iter().position(|field| *field == name)
            && reported[index].replace(value).is_some()
        {
            return Err(invalid_persistence());
        }
    }
    // Report only recognized states, never names or values from the peer.
    // A disabled Rillcache journal does not report last-write/rewrite status.
    let reason = match reported {
        [Some("0"), Some("1"), Some("ok"), Some("ok")] => return Ok(()),
        [
            Some("1"),
            Some("0" | "1"),
            None | Some("ok" | "err"),
            None | Some("ok" | "err"),
        ] => "journal is loading",
        [Some("0"), Some("0"), None, None] => "AOF is disabled",
        // Rillcache's disabled INFO section ends with a lone CR. Recognize
        // that shape only as an unhealthy state, never as healthy framing.
        [Some("0"), Some("0\r"), None, None] if text.ends_with("\r\naof_enabled:0\r") => {
            "AOF is disabled"
        }
        [Some("0"), Some("1"), Some("err"), Some("ok" | "err")] => "AOF last write failed",
        [Some("0"), Some("1"), Some("ok"), Some("err")] => "AOF last rewrite failed",
        _ => return Err(invalid_persistence()),
    };
    Err(io::Error::new(io::ErrorKind::InvalidData, reason))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn aof_write_probe_syncs_a_temporary_byte_and_removes_it() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "rillcache-aof-write-probe-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&directory).unwrap();

        check_aof_write_probe(&directory).unwrap();

        assert_eq!(fs::read_dir(&directory).unwrap().count(), 0);
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn aof_write_probe_fails_for_a_non_directory_without_modifying_it() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "rillcache-aof-write-probe-file-{}-{nonce}",
            std::process::id()
        ));
        fs::write(&directory, b"unchanged").unwrap();

        assert!(check_aof_write_probe(&directory).is_err());
        assert_eq!(fs::read(&directory).unwrap(), b"unchanged");
        fs::remove_file(directory).unwrap();
    }

    #[test]
    fn rejects_aof_write_probe_without_the_journal_status_check_before_connecting() {
        let directory = std::env::temp_dir();
        let error = check_with_status(
            "127.0.0.1:1".parse().unwrap(),
            None,
            None,
            StatusChecks {
                aof_write_probe_directory: Some(&directory),
                ..StatusChecks::default()
            },
            None,
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn validates_ping_and_fragmented_pong_but_rejects_bad_or_truncated_replies() {
        for reply in [
            b"+PONG\r\n".as_slice(),
            b"+PANG\r\n",
            b"-ERR no\r\n",
            b"+PON",
            b"",
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    let (mut stream, _) = listener.accept().unwrap();
                    stream
                        .set_read_timeout(Some(Duration::from_secs(3)))
                        .unwrap();
                    let mut request = [0; 14];
                    stream.read_exact(&mut request).unwrap();
                    assert_eq!(&request, b"*1\r\n$4\r\nPING\r\n");
                    for byte in reply {
                        let _ = stream.write_all(&[*byte]);
                    }
                });
                assert_eq!(
                    check(address, None, None, false, None).is_ok(),
                    reply == b"+PONG\r\n"
                );
            });
        }
    }

    #[test]
    fn authenticates_binary_password_before_ping_and_never_pings_after_rejection() {
        let password = b"probe\0\r\n\xff";
        for (accepted, username) in [
            (true, None),
            (false, None),
            (true, Some(b"probe-user".as_slice())),
            (false, Some(b"probe-user".as_slice())),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    let (mut stream, _) = listener.accept().unwrap();
                    stream
                        .set_read_timeout(Some(Duration::from_secs(3)))
                        .unwrap();
                    let mut expected = Vec::new();
                    if let Some(username) = username {
                        rillcache::protocol::encode_request(
                            &[b"AUTH", username, password],
                            &mut expected,
                        );
                    } else {
                        rillcache::protocol::encode_request(&[b"AUTH", password], &mut expected);
                    }
                    let mut request = vec![0; expected.len()];
                    stream.read_exact(&mut request).unwrap();
                    assert_eq!(request, expected);
                    if accepted {
                        for byte in b"+OK\r\n" {
                            stream.write_all(&[*byte]).unwrap();
                        }
                        let mut ping = [0; 14];
                        stream.read_exact(&mut ping).unwrap();
                        assert_eq!(&ping, b"*1\r\n$4\r\nPING\r\n");
                        stream.write_all(b"+PONG\r\n").unwrap();
                    } else {
                        stream
                            .write_all(b"-ERR credential-must-not-leak\r\n")
                            .unwrap();
                        let mut next = [0];
                        // The client closes without sending PING or reflecting the error.
                        match stream.read(&mut next) {
                            Ok(0) => {}
                            Err(error) if error.kind() == io::ErrorKind::ConnectionReset => {}
                            other => panic!("probe did not close after AUTH rejection: {other:?}"),
                        }
                    }
                });
                let result = check(address, username, Some(password), false, None);
                assert_eq!(result.is_ok(), accepted);
                if let Err(error) = result {
                    assert!(!error.to_string().contains("credential-must-not-leak"));
                }
            });
        }
    }

    const HEALTHY: &str = "# Persistence\r\nloading:0\r\naof_enabled:1\r\naof_last_write_status:ok\r\naof_last_bgrewrite_status:ok\r\n";

    #[test]
    fn payload_headroom_requires_one_numeric_field_and_the_logical_scope() {
        let valid = "# Memory\r\nrillcache_payload_headroom_bytes:32\r\nrillcache_payload_scope:key_and_value_bytes_not_RSS\r\n";
        assert!(validate_payload_headroom(valid.as_bytes(), 32).is_ok());
        assert_eq!(
            validate_payload_headroom(valid.as_bytes(), 33)
                .unwrap_err()
                .to_string(),
            "logical payload headroom is below the configured minimum"
        );
        for invalid in [
            valid.replace("32", "peer-controlled"),
            valid.replace("32", "18446744073709551616"),
            valid.replace("key_and_value_bytes_not_RSS", "RSS"),
            "rillcache_payload_headroom_bytes:32\r\n".into(),
            format!("{valid}rillcache_payload_headroom_bytes:32\r\n"),
            format!("{valid}rillcache_payload_scope:key_and_value_bytes_not_RSS\r\n"),
        ] {
            assert_eq!(
                validate_payload_headroom(invalid.as_bytes(), 0)
                    .unwrap_err()
                    .to_string(),
                "invalid logical payload headroom"
            );
        }
    }

    #[test]
    fn persistence_fields_fail_closed_on_missing_duplicate_or_reported_errors() {
        assert!(validate_persistence(HEALTHY.as_bytes()).is_ok());
        assert!(
            validate_persistence(format!("{HEALTHY}aof_rewrite_in_progress:1\r\n").as_bytes())
                .is_ok()
        );
        for (field, value) in [
            ("loading", "0"),
            ("aof_enabled", "1"),
            ("aof_last_write_status", "ok"),
            ("aof_last_bgrewrite_status", "ok"),
        ] {
            let line = format!("{field}:{value}\r\n");
            for body in [
                HEALTHY.replace(&line, ""),
                HEALTHY.replace(&line, &format!("{field}:err\r\n")),
                format!("{HEALTHY}{line}"),
            ] {
                assert!(
                    validate_persistence(body.as_bytes()).is_err(),
                    "field {field}"
                );
            }
        }
        for body in [
            b"".as_slice(),
            b"not-info",
            b"\xff",
            b"loading:0\naof_enabled:1\n",
        ] {
            assert!(validate_persistence(body).is_err());
        }
    }

    #[test]
    fn persistence_reports_recognized_states_without_echoing_values() {
        let disabled = "# Persistence\r\nloading:0\r\naof_enabled:0";
        let loading = HEALTHY.replace("loading:0", "loading:1");
        let write_failed = HEALTHY.replace("aof_last_write_status:ok", "aof_last_write_status:err");
        let rewrite_failed = HEALTHY.replace(
            "aof_last_bgrewrite_status:ok",
            "aof_last_bgrewrite_status:err",
        );
        let both_failed = write_failed.replace(
            "aof_last_bgrewrite_status:ok",
            "aof_last_bgrewrite_status:err",
        );
        let unknown = HEALTHY.replace(
            "aof_last_write_status:ok",
            "aof_last_write_status:private-value",
        );
        let duplicate = format!("{disabled}\r\naof_enabled:1\r\n");
        for (body, reason) in [
            (disabled, "AOF is disabled"),
            (
                "# Persistence\r\nloading:0\r\naof_enabled:0\r",
                "AOF is disabled",
            ),
            (&loading, "journal is loading"),
            (&write_failed, "AOF last write failed"),
            (&rewrite_failed, "AOF last rewrite failed"),
            (&both_failed, "AOF last write failed"),
            (&unknown, "invalid or unhealthy journal status"),
            (&duplicate, "invalid or unhealthy journal status"),
        ] {
            let error = validate_persistence(body.as_bytes()).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert_eq!(error.to_string(), reason);
        }
    }

    #[test]
    fn persistence_probe_bounds_and_validates_fragmented_bulk_replies() {
        let healthy = [
            format!("${}\r\n", HEALTHY.len()).as_bytes(),
            HEALTHY.as_bytes(),
            b"\r\n",
        ]
        .concat();
        for (accepted, reply) in [
            (true, healthy),
            (false, b"$-1\r\n".to_vec()),
            (false, b"$16385\r\n".to_vec()),
            (false, b"$999999999999999999999999999999999999\r\n".to_vec()),
            (false, b"$3\r\nab".to_vec()),
            (false, b"$3\r\nabcxx".to_vec()),
            (false, b"-NOPERM secret-server-text\r\n".to_vec()),
            (false, b"*0\r\n".to_vec()),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    let (mut stream, _) = listener.accept().unwrap();
                    stream
                        .set_read_timeout(Some(Duration::from_secs(3)))
                        .unwrap();
                    let mut ping = [0; 14];
                    stream.read_exact(&mut ping).unwrap();
                    assert_eq!(&ping, b"*1\r\n$4\r\nPING\r\n");
                    stream.write_all(b"+PONG\r\n").unwrap();
                    let expected = b"*2\r\n$4\r\nINFO\r\n$11\r\npersistence\r\n";
                    let mut request = vec![0; expected.len()];
                    stream.read_exact(&mut request).unwrap();
                    assert_eq!(request, expected);
                    for byte in &reply {
                        if stream.write_all(&[*byte]).is_err() {
                            break;
                        }
                    }
                });
                let result = check(address, None, None, true, None);
                assert_eq!(result.is_ok(), accepted);
                if let Err(error) = result {
                    assert!(!error.to_string().contains("secret-server-text"));
                }
            });
        }
    }

    #[test]
    fn persistence_read_uses_the_same_bounded_socket_deadline() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (release, wait) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut ping = [0; 14];
                stream.read_exact(&mut ping).unwrap();
                stream.write_all(b"+PONG\r\n").unwrap();
                let mut request = [0; 32];
                stream.read_exact(&mut request).unwrap();
                wait.recv_timeout(Duration::from_secs(5)).unwrap();
            });
            let started = Instant::now();
            let result =
                check_with_timeout(address, None, None, true, None, Duration::from_millis(100));
            assert!(result.is_err());
            assert!(started.elapsed() < Duration::from_secs(3));
            release.send(()).unwrap();
        });
    }

    fn tls_fixture(name: &str) -> String {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/tls")
            .join(name)
            .to_str()
            .unwrap()
            .to_owned()
    }

    fn identity_error(certificate_file: &str, key_file: &str) -> Option<String> {
        let address = "127.0.0.1:6380".parse().unwrap();
        TlsSettings::from_ca_file(
            &tls_fixture("ca.crt"),
            None,
            address,
            Some(ClientIdentityFiles {
                certificate_file,
                key_file,
            }),
        )
        .err()
    }

    #[test]
    fn client_identity_requires_a_bounded_matching_certificate_and_single_key() {
        let certificate = tls_fixture("client.crt");
        let key = tls_fixture("client.key");
        assert_eq!(identity_error(&certificate, &key), None);
        // A combined PEM file may be named for both options.
        let directory = std::env::temp_dir().join(format!(
            "rillcache-healthcheck-identity-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let combined = directory.join("combined.pem");
        let mut both = std::fs::read(&certificate).unwrap();
        both.extend_from_slice(&std::fs::read(&key).unwrap());
        std::fs::write(&combined, &both).unwrap();
        let combined = combined.to_str().unwrap().to_owned();
        assert_eq!(identity_error(&combined, &combined), None);

        let secret = "-----BEGIN PRIVATE KEY-----\nc2VjcmV0LWtleS1tYXRlcmlhbA==\n-----END PRIVATE KEY-----\n";
        let write = |name: &str, content: &[u8]| {
            let path = directory.join(name);
            std::fs::write(&path, content).unwrap();
            path.to_str().unwrap().to_owned()
        };
        let empty = write("empty", b"");
        let garbage = write("garbage", b"not pem material");
        let oversized_certificate = write("big.crt", &vec![b'x'; 1024 * 1024 + 1]);
        let oversized_key = write("big.key", &vec![b'x'; 64 * 1024 + 1]);
        let many = write("many.crt", &std::fs::read(&certificate).unwrap().repeat(17));
        let bad_cert_pem = write(
            "bad.crt",
            b"-----BEGIN CERTIFICATE-----\n!!!not-base64!!!\n-----END CERTIFICATE-----\n",
        );
        let bad_key_pem = write(
            "bad.key",
            b"-----BEGIN PRIVATE KEY-----\n!!!not-base64!!!\n-----END PRIVATE KEY-----\n",
        );
        let corrupt_key = write("corrupt.key", secret.as_bytes());
        let mut pair = std::fs::read(&key).unwrap();
        pair.extend_from_slice(&std::fs::read(tls_fixture("alternate.key")).unwrap());
        let two_keys = write("two.key", &pair);
        let missing = directory.join("missing").to_str().unwrap().to_owned();
        for (certificate_file, key_file, expected) in [
            (
                missing.as_str(),
                key.as_str(),
                "could not open healthcheck client certificate file",
            ),
            (
                certificate.as_str(),
                missing.as_str(),
                "could not open healthcheck client key file",
            ),
            (
                empty.as_str(),
                key.as_str(),
                "healthcheck client certificate file contains no certificates",
            ),
            (
                garbage.as_str(),
                key.as_str(),
                "healthcheck client certificate file contains no certificates",
            ),
            (
                bad_cert_pem.as_str(),
                key.as_str(),
                "invalid healthcheck client certificate",
            ),
            (
                oversized_certificate.as_str(),
                key.as_str(),
                "healthcheck client certificate file exceeds 1 MiB",
            ),
            (
                many.as_str(),
                key.as_str(),
                "healthcheck client certificate file exceeds 16 certificates",
            ),
            (
                certificate.as_str(),
                empty.as_str(),
                "healthcheck client key file contains no private key",
            ),
            (
                certificate.as_str(),
                certificate.as_str(),
                "healthcheck client key file contains no private key",
            ),
            (
                certificate.as_str(),
                bad_key_pem.as_str(),
                "invalid healthcheck client private key",
            ),
            (
                certificate.as_str(),
                oversized_key.as_str(),
                "healthcheck client key file exceeds 64 KiB",
            ),
            (
                certificate.as_str(),
                two_keys.as_str(),
                "healthcheck client key file contains more than one private key",
            ),
            (
                certificate.as_str(),
                corrupt_key.as_str(),
                "unsupported healthcheck client certificate or key",
            ),
            (
                certificate.as_str(),
                &tls_fixture("alternate.key"),
                "healthcheck client certificate and key do not match",
            ),
        ] {
            let error = identity_error(certificate_file, key_file)
                .unwrap_or_else(|| panic!("{certificate_file} / {key_file} must be rejected"));
            assert_eq!(error, expected, "{certificate_file} / {key_file}");
            assert!(!error.contains(&directory.to_str().unwrap()[1..]));
            assert!(!error.contains("c2VjcmV0") && !error.contains("BEGIN"));
        }
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn a_silent_tls_peer_cannot_extend_the_handshake_deadline() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let ca = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tls/ca.crt");
        let tls = TlsSettings::from_ca_file(ca.to_str().unwrap(), None, address, None).unwrap();
        let (release, wait) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                let (_stream, _) = listener.accept().unwrap();
                wait.recv_timeout(Duration::from_secs(5)).unwrap();
            });
            let started = Instant::now();
            assert!(
                check_with_timeout(
                    address,
                    None,
                    None,
                    false,
                    Some(tls),
                    Duration::from_millis(100)
                )
                .is_err()
            );
            assert!(started.elapsed() < Duration::from_secs(3));
            release.send(()).unwrap();
        });
    }

    #[test]
    fn a_silent_peer_cannot_keep_the_probe_alive() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (release, wait) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                let (_stream, _) = listener.accept().unwrap();
                wait.recv_timeout(Duration::from_secs(5)).unwrap();
            });
            let started = Instant::now();
            assert!(
                check_with_timeout(address, None, None, false, None, Duration::from_millis(100))
                    .is_err()
            );
            assert!(started.elapsed() < Duration::from_secs(3));
            release.send(()).unwrap();
        });
    }

    const REPLICA_UP: &str = "# Replication\r\nrole:slave\r\nmaster_host:127.0.0.1\r\nmaster_port:6379\r\nmaster_link_status:up\r\nmaster_sync_in_progress:0\r\nslave_read_only:1\r\nslave_repl_offset:7\r\n";

    #[test]
    fn replica_readiness_requires_slave_link_up_and_completed_sync() {
        assert!(validate_replica_readiness(REPLICA_UP.as_bytes()).is_ok());
        let invalid = "invalid or unavailable replication status; the probe needs a read-only replica and a user allowed INFO replication";
        assert_eq!(
            validate_replica_readiness(REPLICA_UP.replace("role:slave", "role:master").as_bytes())
                .unwrap_err()
                .to_string(),
            "health probe target is not a read-only replica"
        );
        assert_eq!(
            validate_replica_readiness(
                REPLICA_UP
                    .replace("master_link_status:up", "master_link_status:down")
                    .as_bytes()
            )
            .unwrap_err()
            .to_string(),
            "replica link to the primary is not up"
        );
        assert_eq!(
            validate_replica_readiness(
                REPLICA_UP
                    .replace("master_sync_in_progress:0", "master_sync_in_progress:1")
                    .as_bytes()
            )
            .unwrap_err()
            .to_string(),
            "replica full synchronization is still in progress"
        );
        for body in [
            REPLICA_UP.replace("role:slave\r\n", ""),
            REPLICA_UP.replace("master_link_status:up\r\n", ""),
            REPLICA_UP.replace("master_sync_in_progress:0\r\n", ""),
            format!("{REPLICA_UP}role:master\r\n"),
            format!("{REPLICA_UP}role:slave\r\n"),
            format!("{REPLICA_UP}master_link_status:up\r\n"),
            format!("{REPLICA_UP}master_sync_in_progress:0\r\n"),
            format!("{REPLICA_UP}malformed-line\r\n"),
            "# comment only\r\n".into(),
            String::new(),
        ] {
            let error = validate_replica_readiness(body.as_bytes()).unwrap_err();
            assert_eq!(error.to_string(), invalid, "{body:?}");
        }
        let non_utf8 = [0xff, 0xfe];
        assert_eq!(
            validate_replica_readiness(&non_utf8)
                .unwrap_err()
                .to_string(),
            invalid
        );
        let arbitrary =
            "role:slave-value-secret\r\nmaster_link_status:up\r\nmaster_sync_in_progress:0\r\n";
        let error = validate_replica_readiness(arbitrary.as_bytes()).unwrap_err();
        assert_eq!(
            error.to_string(),
            "health probe target is not a read-only replica"
        );
        assert!(!error.to_string().contains("slave-value-secret"));
    }

    #[test]
    fn replica_probe_queries_bounded_info_and_fails_closed_on_denial_or_stall() {
        let up = format!("${}\r\n{}\r\n", REPLICA_UP.len(), REPLICA_UP);
        let cases: [(&[u8], bool, &str, &str); 4] = [
            (up.as_bytes(), true, "", ""),
            (
                b"-NOPERM this user has no permissions to run 'info' secret-server-text\r\n",
                false,
                "invalid or unavailable replication status",
                "secret-server-text",
            ),
            (
                b"$5\r\nrole\r\n",
                false,
                "invalid or unavailable replication status",
                "",
            ),
            (
                b"$100000\r\n",
                false,
                "invalid or unavailable replication status",
                "",
            ),
        ];
        for (reply, accepted, needle, secret) in cases {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    let (mut stream, _) = listener.accept().unwrap();
                    stream
                        .set_read_timeout(Some(Duration::from_secs(3)))
                        .unwrap();
                    let mut ping = [0; 14];
                    stream.read_exact(&mut ping).unwrap();
                    stream.write_all(b"+PONG\r\n").unwrap();
                    let expected = b"*2\r\n$4\r\nINFO\r\n$11\r\nreplication\r\n";
                    let mut request = vec![0; expected.len()];
                    stream.read_exact(&mut request).unwrap();
                    assert_eq!(request, expected);
                    let _ = stream.write_all(reply);
                });
                let result = check_with_status(
                    address,
                    None,
                    None,
                    StatusChecks {
                        require_replica: true,
                        ..StatusChecks::default()
                    },
                    None,
                );
                assert_eq!(result.is_ok(), accepted, "{reply:?}");
                if let Err(error) = result {
                    assert!(error.to_string().contains(needle), "{error}");
                    if !secret.is_empty() {
                        assert!(!error.to_string().contains(secret));
                    }
                }
            });
        }

        // A peer that stalls after PONG cannot extend the shared one-second deadline.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (release, wait) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut ping = [0; 14];
                stream.read_exact(&mut ping).unwrap();
                stream.write_all(b"+PONG\r\n").unwrap();
                let mut request = [0; 36];
                let _ = stream.read_exact(&mut request);
                wait.recv_timeout(Duration::from_secs(5)).unwrap();
            });
            let started = Instant::now();
            let result = check_with_status(
                address,
                None,
                None,
                StatusChecks {
                    require_replica: true,
                    ..StatusChecks::default()
                },
                None,
            );
            assert!(
                matches!(
                    result.unwrap_err().kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ),
                "stalled replica status must hit the bounded deadline"
            );
            assert!(started.elapsed() < Duration::from_secs(3));
            release.send(()).unwrap();
        });
    }
}
