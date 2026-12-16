#![forbid(unsafe_code)]

//! CLI replica-readiness probe lifecycle against real servers and a stalled
//! fake primary, plus the minimum ACL needed for `INFO replication`.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use rillcache::protocol::encode_request;
use rillcache::{Config, Server, ServerHandle};

fn workers() -> Option<usize> {
    match std::env::var("RILLCACHE_TEST_THREADS").as_deref() {
        Ok("0") | Err(_) => None,
        Ok("1") => Some(1),
        Ok("4") => Some(4),
        Ok(value) => panic!("invalid test worker mode {value}"),
    }
}

fn start_with(mut config: Config) -> ServerHandle {
    config.bind_addr = "127.0.0.1:0".parse().unwrap();
    config.worker_threads = workers();
    Server::bind(config).unwrap().spawn().unwrap()
}

fn start() -> ServerHandle {
    start_with(Config::default())
}

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "rillcache-healthcheck-replica-{label}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

struct Client {
    stream: TcpStream,
    buffered: Vec<u8>,
}

impl Client {
    fn connect(address: SocketAddr) -> Self {
        let stream = TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(10)))
            .unwrap();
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
        let tail = self.buffered.split_off(length);
        let body = std::mem::take(&mut self.buffered);
        self.buffered = tail[2..].to_vec();
        body
    }

    fn command(&mut self, args: &[&[u8]]) -> Vec<u8> {
        let mut request = Vec::new();
        encode_request(args, &mut request);
        self.stream.write_all(&request).unwrap();
        let prefix = self.take_line();
        let mut reply = prefix.clone();
        reply.extend_from_slice(b"\r\n");
        if prefix.first() == Some(&b'$') {
            let length: i64 = std::str::from_utf8(&prefix[1..]).unwrap().parse().unwrap();
            if length >= 0 {
                let body = self.take_exact(length as usize);
                reply.extend_from_slice(&body);
                reply.extend_from_slice(b"\r\n");
            }
        }
        reply
    }

    fn bulk(&mut self, args: &[&[u8]]) -> String {
        let reply = self.command(args);
        assert_eq!(reply.first(), Some(&b'$'), "{reply:?}");
        let header = reply.windows(2).position(|w| w == b"\r\n").unwrap();
        let length: usize = std::str::from_utf8(&reply[1..header])
            .unwrap()
            .parse()
            .unwrap();
        String::from_utf8(reply[header + 2..header + 2 + length].to_vec()).unwrap()
    }
}

fn wait_for<F: FnMut() -> bool>(label: &str, mut check: F) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if check() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out waiting for {label}");
}

fn attach(client: &mut Client, primary: SocketAddr) {
    let reply = client.command(&[
        b"REPLICAOF",
        primary.ip().to_string().as_bytes(),
        primary.port().to_string().as_bytes(),
    ]);
    assert_eq!(reply, b"+OK\r\n");
}

fn wait_until_up(client: &mut Client) {
    wait_for("master_link_status:up", || {
        let info = client.bulk(&[b"INFO", b"replication"]);
        info.contains("role:slave\r\n")
            && info.contains("master_link_status:up\r\n")
            && info.contains("master_sync_in_progress:0\r\n")
    });
}

fn wait_until_down(client: &mut Client) {
    wait_for("master_link_status:down", || {
        client
            .bulk(&[b"INFO", b"replication"])
            .contains("master_link_status:down\r\n")
    });
}

fn probe(address: SocketAddr, extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rillcache"))
        .args(["--healthcheck", &address.to_string()])
        .args(extra)
        .output()
        .unwrap()
}

fn assert_probe(address: SocketAddr, extra: &[&str], healthy: bool, needle: &str) {
    let output = probe(address, extra);
    assert_eq!(
        output.status.code(),
        Some(if healthy { 0 } else { 1 }),
        "extra={extra:?} stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    if healthy {
        assert!(stderr.is_empty(), "{stderr}");
    } else {
        assert!(stderr.contains(needle), "{stderr}");
    }
}

#[test]
fn replica_probe_follows_standalone_syncing_connected_disconnected_and_reconnected() {
    let replica = start();
    let primary = start();
    let replica_address = replica.local_addr();
    let mut client = Client::connect(replica_address);

    // Standalone: default liveness is unchanged, replica readiness fails closed.
    assert_probe(replica_address, &[], true, "");
    assert_probe(
        replica_address,
        &["--healthcheck-require-replica"],
        false,
        "health probe target is not a read-only replica",
    );

    // A fake primary that sends FULLRESYNC and then stalls holds the replica in
    // its initial snapshot state (master_sync_in_progress:1).
    let fake = TcpListener::bind("127.0.0.1:0").unwrap();
    let fake_address = fake.local_addr().unwrap();
    let (release, wait) = std::sync::mpsc::channel();
    let fake_thread = std::thread::spawn(move || {
        let (mut stream, _) = fake.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut request = [0; 128];
        let read = stream.read(&mut request).unwrap();
        assert!(
            request[..read].windows(9).any(|w| w == b"RREPLSYNC"),
            "{:?}",
            String::from_utf8_lossy(&request[..read])
        );
        let replid = "0123456789abcdef0123456789abcdef01234567";
        stream
            .write_all(format!("+FULLRESYNC {replid} 0\r\n").as_bytes())
            .unwrap();
        stream.flush().unwrap();
        let _ = wait.recv_timeout(Duration::from_secs(20));
    });
    attach(&mut client, fake_address);
    wait_for("master_sync_in_progress:1", || {
        let info = client.bulk(&[b"INFO", b"replication"]);
        info.contains("role:slave\r\n") && info.contains("master_sync_in_progress:1\r\n")
    });
    // PING still succeeds while syncing; only the opt-in readiness check fails.
    assert_eq!(client.command(&[b"PING"]), b"+PONG\r\n");
    assert_probe(
        replica_address,
        &["--healthcheck-require-replica"],
        false,
        "replica full synchronization is still in progress",
    );
    assert_eq!(client.command(&[b"REPLICAOF", b"NO", b"ONE"]), b"+OK\r\n");
    let _ = release.send(());
    fake_thread.join().unwrap();

    // Connected: the probe requires link up and sync complete.
    let primary_address = primary.local_addr();
    attach(&mut client, primary_address);
    wait_until_up(&mut client);
    assert_probe(
        replica_address,
        &["--healthcheck-require-replica"],
        true,
        "",
    );
    let mut writer = Client::connect(primary_address);
    assert_eq!(
        writer.command(&[b"SET", b"replica-probe-key", b"value"]),
        b"+OK\r\n"
    );
    wait_for("replicated value", || {
        client.command(&[b"GET", b"replica-probe-key"]) == b"$5\r\nvalue\r\n"
    });

    // Disconnected: PING and stale reads still work, but readiness fails closed.
    primary.shutdown().unwrap();
    wait_until_down(&mut client);
    assert_eq!(client.command(&[b"PING"]), b"+PONG\r\n");
    assert_eq!(
        client.command(&[b"GET", b"replica-probe-key"]),
        b"$5\r\nvalue\r\n"
    );
    assert_probe(
        replica_address,
        &["--healthcheck-require-replica"],
        false,
        "replica link to the primary is not up",
    );

    // Reconnected: a replacement primary restores the full-resync readiness state.
    let replacement = start();
    attach(&mut client, replacement.local_addr());
    wait_until_up(&mut client);
    assert_probe(
        replica_address,
        &["--healthcheck-require-replica"],
        true,
        "",
    );

    replica.shutdown().unwrap();
    replacement.shutdown().unwrap();
}

#[test]
fn replica_probe_requires_info_replication_and_never_echoes_credentials() {
    let directory = temp_dir("acl");
    let acl = directory.join("users.acl");
    let password = directory.join("password");
    std::fs::write(
        &acl,
        b"user default on nopass ~* &* +@all\n\
user probe on >test-only-replica-secret -@all +ping +info|replication\n\
user pingonly on >test-only-replica-secret -@all +ping\n",
    )
    .unwrap();
    std::fs::write(&password, b"test-only-replica-secret\n").unwrap();

    let primary = start();
    let replica = start_with(Config {
        aclfile: Some(acl.clone()),
        ..Config::default()
    });
    let mut client = Client::connect(replica.local_addr());
    attach(&mut client, primary.local_addr());
    wait_until_up(&mut client);

    let auth = [
        "--healthcheck-user",
        "probe",
        "--healthcheck-password-file",
        password.to_str().unwrap(),
        "--healthcheck-require-replica",
    ];
    assert_probe(replica.local_addr(), &auth, true, "");

    let denied = [
        "--healthcheck-user",
        "pingonly",
        "--healthcheck-password-file",
        password.to_str().unwrap(),
        "--healthcheck-require-replica",
    ];
    let output = probe(replica.local_addr(), &denied);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("invalid or unavailable replication status")
            && stderr.contains("INFO replication"),
        "{stderr}"
    );
    assert!(!stderr.contains("test-only-replica-secret"));
    assert!(!stderr.contains("NOPERM"));

    // The same limited user still passes the default liveness probe.
    assert_probe(
        replica.local_addr(),
        &[
            "--healthcheck-user",
            "pingonly",
            "--healthcheck-password-file",
            password.to_str().unwrap(),
        ],
        true,
        "",
    );

    replica.shutdown().unwrap();
    primary.shutdown().unwrap();
    let _ = std::fs::remove_dir_all(directory);
}
