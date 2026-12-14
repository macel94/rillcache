#![forbid(unsafe_code)]

//! Optional plaintext Unix-domain-socket listener (`--unixsocket`).
//!
//! Covers protocol parity with the TCP listener, the exact socket-file mode,
//! existing-path refusal, shared admission and `CLIENT LIST` reporting, cleanup
//! on shutdown and the documented execution-mode combinations.

#![cfg(unix)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use rillcache::protocol::encode_request;
use rillcache::server::IoMode;
use rillcache::{Config, Server, ServerHandle};

fn workers() -> Option<usize> {
    match std::env::var("RILLCACHE_TEST_THREADS").as_deref() {
        Ok("0") | Ok("tokio") | Err(_) => None,
        Ok("1") => Some(1),
        Ok("4") => Some(4),
        Ok(value) => panic!("invalid test worker mode {value}"),
    }
}

fn socket_path(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "rc-u-{label}-{}-{}.sock",
        std::process::id(),
        std::thread::current().name().unwrap_or("t").len()
    ));
    let _ = std::fs::remove_file(&path);
    path
}

fn start_with(path: &Path, mut config: Config) -> ServerHandle {
    config.bind_addr = "127.0.0.1:0".parse().unwrap();
    config.unixsocket = Some(path.to_path_buf());
    Server::bind(config).unwrap().spawn().unwrap()
}

/// Minimal RESP2 client over any stream (TCP or Unix).
struct Client<S: Read + Write> {
    stream: S,
    buffered: Vec<u8>,
}

impl<S: Read + Write> Client<S> {
    fn new(stream: S) -> Self {
        Self {
            stream,
            buffered: Vec::new(),
        }
    }

    fn fill(&mut self) {
        let mut chunk = [0u8; 8192];
        match self.stream.read(&mut chunk) {
            Ok(0) => panic!("connection closed while reading a reply"),
            Ok(size) => self.buffered.extend_from_slice(&chunk[..size]),
            Err(error) => panic!("read failed: {error}"),
        }
    }

    fn take_line(&mut self) -> Vec<u8> {
        loop {
            if let Some(position) = self.buffered.windows(2).position(|w| w == b"\r\n") {
                let line = self.buffered[..position].to_vec();
                self.buffered.drain(..position + 2);
                return line;
            }
            self.fill();
        }
    }

    fn take_exact(&mut self, length: usize) -> Vec<u8> {
        while self.buffered.len() < length + 2 {
            self.fill();
        }
        let mut rest = self.buffered.split_off(length);
        let body = std::mem::take(&mut self.buffered);
        self.buffered = rest.split_off(2);
        body
    }

    fn frame(&mut self) -> Vec<u8> {
        let prefix = self.take_line();
        let mut output = prefix.clone();
        output.extend_from_slice(b"\r\n");
        match prefix.first() {
            Some(b'+') | Some(b'-') | Some(b':') => {}
            Some(b'$') => {
                let length: i64 = std::str::from_utf8(&prefix[1..]).unwrap().parse().unwrap();
                if length >= 0 {
                    let body = self.take_exact(length as usize);
                    output.extend_from_slice(&body);
                    output.extend_from_slice(b"\r\n");
                }
            }
            Some(b'*') => {
                let count: i64 = std::str::from_utf8(&prefix[1..]).unwrap().parse().unwrap();
                for _ in 0..count.max(0) {
                    output.extend_from_slice(&self.frame());
                }
            }
            other => panic!("unexpected RESP prefix {other:?}"),
        }
        output
    }

    fn command(&mut self, args: &[&[u8]]) -> Vec<u8> {
        let mut request = Vec::new();
        encode_request(args, &mut request);
        self.stream.write_all(&request).unwrap();
        self.frame()
    }

    fn bulk(&mut self, args: &[&[u8]]) -> String {
        let reply = self.command(args);
        assert_eq!(reply.first(), Some(&b'$'), "{reply:?}");
        let header = reply.windows(2).position(|w| w == b"\r\n").unwrap();
        let length: usize = std::str::from_utf8(&reply[1..header])
            .unwrap()
            .parse()
            .unwrap_or_else(|error| panic!("bad bulk header {error}: {reply:?}"));
        String::from_utf8(reply[header + 2..header + 2 + length].to_vec()).unwrap()
    }

    fn expect_eof(&mut self) {
        loop {
            let mut chunk = [0u8; 1024];
            match self.stream.read(&mut chunk) {
                Ok(0) => return,
                Ok(_) => continue,
                Err(error) => panic!("expected close, got {error}"),
            }
        }
    }
}

fn unix_client(path: &Path) -> Client<UnixStream> {
    let stream = UnixStream::connect(path).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    Client::new(stream)
}

fn tcp_client(server: &ServerHandle) -> Client<TcpStream> {
    let stream = TcpStream::connect(server.local_addr()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream.set_nodelay(true).unwrap();
    Client::new(stream)
}

fn wait_for<F: FnMut() -> bool>(label: &str, mut check: F) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if check() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for {label}");
}

fn connected_clients(client: &mut Client<TcpStream>) -> usize {
    client
        .bulk(&[b"INFO", b"clients"])
        .lines()
        .find_map(|line| line.strip_prefix("connected_clients:"))
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(0)
}

#[test]
fn unix_socket_matches_tcp_protocol_and_is_removed_on_shutdown() {
    let path = socket_path("parity");
    let server = start_with(
        &path,
        Config {
            requirepass: Some(b"unix-secret".to_vec()),
            worker_threads: workers(),
            unixsocketperm: 0o600,
            ..Config::default()
        },
    );
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o7777;
    assert_eq!(
        mode, 0o600,
        "created socket mode must match --unixsocketperm"
    );

    let mut unix = unix_client(&path);
    let mut tcp = tcp_client(&server);
    // Both listeners share authentication, commands and errors.
    assert_eq!(
        unix.command(&[b"PING"]),
        b"-NOAUTH Authentication required.\r\n"
    );
    assert_eq!(
        tcp.command(&[b"PING"]),
        b"-NOAUTH Authentication required.\r\n"
    );
    assert_eq!(unix.command(&[b"AUTH", b"unix-secret"]), b"+OK\r\n");
    assert_eq!(tcp.command(&[b"AUTH", b"unix-secret"]), b"+OK\r\n");
    assert_eq!(unix.command(&[b"SET", b"k", b"v"]), b"+OK\r\n");
    assert_eq!(tcp.command(&[b"SET", b"k2", b"v2"]), b"+OK\r\n");
    assert_eq!(unix.bulk(&[b"GET", b"k"]), "v");
    assert_eq!(tcp.bulk(&[b"GET", b"k"]), "v");
    assert_eq!(tcp.bulk(&[b"GET", b"k2"]), "v2");
    assert_eq!(unix.bulk(&[b"GET", b"k2"]), "v2");
    assert_eq!(unix.command(&[b"EXISTS", b"k"]), b":1\r\n");
    // MULTI/EXEC ordering over the Unix socket.
    assert_eq!(unix.command(&[b"MULTI"]), b"+OK\r\n");
    assert_eq!(unix.command(&[b"INCR", b"counter"]), b"+QUEUED\r\n");
    assert_eq!(unix.command(&[b"EXEC"]), b"*1\r\n:1\r\n");
    // Pub/Sub delivery between a TCP publisher and a Unix subscriber.
    assert_eq!(
        unix.command(&[b"SUBSCRIBE", b"events"]),
        b"*3\r\n$9\r\nsubscribe\r\n$6\r\nevents\r\n:1\r\n"
    );
    assert_eq!(tcp.command(&[b"PUBLISH", b"events", b"hello"]), b":1\r\n");
    let push = unix.frame();
    assert_eq!(
        push,
        b"*3\r\n$7\r\nmessage\r\n$6\r\nevents\r\n$5\r\nhello\r\n"
    );
    drop(unix);
    drop(tcp);

    server.shutdown().unwrap();
    assert!(
        !path.exists(),
        "the socket file this process created must be removed on shutdown"
    );
}

#[test]
fn unix_socket_mode_is_configurable_and_invalid_modes_fail_closed() {
    let path = socket_path("mode");
    let server = start_with(
        &path,
        Config {
            worker_threads: workers(),
            unixsocketperm: 0o660,
            ..Config::default()
        },
    );
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o7777,
        0o660
    );
    let mut client = unix_client(&path);
    assert_eq!(client.command(&[b"PING"]), b"+PONG\r\n");
    drop(client);
    server.shutdown().unwrap();
    assert!(!path.exists());

    // An out-of-range mode fails validation before binding anything.
    let rejected_path = socket_path("badmode");
    let rejected = Server::bind(Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        unixsocket: Some(rejected_path.clone()),
        unixsocketperm: 0o1777,
        ..Config::default()
    });
    assert!(rejected.is_err(), "modes above 0777 must be rejected");
    assert!(!rejected_path.exists());

    let binary = env!("CARGO_BIN_EXE_rillcache");
    for bad in ["999", "1777", "70", "0o700"] {
        // Parse-time validation fails before any listener binds and names the
        // offending option; `--check-config` intentionally hides parser text.
        let output = Command::new(binary)
            .args([
                "--bind",
                "127.0.0.1:0",
                "--unixsocket",
                "/tmp/rillcache-check.sock",
                "--unixsocketperm",
                bad,
            ])
            .output()
            .unwrap();
        assert!(!output.status.success(), "--unixsocketperm {bad} must fail");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("--unixsocketperm"),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let rejected = Command::new(binary)
            .args([
                "--check-config",
                "--bind",
                "127.0.0.1:0",
                "--unixsocketperm",
                bad,
            ])
            .output()
            .unwrap();
        assert!(!rejected.status.success());
    }
    let output = Command::new(binary)
        .args([
            "--check-config",
            "--bind",
            "127.0.0.1:0",
            "--unixsocket",
            "/tmp/rillcache-check.sock",
            "--unixsocketperm",
            "660",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    // Config-file directives use the same names and validation.
    let config = std::env::temp_dir().join(format!("rc-u-conf-{}.conf", std::process::id()));
    std::fs::write(
        &config,
        "config-version 1\nbind 127.0.0.1:0\nunixsocket /tmp/rillcache-conf.sock\nunixsocketperm 660\n",
    )
    .unwrap();
    let output = Command::new(binary)
        .args(["--check-config", "--config", config.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let _ = std::fs::remove_file(&config);
}

#[test]
fn existing_paths_are_refused_and_left_untouched() {
    // A regular file is refused and never removed or overwritten.
    let file = socket_path("regular");
    std::fs::write(&file, b"keep me").unwrap();
    let error = Server::bind(Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        unixsocket: Some(file.clone()),
        ..Config::default()
    })
    .err()
    .expect("an existing regular file must be refused");
    assert!(
        error.to_string().contains(&file.display().to_string()),
        "{error}"
    );
    assert_eq!(std::fs::read(&file).unwrap(), b"keep me");
    let _ = std::fs::remove_file(&file);

    // A directory is refused and left in place.
    let directory = std::env::temp_dir().join(format!("rc-u-dir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    assert!(
        Server::bind(Config {
            bind_addr: "127.0.0.1:0".parse().unwrap(),
            unixsocket: Some(directory.clone()),
            ..Config::default()
        })
        .is_err()
    );
    assert!(directory.is_dir());
    let _ = std::fs::remove_dir_all(&directory);

    // A stale socket file is refused (documented policy: refuse, never unlink).
    let stale = socket_path("stale");
    let listener = std::os::unix::net::UnixListener::bind(&stale).unwrap();
    drop(listener);
    assert!(
        stale.exists(),
        "dropping the listener leaves the socket file"
    );
    let error = Server::bind(Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        unixsocket: Some(stale.clone()),
        ..Config::default()
    })
    .err()
    .expect("a stale socket must be refused");
    assert!(
        error.to_string().contains("existing path is refused"),
        "{error}"
    );
    assert!(stale.exists(), "the stale socket file must not be unlinked");
    let _ = std::fs::remove_file(&stale);

    // Failing startup after the bind (incomplete TLS configuration) still
    // removes the socket file this process created.
    let failed = socket_path("failedstart");
    let result = Server::bind(Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        unixsocket: Some(failed.clone()),
        tls_bind_addr: Some("127.0.0.1:0".parse().unwrap()),
        ..Config::default()
    });
    assert!(result.is_err());
    assert!(
        !failed.exists(),
        "a socket bound before a later startup failure must be removed"
    );
}

#[test]
fn unix_and_tcp_share_the_client_budget_and_report_addresses() {
    let path = socket_path("budget");
    let server = start_with(
        &path,
        Config {
            max_clients: 2,
            worker_threads: workers(),
            ..Config::default()
        },
    );
    let path_text = path.to_string_lossy().into_owned();
    let mut tcp = tcp_client(&server);
    assert_eq!(tcp.command(&[b"PING"]), b"+PONG\r\n");
    let mut unix = unix_client(&path);
    assert_eq!(unix.command(&[b"PING"]), b"+PONG\r\n");

    // The budget is shared: a third connection over the Unix listener is refused.
    wait_for("two admitted clients", || connected_clients(&mut tcp) == 2);
    let mut overflow = UnixStream::connect(&path).unwrap();
    overflow
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut refusal = Vec::new();
    let _ = overflow.read_to_end(&mut refusal);
    assert!(
        String::from_utf8_lossy(&refusal).contains("max number of clients reached"),
        "{}",
        String::from_utf8_lossy(&refusal)
    );

    // CLIENT LIST reports the Unix peer with its filesystem address and id.
    let list = tcp.bulk(&[b"CLIENT", b"LIST"]);
    let unix_row = list
        .lines()
        .find(|line| line.contains(&format!("addr={path_text}:0")))
        .unwrap_or_else(|| panic!("no Unix peer row in CLIENT LIST:\n{list}"));
    assert!(
        unix_row.contains(&format!("laddr={path_text}:0")),
        "{unix_row}"
    );
    let id = unix_row
        .split_whitespace()
        .find_map(|field| field.strip_prefix("id="))
        .expect("client id")
        .to_owned();
    // CLIENT KILL over the Unix-aware registry closes the Unix peer.
    assert_eq!(
        tcp.command(&[b"CLIENT", b"KILL", b"ID", id.as_bytes()]),
        b":1\r\n"
    );
    unix.expect_eof();
    // The TCP connection remains usable and the budget is released.
    assert_eq!(tcp.command(&[b"PING"]), b"+PONG\r\n");
    wait_for("budget released", || connected_clients(&mut tcp) == 1);
    drop(tcp);
    server.shutdown().unwrap();
    assert!(!path.exists());
}

#[test]
fn healthcheck_probes_the_unix_socket() {
    let path = socket_path("health");
    let server = start_with(
        &path,
        Config {
            requirepass: Some(b"health-secret".to_vec()),
            worker_threads: workers(),
            ..Config::default()
        },
    );
    let binary = env!("CARGO_BIN_EXE_rillcache");
    let password_file = std::env::temp_dir().join(format!(
        "rc-u-healthpw-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::write(&password_file, b"health-secret\n").unwrap();

    // No password: AUTH is required, so the probe fails cleanly.
    let unauth = Command::new(binary)
        .args(["--healthcheck-unixsocket", path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!unauth.status.success());

    // With the password file the probe exits 0.
    let ok = Command::new(binary)
        .args([
            "--healthcheck-unixsocket",
            path.to_str().unwrap(),
            "--healthcheck-password-file",
            password_file.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );

    // Headroom checks work over the Unix probe too.
    let headroom = Command::new(binary)
        .args([
            "--healthcheck-unixsocket",
            path.to_str().unwrap(),
            "--healthcheck-password-file",
            password_file.to_str().unwrap(),
            "--healthcheck-min-payload-headroom",
            "1",
        ])
        .output()
        .unwrap();
    assert!(
        headroom.status.success(),
        "{}",
        String::from_utf8_lossy(&headroom.stderr)
    );

    // TLS options are rejected for a Unix socket probe.
    let tls = Command::new(binary)
        .args([
            "--healthcheck-unixsocket",
            path.to_str().unwrap(),
            "--healthcheck-tls-ca-file",
            "tests/fixtures/tls/ca.crt",
        ])
        .output()
        .unwrap();
    assert!(!tls.status.success());
    assert!(
        String::from_utf8_lossy(&tls.stderr).contains("not supported over a Unix socket"),
        "{}",
        String::from_utf8_lossy(&tls.stderr)
    );

    // After shutdown the socket is gone and the probe fails.
    server.shutdown().unwrap();
    let missing = Command::new(binary)
        .args([
            "--healthcheck-unixsocket",
            path.to_str().unwrap(),
            "--healthcheck-password-file",
            password_file.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!missing.status.success());
    let _ = std::fs::remove_file(&password_file);
}

#[test]
fn unix_listener_works_in_every_documented_execution_mode() {
    let tls_cert =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tls/server.crt");
    let tls_key =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tls/server.key");
    let modes: Vec<(&str, Config)> = vec![
        ("default", Config::default()),
        (
            "worker-1",
            Config {
                worker_threads: Some(1),
                ..Config::default()
            },
        ),
        (
            "worker-4",
            Config {
                worker_threads: Some(4),
                ..Config::default()
            },
        ),
        (
            "tokio",
            Config {
                io_mode: IoMode::Tokio,
                ..Config::default()
            },
        ),
        (
            "socket-workers-2",
            Config {
                socket_workers: Some(2),
                ..Config::default()
            },
        ),
        (
            "tls",
            Config {
                tls_bind_addr: Some("127.0.0.1:0".parse().unwrap()),
                tls_cert_file: Some(tls_cert),
                tls_key_file: Some(tls_key),
                ..Config::default()
            },
        ),
    ];
    // Multi-owner storage keeps data inside its router owners, not the
    // compatibility bridge a Unix peer executes against, so the combination
    // fails closed instead of serving a second divergent dataset.
    let rejected_path = socket_path("multi-owner");
    assert!(
        Server::bind(Config {
            bind_addr: "127.0.0.1:0".parse().unwrap(),
            unixsocket: Some(rejected_path.clone()),
            storage_owners: Some(2),
            ..Config::default()
        })
        .is_err(),
        "--unixsocket with --storage-owners > 1 must fail closed"
    );
    assert!(!rejected_path.exists());

    for (label, config) in modes {
        let path = socket_path(label);
        let server = start_with(&path, config);
        let mut client = unix_client(&path);
        assert_eq!(client.command(&[b"PING"]), b"+PONG\r\n", "{label}");
        assert_eq!(
            client.command(&[b"SET", label.as_bytes(), b"1"]),
            b"+OK\r\n",
            "{label}"
        );
        assert_eq!(client.bulk(&[b"GET", label.as_bytes()]), "1", "{label}");
        // The TCP listener stays live beside the Unix listener.
        let mut tcp = tcp_client(&server);
        assert_eq!(tcp.command(&[b"PING"]), b"+PONG\r\n", "{label} tcp");
        assert_eq!(tcp.bulk(&[b"GET", label.as_bytes()]), "1", "{label}");
        drop(client);
        drop(tcp);
        server.shutdown().unwrap();
        assert!(!path.exists(), "{label}: socket file must be removed");
    }
}

#[test]
fn unix_socket_handles_non_utf8_and_overlong_paths() {
    use std::os::unix::ffi::OsStringExt;
    // A non-UTF-8 filesystem path binds, serves and cleans up exactly.
    let mut bytes = std::env::temp_dir().into_os_string().into_vec();
    let mut tail = format!("/rc-u-raw-{}-", std::process::id()).into_bytes();
    tail.push(0xff);
    tail.extend_from_slice(b".sock");
    bytes.extend_from_slice(&tail);
    let raw = PathBuf::from(std::ffi::OsString::from_vec(bytes));
    let _ = std::fs::remove_file(&raw);
    let server = start_with(
        &raw,
        Config {
            worker_threads: workers(),
            ..Config::default()
        },
    );
    let mut client = unix_client(&raw);
    assert_eq!(client.command(&[b"PING"]), b"+PONG\r\n");
    assert_eq!(client.command(&[b"SET", b"raw", b"1"]), b"+OK\r\n");
    drop(client);
    server.shutdown().unwrap();
    assert!(!raw.exists(), "non-UTF-8 socket path must be removed");
    let _ = std::fs::remove_file(&raw);

    // A path beyond the platform socket-path limit fails startup cleanly.
    let long = std::env::temp_dir().join(format!("rc-u-{}.sock", "x".repeat(200)));
    let error = Server::bind(Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        unixsocket: Some(long.clone()),
        ..Config::default()
    })
    .err()
    .expect("an overlong socket path must fail to bind");
    assert!(
        error.to_string().contains("cannot bind Unix socket"),
        "{error}"
    );
    assert!(!long.exists());
}

#[test]
fn help_and_documented_defaults_name_the_unix_socket_options() {
    let binary = env!("CARGO_BIN_EXE_rillcache");
    let output = Command::new(binary).arg("--help").output().unwrap();
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    for flag in [
        "--unixsocket PATH",
        "--unixsocketperm MODE",
        "--healthcheck-unixsocket PATH",
    ] {
        assert!(help.contains(flag), "help is missing {flag}:\n{help}");
    }
}
