#![forbid(unsafe_code)]

//! End-to-end OCSP fetching (readiness S5 follow-up, issue #869).
//!
//! The real server, the real reload trigger and the real staple validator run
//! against responses produced by pinned OpenSSL, served by a local HTTP
//! responder. A good response must be published and stapled to a TLS client in
//! every worker mode; a revoked, unknown, malformed or unreachable answer must
//! refuse startup instead of degrading to an unstapled handshake.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use rillcache::{Config, Server, ServerHandle};
use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    ClientConfig, ClientConnection, DigitallySignedStruct, Error, RootCertStore, SignatureScheme,
    StreamOwned,
};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/tls")
        .join(name)
}

struct Staples {
    good: Vec<u8>,
    revoked: Vec<u8>,
    unknown: Vec<u8>,
}

/// Produce real OCSP responses for the fixture leaf with pinned OpenSSL.
///
/// Returns `None` when OpenSSL is unavailable so the suite reports a skip rather
/// than pretending the interop path ran. Responses stay in memory: no fixture is
/// rewritten and no network responder is required.
fn staples() -> Option<&'static Staples> {
    static STAPLES: OnceLock<Option<Staples>> = OnceLock::new();
    STAPLES
        .get_or_init(|| {
            let serial = Command::new("openssl")
                .args(["x509", "-in"])
                .arg(fixture("server.crt"))
                .args(["-noout", "-serial"])
                .output()
                .ok()?;
            if !serial.status.success() {
                return None;
            }
            let serial = String::from_utf8_lossy(&serial.stdout)
                .trim()
                .trim_start_matches("serial=")
                .to_string();
            let work = std::env::temp_dir()
                .join(format!("rillcache-ocsp-fixtures-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&work);
            std::fs::create_dir_all(&work).ok()?;
            let valid = work.join("valid.txt");
            let revoked = work.join("revoked.txt");
            let other = work.join("other.txt");
            std::fs::write(
                &valid,
                format!("V\t260101000000Z\t\t{serial}\tunknown\t/CN=localhost\n"),
            )
            .ok()?;
            std::fs::write(
                &revoked,
                format!("R\t260101000000Z\t261201000000Z\t{serial}\tunknown\t/CN=localhost\n"),
            )
            .ok()?;
            std::fs::write(&other, "V\t260101000000Z\t\t1234\tunknown\t/CN=other\n").ok()?;
            let generate = |index: &Path, out: &Path| -> Option<Vec<u8>> {
                let status = Command::new("openssl")
                    .arg("ocsp")
                    .arg("-index")
                    .arg(index)
                    .arg("-CA")
                    .arg(fixture("ca.crt"))
                    .arg("-rsigner")
                    .arg(fixture("ca.crt"))
                    .arg("-rkey")
                    .arg(fixture("ca.key"))
                    .arg("-issuer")
                    .arg(fixture("ca.crt"))
                    // Match the request profile: SHA-256 CertID and no nonce.
                    // OpenSSL otherwise defaults to SHA-1 and adds a response
                    // nonce, which this server's validator deliberately refuses.
                    .arg("-sha256")
                    .arg("-cert")
                    .arg(fixture("server.crt"))
                    .arg("-respout")
                    .arg(out)
                    .args(["-ndays", "1", "-nmin", "120", "-no_nonce"])
                    .output()
                    .ok()?;
                if !status.status.success() {
                    return None;
                }
                std::fs::read(out).ok()
            };
            let staples = Staples {
                good: generate(&valid, &work.join("good.der"))?,
                revoked: generate(&revoked, &work.join("revoked.der"))?,
                unknown: generate(&other, &work.join("unknown.der"))?,
            };
            let _ = std::fs::remove_dir_all(&work);
            Some(staples)
        })
        .as_ref()
}

/// Local responder that serves one fixed DER body to every request.
struct Responder {
    addr: SocketAddr,
    stop: Arc<Mutex<bool>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Responder {
    fn start(body: Vec<u8>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind responder");
        listener
            .set_nonblocking(true)
            .expect("nonblocking responder");
        let addr = listener.local_addr().expect("responder addr");
        let body = Arc::new(Mutex::new(body));
        let stop = Arc::new(Mutex::new(false));
        let thread_body = Arc::clone(&body);
        let thread_stop = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            while !*thread_stop.lock().expect("stop flag") {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                        let mut content_length = 0usize;
                        loop {
                            let mut line = String::new();
                            if reader.read_line(&mut line).is_err() || line == "\r\n" {
                                break;
                            }
                            if let Some(value) =
                                line.to_ascii_lowercase().strip_prefix("content-length:")
                            {
                                content_length = value.trim().parse().unwrap_or(0);
                            }
                        }
                        let mut request = vec![0u8; content_length];
                        let _ = reader.read_exact(&mut request);
                        let body = thread_body.lock().expect("body").clone();
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/ocsp-response\r\n\
                             Content-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(head.as_bytes());
                        let _ = stream.write_all(&body);
                        let _ = stream.flush();
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            addr,
            stop,
            handle: Some(handle),
        }
    }

    fn url(&self) -> String {
        format!("http://{}/ocsp", self.addr)
    }

}

impl Drop for Responder {
    fn drop(&mut self) {
        *self.stop.lock().expect("stop flag") = true;
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "rillcache-ocsp-fetch-{label}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("temp dir");
        Self(path)
    }

    fn trigger(&self) -> PathBuf {
        let path = self.0.join("reload.token");
        if !path.exists() {
            std::fs::write(&path, b"seed").expect("seed trigger");
        }
        path
    }

    fn cache(&self) -> PathBuf {
        self.0.join("staple.der")
    }

    /// Leaf followed by issuer: the chain the request builder and the staple
    /// validator require, which the shipped leaf-only fixture does not carry.
    fn chain(&self) -> PathBuf {
        let path = self.0.join("server-chain.pem");
        let mut pem = std::fs::read(fixture("server.crt")).expect("leaf fixture");
        pem.extend_from_slice(&std::fs::read(fixture("ca.crt")).expect("issuer fixture"));
        std::fs::write(&path, pem).expect("chain fixture");
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn config(workers: Option<usize>, temp: &TempDir, fetch_url: Option<String>) -> Config {
    Config {
        bind_addr: "127.0.0.1:0".parse().expect("bind"),
        tls_bind_addr: Some("127.0.0.1:0".parse().expect("tls bind")),
        tls_cert_file: Some(temp.chain()),
        tls_key_file: Some(fixture("server.key")),
        tls_ocsp_file: Some(temp.cache()),
        tls_reload_trigger: Some(temp.trigger()),
        tls_ocsp_fetch: fetch_url,
        tls_ocsp_fetch_timeout_ms: 500,
        tls_ocsp_fetch_attempts: 2,
        tls_ocsp_refresh_margin_seconds: 300,
        tls_require_ocsp: true,
        worker_threads: workers,
        ..Config::default()
    }
}

#[derive(Debug)]
struct CaptureVerifier {
    inner: Arc<dyn ServerCertVerifier>,
    responses: Arc<Mutex<Vec<Vec<u8>>>>,
}

impl ServerCertVerifier for CaptureVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        self.responses
            .lock()
            .expect("responses")
            .push(ocsp_response.to_vec());
        self.inner
            .verify_server_cert(end_entity, intermediates, server_name, ocsp_response, now)
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

fn roots() -> RootCertStore {
    let mut roots = RootCertStore::empty();
    let pem = std::fs::read(fixture("ca.crt")).expect("ca fixture");
    let certs = CertificateDer::pem_slice_iter(&pem)
        .collect::<Result<Vec<_>, _>>()
        .expect("ca pem");
    for cert in certs {
        roots.add(cert).expect("trust anchor");
    }
    roots
}

fn captured_staple(server: &ServerHandle) -> Vec<u8> {
    let addr = server
        .tls_local_addr()
        .expect("the TLS listener must be bound");
    let responses = Arc::new(Mutex::new(Vec::new()));
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let inner =
        WebPkiServerVerifier::builder_with_provider(Arc::new(roots()), Arc::clone(&provider))
            .build()
            .expect("verifier");
    let verifier = Arc::new(CaptureVerifier {
        inner: inner as Arc<dyn ServerCertVerifier>,
        responses: Arc::clone(&responses),
    });
    let config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("tls13")
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    let name = ServerName::try_from("localhost").expect("server name");
    let connection = ClientConnection::new(Arc::new(config), name).expect("client");
    let stream = TcpStream::connect(addr).expect("connect");
    let mut stream = StreamOwned::new(connection, stream);
    stream
        .write_all(b"*1\r\n$4\r\nPING\r\n")
        .expect("ping write");
    let mut reply = [0u8; 7];
    stream.read_exact(&mut reply).expect("ping reply");
    assert_eq!(&reply, b"+PONG\r\n");
    let responses = responses.lock().expect("responses");
    responses
        .first()
        .cloned()
        .expect("the client must receive a stapled response")
}

#[test]
fn fetched_staple_is_published_and_served_in_every_worker_mode() {
    let Some(staples) = staples() else {
        eprintln!("SKIP: openssl is not available to generate OCSP responses");
        return;
    };
    for workers in [None, Some(1), Some(4)] {
        let temp = TempDir::new("good");
        let responder = Responder::start(staples.good.clone());
        let server = Server::bind(config(workers, &temp, Some(responder.url())))
            .expect("startup fetches a usable staple")
            .spawn()
            .expect("spawn");
        assert_eq!(
            std::fs::read(temp.cache()).expect("published staple"),
            staples.good,
            "the fetched response must be published unchanged"
        );
        let served = captured_staple(&server);
        assert_eq!(served, staples.good, "the client must receive the staple");
        let token = std::fs::read(temp.trigger()).expect("trigger");
        assert_ne!(token, b"seed", "a refresh must publish a new reload token");
        server.shutdown().expect("shutdown");
    }
}

#[test]
fn a_refresh_replaces_a_stale_cached_staple() {
    let Some(staples) = staples() else {
        eprintln!("SKIP: openssl is not available to generate OCSP responses");
        return;
    };
    let temp = TempDir::new("refresh");
    // A cached response the validator rejects cannot bootstrap: the startup pass
    // must replace it with the fetched one instead of failing or serving it.
    std::fs::write(temp.cache(), b"not a staple").expect("seed cache");
    let responder = Responder::start(staples.good.clone());
    let server = Server::bind(config(None, &temp, Some(responder.url())))
        .expect("startup repairs the cache")
        .spawn()
        .expect("spawn");
    assert_eq!(std::fs::read(temp.cache()).expect("cache"), staples.good);
    server.shutdown().expect("shutdown");
}

#[test]
fn revoked_unknown_malformed_and_unreachable_refuse_startup() {
    let Some(staples) = staples() else {
        eprintln!("SKIP: openssl is not available to generate OCSP responses");
        return;
    };
    let cases: [(&str, Option<Vec<u8>>); 4] = [
        ("revoked", Some(staples.revoked.clone())),
        ("unknown", Some(staples.unknown.clone())),
        (
            "malformed",
            Some(b"definitely not an OCSP response".to_vec()),
        ),
        ("unreachable", None),
    ];
    for (label, body) in cases {
        let temp = TempDir::new(label);
        let (url, _responder) = match body {
            Some(body) => {
                let responder = Responder::start(body);
                (responder.url(), Some(responder))
            }
            None => {
                // Bind and drop a listener so the port is closed but was real.
                let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
                let addr = listener.local_addr().expect("addr");
                drop(listener);
                (format!("http://{addr}/ocsp"), None)
            }
        };
        let error = expect_refused(Server::bind(config(None, &temp, Some(url))));
        let message = error.to_string();
        assert!(
            message.contains("OCSP"),
            "{label}: unexpected startup error: {message}"
        );
        assert!(
            !temp.cache().exists(),
            "{label}: nothing may be published on failure"
        );
    }
}

#[test]
fn fetching_without_a_staple_file_or_trigger_is_rejected() {
    let temp = TempDir::new("required");
    let mut without_cache = config(None, &temp, Some("http://127.0.0.1:1/ocsp".into()));
    without_cache.tls_ocsp_file = None;
    assert!(Server::bind(without_cache).is_err());
    let mut without_trigger = config(None, &temp, Some("http://127.0.0.1:1/ocsp".into()));
    without_trigger.tls_reload_trigger = None;
    assert!(Server::bind(without_trigger).is_err());
    let mut https = config(None, &temp, Some("https://127.0.0.1:1/ocsp".into()));
    https.tls_ocsp_fetch_timeout_ms = 500;
    let error = expect_refused(Server::bind(https));
    assert!(
        error.to_string().contains("https"),
        "unexpected error: {error}"
    );
}

/// `Server` is not `Debug`, so unwrap the error side explicitly.
fn expect_refused(result: Result<Server, std::io::Error>) -> std::io::Error {
    match result {
        Ok(_) => panic!("an unusable OCSP status must refuse startup"),
        Err(error) => error,
    }
}

#[allow(dead_code)]
fn _assert_paths_exist() {
    assert!(Path::new(env!("CARGO_MANIFEST_DIR")).exists());
}
