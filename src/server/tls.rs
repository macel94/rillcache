//! Native TLS 1.3 for RESP using the rustls-only dependency exception.
//!
//! There is no sidecar and no OpenSSL. Certificates and keys are loaded from
//! PEM files; clients speak ordinary RESP over the TLS stream. ALPN is left
//! empty because Redis clients do not use HTTP/2 or HTTP/3.

use crate::engine::{OcspRefreshOutcome, ServerServices};
use rustls::pki_types::pem::{Error as PemError, PemObject};
use rustls::pki_types::{CertificateDer, CertificateRevocationListDer, PrivateKeyDer};
use rustls::server::{ClientHello, ResolvesServerCert, WebPkiClientVerifier};
use rustls::sign::CertifiedKey;
use rustls::{RootCertStore, ServerConfig, ServerConnection, StreamOwned};
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::task::{Context as TaskContext, Poll};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

#[derive(Debug)]
struct StapledIdentity {
    key: Arc<CertifiedKey>,
    freshness: Option<super::ocsp::StapleWindow>,
}

impl StapledIdentity {
    fn load(
        mut key: CertifiedKey,
        path: Option<&Path>,
        provider: &rustls::crypto::CryptoProvider,
    ) -> io::Result<Self> {
        let freshness = if let Some(path) = path {
            let (bytes, window) = read_ocsp_response(path, &key.cert, provider)?;
            key.ocsp = Some(bytes);
            Some(window)
        } else {
            None
        };
        Ok(Self {
            key: Arc::new(key),
            freshness,
        })
    }

    fn resolve_at(&self, unix_seconds: impl FnOnce() -> Option<u64>) -> Option<Arc<CertifiedKey>> {
        if let Some(window) = self.freshness
            && !unix_seconds().is_some_and(|now| window.contains(now))
        {
            return None;
        }
        Some(Arc::clone(&self.key))
    }
}

#[derive(Debug)]
struct SniResolver {
    default: StapledIdentity,
    identities: HashMap<String, StapledIdentity>,
}

impl SniResolver {
    fn resolve_name(
        &self,
        name: Option<&str>,
        unix_seconds: impl FnOnce() -> Option<u64>,
    ) -> Option<Arc<CertifiedKey>> {
        let identity = match name {
            None => &self.default,
            Some(_) if self.identities.is_empty() => &self.default,
            Some(name) => self.identities.get(&name.to_ascii_lowercase())?,
        };
        identity.resolve_at(unix_seconds)
    }
}

impl ResolvesServerCert for SniResolver {
    fn resolve(&self, client_hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        // rustls 0.23 selects the certificate before checking resumption. An
        // expired identity therefore rejects new full and resumed handshakes.
        self.resolve_name(client_hello.server_name(), || unix_now().ok())
    }
}

/// How often the refresher re-checks the cached staple window.
const OCSP_REFRESH_TICK: Duration = Duration::from_secs(30);
/// Upper bound on a published staple cache file (same bound as the reader).
const MAX_STAPLE_BYTES: usize = 1024 * 1024;

/// Opt-in periodic OCSP refresh for the default server identity (issue #869).
///
/// Only the default identity is refreshed. SNI identities keep their
/// operator-provisioned staples because each one has its own certificate and
/// issuer, and a refresh loop that guessed which responder belongs to which
/// identity would be a second, unreviewed policy.
#[derive(Clone, Debug)]
pub(crate) struct OcspRefreshPlan {
    pub(crate) url: String,
    pub(crate) timeout: Duration,
    pub(crate) attempts: u32,
    pub(crate) refresh_margin: Duration,
}

struct OcspRefresher {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for OcspRefresher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

const MAX_TLS_FILE_BYTES: usize = 1024 * 1024;
const MAX_CLIENT_CERT_USERS: usize = 4096;
const MAX_RELOAD_TOKEN_BYTES: usize = 64;

pub(crate) type ClientCertUsers = BTreeMap<[u8; 32], Vec<u8>>;

struct TlsGeneration {
    config: Arc<ServerConfig>,
    client_cert_users: Option<ClientCertUsers>,
}

pub(crate) struct TlsSettings<'a> {
    pub(crate) cert_file: &'a Path,
    pub(crate) key_file: &'a Path,
    pub(crate) ocsp_file: Option<&'a Path>,
    pub(crate) client_ca_file: Option<&'a Path>,
    pub(crate) client_crl_file: Option<&'a Path>,
    pub(crate) sni_certificates: &'a [crate::server::TlsSniCertificate],
    pub(crate) reload_trigger: Option<&'a Path>,
    pub(crate) ocsp_refresh: Option<&'a OcspRefreshPlan>,
    pub(crate) client_cert_users: Option<&'a ClientCertUsers>,
    pub(crate) client_cert_users_file: Option<&'a Path>,
    pub(crate) services: Arc<crate::engine::ServerServices>,
    pub(crate) handshake_timeout: Duration,
    pub(crate) idle_timeout: Duration,
    /// Slow-reader write-stall deadline; `None` keeps the idle timeout.
    pub(crate) write_stall_timeout: Option<Duration>,
}

pub(crate) struct TlsAcceptor {
    generation: RwLock<Arc<TlsGeneration>>,
    cert_file: PathBuf,
    key_file: PathBuf,
    ocsp_file: Option<PathBuf>,
    client_ca_file: Option<PathBuf>,
    client_crl_file: Option<PathBuf>,
    sni_certificates: Vec<crate::server::TlsSniCertificate>,
    static_client_cert_users: Option<ClientCertUsers>,
    client_cert_users_file: Option<PathBuf>,
    services: Arc<crate::engine::ServerServices>,
    reload_trigger: Option<PathBuf>,
    reload_token: Mutex<Option<Vec<u8>>>,
    reload_error_logged: AtomicBool,
    handshake_timeout: Duration,
    idle_timeout: Duration,
    write_stall_timeout: Option<Duration>,
    ocsp_refresher: Option<OcspRefresher>,
}

/// One refresh pass: keep a current staple, or fetch, validate and publish one.
///
/// Publication is two atomic renames: the staple first, then the trigger token.
/// A crash between them republishes the same staple on the next pass, and the
/// server never observes a half-written file.
#[allow(clippy::too_many_arguments)]
fn refresh_staple(
    ocsp_file: &Path,
    trigger: &Path,
    endpoint: &super::ocsp::OcspFetchEndpoint,
    limits: super::ocsp::OcspFetchLimits,
    chain: &[CertificateDer<'static>],
    provider: &rustls::crypto::CryptoProvider,
    refresh_margin: Duration,
    token_counter: &mut u64,
) -> OcspRefreshOutcome {
    let now = match unix_now() {
        Ok(now) => now,
        Err(error) => return OcspRefreshOutcome::Failed(error.to_string()),
    };
    let margin = refresh_margin.as_secs();
    if let Ok(bytes) = read_bounded_tls_file(ocsp_file, "OCSP response")
        && let Ok(window) = super::ocsp::validate_staple(&bytes, now, chain, provider)
        && window.expires_at > now.saturating_add(margin)
    {
        return OcspRefreshOutcome::Current {
            expires_at: window.expires_at,
        };
    }
    let request = match super::ocsp::build_ocsp_request(chain, provider) {
        Ok(request) => request,
        Err(error) => return OcspRefreshOutcome::Failed(error),
    };
    let response = match super::ocsp::fetch_ocsp(endpoint, &request, limits) {
        Ok(response) => response,
        Err(error) => return OcspRefreshOutcome::Failed(error),
    };
    let window = match super::ocsp::validate_staple(&response, now, chain, provider) {
        Ok(window) => window,
        Err(error) => return OcspRefreshOutcome::Failed(error),
    };
    if let Err(error) = publish_atomically(ocsp_file, &response) {
        return OcspRefreshOutcome::Failed(format!("cannot publish the staple: {error}"));
    }
    *token_counter = token_counter.wrapping_add(1);
    let token = format!("ocsp-{now}-{token_counter}");
    if let Err(error) = publish_atomically(trigger, token.as_bytes()) {
        return OcspRefreshOutcome::Failed(format!("cannot publish the reload trigger: {error}"));
    }
    OcspRefreshOutcome::Refreshed {
        expires_at: window.expires_at,
    }
}

/// Write a bounded file next to its destination, sync it and rename it into place.
fn publish_atomically(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    if contents.is_empty() || contents.len() > MAX_STAPLE_BYTES {
        return Err(invalid(format!(
            "refusing to publish {} bytes to {}",
            contents.len(),
            path.display()
        )));
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| invalid(format!("{} has no file name", path.display())))?;
    let staged = parent.join(format!(
        ".{}.refresh-{}",
        name.to_string_lossy(),
        std::process::id()
    ));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&staged)?;
    {
        use std::io::Write;
        file.write_all(contents)?;
        file.sync_all()?;
    }
    drop(file);
    std::fs::rename(&staged, path)?;
    if let Ok(directory) = std::fs::File::open(parent) {
        let _ = directory.sync_all();
    }
    Ok(())
}

impl TlsAcceptor {
    pub(crate) fn from_files(settings: TlsSettings<'_>) -> io::Result<Self> {
        // Warm a cold or stale staple before the TLS generation is built: a
        // server that must serve a staple cannot start on bytes it would refuse
        // to publish, and failing here is the fail-closed alternative to starting
        // without a usable status.
        if let Some(plan) = settings.ocsp_refresh
            && let Some(ocsp_file) = settings.ocsp_file
            && let Some(trigger) = settings.reload_trigger
        {
            let chain = read_certs(settings.cert_file)?;
            if chain.is_empty() {
                return Err(invalid("TLS certificate file contains no certificates"));
            }
            let provider = rustls::crypto::ring::default_provider();
            let endpoint = super::ocsp::parse_ocsp_endpoint(&plan.url)
                .map_err(|error| invalid(format!("OCSP fetch endpoint: {error}")))?;
            let limits = super::ocsp::OcspFetchLimits {
                timeout: plan.timeout,
                attempts: plan.attempts,
            };
            let mut token_counter = 0u64;
            let outcome = refresh_staple(
                ocsp_file,
                trigger,
                &endpoint,
                limits,
                &chain,
                &provider,
                plan.refresh_margin,
                &mut token_counter,
            );
            settings.services.record_ocsp_refresh(&outcome);
            if let OcspRefreshOutcome::Failed(reason) = outcome {
                return Err(invalid(format!(
                    "OCSP fetching is configured but no usable staple could be published at                      startup: {reason}. Provide a fresh staple file, or restore responder                      reachability, or stop configuring --tls-ocsp-fetch"
                )));
            }
        }
        let config = Self::build_config(
            settings.cert_file,
            settings.key_file,
            settings.ocsp_file,
            settings.client_ca_file,
            settings.client_crl_file,
            settings.sni_certificates,
        )?;
        let reload_token = settings.reload_trigger.map(read_reload_token).transpose()?;
        let mut acceptor = Self {
            generation: RwLock::new(Arc::new(TlsGeneration {
                config,
                client_cert_users: settings.client_cert_users.cloned(),
            })),
            cert_file: settings.cert_file.to_owned(),
            key_file: settings.key_file.to_owned(),
            ocsp_file: settings.ocsp_file.map(Path::to_owned),
            client_ca_file: settings.client_ca_file.map(Path::to_owned),
            client_crl_file: settings.client_crl_file.map(Path::to_owned),
            sni_certificates: settings.sni_certificates.to_vec(),
            static_client_cert_users: settings.client_cert_users.cloned(),
            client_cert_users_file: settings.client_cert_users_file.map(Path::to_owned),
            services: settings.services,
            reload_trigger: settings.reload_trigger.map(Path::to_owned),
            reload_token: Mutex::new(reload_token),
            reload_error_logged: AtomicBool::new(false),
            handshake_timeout: settings.handshake_timeout,
            idle_timeout: settings.idle_timeout,
            write_stall_timeout: settings.write_stall_timeout,
            ocsp_refresher: None,
        };
        acceptor.start_ocsp_refresher(settings.ocsp_refresh)?;
        Ok(acceptor)
    }

    /// Start the opt-in OCSP refresh thread for the default identity.
    ///
    /// A refresh publishes only a response that the same validator accepts at
    /// load time, so a revoked, unknown, stale, malformed or unreachable answer
    /// leaves the previous generation in place. Once that generation's window
    /// passes, certificate selection refuses new handshakes: the deployment fails
    /// closed instead of serving an unrevoked-looking certificate.
    fn start_ocsp_refresher(&mut self, plan: Option<&OcspRefreshPlan>) -> io::Result<()> {
        let Some(plan) = plan.cloned() else {
            return Ok(());
        };
        let ocsp_file = self
            .ocsp_file
            .clone()
            .ok_or_else(|| invalid("OCSP fetching requires --tls-ocsp-file"))?;
        let trigger = self
            .reload_trigger
            .clone()
            .ok_or_else(|| invalid("OCSP fetching requires --tls-reload-trigger"))?;
        let endpoint = super::ocsp::parse_ocsp_endpoint(&plan.url)
            .map_err(|error| invalid(format!("OCSP fetch endpoint: {error}")))?;
        let cert_file = self.cert_file.clone();
        let services = Arc::clone(&self.services);
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let handle = std::thread::Builder::new()
            .name("ocsp-refresh".into())
            .spawn(move || {
                let chain = match read_certs(&cert_file) {
                    Ok(chain) if !chain.is_empty() => chain,
                    Ok(_) => {
                        eprintln!("OCSP refresh: certificate file contains no certificates");
                        return;
                    }
                    Err(error) => {
                        eprintln!("OCSP refresh: cannot read the certificate file: {error}");
                        return;
                    }
                };
                let provider = rustls::crypto::ring::default_provider();
                let limits = super::ocsp::OcspFetchLimits {
                    timeout: plan.timeout,
                    attempts: plan.attempts,
                };
                let mut token_counter = 0u64;
                loop {
                    if thread_stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let outcome = refresh_staple(
                        &ocsp_file,
                        &trigger,
                        &endpoint,
                        limits,
                        &chain,
                        &provider,
                        plan.refresh_margin,
                        &mut token_counter,
                    );
                    services.record_ocsp_refresh(&outcome);
                    match outcome {
                        OcspRefreshOutcome::Refreshed { .. } => {}
                        OcspRefreshOutcome::Current { .. } => {}
                        OcspRefreshOutcome::Failed(reason) => {
                            eprintln!("OCSP refresh failed: {reason}");
                        }
                    }
                    // Sleep in slices so shutdown does not wait a full tick.
                    for _ in 0..OCSP_REFRESH_TICK.as_secs().max(1) {
                        if thread_stop.load(Ordering::Relaxed) {
                            return;
                        }
                        std::thread::sleep(Duration::from_secs(1));
                    }
                }
            })
            .map_err(|error| invalid(format!("cannot start the OCSP refresh thread: {error}")))?;
        self.ocsp_refresher = Some(OcspRefresher {
            stop,
            handle: Some(handle),
        });
        Ok(())
    }

    fn build_config(
        cert_file: &Path,
        key_file: &Path,
        ocsp_file: Option<&Path>,
        client_ca_file: Option<&Path>,
        client_crl_file: Option<&Path>,
        sni_certificates: &[crate::server::TlsSniCertificate],
    ) -> io::Result<Arc<ServerConfig>> {
        let certs = read_certs(cert_file)?;
        if certs.is_empty() {
            return Err(invalid("TLS certificate file contains no certificates"));
        }
        let key = read_private_key(key_file)?;
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let default_key = CertifiedKey::from_der(certs, key, &provider)
            .map_err(|error| invalid(format!("TLS certificate/key: {error}")))?;
        let default_key = StapledIdentity::load(default_key, ocsp_file, &provider)?;
        let mut identities = HashMap::new();
        for identity in sni_certificates {
            let certs = read_certs(&identity.cert_file)?;
            if certs.is_empty() {
                return Err(invalid(format!(
                    "TLS certificate file for SNI name {} contains no certificates",
                    identity.server_name
                )));
            }
            let key = read_private_key(&identity.key_file)?;
            let certified_key = CertifiedKey::from_der(certs, key, &provider).map_err(|error| {
                invalid(format!(
                    "TLS certificate/key for SNI name {}: {error}",
                    identity.server_name
                ))
            })?;
            identities.insert(
                identity.server_name.to_ascii_lowercase(),
                StapledIdentity::load(certified_key, identity.ocsp_file.as_deref(), &provider)?,
            );
        }
        let builder = ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|error| invalid(format!("TLS protocol configuration: {error}")))?;
        let builder = match client_ca_file {
            None => builder.with_no_client_auth(),
            Some(path) => {
                let mut roots = RootCertStore::empty();
                for cert in read_certs(path)? {
                    roots
                        .add(cert)
                        .map_err(|error| invalid(format!("TLS client CA: {error}")))?;
                }
                if roots.is_empty() {
                    return Err(invalid("TLS client CA file contains no certificates"));
                }
                let verifier_builder = WebPkiClientVerifier::builder(Arc::new(roots));
                let verifier_builder = if let Some(path) = client_crl_file {
                    let crls = read_crls(path)?;
                    if crls.is_empty() {
                        return Err(invalid("TLS client CRL file contains no CRLs"));
                    }
                    verifier_builder
                        .with_crls(crls)
                        .enforce_revocation_expiration()
                } else {
                    verifier_builder
                };
                let verifier = verifier_builder
                    .build()
                    .map_err(|error| invalid(format!("TLS client verifier: {error}")))?;
                builder.with_client_cert_verifier(verifier)
            }
        };
        Ok(Arc::new(builder.with_cert_resolver(Arc::new(
            SniResolver {
                default: default_key,
                identities,
            },
        ))))
    }

    fn build_generation(&self) -> io::Result<TlsGeneration> {
        let client_cert_users = if let Some(path) = &self.client_cert_users_file {
            Some(read_client_cert_users_file(path)?)
        } else {
            self.static_client_cert_users.clone()
        };
        let client_cert_users = client_cert_users
            .map(|users| self.validate_client_cert_users(users))
            .transpose()?;
        let config = Self::build_config(
            &self.cert_file,
            &self.key_file,
            self.ocsp_file.as_deref(),
            self.client_ca_file.as_deref(),
            self.client_crl_file.as_deref(),
            &self.sni_certificates,
        )?;
        Ok(TlsGeneration {
            config,
            client_cert_users,
        })
    }

    fn validate_client_cert_users(&self, users: ClientCertUsers) -> io::Result<ClientCertUsers> {
        users
            .into_iter()
            .map(|(fingerprint, username)| {
                let canonical = self
                    .services
                    .validate_client_certificate_user(&username)
                    .map_err(|_| {
                        invalid("TLS client certificate mapping must reference enabled ACL users")
                    })?;
                Ok((fingerprint, canonical))
            })
            .collect()
    }

    fn refresh_if_requested(&self) {
        let Some(trigger) = &self.reload_trigger else {
            return;
        };
        let Ok(mut previous_token) = self.reload_token.lock() else {
            eprintln!("rillcache: TLS reload state is unavailable; retaining active generation");
            return;
        };
        let token = match read_reload_token(trigger) {
            Ok(token) => token,
            Err(error) => {
                if !self.reload_error_logged.swap(true, Ordering::AcqRel) {
                    eprintln!("rillcache: cannot read TLS reload trigger: {error}");
                }
                return;
            }
        };
        self.reload_error_logged.store(false, Ordering::Release);
        if previous_token.as_ref() == Some(&token) {
            return;
        }
        match self.build_generation() {
            Ok(generation) => match self.generation.write() {
                Ok(mut active) => {
                    *active = Arc::new(generation);
                    *previous_token = Some(token);
                    eprintln!("rillcache: TLS identity and client ACL mapping generation reloaded");
                }
                Err(_) => {
                    eprintln!(
                        "rillcache: TLS generation lock poisoned; retaining active generation"
                    )
                }
            },
            Err(error) => {
                *previous_token = Some(token);
                eprintln!(
                    "rillcache: TLS generation reload rejected; retaining active generation: {error}"
                );
            }
        }
    }

    /// Complete the TLS handshake before returning a stream to the RESP loop.
    pub(crate) fn accept(&self, socket: TcpStream) -> io::Result<(Connection, Option<Vec<u8>>)> {
        self.refresh_if_requested();
        let handshake_deadline = Instant::now()
            .checked_add(self.handshake_timeout)
            .ok_or_else(|| invalid("TLS handshake timeout is too large"))?;
        let mut sock = DeadlineSocket {
            stream: socket,
            baseline_read_timeout: Some(self.handshake_timeout),
            baseline_write_timeout: Some(self.handshake_timeout),
            handshake_deadline: Some(handshake_deadline),
            frame_deadline: None,
            plaintext_idle_timeout: None,
            plaintext_idle_deadline: None,
        };
        let generation = self
            .generation
            .read()
            .map_err(|_| io::Error::other("TLS generation lock poisoned"))?
            .clone();
        let mut conn = ServerConnection::new(Arc::clone(&generation.config))
            .map_err(|error| invalid(format!("TLS connection setup: {error}")))?;
        while conn.is_handshaking() {
            conn.complete_io(&mut sock)?;
        }
        // rustls can finish processing buffered handshake bytes without another
        // socket operation, so completion itself must still be inside budget.
        sock.ensure_handshake_time()?;
        let client_user = match &generation.client_cert_users {
            None => None,
            Some(users) => {
                let certificate = conn
                    .peer_certificates()
                    .and_then(|chain| chain.first())
                    .ok_or_else(|| invalid("TLS client certificate is required for ACL mapping"))?;
                let fingerprint = crate::engine::tls_certificate_fingerprint(certificate.as_ref());
                Some(users.get(&fingerprint).cloned().ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "TLS client certificate has no ACL user mapping",
                    )
                })?)
            }
        };
        sock.baseline_read_timeout = Some(self.idle_timeout);
        let write_stall_timeout = self
            .write_stall_timeout
            .map_or(self.idle_timeout, |stall| stall.min(self.idle_timeout));
        sock.baseline_write_timeout = Some(write_stall_timeout);
        sock.handshake_deadline = None;
        sock.plaintext_idle_timeout = Some(self.idle_timeout);
        sock.reset_plaintext_idle_deadline();
        sock.stream.set_read_timeout(Some(self.idle_timeout))?;
        sock.stream.set_write_timeout(Some(write_stall_timeout))?;
        Ok((
            Connection::Tls(Box::new(StreamOwned::new(conn, sock))),
            client_user,
        ))
    }
}

pub(crate) fn read_client_cert_users_file(path: &Path) -> io::Result<ClientCertUsers> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take((MAX_TLS_FILE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    parse_client_cert_users(&bytes)
}

fn parse_client_cert_users(bytes: &[u8]) -> io::Result<ClientCertUsers> {
    if bytes.len() > MAX_TLS_FILE_BYTES {
        return Err(invalid("TLS client certificate mapping file exceeds 1 MiB"));
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| invalid("TLS client certificate mapping file is not UTF-8"))?;
    let mut users = ClientCertUsers::new();
    for (line_index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (fingerprint, username) = parse_client_cert_user(line).map_err(|_| {
            invalid(format!(
                "invalid TLS client certificate mapping at line {}",
                line_index + 1
            ))
        })?;
        if users.contains_key(&fingerprint) {
            return Err(invalid(format!(
                "duplicate TLS client certificate fingerprint at line {}",
                line_index + 1
            )));
        }
        if users.len() == MAX_CLIENT_CERT_USERS {
            return Err(invalid(
                "TLS client certificate mapping exceeds 4096 entries",
            ));
        }
        users.insert(fingerprint, username);
    }
    Ok(users)
}

fn parse_client_cert_user(value: &str) -> io::Result<([u8; 32], Vec<u8>)> {
    let (fingerprint, username) = value
        .split_once('=')
        .ok_or_else(|| invalid("expected SHA256=ACL-USERNAME"))?;
    if fingerprint.len() != 64
        || username.is_empty()
        || username.len() > 128
        || !username
            .bytes()
            .all(|byte| (b'!'..=b'~').contains(&byte) && byte != b'|')
    {
        return Err(invalid("invalid TLS client certificate mapping"));
    }
    let mut digest = [0u8; 32];
    for (index, chunk) in fingerprint.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        let pair = std::str::from_utf8(chunk).map_err(|_| invalid("invalid fingerprint"))?;
        digest[index] = u8::from_str_radix(pair, 16)
            .map_err(|_| invalid("TLS client certificate fingerprint must be hexadecimal"))?;
    }
    Ok((digest, username.as_bytes().to_vec()))
}

/// Plain or TLS RESP transport. The default per-client worker path can use
/// either without changing session or protocol code.
pub(crate) enum Connection {
    Plain(TcpStream),
    /// Plaintext over a Unix domain socket. TLS over a Unix socket is excluded.
    #[cfg(unix)]
    Unix(UnixStream),
    Tls(Box<StreamOwned<ServerConnection, DeadlineSocket>>),
}

/// Async TLS record transport used by the Tokio-local owner path. Plaintext is
/// admitted to rustls in bounded chunks; ciphertext remains bounded to the
/// current TLS record while the socket applies backpressure asynchronously.
pub(crate) struct AsyncTlsStream {
    stream: tokio::net::TcpStream,
    conn: ServerConnection,
    encrypted_in: Vec<u8>,
    encrypted_out: Vec<u8>,
    encrypted_offset: usize,
    decrypted: Vec<u8>,
    decrypted_offset: usize,
    peer_closed: bool,
    close_notify_sent: bool,
}

/// Accept a whole reply quantum before handing it to rustls. A 16 KiB value
/// reply then becomes two maximum-size TLS records in one `write_tls` call and
/// one socket write instead of 8 KiB fragments with a scheduler yield between
/// each. Matched same-host A/B: 16 KiB/P1 1.64x, 16 KiB/P16 1.58x, 1 KiB/P16
/// 1.15x, and 1 KiB/P1 unchanged (one short reply is always a single fragment).
/// Evidence: docs/acceptance/tls-record-coalescing-2026-12-10.md.
const TLS_WRITE_QUANTUM: usize = 64 * 1024;
const TLS_READ_CHUNK: usize = 16 * 1024;

impl AsyncTlsStream {
    pub(crate) fn new(stream: tokio::net::TcpStream, conn: ServerConnection) -> Self {
        Self {
            stream,
            conn,
            encrypted_in: Vec::with_capacity(TLS_READ_CHUNK),
            // Grow on demand: a short reply does not reserve a full quantum.
            encrypted_out: Vec::with_capacity(16 * 1024 + 128),
            encrypted_offset: 0,
            decrypted: Vec::with_capacity(TLS_READ_CHUNK),
            decrypted_offset: 0,
            peer_closed: false,
            close_notify_sent: false,
        }
    }

    fn poll_send_pending(&mut self, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        loop {
            if self.encrypted_offset < self.encrypted_out.len() {
                let result = Pin::new(&mut self.stream)
                    .poll_write(cx, &self.encrypted_out[self.encrypted_offset..]);
                match result {
                    Poll::Pending => return Poll::Pending,
                    Poll::Ready(Err(error)) => return Poll::Ready(Err(error)),
                    Poll::Ready(Ok(0)) => return Poll::Ready(Err(io::ErrorKind::WriteZero.into())),
                    Poll::Ready(Ok(written)) => {
                        self.encrypted_offset += written;
                    }
                }
                continue;
            }

            self.encrypted_out.clear();
            self.encrypted_offset = 0;
            if !self.conn.wants_write() {
                return Poll::Ready(Ok(()));
            }
            match self.conn.write_tls(&mut self.encrypted_out) {
                Ok(0) => return Poll::Ready(Err(io::ErrorKind::WriteZero.into())),
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Poll::Pending,
                Err(error) => return Poll::Ready(Err(error)),
            }
        }
    }
}

impl AsyncRead for AsyncTlsStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        output: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.as_mut().get_mut();
        if output.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        loop {
            if this.decrypted_offset < this.decrypted.len() {
                let size = (this.decrypted.len() - this.decrypted_offset).min(output.remaining());
                output.put_slice(
                    &this.decrypted[this.decrypted_offset..this.decrypted_offset + size],
                );
                this.decrypted_offset += size;
                if this.decrypted_offset == this.decrypted.len() {
                    this.decrypted.clear();
                    this.decrypted_offset = 0;
                }
                return Poll::Ready(Ok(()));
            }
            let mut plaintext = [0u8; TLS_READ_CHUNK];
            match this.conn.reader().read(&mut plaintext) {
                Ok(size) => {
                    if size > 0 {
                        this.decrypted.extend_from_slice(&plaintext[..size]);
                        continue;
                    }
                    if this.peer_closed {
                        return Poll::Ready(Ok(()));
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => return Poll::Ready(Err(error)),
            }

            if !this.encrypted_in.is_empty() {
                let (read_result, consumed) = {
                    let mut cursor = io::Cursor::new(&this.encrypted_in);
                    let result = this.conn.read_tls(&mut cursor);
                    (result, cursor.position() as usize)
                };
                if consumed > 0 {
                    this.encrypted_in.drain(..consumed);
                }
                match read_result {
                    Ok(0) => this.peer_closed = true,
                    Ok(_) => {}
                    Err(error) => return Poll::Ready(Err(error)),
                }
                let io_state = match this.conn.process_new_packets() {
                    Ok(io_state) => io_state,
                    Err(error) => {
                        return Poll::Ready(Err(io::Error::new(io::ErrorKind::InvalidData, error)));
                    }
                };
                this.peer_closed |= io_state.peer_has_closed();
                continue;
            }
            if this.conn.wants_write() || this.encrypted_offset < this.encrypted_out.len() {
                match this.poll_send_pending(cx) {
                    Poll::Ready(Ok(())) => {}
                    Poll::Ready(Err(error)) => return Poll::Ready(Err(error)),
                    Poll::Pending => return Poll::Pending,
                }
            }
            if this.peer_closed {
                return Poll::Ready(Ok(()));
            }

            let mut encrypted = [0u8; TLS_READ_CHUNK];
            let mut wire = ReadBuf::new(&mut encrypted);
            match Pin::new(&mut this.stream).poll_read(cx, &mut wire) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(error)) => return Poll::Ready(Err(error)),
                Poll::Ready(Ok(())) if wire.filled().is_empty() => {
                    this.peer_closed = true;
                    return Poll::Ready(Ok(()));
                }
                Poll::Ready(Ok(())) => {
                    this.encrypted_in.extend_from_slice(wire.filled());
                }
            }
        }
    }
}

impl AsyncWrite for AsyncTlsStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.as_mut().get_mut();
        if bytes.is_empty() {
            return Poll::Ready(Ok(0));
        }
        match this.poll_send_pending(cx) {
            Poll::Ready(Ok(())) => {}
            Poll::Ready(Err(error)) => return Poll::Ready(Err(error)),
            Poll::Pending => return Poll::Pending,
        }
        let size = bytes.len().min(TLS_WRITE_QUANTUM);
        let written = match this.conn.writer().write(&bytes[..size]) {
            Ok(0) => return Poll::Ready(Err(io::ErrorKind::WriteZero.into())),
            Ok(written) => written,
            Err(error) => return Poll::Ready(Err(error)),
        };
        match this.poll_send_pending(cx) {
            Poll::Ready(Ok(())) | Poll::Pending => Poll::Ready(Ok(written)),
            Poll::Ready(Err(error)) => Poll::Ready(Err(error)),
        }
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        let this = self.as_mut().get_mut();
        match this.poll_send_pending(cx) {
            Poll::Ready(Ok(())) => Pin::new(&mut this.stream).poll_flush(cx),
            Poll::Ready(Err(error)) => Poll::Ready(Err(error)),
            Poll::Pending => Poll::Pending,
        }
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        let this = self.as_mut().get_mut();
        if !this.close_notify_sent {
            this.conn.send_close_notify();
            this.close_notify_sent = true;
        }
        match this.poll_send_pending(cx) {
            Poll::Ready(Ok(())) => Pin::new(&mut this.stream).poll_shutdown(cx),
            Poll::Ready(Err(error)) => Poll::Ready(Err(error)),
            Poll::Pending => Poll::Pending,
        }
    }
}

/// Recomputes socket timeouts before every TLS record read/write. rustls may
/// perform multiple underlying operations inside one call; absolute phase
/// deadlines therefore need to be enforced here, not only by the outer loop.
pub(crate) struct DeadlineSocket {
    stream: TcpStream,
    baseline_read_timeout: Option<Duration>,
    baseline_write_timeout: Option<Duration>,
    handshake_deadline: Option<Instant>,
    frame_deadline: Option<Instant>,
    plaintext_idle_timeout: Option<Duration>,
    plaintext_idle_deadline: Option<Instant>,
}

impl DeadlineSocket {
    fn ensure_handshake_time(&self) -> io::Result<()> {
        if self
            .handshake_deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(())
    }

    fn remaining_timeout(
        baseline: Option<Duration>,
        deadlines: impl Iterator<Item = Instant>,
    ) -> io::Result<Option<Duration>> {
        let remaining = deadlines
            .map(|deadline| deadline.saturating_duration_since(Instant::now()))
            .min();
        let timeout = match (baseline, remaining) {
            (Some(base), Some(remaining)) => Some(base.min(remaining)),
            (Some(base), None) => Some(base),
            (None, Some(remaining)) => Some(remaining),
            (None, None) => None,
        };
        if timeout.is_some_and(|timeout| timeout.is_zero()) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(timeout)
    }

    fn read_timeout(&self) -> io::Result<Option<Duration>> {
        Self::remaining_timeout(
            self.baseline_read_timeout,
            self.handshake_deadline
                .into_iter()
                .chain(self.frame_deadline)
                .chain(self.plaintext_idle_deadline),
        )
    }

    fn reset_plaintext_idle_deadline(&mut self) {
        self.plaintext_idle_deadline = self.plaintext_idle_timeout.map(|timeout| {
            let now = Instant::now();
            now.checked_add(timeout).unwrap_or(now)
        });
    }

    fn write_timeout(&self) -> io::Result<Option<Duration>> {
        Self::remaining_timeout(
            self.baseline_write_timeout,
            self.handshake_deadline.into_iter(),
        )
    }

    fn check_after_handshake_io<T>(&self, result: io::Result<T>) -> io::Result<T> {
        self.ensure_handshake_time()?;
        result
    }
}

impl Read for DeadlineSocket {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.ensure_handshake_time()?;
        let result = (|| {
            self.stream.set_read_timeout(self.read_timeout()?)?;
            self.stream.read(buffer)
        })();
        if result.as_ref().is_err_and(|error| {
            matches!(
                error.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
            )
        }) {
            // A polling session may retry a socket timeout, but no later read
            // can make progress once an absolute established deadline expires.
            let now = Instant::now();
            if self
                .plaintext_idle_deadline
                .into_iter()
                .chain(self.frame_deadline)
                .any(|deadline| now >= deadline)
            {
                return Err(io::Error::new(
                    io::ErrorKind::ConnectionAborted,
                    "TLS read deadline expired",
                ));
            }
        }
        self.check_after_handshake_io(result)
    }
}

impl Write for DeadlineSocket {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.ensure_handshake_time()?;
        self.stream.set_write_timeout(self.write_timeout()?)?;
        let result = self.stream.write(buffer);
        self.check_after_handshake_io(result)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

impl DeadlineSocket {
    fn shutdown(&self, how: Shutdown) -> io::Result<()> {
        self.stream.shutdown(how)
    }
}

pub(super) fn write_stream_counted(
    stream: &mut impl Write,
    bytes: &[u8],
    services: &ServerServices,
) -> io::Result<()> {
    let mut rest = bytes;
    while !rest.is_empty() {
        match stream.write(rest) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(size) => {
                services.record_net_output(size as u64);
                rest = &rest[size..];
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

impl Connection {
    pub(crate) fn into_async_parts(self) -> io::Result<(ServerConnection, TcpStream)> {
        match self {
            Self::Tls(stream) => {
                let StreamOwned { conn, sock } = *stream;
                let stream = sock.stream;
                stream.set_read_timeout(None)?;
                stream.set_write_timeout(None)?;
                stream.set_nonblocking(true)?;
                Ok((conn, stream))
            }
            Self::Plain(_) => Err(invalid(
                "cannot convert a plaintext connection to async TLS",
            )),
            #[cfg(unix)]
            Self::Unix(_) => Err(invalid(
                "cannot convert a plaintext connection to async TLS",
            )),
        }
    }

    pub(crate) fn plain(stream: TcpStream) -> Self {
        Self::Plain(stream)
    }

    #[cfg(unix)]
    pub(crate) fn unix(stream: UnixStream) -> Self {
        Self::Unix(stream)
    }

    pub(crate) fn set_read_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            Self::Plain(stream) => stream.set_read_timeout(timeout),
            #[cfg(unix)]
            Self::Unix(stream) => stream.set_read_timeout(timeout),
            Self::Tls(stream) => {
                stream.sock.baseline_read_timeout = timeout;
                stream.sock.stream.set_read_timeout(timeout)
            }
        }
    }

    pub(crate) fn set_frame_assembly_deadline(&mut self, deadline: Option<Instant>) {
        if let Self::Tls(stream) = self {
            stream.sock.frame_deadline = deadline;
        }
    }

    pub(crate) fn shutdown(&mut self, how: Shutdown) -> io::Result<()> {
        match self {
            Self::Plain(stream) => stream.shutdown(how),
            #[cfg(unix)]
            Self::Unix(stream) => stream.shutdown(how),
            Self::Tls(stream) => {
                stream.conn.send_close_notify();
                let _ = stream.conn.write_tls(&mut stream.sock);
                stream.sock.shutdown(how)
            }
        }
    }

    /// Write one reply with a bounded rustls send buffer. `StreamOwned::write`
    /// silently accepts plaintext faster than the socket drains it, so a TLS
    /// slow reader would otherwise buffer a whole reply in memory and outlive
    /// the write-stall deadline. This drains TLS output after every bounded
    /// chunk and treats a socket write timeout (SO_SNDTIMEO already waited the
    /// configured stall deadline) as no progress.
    pub(crate) fn write_all_bounded(
        &mut self,
        bytes: &[u8],
        services: &ServerServices,
    ) -> io::Result<()> {
        match self {
            Self::Plain(stream) => write_stream_counted(stream, bytes, services),
            #[cfg(unix)]
            Self::Unix(stream) => write_stream_counted(stream, bytes, services),
            Self::Tls(stream) => {
                let mut rest = bytes;
                while !rest.is_empty() {
                    let chunk = &rest[..rest.len().min(8 * 1024)];
                    let written = stream.conn.writer().write(chunk)?;
                    if written == 0 {
                        return Err(io::ErrorKind::WriteZero.into());
                    }
                    services.record_net_output(written as u64);
                    rest = &rest[written..];
                    while stream.conn.wants_write() {
                        match stream.conn.write_tls(&mut stream.sock) {
                            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                            Ok(_) => {}
                            Err(error)
                                if matches!(
                                    error.kind(),
                                    io::ErrorKind::WouldBlock
                                        | io::ErrorKind::TimedOut
                                        | io::ErrorKind::Interrupted
                                ) =>
                            {
                                return Err(io::Error::new(
                                    io::ErrorKind::TimedOut,
                                    "client write stall",
                                ));
                            }
                            Err(error) => return Err(error),
                        }
                    }
                }
                Ok(())
            }
        }
    }

    pub(crate) fn read_counted(
        &mut self,
        buffer: &mut [u8],
        services: &ServerServices,
    ) -> io::Result<usize> {
        let read = self.read(buffer)?;
        if read > 0 {
            services.record_net_input(read as u64);
        }
        Ok(read)
    }

    pub(crate) fn plain_mut(&mut self) -> Option<&mut TcpStream> {
        match self {
            Self::Plain(stream) => Some(stream),
            #[cfg(unix)]
            Self::Unix(_) => None,
            Self::Tls(_) => None,
        }
    }
}

impl Read for Connection {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.read(buffer),
            #[cfg(unix)]
            Self::Unix(stream) => stream.read(buffer),
            Self::Tls(stream) => {
                let result = stream.read(buffer);
                if result.as_ref().is_ok_and(|&size| size > 0) {
                    stream.sock.reset_plaintext_idle_deadline();
                }
                result
            }
        }
    }
}

impl Write for Connection {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.write(buffer),
            #[cfg(unix)]
            Self::Unix(stream) => stream.write(buffer),
            Self::Tls(stream) => stream.write(buffer),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(stream) => stream.flush(),
            #[cfg(unix)]
            Self::Unix(stream) => stream.flush(),
            Self::Tls(stream) => stream.flush(),
        }
    }
}

fn read_bounded_tls_file(path: &Path, description: &str) -> io::Result<Vec<u8>> {
    let file = File::open(path).map_err(|error| {
        invalid(format!(
            "cannot read TLS {description} {}: {error}",
            path.display()
        ))
    })?;
    let mut bytes = Vec::new();
    file.take((MAX_TLS_FILE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_TLS_FILE_BYTES {
        return Err(invalid(format!(
            "TLS {description} {} exceeds the {MAX_TLS_FILE_BYTES}-byte limit",
            path.display()
        )));
    }
    Ok(bytes)
}

fn unix_now() -> io::Result<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .map_err(|error| invalid(format!("system clock before the Unix epoch: {error}")))
}

fn read_ocsp_response(
    path: &Path,
    chain: &[CertificateDer<'_>],
    provider: &rustls::crypto::CryptoProvider,
) -> io::Result<(Vec<u8>, super::ocsp::StapleWindow)> {
    let bytes = read_bounded_tls_file(path, "OCSP response")?;
    if !valid_der_sequence(&bytes) {
        return Err(invalid(format!(
            "TLS OCSP response {} is not one bounded DER sequence",
            path.display()
        )));
    }
    let freshness =
        super::ocsp::validate_staple(&bytes, unix_now()?, chain, provider).map_err(|reason| {
            invalid(format!(
                "TLS OCSP response {} is not usable: {reason}",
                path.display()
            ))
        })?;
    Ok((bytes, freshness))
}

// Validate complete DER TLV framing before the semantic OCSP checks in
// `crate::server::ocsp`. rustls treats the staple as opaque bytes, so the
// status, freshness and certificate-identity checks live in that module.
fn valid_der_sequence(bytes: &[u8]) -> bool {
    if bytes.first() != Some(&0x30) {
        return false;
    }
    der_value_end(bytes, 0, 0) == Some(bytes.len())
}

fn der_value_end(bytes: &[u8], start: usize, depth: usize) -> Option<usize> {
    if depth > 64 {
        return None;
    }
    let tag = *bytes.get(start)?;
    if tag & 0x1f == 0x1f || tag == 0 {
        return None; // High-tag-number form and EOC are not used in OCSPResponse DER.
    }
    let first_len = *bytes.get(start.checked_add(1)?)?;
    let (header_len, content_len) = if first_len < 0x80 {
        (2usize, first_len as usize)
    } else {
        let octets = (first_len & 0x7f) as usize;
        if octets == 0 || octets > std::mem::size_of::<usize>() {
            return None; // DER forbids indefinite lengths.
        }
        let length_start = start.checked_add(2)?;
        let length_end = length_start.checked_add(octets)?;
        let encoded = bytes.get(length_start..length_end)?;
        if encoded.first() == Some(&0) {
            return None;
        }
        let mut length = 0usize;
        for byte in encoded {
            length = length.checked_mul(256)?.checked_add(*byte as usize)?;
        }
        if length < 128 {
            return None; // DER requires short-form for lengths below 128.
        }
        (2 + octets, length)
    };
    let content_start = start.checked_add(header_len)?;
    let end = content_start.checked_add(content_len)?;
    if end > bytes.len() {
        return None;
    }
    if tag & 0x20 != 0 {
        let mut child = content_start;
        while child < end {
            child = der_value_end(&bytes[..end], child, depth + 1)?;
        }
        if child != end {
            return None;
        }
    }
    Some(end)
}

fn read_certs(path: &Path) -> io::Result<Vec<CertificateDer<'static>>> {
    let bytes = read_bounded_tls_file(path, "certificate")?;
    CertificateDer::pem_slice_iter(&bytes)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| {
            invalid(format!(
                "cannot parse TLS certificate file {}: {error}",
                path.display()
            ))
        })
}

fn read_crls(path: &Path) -> io::Result<Vec<CertificateRevocationListDer<'static>>> {
    let file = File::open(path).map_err(|error| {
        invalid(format!(
            "cannot read TLS client CRL {}: {error}",
            path.display()
        ))
    })?;
    let length = file.metadata()?.len();
    if length == 0 || length > MAX_TLS_FILE_BYTES as u64 {
        return Err(invalid("TLS client CRL file must be 1..=1048576 bytes"));
    }
    let mut bytes = Vec::with_capacity(length as usize);
    file.take(MAX_TLS_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != length || bytes.len() > MAX_TLS_FILE_BYTES {
        return Err(invalid(
            "TLS client CRL file changed or exceeds 1048576 bytes",
        ));
    }
    Ok(vec![CertificateRevocationListDer::from(bytes)])
}

fn read_private_key(path: &Path) -> io::Result<PrivateKeyDer<'static>> {
    let bytes = read_bounded_tls_file(path, "key")?;
    PrivateKeyDer::from_pem_slice(&bytes).map_err(|error| match error {
        PemError::NoItemsFound => invalid(format!(
            "TLS key file {} contains no private key",
            path.display()
        )),
        other => invalid(format!(
            "cannot parse TLS key file {}: {other}",
            path.display()
        )),
    })
}

fn read_reload_token(path: &Path) -> io::Result<Vec<u8>> {
    let file = File::open(path).map_err(|error| {
        invalid(format!(
            "cannot read TLS reload trigger {}: {error}",
            path.display()
        ))
    })?;
    let mut token = Vec::new();
    file.take((MAX_RELOAD_TOKEN_BYTES + 1) as u64)
        .read_to_end(&mut token)?;
    if token.is_empty()
        || token.len() > MAX_RELOAD_TOKEN_BYTES
        || !token.iter().all(|byte| (b'!'..=b'~').contains(byte))
    {
        return Err(invalid(format!(
            "TLS reload trigger {} must contain 1..={MAX_RELOAD_TOKEN_BYTES} visible ASCII bytes",
            path.display()
        )));
    }
    Ok(token)
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn selected_staple_is_rechecked_for_each_handshake() {
        fn identity(freshness: Option<super::super::ocsp::StapleWindow>) -> StapledIdentity {
            let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tls");
            let key = CertifiedKey::from_der(
                read_certs(&dir.join("server.crt")).unwrap(),
                read_private_key(&dir.join("server.key")).unwrap(),
                &rustls::crypto::ring::default_provider(),
            )
            .unwrap();
            StapledIdentity {
                key: Arc::new(key),
                freshness,
            }
        }
        let resolver = SniResolver {
            default: identity(Some(super::super::ocsp::StapleWindow {
                usable_from: 5,
                expires_at: 20,
            })),
            identities: HashMap::from([
                (
                    "fresh.test".into(),
                    identity(Some(super::super::ocsp::StapleWindow {
                        usable_from: 10,
                        expires_at: 30,
                    })),
                ),
                ("optional.test".into(), identity(None)),
            ]),
        };
        assert!(resolver.resolve_name(None, || Some(19)).is_some());
        assert!(resolver.resolve_name(None, || Some(20)).is_none());
        assert!(resolver.resolve_name(None, || Some(4)).is_none());
        assert!(resolver.resolve_name(None, || None).is_none());
        assert!(
            resolver
                .resolve_name(Some("FRESH.test"), || Some(20))
                .is_some()
        );
        assert!(
            resolver
                .resolve_name(Some("fresh.test"), || Some(30))
                .is_none()
        );
        assert!(
            resolver
                .resolve_name(Some("unknown.test"), || Some(19))
                .is_none()
        );
        assert!(
            resolver
                .resolve_name(Some("optional.test"), || panic!("no clock needed"))
                .is_some()
        );
    }

    #[test]
    fn reload_tokens_are_bounded_nonempty_visible_ascii() {
        let path = std::env::temp_dir().join(format!(
            "rillcache-tls-token-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::write(&path, b"generation-1").unwrap();
        assert_eq!(read_reload_token(&path).unwrap(), b"generation-1");
        std::fs::write(&path, b"\n").unwrap();
        assert!(read_reload_token(&path).is_err());
        std::fs::write(&path, vec![b'x'; MAX_RELOAD_TOKEN_BYTES + 1]).unwrap();
        assert!(read_reload_token(&path).is_err());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn client_certificate_mapping_file_parses_comments_and_case_insensitive_hex() {
        let parsed = parse_client_cert_users(
            b" # operators may comment\n\nC25150AC1267BF09E754F1C1CCBD783C6A49AAAAB4C66FE1F0B2E2178BDD8E0C=reader\n",
        )
        .unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed.values().next().unwrap(), b"reader");
        assert!(parse_client_cert_users(b"").unwrap().is_empty());
    }

    #[test]
    fn client_certificate_mapping_file_rejects_malformed_duplicate_and_unbounded_records() {
        assert!(parse_client_cert_users(b"not-a-mapping\n").is_err());
        assert!(
            parse_client_cert_users(
                b"0000000000000000000000000000000000000000000000000000000000000000=\n"
            )
            .is_err()
        );
        assert!(parse_client_cert_users(b"0000000000000000000000000000000000000000000000000000000000000000=one\n0000000000000000000000000000000000000000000000000000000000000000=two\n").is_err());
        assert!(parse_client_cert_users(&[0xff]).is_err());
        assert!(parse_client_cert_users(&vec![b'x'; MAX_TLS_FILE_BYTES + 1]).is_err());

        let mut too_many = String::new();
        for index in 0..=MAX_CLIENT_CERT_USERS {
            too_many.push_str(&format!("{index:064x}=reader\n"));
        }
        assert!(parse_client_cert_users(too_many.as_bytes()).is_err());
    }

    #[test]
    fn plaintext_idle_deadline_is_absolute_and_refreshable_on_progress() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (stream, _) = listener.accept().unwrap();
        let mut socket = DeadlineSocket {
            stream,
            baseline_read_timeout: Some(Duration::from_secs(2)),
            baseline_write_timeout: Some(Duration::from_secs(2)),
            handshake_deadline: None,
            frame_deadline: None,
            plaintext_idle_timeout: Some(Duration::from_millis(500)),
            plaintext_idle_deadline: None,
        };
        socket.reset_plaintext_idle_deadline();
        let first = socket.plaintext_idle_deadline.unwrap();
        thread::sleep(Duration::from_millis(20));
        socket.reset_plaintext_idle_deadline();
        let refreshed = socket.plaintext_idle_deadline.unwrap();
        assert!(refreshed > first);

        socket.plaintext_idle_deadline = Some(Instant::now() + Duration::from_millis(30));
        let before = socket.read_timeout().unwrap().unwrap();
        thread::sleep(Duration::from_millis(40));
        assert_eq!(
            socket.read_timeout().unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        assert!(before <= Duration::from_millis(30));
        assert_eq!(
            socket.read(&mut [0]).unwrap_err().kind(),
            io::ErrorKind::ConnectionAborted,
            "expired idle deadline must not look like a retryable polling timeout"
        );
        socket.reset_plaintext_idle_deadline();
        socket.stream.set_nonblocking(true).unwrap();
        assert_eq!(
            socket.read(&mut [0]).unwrap_err().kind(),
            io::ErrorKind::WouldBlock,
            "a live polling session can retry when a read would block"
        );
        socket.frame_deadline = Some(Instant::now());
        assert_eq!(
            socket.read(&mut [0]).unwrap_err().kind(),
            io::ErrorKind::ConnectionAborted,
            "frame deadline is also terminal"
        );
        drop(peer);
    }

    #[test]
    fn handshake_deadline_shrinks_read_and_write_budgets() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (stream, _) = listener.accept().unwrap();
        let deadline = Instant::now() + Duration::from_millis(300);
        let socket = DeadlineSocket {
            stream,
            baseline_read_timeout: Some(Duration::from_secs(2)),
            baseline_write_timeout: Some(Duration::from_secs(2)),
            handshake_deadline: Some(deadline),
            frame_deadline: None,
            plaintext_idle_timeout: None,
            plaintext_idle_deadline: None,
        };

        let first_read = socket.read_timeout().unwrap().unwrap();
        let first_write = socket.write_timeout().unwrap().unwrap();
        thread::sleep(Duration::from_millis(20));
        let later_read = socket.read_timeout().unwrap().unwrap();
        let later_write = socket.write_timeout().unwrap().unwrap();
        assert!(later_read < first_read, "read budget did not shrink");
        assert!(later_write < first_write, "write budget did not shrink");
        drop(peer);
    }
}

#[cfg(test)]
mod ocsp_refresh_tests {
    use super::*;

    /// A failed pass must never replace the published staple or the reload token.
    #[test]
    fn failed_refresh_keeps_the_published_staple_and_token() {
        let work = std::env::temp_dir().join(format!(
            "rillcache-ocsp-refresh-unit-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&work).expect("work dir");
        let staple = work.join("staple.der");
        let trigger = work.join("token");
        std::fs::write(&staple, b"validated-bytes").expect("staple");
        std::fs::write(&trigger, b"seed").expect("token");

        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tls");
        let mut pem = std::fs::read(fixtures.join("server.crt")).expect("leaf");
        pem.extend_from_slice(&std::fs::read(fixtures.join("ca.crt")).expect("issuer"));
        let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(&pem)
            .collect::<Result<Vec<_>, _>>()
            .expect("chain");
        let provider = rustls::crypto::ring::default_provider();
        // A closed port makes every attempt fail before any publication.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        drop(listener);
        let endpoint =
            super::super::ocsp::parse_ocsp_endpoint(&format!("http://{addr}/ocsp")).expect("url");
        let mut token_counter = 0;
        let outcome = refresh_staple(
            &staple,
            &trigger,
            &endpoint,
            super::super::ocsp::OcspFetchLimits {
                timeout: Duration::from_millis(100),
                attempts: 1,
            },
            &chain,
            &provider,
            Duration::from_secs(300),
            &mut token_counter,
        );
        assert!(matches!(outcome, OcspRefreshOutcome::Failed(_)));
        assert_eq!(std::fs::read(&staple).expect("staple"), b"validated-bytes");
        assert_eq!(std::fs::read(&trigger).expect("token"), b"seed");
        assert_eq!(token_counter, 0);
        let _ = std::fs::remove_dir_all(&work);
    }
}
