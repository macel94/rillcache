#![forbid(unsafe_code)]

//! OpenMetrics listener contract: fixed names, bounded labels, INFO agreement and
//! the same wire behavior in default, fixed-worker and TLS modes.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

use rillcache::protocol::encode_request;
use rillcache::{Config, Server, ServerHandle};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/tls")
        .join(name)
}

fn start(workers: Option<usize>, tls: bool) -> ServerHandle {
    let mut config = Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        metrics_bind_addr: Some("127.0.0.1:0".parse().unwrap()),
        worker_threads: workers,
        ..Config::default()
    };
    if tls {
        config.tls_bind_addr = Some("127.0.0.1:0".parse().unwrap());
        config.tls_cert_file = Some(fixture("server.crt"));
        config.tls_key_file = Some(fixture("server.key"));
    }
    Server::bind(config).unwrap().spawn().unwrap()
}

fn connect(server: &ServerHandle) -> TcpStream {
    let stream = TcpStream::connect(server.local_addr()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream
}

fn request(stream: &mut TcpStream, args: &[&[u8]]) {
    let mut encoded = Vec::new();
    encode_request(args, &mut encoded);
    stream.write_all(&encoded).unwrap();
}

fn read_line(stream: &mut TcpStream) -> Vec<u8> {
    let mut line = Vec::new();
    loop {
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        line.push(byte[0]);
        if byte[0] == b'\n' {
            assert!(line.ends_with(b"\r\n"), "unterminated RESP line");
            return line;
        }
    }
}

fn info(stream: &mut TcpStream) -> String {
    request(stream, &[b"INFO", b"all"]);
    let mut prefix = [0];
    stream.read_exact(&mut prefix).unwrap();
    assert_eq!(prefix[0], b'$');
    let header = read_line(stream);
    let length: usize = std::str::from_utf8(&header[..header.len() - 2])
        .unwrap()
        .parse()
        .unwrap();
    let mut body = vec![0; length + 2];
    stream.read_exact(&mut body).unwrap();
    String::from_utf8(body[..length].to_vec()).unwrap()
}

fn field(info: &str, name: &str) -> u64 {
    info.lines()
        .find_map(|line| {
            let (key, value) = line.trim_end_matches('\r').split_once(':')?;
            (key == name).then(|| value.parse().unwrap())
        })
        .unwrap_or_else(|| panic!("missing INFO field {name}"))
}

fn db0(info: &str, key: &str) -> u64 {
    info.lines()
        .find(|line| line.starts_with("db0:"))
        .and_then(|line| {
            line.strip_prefix("db0:")?.split(',').find_map(|pair| {
                let (name, value) = pair.split_once('=')?;
                (name == key).then(|| value.parse().unwrap())
            })
        })
        .unwrap_or(0)
}

fn scrape(metrics: SocketAddr) -> String {
    let mut stream = TcpStream::connect(metrics).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream
        .write_all(b"GET /metrics HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let (head, body) = response
        .split_once("\r\n\r\n")
        .expect("complete HTTP response");
    assert!(head.contains("200 OK"), "unexpected response: {head}");
    assert!(
        head.contains("application/openmetrics-text"),
        "wrong content type: {head}"
    );
    body.to_owned()
}

fn metric(body: &str, name: &str) -> u64 {
    body.lines()
        .find_map(|line| {
            let value = line.strip_prefix(name)?.strip_prefix(' ')?;
            value.parse().ok()
        })
        .unwrap_or_else(|| panic!("missing metric {name} in {body}"))
}

#[test]
fn metrics_agree_with_info_and_keep_fixed_cardinality() {
    let server = start(None, false);
    let metrics = server.metrics_local_addr().expect("metrics listener");
    let mut client = connect(&server);
    request(&mut client, &[b"SET", b"secret-key", b"do-not-leak"]);
    assert_eq!(read_line(&mut client), b"+OK\r\n");
    request(&mut client, &[b"GET", b"missing"]);
    assert_eq!(read_line(&mut client), b"$-1\r\n");

    let before = scrape(metrics);
    assert!(
        !before.contains("do-not-leak"),
        "metric body leaked a value"
    );
    assert!(!before.contains("secret-key"), "metric body leaked a key");
    for line in before.lines() {
        if let Some((_, labels)) = line.split_once('{') {
            assert!(labels.starts_with("le=\""), "unexpected label set: {line}");
        }
        assert!(line.len() < 512, "unbounded metric line: {line}");
    }
    assert!(
        before.lines().filter(|line| !line.starts_with('#')).count() < 100,
        "cardinality bound exceeded"
    );
    assert_eq!(metric(&before, "rillcache_keys"), 1);
    assert_eq!(metric(&before, "rillcache_expiring_keys"), 0);
    assert_eq!(
        metric(&before, "rillcache_commands_processed_total"),
        2,
        "metrics scrape must not count itself"
    );

    let reported = info(&mut client);
    assert_eq!(
        metric(&before, "rillcache_commands_processed_total") + 1,
        field(&reported, "total_commands_processed"),
        "INFO counts its own command; the metrics scrape does not"
    );
    assert_eq!(metric(&before, "rillcache_keys"), db0(&reported, "keys"));
    assert_eq!(
        metric(&before, "rillcache_expired_keys_total"),
        field(&reported, "expired_keys")
    );
    assert_eq!(
        metric(&before, "rillcache_payload_bytes"),
        field(&reported, "rillcache_payload_bytes")
    );
    assert_eq!(
        metric(&before, "rillcache_errors_total"),
        0,
        "a missing GET is not an error reply"
    );

    request(&mut client, &[b"NOUNKNOWN"]);
    assert!(read_line(&mut client).starts_with(b"-ERR"));
    let after = scrape(metrics);
    assert_eq!(metric(&after, "rillcache_errors_total"), 1);
    assert!(
        after.contains("rillcache_command_latency_seconds_bucket{le=\"+Inf\"} "),
        "latency histogram is missing"
    );
    assert!(
        metric(&after, "rillcache_command_latency_seconds_count") >= 1,
        "failed command was not counted by the histogram"
    );

    request(&mut client, &[b"CONFIG", b"RESETSTAT"]);
    assert_eq!(read_line(&mut client), b"+OK\r\n");
    let reset = scrape(metrics);
    assert_eq!(metric(&reset, "rillcache_commands_processed_total"), 0);
    assert_eq!(metric(&reset, "rillcache_errors_total"), 0);
    assert!(
        metric(&reset, "rillcache_command_latency_seconds_count") <= 1,
        "only the RESETSTAT command itself may be recorded after clearing"
    );
}

#[test]
fn metrics_listener_works_in_every_worker_mode_and_with_tls() {
    for (workers, tls) in [
        (None, false),
        (Some(1), false),
        (Some(4), false),
        (None, true),
    ] {
        let server = start(workers, tls);
        let metrics = server.metrics_local_addr().unwrap_or_else(|| {
            panic!("missing metrics listener for workers={workers:?} tls={tls}")
        });
        assert!(metrics.ip().is_loopback());
        let body = scrape(metrics);
        assert!(body.ends_with("# EOF\n"), "missing OpenMetrics terminator");
        assert!(body.contains("rillcache_commands_processed_total 0"));
        assert!(body.contains("rillcache_connected_clients 0"));
        assert!(
            body.contains("rillcache_command_latency_seconds_count 0"),
            "unexpected samples for workers={workers:?} tls={tls}: {body}"
        );
    }
}

#[test]
fn non_get_and_unknown_paths_are_rejected_without_metrics() {
    let server = start(None, false);
    let metrics = server.metrics_local_addr().unwrap();
    let mut stream = TcpStream::connect(metrics).unwrap();
    stream.write_all(b"POST /metrics HTTP/1.1\r\n\r\n").unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.1 400"), "{response}");
    assert!(!response.contains("rillcache_commands_processed_total"));

    let mut stream = TcpStream::connect(metrics).unwrap();
    stream.write_all(b"GET /nope HTTP/1.1\r\n\r\n").unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.1 404"), "{response}");
    assert!(!response.contains("rillcache_commands_processed_total"));
}

#[test]
fn non_loopback_bind_is_rejected() {
    let config = Config {
        metrics_bind_addr: Some("0.0.0.0:0".parse().unwrap()),
        ..Config::default()
    };
    assert!(config.validate().is_err());
}

#[test]
fn journal_mode_exposes_persistence_gauges() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "rillcache-metrics-aof-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir(&dir).unwrap();
    let server = Server::bind(Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        metrics_bind_addr: Some("127.0.0.1:0".parse().unwrap()),
        appendonly: true,
        dir: dir.clone(),
        ..Config::default()
    })
    .unwrap()
    .spawn()
    .unwrap();
    let mut client = connect(&server);
    request(&mut client, &[b"SET", b"k", b"v"]);
    assert_eq!(read_line(&mut client), b"+OK\r\n");
    let body = scrape(server.metrics_local_addr().unwrap());
    assert_eq!(metric(&body, "rillcache_aof_enabled"), 1);
    assert_eq!(metric(&body, "rillcache_aof_last_write_ok"), 1);
    assert_eq!(metric(&body, "rillcache_aof_rewrite_in_progress"), 0);
    // `aof_current_size_bytes` is emitted only while INFO reports a size.
    drop(server);
    std::fs::remove_dir_all(dir).unwrap();
}
