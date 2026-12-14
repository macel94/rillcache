#![forbid(unsafe_code)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use rillcache::protocol::encode_request;
use rillcache::{Config, Server, ServerHandle};

// ---------------------------------------------------------------------------
// RESP and server helpers
// ---------------------------------------------------------------------------

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "rillcache-rdb-{label}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn test_workers() -> Option<usize> {
    match std::env::var("RILLCACHE_TEST_THREADS").as_deref() {
        Ok("0") | Err(_) => None,
        Ok("1") => Some(1),
        Ok("4") => Some(4),
        Ok("tokio") => None,
        Ok(value) => panic!("invalid test worker mode {value}"),
    }
}

fn start(dir: &Path, dbfilename: &str, owners: Option<usize>) -> ServerHandle {
    let workers = test_workers();
    Server::bind(Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        worker_threads: workers,
        storage_owners: owners,
        dir: dir.to_path_buf(),
        dbfilename: dbfilename.to_string(),
        ..Config::default()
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
    stream
}

fn read_line(stream: &mut TcpStream, output: &mut Vec<u8>) -> String {
    let mut line = Vec::new();
    loop {
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        if byte[0] == b'\n' {
            assert_eq!(line.pop(), Some(b'\r'));
            output.extend_from_slice(&line);
            output.extend_from_slice(b"\r\n");
            return String::from_utf8(line).unwrap();
        }
        line.push(byte[0]);
    }
}

fn read_frame(stream: &mut TcpStream, depth: usize) -> Vec<u8> {
    assert!(depth <= 16);
    let mut output = Vec::new();
    let mut prefix = [0];
    stream.read_exact(&mut prefix).unwrap();
    output.push(prefix[0]);
    match prefix[0] {
        b'+' | b'-' | b':' => {
            read_line(stream, &mut output);
        }
        b'$' => {
            let length = read_line(stream, &mut output).parse::<i64>().unwrap();
            if length >= 0 {
                let mut body = vec![0; length as usize + 2];
                stream.read_exact(&mut body).unwrap();
                assert!(body.ends_with(b"\r\n"));
                output.extend_from_slice(&body);
            }
        }
        b'*' => {
            let count = read_line(stream, &mut output).parse::<i64>().unwrap();
            if count >= 0 {
                for _ in 0..count {
                    output.extend_from_slice(&read_frame(stream, depth + 1));
                }
            }
        }
        other => panic!("unexpected RESP prefix {other:?}"),
    }
    output
}

fn command(stream: &mut TcpStream, args: &[&[u8]]) -> Vec<u8> {
    let mut request = Vec::new();
    encode_request(args, &mut request);
    stream.write_all(&request).unwrap();
    read_frame(stream, 0)
}

fn expect(stream: &mut TcpStream, args: &[&[u8]], expected: &[u8]) {
    assert_eq!(command(stream, args), expected, "{args:?}");
}

/// Shutdown is acknowledged by closing the connection, not by a reply.
fn shutdown(stream: &mut TcpStream, args: &[&[u8]]) {
    let mut request = Vec::new();
    encode_request(args, &mut request);
    stream.write_all(&request).unwrap();
    let mut discarded = Vec::new();
    let _ = stream.read_to_end(&mut discarded);
}

fn integer(reply: &[u8]) -> i64 {
    assert_eq!(reply.first(), Some(&b':'), "{reply:?}");
    std::str::from_utf8(&reply[1..reply.len() - 2])
        .unwrap()
        .parse()
        .unwrap()
}

fn bulk(reply: &[u8]) -> Option<&[u8]> {
    assert_eq!(reply.first(), Some(&b'$'), "{reply:?}");
    let end = reply
        .windows(2)
        .position(|window| window == b"\r\n")
        .unwrap();
    let length: i64 = std::str::from_utf8(&reply[1..end])
        .unwrap()
        .parse()
        .unwrap();
    if length < 0 {
        return None;
    }
    let start = end + 2;
    Some(&reply[start..start + length as usize])
}

fn info_field<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        line.strip_prefix(name)?
            .strip_prefix(':')
            .map(|value| value.trim_end_matches('\r'))
    })
}

fn info(stream: &mut TcpStream) -> String {
    let reply = command(stream, &[b"INFO", b"persistence"]);
    String::from_utf8(bulk(&reply).unwrap().to_vec()).unwrap()
}

fn wait_for_bgsave(stream: &mut TcpStream) -> String {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let text = info(stream);
        if info_field(&text, "rdb_bgsave_in_progress") == Some("0") {
            return text;
        }
        assert!(Instant::now() < deadline, "background save hung: {text}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

// ---------------------------------------------------------------------------
// Minimal RDB key scanner (independent of the implementation under test)
// ---------------------------------------------------------------------------

const CRC64_POLY_REFLECTED: u64 = 0x95ac_9329_ac4b_c9b5;

fn crc64(bytes: &[u8]) -> u64 {
    let mut table = [0u64; 256];
    for (index, entry) in table.iter_mut().enumerate() {
        let mut value = index as u64;
        for _ in 0..8 {
            value = if value & 1 == 1 {
                (value >> 1) ^ CRC64_POLY_REFLECTED
            } else {
                value >> 1
            };
        }
        *entry = value;
    }
    let mut crc = 0u64;
    for byte in bytes {
        crc = table[((crc ^ u64::from(*byte)) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> &'a [u8] {
        let end = self.at.checked_add(count).expect("length overflow");
        let value = &self.bytes[self.at..end];
        self.at = end;
        value
    }

    fn byte(&mut self) -> u8 {
        self.take(1)[0]
    }

    fn len(&mut self) -> usize {
        let first = self.byte();
        match first >> 6 {
            0 => usize::from(first & 0x3F),
            1 => (usize::from(first & 0x3F) << 8) | usize::from(self.byte()),
            2 if first == 0x80 => {
                let raw: [u8; 4] = self.take(4).try_into().unwrap();
                u32::from_be_bytes(raw) as usize
            }
            other => panic!("unsupported length encoding {other:#04x}"),
        }
    }

    fn string(&mut self) -> Vec<u8> {
        let len = self.len();
        self.take(len).to_vec()
    }

    fn score(&mut self) {
        let tag = self.byte();
        if !matches!(tag, 253..=255) {
            self.take(usize::from(tag));
        }
    }
}

/// Return each encoded key with its absolute expiry and type byte while
/// verifying the header, footer and CRC64. This is deliberately independent of
/// the server code so a format regression cannot pass its own test.
fn scan_snapshot(bytes: &[u8]) -> Vec<(Vec<u8>, Option<i64>, u8)> {
    assert!(bytes.len() > 18);
    assert_eq!(&bytes[..9], b"REDIS0009");
    assert_eq!(crc64(&bytes[..bytes.len() - 8]), {
        let mut raw = [0u8; 8];
        raw.copy_from_slice(&bytes[bytes.len() - 8..]);
        u64::from_le_bytes(raw)
    });
    let mut reader = Reader { bytes, at: 9 };
    let mut records = Vec::new();
    let mut expires = None;
    loop {
        match reader.byte() {
            0xFF => break,
            0xFE => assert_eq!(reader.len(), 0),
            0xFC => {
                let raw: [u8; 8] = reader.take(8).try_into().unwrap();
                expires = Some(i64::from_le_bytes(raw));
            }
            ty => {
                let key = reader.string();
                match ty {
                    0 => {
                        reader.string();
                    }
                    1 | 2 => {
                        let count = reader.len();
                        for _ in 0..count {
                            reader.string();
                        }
                    }
                    3 => {
                        let count = reader.len();
                        for _ in 0..count {
                            reader.string();
                            reader.score();
                        }
                    }
                    4 => {
                        let count = reader.len();
                        for _ in 0..count {
                            reader.string();
                            reader.string();
                        }
                    }
                    other => panic!("unexpected RDB type {other}"),
                }
                records.push((key, expires.take(), ty));
            }
        }
    }
    let _checksum = reader.take(8);
    assert_eq!(reader.at, bytes.len(), "trailing bytes after checksum");
    records
}

fn scan_file(path: &Path) -> Vec<(Vec<u8>, Option<i64>, u8)> {
    scan_snapshot(&std::fs::read(path).unwrap())
}

// ---------------------------------------------------------------------------
// Export, status and fidelity
// ---------------------------------------------------------------------------

#[test]
fn save_writes_one_loadable_snapshot_and_reports_persistence_status() {
    let dir = temp_dir("save");
    let server = start(&dir, "dump.rdb", None);
    let mut stream = connect(&server);
    expect(
        &mut stream,
        &[b"SET", b"bin\0\xff", b"\0\xff\r\n"],
        b"+OK\r\n",
    );
    expect(&mut stream, &[b"SET", b"empty", b""], b"+OK\r\n");
    expect(&mut stream, &[b"SET", b"integer", b"00123"], b"+OK\r\n");
    expect(
        &mut stream,
        &[b"RPUSH", b"list", b"a", b"", b"c"],
        b":3\r\n",
    );
    expect(&mut stream, &[b"SADD", b"set", b"a", b"b"], b":2\r\n");
    expect(
        &mut stream,
        &[b"HSET", b"hash", b"field", b"value", b"\0", b""],
        b":2\r\n",
    );
    expect(
        &mut stream,
        &[
            b"ZADD", b"zset", b"1.5", b"m", b"+inf", b"inf", b"0", b"zero",
        ],
        b":3\r\n",
    );
    let deadline = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64)
        + 3_600_000;
    expect(
        &mut stream,
        &[
            b"SET",
            b"ttl",
            b"v",
            b"PXAT",
            deadline.to_string().as_bytes(),
        ],
        b"+OK\r\n",
    );
    expect(
        &mut stream,
        &[b"SET", b"gone", b"v", b"PXAT", b"1"],
        b"+OK\r\n",
    );

    let before = integer(&command(&mut stream, &[b"LASTSAVE"]));
    assert_eq!(command(&mut stream, &[b"SAVE"]), b"+OK\r\n");
    let after = integer(&command(&mut stream, &[b"LASTSAVE"]));
    assert!(after >= before);
    assert!(after > 0);

    let path = dir.join("dump.rdb");
    let records = scan_file(&path);
    let keys: Vec<&[u8]> = records.iter().map(|(key, _, _)| key.as_slice()).collect();
    assert!(keys.contains(&b"bin\0\xff".as_slice()));
    assert!(keys.contains(&b"empty".as_slice()));
    assert!(keys.contains(&b"list".as_slice()));
    assert!(keys.contains(&b"set".as_slice()));
    assert!(keys.contains(&b"hash".as_slice()));
    assert!(keys.contains(&b"zset".as_slice()));
    assert!(keys.contains(&b"ttl".as_slice()));
    assert!(!keys.contains(&b"gone".as_slice()));
    let ttl = records
        .iter()
        .find(|(key, _, _)| key.as_slice() == b"ttl")
        .unwrap();
    assert_eq!(ttl.1, Some(deadline));

    let config_dir = command(&mut stream, &[b"CONFIG", b"GET", b"dir"]);
    let dir_text = dir.to_string_lossy();
    assert_eq!(
        config_dir,
        format!("*2\r\n$3\r\ndir\r\n${}\r\n{dir_text}\r\n", dir_text.len()).into_bytes()
    );
    let config_name = command(&mut stream, &[b"CONFIG", b"GET", b"dbfilename"]);
    assert_eq!(
        config_name,
        b"*2\r\n$10\r\ndbfilename\r\n$8\r\ndump.rdb\r\n"
    );

    let text = info(&mut stream);
    assert_eq!(info_field(&text, "rdb_bgsave_in_progress"), Some("0"));
    assert_eq!(info_field(&text, "rdb_last_bgsave_status"), Some("ok"));
    assert_eq!(
        info_field(&text, "rdb_last_save_time"),
        Some(after.to_string().as_str())
    );
    assert_eq!(info_field(&text, "rdb_current_bgsave_time_sec"), Some("-1"));

    // A second save replaces the file atomically and leaves no staging file.
    expect(&mut stream, &[b"SET", b"extra", b"v"], b"+OK\r\n");
    assert_eq!(command(&mut stream, &[b"SAVE"]), b"+OK\r\n");
    assert!(
        scan_file(&path)
            .iter()
            .any(|(key, _, _)| key.as_slice() == b"extra")
    );
    let staging: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp."))
        .collect();
    assert!(staging.is_empty(), "temporary snapshot was not removed");
    drop(stream);
    server.shutdown().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn background_save_serves_mutations_and_publishes_on_completion() {
    let dir = temp_dir("bgsave");
    let server = start(&dir, "dump.rdb", None);
    let mut stream = connect(&server);
    for index in 0..256 {
        let key = format!("k{index}");
        expect(&mut stream, &[b"SET", key.as_bytes(), b"value"], b"+OK\r\n");
    }
    assert_eq!(
        command(&mut stream, &[b"BGSAVE"]),
        b"+Background saving started\r\n"
    );
    // The server must still accept writes while the writer runs.
    expect(&mut stream, &[b"SET", b"during", b"yes"], b"+OK\r\n");
    let text = wait_for_bgsave(&mut stream);
    assert_eq!(info_field(&text, "rdb_last_bgsave_status"), Some("ok"));
    assert!(dir.join("dump.rdb").exists());

    // A second request while the first is active may be refused; SCHEDULE keeps
    // the documented scheduled reply. Both are valid Redis replies.
    let second = command(&mut stream, &[b"BGSAVE"]);
    assert!(
        second == b"+Background saving started\r\n"
            || second == b"-ERR Background save already in progress\r\n",
        "{second:?}"
    );
    let scheduled = command(&mut stream, &[b"BGSAVE", b"SCHEDULE"]);
    assert!(
        scheduled == b"+Background saving scheduled\r\n"
            || scheduled == b"+Background saving started\r\n",
        "{scheduled:?}"
    );
    wait_for_bgsave(&mut stream);
    // A scheduled worker can be published between the INFO poll and the next
    // command; retry only the documented "in progress" reply, bounded.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let reply = command(&mut stream, &[b"SAVE"]);
        if reply == b"+OK\r\n" {
            break;
        }
        assert!(
            reply == b"-ERR Background save already in progress\r\n",
            "{reply:?}"
        );
        assert!(Instant::now() < deadline, "background save never finished");
        std::thread::sleep(Duration::from_millis(5));
    }
    let records = scan_file(&dir.join("dump.rdb"));
    assert!(
        records
            .iter()
            .any(|(key, _, _)| key.as_slice() == b"during")
    );
    drop(stream);
    server.shutdown().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn unsupported_values_fail_closed_and_preserve_the_previous_dump() {
    let dir = temp_dir("refuse");
    let server = start(&dir, "dump.rdb", None);
    let mut stream = connect(&server);
    expect(&mut stream, &[b"SET", b"k", b"v"], b"+OK\r\n");
    assert_eq!(command(&mut stream, &[b"SAVE"]), b"+OK\r\n");
    let baseline = std::fs::read(dir.join("dump.rdb")).unwrap();

    let stream_id = command(&mut stream, &[b"XADD", b"stream", b"*", b"field", b"value"]);
    assert_eq!(stream_id.first(), Some(&b'$'), "{stream_id:?}");
    let reply = command(&mut stream, &[b"SAVE"]);
    assert!(
        reply.starts_with(b"-ERR SAVE failed: RDB export does not support stream values"),
        "{reply:?}"
    );
    assert_eq!(std::fs::read(dir.join("dump.rdb")).unwrap(), baseline);

    expect(&mut stream, &[b"DEL", b"stream"], b":1\r\n");
    expect(&mut stream, &[b"HSET", b"hash", b"f", b"v"], b":1\r\n");
    expect(
        &mut stream,
        &[b"HPEXPIRE", b"hash", b"100000", b"FIELDS", b"1", b"f"],
        b"*1\r\n:1\r\n",
    );
    let reply = command(&mut stream, &[b"SAVE"]);
    assert!(
        reply.starts_with(b"-ERR SAVE failed: RDB export does not support hash field expiration"),
        "{reply:?}"
    );
    assert_eq!(std::fs::read(dir.join("dump.rdb")).unwrap(), baseline);

    let reply = command(&mut stream, &[b"BGSAVE"]);
    assert!(
        reply.starts_with(b"-ERR BGSAVE failed: RDB export does not support hash field expiration"),
        "{reply:?}"
    );
    assert_eq!(std::fs::read(dir.join("dump.rdb")).unwrap(), baseline);
    drop(stream);
    server.shutdown().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn failed_destination_and_missing_directory_do_not_publish_or_lose_the_previous_dump() {
    let dir = temp_dir("destination");
    let missing = dir.join("missing");
    let server = start(&missing, "dump.rdb", None);
    let mut stream = connect(&server);
    expect(&mut stream, &[b"SET", b"k", b"v"], b"+OK\r\n");
    let reply = command(&mut stream, &[b"SAVE"]);
    assert!(reply.starts_with(b"-ERR SAVE failed:"), "{reply:?}");
    assert!(!missing.join("dump.rdb").exists());
    let text = info(&mut stream);
    assert_eq!(info_field(&text, "rdb_last_bgsave_status"), Some("ok"));
    drop(stream);
    server.shutdown().unwrap();

    // A destination that is a non-empty directory keeps its contents when the
    // rename fails, and no staging file is left behind.
    let other = temp_dir("rename-failure");
    std::fs::create_dir_all(other.join("dump.rdb")).unwrap();
    std::fs::write(other.join("dump.rdb/marker"), b"keep").unwrap();
    let server = start(&other, "dump.rdb", None);
    let mut stream = connect(&server);
    expect(&mut stream, &[b"SET", b"k", b"v"], b"+OK\r\n");
    let reply = command(&mut stream, &[b"SAVE"]);
    assert!(reply.starts_with(b"-ERR SAVE failed:"), "{reply:?}");
    assert_eq!(
        std::fs::read(other.join("dump.rdb/marker")).unwrap(),
        b"keep"
    );
    let staging: Vec<_> = std::fs::read_dir(&other)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp."))
        .collect();
    assert!(staging.is_empty());
    drop(stream);
    server.shutdown().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::remove_dir_all(&other).unwrap();
}

#[test]
fn save_inside_multi_is_rejected_at_queue_time_and_does_not_run() {
    let dir = temp_dir("multi");
    let server = start(&dir, "dump.rdb", None);
    let mut stream = connect(&server);
    expect(&mut stream, &[b"MULTI"], b"+OK\r\n");
    expect(&mut stream, &[b"SET", b"k", b"v"], b"+QUEUED\r\n");
    expect(
        &mut stream,
        &[b"SAVE"],
        b"-ERR SAVE is not allowed in transactions\r\n",
    );
    expect(
        &mut stream,
        &[b"EXEC"],
        b"-EXECABORT Transaction discarded because of previous errors.\r\n",
    );
    assert!(!dir.join("dump.rdb").exists());
    expect(&mut stream, &[b"GET", b"k"], b"$-1\r\n");
    drop(stream);
    server.shutdown().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn shutdown_save_publishes_before_stopping() {
    let dir = temp_dir("shutdown-save");
    let server = start(&dir, "dump.rdb", None);
    let mut stream = connect(&server);
    expect(&mut stream, &[b"SET", b"k", b"v"], b"+OK\r\n");
    shutdown(&mut stream, &[b"SHUTDOWN", b"SAVE"]);
    drop(stream);
    let _ = server.shutdown();
    let records = scan_file(&dir.join("dump.rdb"));
    assert!(records.iter().any(|(key, _, _)| key.as_slice() == b"k"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn dbfilename_validation_rejects_paths_and_empty_names() {
    for name in ["", ".", "..", "a/b", "a\\b"] {
        let result = Server::bind(Config {
            bind_addr: "127.0.0.1:0".parse().unwrap(),
            dbfilename: name.to_string(),
            ..Config::default()
        });
        assert!(result.is_err(), "dbfilename {name:?} must be rejected");
    }
}

#[cfg(unix)]
#[test]
fn multi_owner_save_gathers_every_owner_and_refuses_shutdown_save() {
    // `--storage-owners` is only the multi-owner router; fixed worker modes use
    // the single Store and are covered by the other save tests.
    if test_workers().is_some() {
        return;
    }
    let dir = temp_dir("multi-owner");
    let server = start(&dir, "dump.rdb", Some(2));
    let mut stream = connect(&server);
    let mut expected = Vec::new();
    for index in 0..64 {
        let key = format!("owner-{index}");
        expect(&mut stream, &[b"SET", key.as_bytes(), b"v"], b"+OK\r\n");
        expected.push(key.into_bytes());
    }
    assert_eq!(command(&mut stream, &[b"SAVE"]), b"+OK\r\n");
    let records = scan_file(&dir.join("dump.rdb"));
    let keys: Vec<Vec<u8>> = records.iter().map(|(key, _, _)| key.clone()).collect();
    expected.sort_unstable();
    let mut keys_sorted = keys.clone();
    keys_sorted.sort_unstable();
    assert_eq!(keys_sorted, expected);

    expect(
        &mut stream,
        &[b"SHUTDOWN", b"SAVE"],
        b"-ERR SHUTDOWN SAVE requires one storage owner; run SAVE then SHUTDOWN NOSAVE\r\n",
    );
    expect(&mut stream, &[b"PING"], b"+PONG\r\n");
    shutdown(&mut stream, &[b"SHUTDOWN", b"NOSAVE"]);
    drop(stream);
    let _ = server.shutdown();
    std::fs::remove_dir_all(&dir).unwrap();
}

// ---------------------------------------------------------------------------
// Pinned native native interop
// ---------------------------------------------------------------------------

fn pinned_binary(env_name: &str, directory: &str, filename: &str) -> Option<PathBuf> {
    if let Ok(path) = std::env::var(env_name) {
        let path = PathBuf::from(path);
        return path.is_file().then_some(path);
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut candidates = Vec::new();
    for base in ["target/competitors", "target/upstream"] {
        let Ok(entries) = std::fs::read_dir(root.join(base)) else {
            continue;
        };
        for entry in entries.flatten() {
            if !entry.file_name().to_string_lossy().starts_with(directory) {
                continue;
            }
            let path = entry.path().join("src").join(filename);
            if path.is_file() {
                candidates.push(path);
            }
        }
    }
    candidates.sort();
    candidates.pop()
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

struct Reference {
    child: Child,
    port: u16,
    dir: PathBuf,
}

impl Reference {
    fn spawn(binary: &Path, dir: &Path, port: u16) -> Self {
        let log = dir.join("reference.log");
        let child = Command::new(binary)
            .arg("--bind")
            .arg("127.0.0.1")
            .arg("--port")
            .arg(port.to_string())
            .arg("--dir")
            .arg(dir)
            .arg("--dbfilename")
            .arg("dump.rdb")
            .arg("--save")
            .arg("")
            .arg("--appendonly")
            .arg("no")
            .arg("--daemonize")
            .arg("no")
            .arg("--logfile")
            .arg(&log)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start pinned reference server");
        Self {
            child,
            port,
            dir: dir.to_path_buf(),
        }
    }

    fn connect(&self) -> TcpStream {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            match TcpStream::connect(("127.0.0.1", self.port)) {
                Ok(stream) => {
                    stream
                        .set_read_timeout(Some(Duration::from_secs(10)))
                        .unwrap();
                    stream
                        .set_write_timeout(Some(Duration::from_secs(10)))
                        .unwrap();
                    return stream;
                }
                Err(_) => {
                    assert!(
                        Instant::now() < deadline,
                        "reference did not accept connections; log: {}",
                        std::fs::read_to_string(self.dir.join("reference.log")).unwrap_or_default()
                    );
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        }
    }

    fn stop(mut self) {
        if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", self.port)) {
            let mut request = Vec::new();
            encode_request(&[b"SHUTDOWN", b"NOSAVE"], &mut request);
            let _ = stream.write_all(&request);
            let mut discarded = Vec::new();
            let _ = stream.read_to_end(&mut discarded);
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(_status) = self.child.try_wait().unwrap() {
                return;
            }
            assert!(Instant::now() < deadline, "reference did not stop");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn verify_reference_dataset(stream: &mut TcpStream) {
    assert_eq!(integer(&command(stream, &[b"DBSIZE"])), 8);
    assert_eq!(
        bulk(&command(stream, &[b"GET", b"bin\0\xff"])),
        Some(b"\0\xff\r\n".as_slice())
    );
    assert_eq!(
        bulk(&command(stream, &[b"GET", b"empty"])),
        Some(b"".as_slice())
    );
    assert_eq!(
        bulk(&command(stream, &[b"GET", b"integer"])),
        Some(b"00123".as_slice())
    );
    assert_eq!(
        command(stream, &[b"LRANGE", b"list", b"0", b"-1"]),
        b"*3\r\n$1\r\na\r\n$0\r\n\r\n$1\r\nc\r\n"
    );
    assert_eq!(integer(&command(stream, &[b"SCARD", b"set"])), 2);
    assert_eq!(integer(&command(stream, &[b"SISMEMBER", b"set", b"a"])), 1);
    assert_eq!(integer(&command(stream, &[b"SISMEMBER", b"set", b"b"])), 1);
    assert_eq!(
        bulk(&command(stream, &[b"HGET", b"hash", b"field"])),
        Some(b"value".as_slice())
    );
    assert_eq!(
        bulk(&command(stream, &[b"HGET", b"hash", b"\0"])),
        Some(b"".as_slice())
    );
    assert_eq!(
        bulk(&command(stream, &[b"ZSCORE", b"zset", b"m"])),
        Some(b"1.5".as_slice())
    );
    assert_eq!(
        bulk(&command(stream, &[b"ZSCORE", b"zset", b"inf"])),
        Some(b"inf".as_slice())
    );
    let ttl = integer(&command(stream, &[b"PTTL", b"ttl"]));
    assert!((3_000_000..=3_600_000).contains(&ttl), "PTTL {ttl}");
    assert_eq!(
        bulk(&command(stream, &[b"GET", b"ttl"])),
        Some(b"v".as_slice())
    );
}

#[test]
fn pinned_reference_servers_load_and_round_trip_the_snapshot() {
    let redis = pinned_binary("RILLCACHE_REDIS_SERVER", "redis-", "redis-server");
    let valkey = pinned_binary("RILLCACHE_VALKEY_SERVER", "valkey-", "valkey-server");
    let required = matches!(
        std::env::var("RILLCACHE_RDB_INTEROP").as_deref(),
        Ok("require") | Ok("1") | Ok("yes")
    );
    if required {
        assert!(
            redis.is_some() && valkey.is_some(),
            "RILLCACHE_RDB_INTEROP requires both pinned Redis and Valkey server binaries"
        );
    }
    if redis.is_none() && valkey.is_none() {
        assert!(
            !required,
            "RILLCACHE_RDB_INTEROP requires pinned Redis/Valkey server binaries"
        );
        eprintln!(
            "skipped: set RILLCACHE_REDIS_SERVER/RILLCACHE_VALKEY_SERVER or build target/competitors to run native RDB interop"
        );
        return;
    }

    let source = temp_dir("interop-source");
    let server = start(&source, "dump.rdb", None);
    let mut stream = connect(&server);
    expect(
        &mut stream,
        &[b"SET", b"bin\0\xff", b"\0\xff\r\n"],
        b"+OK\r\n",
    );
    expect(&mut stream, &[b"SET", b"empty", b""], b"+OK\r\n");
    expect(&mut stream, &[b"SET", b"integer", b"00123"], b"+OK\r\n");
    expect(
        &mut stream,
        &[b"RPUSH", b"list", b"a", b"", b"c"],
        b":3\r\n",
    );
    expect(&mut stream, &[b"SADD", b"set", b"a", b"b"], b":2\r\n");
    expect(
        &mut stream,
        &[b"HSET", b"hash", b"field", b"value", b"\0", b""],
        b":2\r\n",
    );
    expect(
        &mut stream,
        &[b"ZADD", b"zset", b"1.5", b"m", b"+inf", b"inf"],
        b":2\r\n",
    );
    let deadline = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64)
        + 3_600_000;
    expect(
        &mut stream,
        &[
            b"SET",
            b"ttl",
            b"v",
            b"PXAT",
            deadline.to_string().as_bytes(),
        ],
        b"+OK\r\n",
    );
    assert_eq!(command(&mut stream, &[b"SAVE"]), b"+OK\r\n");
    drop(stream);
    server.shutdown().unwrap();
    let snapshot = std::fs::read(source.join("dump.rdb")).unwrap();
    assert!(!scan_snapshot(&snapshot).is_empty());

    for (kind, binary) in [("redis", redis), ("valkey", valkey)] {
        let Some(binary) = binary else {
            continue;
        };
        let directory = temp_dir(&format!("interop-{kind}"));
        std::fs::copy(source.join("dump.rdb"), directory.join("dump.rdb")).unwrap();
        let port = free_port();
        let reference = Reference::spawn(&binary, &directory, port);
        {
            let mut stream = reference.connect();
            verify_reference_dataset(&mut stream);
            // Ask the reference to re-encode the same dataset, then restart it
            // from its own dump for the round trip.
            assert_eq!(command(&mut stream, &[b"SAVE"]), b"+OK\r\n");
        }
        reference.stop();
        let port = free_port();
        let reference = Reference::spawn(&binary, &directory, port);
        {
            let mut stream = reference.connect();
            verify_reference_dataset(&mut stream);
        }
        reference.stop();
        std::fs::remove_dir_all(&directory).unwrap();
    }
    std::fs::remove_dir_all(&source).unwrap();
}
