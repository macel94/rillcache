#![forbid(unsafe_code)]

//! RESP connection byte counters in INFO stats/all: exact application-boundary
//! deltas across transports, partial I/O, disconnects, reset and metrics exclusion.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use rillcache::protocol::encode_request;
use rillcache::{Config, Server, ServerHandle};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/tls")
        .join(name)
}

fn workers() -> Option<usize> {
    match std::env::var("RILLCACHE_TEST_THREADS").as_deref() {
        Ok("0") | Err(_) => None,
        Ok("1") => Some(1),
        Ok("4") => Some(4),
        Ok(value) => panic!("invalid test worker mode {value}"),
    }
}

fn start(config: Config) -> ServerHandle {
    Server::bind(Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        worker_threads: workers(),
        ..config
    })
    .unwrap()
    .spawn()
    .unwrap()
}

fn connect(server: &ServerHandle) -> TcpStream {
    let stream = TcpStream::connect(server.local_addr()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream.set_nodelay(true).unwrap();
    stream
}

#[derive(Clone, Copy, Debug)]
struct Probe {
    input: u64,
    output: u64,
    request_len: usize,
    response_len: usize,
}

fn field(text: &str, name: &str) -> u64 {
    text.lines()
        .find_map(|line| line.strip_prefix(&format!("{name}:")))
        .unwrap_or_else(|| panic!("missing {name} in {text}"))
        .parse()
        .unwrap()
}

fn read_bulk_raw<S: Read>(stream: &mut S) -> (Vec<u8>, usize) {
    let mut raw = Vec::new();
    let mut header = Vec::new();
    loop {
        let mut byte = [0u8; 1];
        stream.read_exact(&mut byte).unwrap();
        raw.push(byte[0]);
        header.push(byte[0]);
        if header.ends_with(b"\r\n") {
            break;
        }
    }
    assert_eq!(header.first(), Some(&b'$'), "{header:?}");
    let length: usize = std::str::from_utf8(&header[1..header.len() - 2])
        .unwrap()
        .parse()
        .unwrap();
    let mut body = vec![0u8; length];
    stream.read_exact(&mut body).unwrap();
    raw.extend_from_slice(&body);
    let mut tail = [0u8; 2];
    stream.read_exact(&mut tail).unwrap();
    assert_eq!(&tail, b"\r\n");
    raw.extend_from_slice(&tail);
    (body, raw.len())
}

fn probe<S: Read + Write>(stream: &mut S) -> Probe {
    let mut request = Vec::new();
    encode_request(&[b"INFO", b"stats"], &mut request);
    stream.write_all(&request).unwrap();
    stream.flush().unwrap();
    let (body, response_len) = read_bulk_raw(stream);
    let text = String::from_utf8(body).unwrap();
    Probe {
        input: field(&text, "total_net_input_bytes"),
        output: field(&text, "total_net_output_bytes"),
        request_len: request.len(),
        response_len,
    }
}

fn stage<S, F>(stream: &mut S, run: F)
where
    S: Read + Write,
    F: FnOnce(&mut S) -> (u64, u64),
{
    let before = probe(stream);
    let (written_input, read_output) = run(stream);
    let after = probe(stream);
    assert_eq!(
        after.input - before.input,
        written_input + after.request_len as u64,
        "input delta includes workload and the measuring INFO probe"
    );
    assert_eq!(
        after.output - before.output,
        before.response_len as u64 + read_output,
        "output delta includes the previous probe response and workload replies"
    );
}

fn exercise_stream<S: Read + Write>(stream: &mut S) {
    // Binary pipeline: both commands are written together and read back whole.
    stage(stream, |stream| {
        let value = b"val\0\xff\r\n";
        let mut request = Vec::new();
        encode_request(&[b"SET", b"bin\0key", value], &mut request);
        encode_request(&[b"GET", b"bin\0key"], &mut request);
        stream.write_all(&request).unwrap();
        stream.flush().unwrap();
        let mut expected = b"+OK\r\n$7\r\n".to_vec();
        expected.extend_from_slice(value);
        expected.extend_from_slice(b"\r\n");
        let mut reply = vec![0u8; expected.len()];
        stream.read_exact(&mut reply).unwrap();
        assert_eq!(reply, expected);
        (request.len() as u64, reply.len() as u64)
    });

    // Large reply larger than a typical socket buffer forces partial writes.
    stage(stream, |stream| {
        let value = vec![b'x'; 64 * 1024];
        let mut request = Vec::new();
        encode_request(&[b"SET", b"large", &value], &mut request);
        for _ in 0..64 {
            encode_request(&[b"GET", b"large"], &mut request);
        }
        stream.write_all(&request).unwrap();
        stream.flush().unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let reply_len = 5 + 64 * ("$65536\r\n".len() + value.len() + 2);
        let mut reply = vec![0u8; reply_len];
        stream.read_exact(&mut reply).unwrap();
        assert_eq!(&reply[..5], b"+OK\r\n");
        (request.len() as u64, reply_len as u64)
    });

    // CONFIG RESETSTAT clears the counters during dispatch; its +OK output and
    // the input bytes of the following INFO probe are then counted.
    let mut reset = Vec::new();
    encode_request(&[b"CONFIG", b"RESETSTAT"], &mut reset);
    stream.write_all(&reset).unwrap();
    stream.flush().unwrap();
    let mut ok = [0u8; 5];
    stream.read_exact(&mut ok).unwrap();
    assert_eq!(&ok, b"+OK\r\n");
    let after_reset = probe(stream);
    assert_eq!(after_reset.input, after_reset.request_len as u64);
    assert_eq!(after_reset.output, 5);

    let mut all = Vec::new();
    encode_request(&[b"INFO", b"all"], &mut all);
    stream.write_all(&all).unwrap();
    stream.flush().unwrap();
    let (body, _) = read_bulk_raw(stream);
    let all = String::from_utf8(body).unwrap();
    assert!(all.contains("total_net_input_bytes:"));
    assert!(all.contains("total_net_output_bytes:"));
}

fn exercise_disconnect<S, V, F>(admin: &mut S, mut victim: V, close_write: F)
where
    S: Read + Write,
    V: Read + Write,
    F: FnOnce(&V),
{
    let before = probe(admin);
    let partial = b"*2\r\n$3\r\nGET\r\n$5\r\nab";
    victim.write_all(partial).unwrap();
    victim.flush().unwrap();
    close_write(&victim);
    let mut victim_reply = Vec::new();
    victim.read_to_end(&mut victim_reply).unwrap();
    let after = probe(admin);
    assert_eq!(
        after.input - before.input,
        partial.len() as u64 + after.request_len as u64
    );
    assert_eq!(
        after.output - before.output,
        before.response_len as u64 + victim_reply.len() as u64
    );
}

#[test]
fn tcp_network_bytes_track_exact_io_partial_replies_disconnect_and_reset() {
    let server = start(Config::default());
    let mut stream = connect(&server);
    exercise_stream(&mut stream);
    let victim = connect(&server);
    exercise_disconnect(&mut stream, victim, |victim| {
        victim.shutdown(Shutdown::Write).unwrap();
    });
    server.shutdown().unwrap();
}

#[cfg(unix)]
#[test]
fn unix_socket_network_bytes_track_exact_io_and_disconnect() {
    let directory = std::env::temp_dir().join(format!(
        "rillcache-netbytes-unix-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("rillcache.sock");
    let server = start(Config {
        unixsocket: Some(path.clone()),
        ..Config::default()
    });
    let mut stream = UnixStream::connect(&path).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    exercise_stream(&mut stream);
    let victim = UnixStream::connect(&path).unwrap();
    victim
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    exercise_disconnect(&mut stream, victim, |victim| {
        victim.shutdown(Shutdown::Write).unwrap();
    });
    server.shutdown().unwrap();
    let _ = std::fs::remove_dir_all(&directory);
}

#[cfg(unix)]
#[test]
fn tokio_plain_transport_network_bytes_match_known_deltas() {
    let server = start(Config {
        io_mode: rillcache::server::IoMode::Tokio,
        ..Config::default()
    });
    let mut stream = connect(&server);
    exercise_stream(&mut stream);
    server.shutdown().unwrap();
}

fn tls_client_config() -> Arc<rustls::ClientConfig> {
    use rustls::pki_types::CertificateDer;
    use rustls::pki_types::pem::PemObject;
    let mut roots = rustls::RootCertStore::empty();
    let file = std::fs::File::open(fixture("ca.crt")).unwrap();
    for certificate in CertificateDer::pem_reader_iter(file) {
        roots.add(certificate.unwrap()).unwrap();
    }
    Arc::new(
        rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth(),
    )
}

#[test]
fn tls_network_bytes_count_plaintext_not_encrypted_wire_traffic() {
    use rustls::pki_types::ServerName;
    use rustls::{ClientConnection, StreamOwned};
    let server = start(Config {
        tls_bind_addr: Some("127.0.0.1:0".parse().unwrap()),
        tls_cert_file: Some(fixture("server.crt")),
        tls_key_file: Some(fixture("server.key")),
        ..Config::default()
    });
    let tcp = TcpStream::connect(server.tls_local_addr().unwrap()).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    tcp.set_write_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    tcp.set_nodelay(true).unwrap();
    let connection = ClientConnection::new(
        tls_client_config(),
        ServerName::try_from("localhost".to_owned()).unwrap(),
    )
    .unwrap();
    let mut stream = StreamOwned::new(connection, tcp);
    exercise_stream(&mut stream);
    server.shutdown().unwrap();
}

#[test]
fn metrics_http_listener_bytes_are_excluded_from_resp_counters() {
    let server = start(Config {
        metrics_bind_addr: Some("127.0.0.1:0".parse().unwrap()),
        ..Config::default()
    });
    let metrics = server.metrics_local_addr().unwrap();
    let mut stream = connect(&server);
    stage(&mut stream, |stream| {
        let metrics_request =
            b"GET /metrics HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
        let mut metrics_stream = TcpStream::connect(metrics).unwrap();
        metrics_stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        metrics_stream.write_all(metrics_request).unwrap();
        let mut response = String::new();
        metrics_stream.read_to_string(&mut response).unwrap();
        assert!(response.contains("200 OK"), "{response}");
        let mut ping = Vec::new();
        encode_request(&[b"PING"], &mut ping);
        stream.write_all(&ping).unwrap();
        stream.flush().unwrap();
        let mut reply = [0u8; 7];
        stream.read_exact(&mut reply).unwrap();
        assert_eq!(&reply, b"+PONG\r\n");
        (ping.len() as u64, reply.len() as u64)
    });
    server.shutdown().unwrap();
}

#[cfg(unix)]
#[test]
fn multi_owner_network_bytes_match_known_deltas() {
    let server = Server::bind(Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        storage_owners: Some(2),
        ..Config::default()
    })
    .unwrap()
    .spawn()
    .unwrap();
    let mut stream = connect(&server);
    exercise_stream(&mut stream);
    server.shutdown().unwrap();
}
