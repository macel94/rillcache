#![forbid(unsafe_code)]

//! Two-instance replication tests: full resynchronisation, live stream,
//! read-only enforcement, reconnect after a primary restart, append-only
//! durability replay, bounded sinks and joined shutdown.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use rillcache::engine::FsyncPolicy;
use rillcache::protocol::encode_request;
use rillcache::{Config, Server, ServerHandle};

const READONLY: &[u8] = b"-READONLY You can't write against a read only replica.\r\n";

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

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/tls")
        .join(name)
}

fn start_tls_with(mut config: Config) -> ServerHandle {
    config.bind_addr = "127.0.0.1:0".parse().unwrap();
    config.tls_bind_addr = Some("127.0.0.1:0".parse().unwrap());
    config.tls_cert_file = Some(fixture("server.crt"));
    config.tls_key_file = Some(fixture("server.key"));
    config.worker_threads = workers();
    Server::bind(config).unwrap().spawn().unwrap()
}

fn attach_to(replica: &mut Client, address: SocketAddr) {
    let reply = replica.command(&[
        b"REPLICAOF",
        address.ip().to_string().as_bytes(),
        address.port().to_string().as_bytes(),
    ]);
    assert_eq!(reply, b"+OK\r\n");
}

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "rillcache-replication-{label}-{}-{:?}",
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
    fn connect(server: &ServerHandle) -> Self {
        let stream = TcpStream::connect(server.local_addr()).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        stream.set_nodelay(true).unwrap();
        Self {
            stream,
            buffered: Vec::new(),
        }
    }

    fn send(&mut self, args: &[&[u8]]) {
        let mut request = Vec::new();
        encode_request(args, &mut request);
        self.stream.write_all(&request).unwrap();
    }

    fn command(&mut self, args: &[&[u8]]) -> Vec<u8> {
        self.send(args);
        self.frame()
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
        let mut bytes = self.buffered.split_off(length);
        let body = std::mem::take(&mut self.buffered);
        self.buffered = bytes.split_off(2);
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

    fn info_replication(&mut self) -> String {
        self.bulk(&[b"INFO", b"replication"])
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

fn attach(replica: &mut Client, primary: &ServerHandle) {
    let address = primary.local_addr();
    let reply = replica.command(&[
        b"REPLICAOF",
        address.ip().to_string().as_bytes(),
        address.port().to_string().as_bytes(),
    ]);
    assert_eq!(reply, b"+OK\r\n");
}

fn wait_until_up(replica: &mut Client) {
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut info = String::new();
    while Instant::now() < deadline {
        info = replica.info_replication();
        if info.contains("master_link_status:up\r\n") {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out waiting for master_link_status:up; last INFO replication:\n{info}");
}

fn wait_until_down(replica: &mut Client) {
    let mut info = String::new();
    wait_for("master_link_status:down", || {
        info = replica.info_replication();
        info.contains("master_link_status:down\r\n")
    });
}

/// Wait for a reported upstream failure reason (the link starts `down`).
fn wait_for_sync_error(replica: &mut Client) -> String {
    let mut info = String::new();
    wait_for("master_sync_last_error", || {
        info = replica.info_replication();
        info.contains("master_sync_last_error:")
    });
    info
}

fn popcount_lines(text: &str) -> usize {
    text.lines().count()
}

#[test]
fn full_resync_streams_every_type_and_enforces_readonly() {
    let primary = start();
    let replica = start();
    let mut writer = Client::connect(&primary);
    let mut reader = Client::connect(&replica);

    // Data written before the replica attaches must arrive in the snapshot.
    let cases: &[(&[&[u8]], &[u8])] = &[
        (&[b"SET", b"string", b"value"], b"+OK\r\n"),
        (&[b"SETEX", b"expiring", b"100", b"soon"], b"+OK\r\n"),
        (&[b"RPUSH", b"list", b"a", b"b", b"c"], b":3\r\n"),
        (&[b"SADD", b"set", b"x", b"y"], b":2\r\n"),
        (&[b"HSET", b"hash", b"f1", b"v1", b"f2", b"v2"], b":2\r\n"),
        (&[b"ZADD", b"zset", b"1", b"one", b"2", b"two"], b":2\r\n"),
        (
            &[b"XADD", b"stream", b"1-1", b"field", b"value"],
            b"$3\r\n1-1\r\n",
        ),
        (&[b"PFADD", b"hll", b"a", b"b", b"c"], b":1\r\n"),
        (&[b"SETRANGE", b"range", b"0", b"hello"], b":5\r\n"),
    ];
    for (arguments, expected) in cases {
        assert_eq!(writer.command(arguments), *expected, "{arguments:?}");
    }

    // Lookup indexes have to be rebuilt on the replica by the same commands.
    assert_eq!(
        writer.command(&[b"GEOADD", b"geo", b"13.361389", b"38.115556", b"palermo"]),
        b":1\r\n"
    );

    attach(&mut reader, &primary);
    wait_until_up(&mut reader);

    assert_eq!(reader.bulk(&[b"GET", b"string"]), "value");
    assert_eq!(
        reader.command(&[b"LRANGE", b"list", b"0", b"-1"]),
        b"*3\r\n$1\r\na\r\n$1\r\nb\r\n$1\r\nc\r\n"
    );
    assert_eq!(
        reader.command(&[b"SCARD", b"set"]),
        b":2\r\n",
        "set members"
    );
    assert_eq!(reader.bulk(&[b"HGET", b"hash", b"f2"]), "v2");
    assert_eq!(reader.bulk(&[b"ZSCORE", b"zset", b"two"]), "2");
    assert_eq!(reader.command(&[b"XLEN", b"stream"]), b":1\r\n");
    assert_eq!(reader.command(&[b"PFCOUNT", b"hll"]), b":3\r\n");
    assert_eq!(reader.bulk(&[b"GET", b"range"]), "hello");
    let ttl = reader.command(&[b"TTL", b"expiring"]);
    assert!(ttl.starts_with(b":"), "{ttl:?}");
    let geosearch = reader.command(&[b"GEOPOS", b"geo", b"palermo"]);
    assert_eq!(geosearch.first(), Some(&b'*'), "{geosearch:?}");

    // Live stream: every acknowledged write becomes visible on the replica.
    assert_eq!(writer.command(&[b"SET", b"live", b"1"]), b"+OK\r\n");
    wait_for("live write", || {
        reader.command(&[b"GET", b"live"]) == b"$1\r\n1\r\n"
    });
    assert_eq!(writer.command(&[b"APPEND", b"live", b"23"]), b":3\r\n");
    wait_for("append", || {
        reader.command(&[b"GET", b"live"]) == b"$3\r\n123\r\n"
    });
    assert_eq!(writer.command(&[b"DEL", b"live"]), b":1\r\n");
    wait_for("delete", || {
        reader.command(&[b"EXISTS", b"live"]) == b":0\r\n"
    });

    // Read-only enforcement covers every write path and keeps reads working.
    for arguments in [
        [b"SET".as_slice(), b"k", b"v"].as_slice(),
        [b"DEL".as_slice(), b"k"].as_slice(),
        [b"FLUSHALL".as_slice()].as_slice(),
        [b"EXPIRE".as_slice(), b"string", b"10"].as_slice(),
    ] {
        assert_eq!(reader.command(arguments), READONLY, "{arguments:?}");
    }
    // Blocking writes are gated too (they bypass normal dispatch).
    for arguments in [
        [b"BLPOP".as_slice(), b"list", b"0"].as_slice(),
        [b"BRPOPLPUSH".as_slice(), b"list", b"other", b"0"].as_slice(),
        [b"BZPOPMIN".as_slice(), b"zset", b"0"].as_slice(),
    ] {
        assert_eq!(reader.command(arguments), READONLY, "{arguments:?}");
    }
    // INTERNAL: MULTI queues a write and EXEC rejects it as well.
    assert_eq!(reader.command(&[b"MULTI"]), b"+OK\r\n");
    assert_eq!(reader.command(&[b"SET", b"queued", b"1"]), b"+QUEUED\r\n");
    let exec = reader.command(&[b"EXEC"]);
    assert!(exec.starts_with(b"*1\r\n-READONLY"), "{exec:?}");
    assert_eq!(reader.bulk(&[b"GET", b"string"]), "value");

    // Status reporting on both sides.
    let role = reader.command(&[b"ROLE"]);
    assert_eq!(role.first(), Some(&b'*'), "{role:?}");
    assert!(
        role.windows(9).any(|window| window == b"$5\r\nslave"),
        "{role:?}"
    );
    let replica_info = reader.info_replication();
    assert!(replica_info.starts_with("# Replication\r\nrole:slave\r\n"));
    assert!(!replica_info.contains("connected_slaves"));
    let master_info = writer.info_replication();
    assert!(master_info.contains("role:master\r\n"), "{master_info}");
    assert!(
        master_info.contains("connected_slaves:1\r\n"),
        "{master_info}"
    );
    assert!(
        master_info.contains("slave0:ip=127.0.0.1,port="),
        "{master_info}"
    );
    assert!(master_info.contains("master_replid:"), "{master_info}");
    let master_role = writer.command(&[b"ROLE"]);
    assert!(
        master_role.windows(6).any(|window| window == b"master"),
        "{master_role:?}"
    );
    assert_eq!(writer.command(&[b"WAIT", b"1", b"0"]), b":1\r\n");
    assert_eq!(writer.command(&[b"WAIT", b"0", b"0"]), b":0\r\n");
    assert!(popcount_lines(&master_info) >= 8);

    // No partial-resynchronisation surface was invented.
    for (arguments, expected) in [
        (
            [b"PSYNC".as_slice(), b"?", b"-1"].as_slice(),
            b"-ERR replication is not supported by this standalone server\r\n".as_slice(),
        ),
        (
            [b"SYNC".as_slice()].as_slice(),
            b"-ERR replication is not supported by this standalone server\r\n".as_slice(),
        ),
        (
            [b"REPLCONF".as_slice(), b"ACK", b"1"].as_slice(),
            b"-ERR replication is not supported by this standalone server\r\n".as_slice(),
        ),
        (
            [b"FAILOVER".as_slice()].as_slice(),
            b"-ERR replication is not supported by this standalone server\r\n".as_slice(),
        ),
    ] {
        assert_eq!(writer.command(arguments), expected, "{arguments:?}");
    }

    replica.shutdown().unwrap();
    primary.shutdown().unwrap();
}

#[test]
fn replica_detaches_and_reattaches_and_promotion_keeps_data() {
    let primary = start();
    let replica = start();
    let mut writer = Client::connect(&primary);
    let mut reader = Client::connect(&replica);

    assert_eq!(writer.command(&[b"SET", b"before", b"1"]), b"+OK\r\n");
    attach(&mut reader, &primary);
    wait_until_up(&mut reader);
    assert_eq!(reader.bulk(&[b"GET", b"before"]), "1");

    // A replica keeps serving reads but rejects writes.
    assert_eq!(reader.command(&[b"SET", b"lost", b"1"]), READONLY);

    assert_eq!(reader.command(&[b"REPLICAOF", b"NO", b"ONE"]), b"+OK\r\n");
    wait_for("detach", || {
        reader
            .info_replication()
            .starts_with("# Replication\r\nrole:master\r\n")
    });
    // Detached promotion keeps the current dataset and allows writes.
    assert_eq!(reader.bulk(&[b"GET", b"before"]), "1");
    assert_eq!(reader.command(&[b"SET", b"promoted", b"yes"]), b"+OK\r\n");

    // Re-attach to the same primary and full-resynchronise again.
    attach(&mut reader, &primary);
    wait_until_up(&mut reader);
    assert_eq!(reader.command(&[b"GET", b"promoted"]), b"$-1\r\n");
    assert_eq!(writer.command(&[b"SET", b"after", b"2"]), b"+OK\r\n");
    wait_for("post-reattach write", || {
        reader.command(&[b"GET", b"after"]) == b"$1\r\n2\r\n"
    });

    // Invalid master port and unknown host forms stay explicit errors.
    assert_eq!(
        reader.command(&[b"REPLICAOF", b"127.0.0.1", b"0"]),
        b"-ERR Invalid master port\r\n"
    );
    assert_eq!(
        reader.command(&[b"REPLICAOF", b"127.0.0.1", b"not-a-port"]),
        b"-ERR Invalid master port\r\n"
    );
    assert_eq!(
        reader.command(&[b"REPLICAOF", b"127.0.0.1"]),
        b"-ERR wrong number of arguments for 'replicaof' command\r\n"
    );
    assert_eq!(
        reader.command(&[b"SLAVEOF", b"NO"]),
        b"-ERR wrong number of arguments for 'slaveof' command\r\n"
    );

    replica.shutdown().unwrap();
    primary.shutdown().unwrap();
}

#[test]
fn replica_reconnects_and_full_resyncs_after_primary_restart() {
    let first = start();
    let replica = start();
    let mut writer = Client::connect(&first);
    let mut reader = Client::connect(&replica);

    assert_eq!(writer.command(&[b"SET", b"stable", b"first"]), b"+OK\r\n");
    let address = first.local_addr();
    assert_eq!(
        reader.command(&[
            b"REPLICAOF",
            address.ip().to_string().as_bytes(),
            address.port().to_string().as_bytes()
        ]),
        b"+OK\r\n"
    );
    wait_until_up(&mut reader);
    assert_eq!(reader.bulk(&[b"GET", b"stable"]), "first");

    first.shutdown().unwrap();
    wait_until_down(&mut reader);
    // Reads keep working from the last consistent state while the link is down.
    assert_eq!(reader.bulk(&[b"GET", b"stable"]), "first");
    assert_eq!(reader.command(&[b"SET", b"nope", b"1"]), READONLY);

    // A fresh primary with a different dataset must replace the replica's data.
    let second = start();
    let mut second_writer = Client::connect(&second);
    assert_eq!(
        second_writer.command(&[b"SET", b"second", b"primary"]),
        b"+OK\r\n"
    );
    let address = second.local_addr();
    assert_eq!(
        reader.command(&[
            b"REPLICAOF",
            address.ip().to_string().as_bytes(),
            address.port().to_string().as_bytes()
        ]),
        b"+OK\r\n"
    );
    wait_until_up(&mut reader);
    assert_eq!(reader.command(&[b"GET", b"stable"]), b"$-1\r\n");
    assert_eq!(reader.bulk(&[b"GET", b"second"]), "primary");
    assert_eq!(
        second_writer.command(&[b"SET", b"continued", b"1"]),
        b"+OK\r\n"
    );
    wait_for("continued stream", || {
        reader.command(&[b"GET", b"continued"]) == b"$1\r\n1\r\n"
    });

    replica.shutdown().unwrap();
    second.shutdown().unwrap();
}

#[test]
fn appendonly_primary_replay_converges_on_the_replica() {
    let dir = temp_dir("aof");
    let config = Config {
        appendonly: true,
        appendfsync: FsyncPolicy::Always,
        dir: dir.clone(),
        ..Config::default()
    };
    let first = start_with(config.clone());
    let replica = start();
    let mut writer = Client::connect(&first);
    let mut reader = Client::connect(&replica);

    for index in 0..20 {
        let key = format!("key-{index}");
        let value = format!("value-{index}");
        assert_eq!(
            writer.command(&[b"SET", key.as_bytes(), value.as_bytes()]),
            b"+OK\r\n"
        );
    }
    assert_eq!(writer.command(&[b"RPUSH", b"list", b"a", b"b"]), b":2\r\n");
    let address = first.local_addr();
    assert_eq!(
        reader.command(&[
            b"REPLICAOF",
            address.ip().to_string().as_bytes(),
            address.port().to_string().as_bytes()
        ]),
        b"+OK\r\n"
    );
    wait_until_up(&mut reader);
    assert_eq!(reader.bulk(&[b"GET", b"key-7"]), "value-7");

    // Restart the primary from its journal and re-point the replica.
    first.shutdown().unwrap();
    wait_until_down(&mut reader);
    let restarted = start_with(config);
    let mut restarted_writer = Client::connect(&restarted);
    assert_eq!(restarted_writer.bulk(&[b"GET", b"key-7"]), "value-7");
    let address = restarted.local_addr();
    assert_eq!(
        reader.command(&[
            b"REPLICAOF",
            address.ip().to_string().as_bytes(),
            address.port().to_string().as_bytes()
        ]),
        b"+OK\r\n"
    );
    wait_until_up(&mut reader);
    wait_for("replayed state", || {
        reader.bulk(&[b"GET", b"key-19"]) == "value-19"
    });
    assert_eq!(reader.command(&[b"LLEN", b"list"]), b":2\r\n");
    assert_eq!(restarted_writer.command(&[b"DEL", b"key-0"]), b":1\r\n");
    wait_for("live update after replay", || {
        reader.command(&[b"EXISTS", b"key-0"]) == b":0\r\n"
    });

    replica.shutdown().unwrap();
    restarted.shutdown().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_oversized_snapshot_keeps_the_replicas_last_consistent_state() {
    let primary = start_with(Config {
        replica_snapshot_max_bytes: 1024 * 1024,
        ..Config::default()
    });
    let replica = start();
    let mut writer = Client::connect(&primary);
    let mut reader = Client::connect(&replica);

    // Pre-existing replica data must survive a failed resynchronisation.
    assert_eq!(reader.command(&[b"SET", b"local", b"kept"]), b"+OK\r\n");
    let payload = vec![b'x'; 8 * 1024];
    for index in 0..200 {
        let key = format!("big-{index}");
        assert_eq!(
            writer.command(&[b"SET", key.as_bytes(), &payload]),
            b"+OK\r\n"
        );
    }
    let address = primary.local_addr();
    assert_eq!(
        reader.command(&[
            b"REPLICAOF",
            address.ip().to_string().as_bytes(),
            address.port().to_string().as_bytes()
        ]),
        b"+OK\r\n"
    );
    let info = wait_for_sync_error(&mut reader);
    // The replica never publishes a half-loaded dataset.
    assert_eq!(reader.bulk(&[b"GET", b"local"]), "kept");
    assert_eq!(reader.command(&[b"EXISTS", b"big-0"]), b":0\r\n");
    assert!(info.contains("master_link_status:down\r\n"), "{info}");

    reader.shutdown_connections_only();
    replica.shutdown().unwrap();
    primary.shutdown().unwrap();
}

#[test]
fn a_replica_that_stops_reading_is_disconnected_within_the_declared_bound() {
    let primary = start_with(Config {
        write_stall_timeout: Some(Duration::from_millis(500)),
        ..Config::default()
    });
    let mut writer = Client::connect(&primary);

    // Handshake without ever draining the stream.
    let mut slow = TcpStream::connect(primary.local_addr()).unwrap();
    slow.set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    slow.set_write_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut request = Vec::new();
    encode_request(&[b"RREPLSYNC", b"6390"], &mut request);
    slow.write_all(&request).unwrap();
    let mut line = Vec::new();
    let mut byte = [0u8];
    loop {
        slow.read_exact(&mut byte).unwrap();
        line.push(byte[0]);
        if line.ends_with(b"\r\n") {
            break;
        }
    }
    assert!(
        String::from_utf8_lossy(&line).starts_with("+FULLRESYNC "),
        "{}",
        String::from_utf8_lossy(&line)
    );
    // Fill the bounded sink (16 MiB of queued stream chunks) and the socket
    // buffers. 4,000 x 8 KiB writes are ~33 MiB of stream, so the primary cannot
    // absorb the backlog no matter how large the loopback buffers are.
    let payload = vec![b'y'; 8 * 1024];
    for index in 0..4000 {
        let key = format!("slow-{index}");
        assert_eq!(
            writer.command(&[b"SET", key.as_bytes(), &payload]),
            b"+OK\r\n"
        );
    }
    let mut sink = Vec::new();
    let mut buffer = [0u8; 64 * 1024];
    slow.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    // A read timeout only means the primary has not written more yet; the
    // connection must close (overflow, or the 500 ms write-stall deadline) well
    // inside this generous CI deadline.
    let deadline = Instant::now() + Duration::from_secs(30);
    let closed = loop {
        match slow.read(&mut buffer) {
            Ok(0) => break true,
            Ok(size) => {
                sink.extend_from_slice(&buffer[..size]);
                assert!(sink.len() < 128 * 1024 * 1024, "primary never closed");
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::Interrupted
                ) =>
            {
                assert!(
                    Instant::now() < deadline,
                    "primary kept a non-reading replica link open"
                );
            }
            Err(error) => panic!("read failed before close: {error}"),
        }
    };
    assert!(closed);

    primary.shutdown().unwrap();
}

#[test]
fn replication_requires_an_authenticated_handshake() {
    let primary = start_with(Config {
        requirepass: Some(b"replication-secret".to_vec()),
        ..Config::default()
    });
    let replica = start();
    let mut reader = Client::connect(&replica);
    let address = primary.local_addr();
    assert_eq!(
        reader.command(&[
            b"REPLICAOF",
            address.ip().to_string().as_bytes(),
            address.port().to_string().as_bytes()
        ]),
        b"+OK\r\n"
    );
    let info = wait_for_sync_error(&mut reader);
    assert!(info.contains("master_link_status:down\r\n"), "{info}");
    assert!(info.contains("NOAUTH"), "{info}");
    replica.shutdown().unwrap();
    primary.shutdown().unwrap();

    // The same primary accepts a replica configured with the password.
    let primary = start_with(Config {
        requirepass: Some(b"replication-secret".to_vec()),
        ..Config::default()
    });
    let replica = start_with(Config {
        masterauth: Some(b"replication-secret".to_vec()),
        ..Config::default()
    });
    let mut writer = Client::connect(&primary);
    assert_eq!(
        writer.command(&[b"AUTH", b"replication-secret"]),
        b"+OK\r\n"
    );
    assert_eq!(writer.command(&[b"SET", b"secured", b"1"]), b"+OK\r\n");
    let mut reader = Client::connect(&replica);
    let address = primary.local_addr();
    assert_eq!(
        reader.command(&[
            b"REPLICAOF",
            address.ip().to_string().as_bytes(),
            address.port().to_string().as_bytes()
        ]),
        b"+OK\r\n"
    );
    wait_until_up(&mut reader);
    assert_eq!(reader.bulk(&[b"GET", b"secured"]), "1");
    replica.shutdown().unwrap();
    primary.shutdown().unwrap();
}

impl Client {
    fn shutdown_connections_only(self) {
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }
}

#[test]
fn tls_replica_full_sync_live_stream_and_reconnect() {
    let secret = b"tls-replica-secret";
    let primary = start_tls_with(Config {
        requirepass: Some(secret.to_vec()),
        ..Config::default()
    });
    let mut writer = Client::connect(&primary);
    assert_eq!(writer.command(&[b"AUTH", secret]), b"+OK\r\n");
    assert_eq!(writer.command(&[b"SET", b"before", b"tls"]), b"+OK\r\n");
    assert_eq!(writer.command(&[b"RPUSH", b"list", b"a", b"b"]), b":2\r\n");

    let replica = start_with(Config {
        masterauth: Some(secret.to_vec()),
        replica_tls_ca_file: Some(fixture("ca.crt")),
        ..Config::default()
    });
    let mut reader = Client::connect(&replica);
    attach_to(&mut reader, primary.tls_local_addr().unwrap());
    wait_until_up(&mut reader);
    assert_eq!(reader.bulk(&[b"GET", b"before"]), "tls");
    assert_eq!(reader.command(&[b"LLEN", b"list"]), b":2\r\n");
    assert_eq!(reader.command(&[b"SET", b"local", b"no"]), READONLY);

    assert_eq!(writer.command(&[b"SET", b"live", b"1"]), b"+OK\r\n");
    wait_for("TLS live write", || {
        reader.command(&[b"GET", b"live"]) == b"$1\r\n1\r\n"
    });

    primary.shutdown().unwrap();
    wait_until_down(&mut reader);
    assert_eq!(reader.bulk(&[b"GET", b"before"]), "tls");

    let second = start_tls_with(Config {
        requirepass: Some(secret.to_vec()),
        ..Config::default()
    });
    let mut second_writer = Client::connect(&second);
    assert_eq!(second_writer.command(&[b"AUTH", secret]), b"+OK\r\n");
    assert_eq!(
        second_writer.command(&[b"SET", b"second", b"primary"]),
        b"+OK\r\n"
    );
    attach_to(&mut reader, second.tls_local_addr().unwrap());
    wait_until_up(&mut reader);
    assert_eq!(reader.command(&[b"GET", b"before"]), b"$-1\r\n");
    assert_eq!(reader.bulk(&[b"GET", b"second"]), "primary");
    assert_eq!(
        second_writer.command(&[b"SET", b"continued", b"1"]),
        b"+OK\r\n"
    );
    wait_for("TLS reconnected live stream", || {
        reader.command(&[b"GET", b"continued"]) == b"$1\r\n1\r\n"
    });

    replica.shutdown().unwrap();
    second.shutdown().unwrap();
}

#[test]
fn tls_replica_rejects_wrong_name_and_untrusted_ca_without_publishing() {
    let primary = start_tls_with(Config::default());
    let mut writer = Client::connect(&primary);
    assert_eq!(writer.command(&[b"SET", b"remote", b"secret"]), b"+OK\r\n");
    let address = primary.tls_local_addr().unwrap();

    let wrong_name = start_with(Config {
        replica_tls_ca_file: Some(fixture("ca.crt")),
        replica_tls_server_name: Some("alt.test".into()),
        ..Config::default()
    });
    let mut wrong_reader = Client::connect(&wrong_name);
    assert_eq!(
        wrong_reader.command(&[b"SET", b"local", b"kept"]),
        b"+OK\r\n"
    );
    attach_to(&mut wrong_reader, address);
    let error = wait_for_sync_error(&mut wrong_reader);
    assert!(error.contains("TLS handshake failed"), "{error}");
    assert!(error.contains("master_link_status:down\r\n"), "{error}");
    assert_eq!(wrong_reader.bulk(&[b"GET", b"local"]), "kept");
    assert_eq!(wrong_reader.command(&[b"EXISTS", b"remote"]), b":0\r\n");
    wrong_name.shutdown().unwrap();

    let untrusted = start_with(Config {
        replica_tls_ca_file: Some(fixture("untrusted-ca.crt")),
        replica_tls_server_name: Some("localhost".into()),
        ..Config::default()
    });
    let mut untrusted_reader = Client::connect(&untrusted);
    assert_eq!(
        untrusted_reader.command(&[b"SET", b"local", b"kept"]),
        b"+OK\r\n"
    );
    attach_to(&mut untrusted_reader, address);
    let error = wait_for_sync_error(&mut untrusted_reader);
    assert!(error.contains("TLS handshake failed"), "{error}");
    assert!(error.contains("master_link_status:down\r\n"), "{error}");
    assert_eq!(untrusted_reader.bulk(&[b"GET", b"local"]), "kept");
    assert_eq!(untrusted_reader.command(&[b"EXISTS", b"remote"]), b":0\r\n");
    untrusted.shutdown().unwrap();
    primary.shutdown().unwrap();
}

#[test]
fn tls_replica_never_sends_credentials_before_verification_or_retries_plaintext() {
    let secret = b"top-secret-replica-credential";
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (sender, receiver) = mpsc::channel();
    let server = std::thread::spawn(move || {
        for index in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut bytes = vec![0u8; 2048];
            let read = stream.read(&mut bytes).unwrap_or(0);
            sender.send((index, bytes[..read].to_vec())).unwrap();
        }
    });
    let replica = start_with(Config {
        masterauth: Some(secret.to_vec()),
        replica_tls_ca_file: Some(fixture("ca.crt")),
        replica_tls_server_name: Some("localhost".into()),
        ..Config::default()
    });
    let mut reader = Client::connect(&replica);
    attach_to(&mut reader, address);
    for index in 0..2 {
        let (got, bytes) = receiver
            .recv_timeout(Duration::from_secs(10))
            .expect("worker must retry");
        assert_eq!(got, index);
        assert_eq!(bytes.first(), Some(&0x16), "expected TLS record: {bytes:?}");
        assert!(!bytes.windows(4).any(|part| part == b"AUTH"), "{bytes:?}");
        assert!(
            !bytes.windows(8).any(|part| part == b"RREPLSYNC"),
            "{bytes:?}"
        );
        assert!(
            !bytes
                .windows(secret.len())
                .any(|part| part == secret.as_slice()),
            "credentials leaked before TLS verification"
        );
    }
    let info = wait_for_sync_error(&mut reader);
    assert!(info.contains("TLS handshake failed"), "{info}");
    assert!(
        !info.contains(std::str::from_utf8(secret).unwrap()),
        "{info}"
    );
    replica.shutdown().unwrap();
    server.join().unwrap();
}

#[test]
fn tls_replica_stalled_handshake_is_bounded_and_keeps_previous_data() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (sender, receiver) = mpsc::channel();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        let mut bytes = [0u8; 2048];
        let read = stream.read(&mut bytes).unwrap_or(0);
        sender.send(bytes[..read].to_vec()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(6);
        loop {
            let mut discard = [0u8; 1024];
            match stream.read(&mut discard) {
                Ok(0) => break,
                Ok(_) => {}
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock
                            | std::io::ErrorKind::TimedOut
                            | std::io::ErrorKind::Interrupted
                    ) =>
                {
                    if Instant::now() >= deadline {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    let replica = start_with(Config {
        replica_tls_ca_file: Some(fixture("ca.crt")),
        replica_tls_server_name: Some("localhost".into()),
        ..Config::default()
    });
    let mut reader = Client::connect(&replica);
    assert_eq!(reader.command(&[b"SET", b"local", b"kept"]), b"+OK\r\n");
    let started = Instant::now();
    attach_to(&mut reader, address);
    let error = wait_for_sync_error(&mut reader);
    let elapsed = started.elapsed();
    assert!(error.contains("TLS handshake timed out"), "{error}");
    assert!(error.contains("master_link_status:down\r\n"), "{error}");
    assert!(
        elapsed >= Duration::from_millis(1200) && elapsed < Duration::from_secs(5),
        "stalled handshake was not bounded: {elapsed:?}"
    );
    let hello = receiver
        .recv_timeout(Duration::from_secs(3))
        .expect("ClientHello");
    assert_eq!(hello.first(), Some(&0x16), "{hello:?}");
    assert_eq!(reader.bulk(&[b"GET", b"local"]), "kept");
    assert_eq!(reader.command(&[b"EXISTS", b"remote"]), b":0\r\n");
    replica.shutdown().unwrap();
    server.join().unwrap();
}

#[test]
fn replication_tls_configuration_is_validated_before_bind() {
    let valid = Config {
        replica_tls_ca_file: Some(fixture("ca.crt")),
        replica_tls_server_name: Some("localhost".into()),
        ..Config::default()
    };
    valid.validate().unwrap();
    assert!(
        Config {
            replica_tls_server_name: Some("localhost".into()),
            ..Config::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        Config {
            replica_tls_ca_file: Some(PathBuf::new()),
            ..Config::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        Config {
            replica_tls_ca_file: Some(fixture("ca.crt")),
            replica_tls_server_name: Some("not a name".into()),
            ..Config::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        Config {
            replica_tls_ca_file: Some(fixture("missing-ca.crt")),
            ..Config::default()
        }
        .validate()
        .is_err()
    );
    let directory = temp_dir("tls-config");
    let empty = directory.join("empty.crt");
    std::fs::write(&empty, b"").unwrap();
    assert!(
        Config {
            replica_tls_ca_file: Some(empty),
            ..Config::default()
        }
        .validate()
        .is_err()
    );
    let binary = env!("CARGO_BIN_EXE_rillcache");
    let accepted = Command::new(binary)
        .args(["--check-config", "--replica-tls-ca-file"])
        .arg(fixture("ca.crt"))
        .args(["--replica-tls-server-name", "127.0.0.1"])
        .output()
        .unwrap();
    assert!(accepted.status.success(), "{accepted:?}");
    for arguments in [
        vec![
            "--check-config".to_string(),
            "--replica-tls-server-name".into(),
            "localhost".into(),
        ],
        vec![
            "--check-config".to_string(),
            "--replica-tls-ca-file".into(),
            directory.join("missing.crt").to_string_lossy().into_owned(),
        ],
        vec![
            "--check-config".to_string(),
            "--replica-tls-ca-file".into(),
            fixture("untrusted-ca.crt").to_string_lossy().into_owned(),
            "--replica-tls-server-name".into(),
            "bad name!".into(),
        ],
    ] {
        let output = Command::new(binary).args(arguments).output().unwrap();
        assert!(!output.status.success(), "{output:?}");
    }
    let _ = std::fs::remove_dir_all(&directory);
}
