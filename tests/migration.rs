#![forbid(unsafe_code)]

//! Offline standard-AOF import contract: type/TTL fidelity, checkpoint resume,
//! destructive-command rejection and prefix verification.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rillcache::{Config, Server, ServerHandle};

fn aof_command(arguments: &[&[u8]]) -> Vec<u8> {
    let mut out = format!("*{}\r\n", arguments.len()).into_bytes();
    for argument in arguments {
        out.extend_from_slice(format!("${}\r\n", argument.len()).as_bytes());
        out.extend_from_slice(argument);
        out.extend_from_slice(b"\r\n");
    }
    out
}

fn aof(commands: &[&[&[u8]]]) -> Vec<u8> {
    let mut out = Vec::new();
    for command in commands {
        out.extend_from_slice(&aof_command(command));
    }
    out
}

fn temp_dir(label: &str) -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "rillcache-migration-{label}-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir(&path).unwrap();
    path
}

fn import(input: &Path, directory: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rillcache-migrate"))
        .args(["import", "--input"])
        .arg(input)
        .arg("--dir")
        .arg(directory)
        .output()
        .unwrap()
}

fn rdb_import(input: &Path, directory: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rillcache-migrate"))
        .args(["import-rdb", "--input"])
        .arg(input)
        .arg("--dir")
        .arg(directory)
        .output()
        .unwrap()
}

fn rdb_crc64(bytes: &[u8]) -> u64 {
    let mut table = [0u64; 256];
    for (index, slot) in table.iter_mut().enumerate() {
        let mut value = index as u64;
        for _ in 0..8 {
            value = if value & 1 == 1 {
                (value >> 1) ^ 0x95ac_9329_ac4b_c9b5
            } else {
                value >> 1
            };
        }
        *slot = value;
    }
    let mut crc = 0u64;
    for byte in bytes {
        crc = table[((crc ^ u64::from(*byte)) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc
}

fn rdb_len(out: &mut Vec<u8>, len: usize) {
    if len < 64 {
        out.push(len as u8);
    } else if len < (1 << 14) {
        out.push(0x40 | ((len >> 8) as u8));
        out.push((len & 0xFF) as u8);
    } else {
        out.push(0x80);
        out.extend_from_slice(&(len as u32).to_be_bytes());
    }
}

fn rdb_blob(out: &mut Vec<u8>, bytes: &[u8]) {
    rdb_len(out, bytes.len());
    out.extend_from_slice(bytes);
}

fn rdb_prefix() -> Vec<u8> {
    let mut out = b"REDIS0009".to_vec();
    out.push(0xFE);
    rdb_len(&mut out, 0);
    out
}

fn rdb_finish(mut body: Vec<u8>) -> Vec<u8> {
    body.push(0xFF);
    let crc = rdb_crc64(&body);
    body.extend_from_slice(&crc.to_le_bytes());
    body
}

fn bulk_text(reply: Vec<u8>) -> String {
    assert_eq!(reply.first(), Some(&b'$'), "{reply:?}");
    let header = reply.windows(2).position(|w| w == b"\r\n").unwrap();
    let length: usize = std::str::from_utf8(&reply[1..header])
        .unwrap()
        .parse()
        .unwrap();
    String::from_utf8(reply[header + 2..header + 2 + length].to_vec()).unwrap()
}

fn connect(server: &ServerHandle) -> TcpStream {
    let stream = TcpStream::connect(server.local_addr()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream
}

fn request(stream: &mut TcpStream, args: &[&[u8]]) -> Vec<u8> {
    stream.write_all(&aof_command(args)).unwrap();
    let mut prefix = [0];
    stream.read_exact(&mut prefix).unwrap();
    let mut reply = vec![prefix[0]];
    match prefix[0] {
        b'+' | b'-' | b':' => loop {
            let mut byte = [0];
            stream.read_exact(&mut byte).unwrap();
            reply.push(byte[0]);
            if reply.ends_with(b"\r\n") {
                break;
            }
        },
        b'$' => {
            let mut header = Vec::new();
            loop {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                header.push(byte[0]);
                if header.ends_with(b"\r\n") {
                    break;
                }
            }
            reply.extend_from_slice(&header);
            let length: i64 = std::str::from_utf8(&header[..header.len() - 2])
                .unwrap()
                .parse()
                .unwrap();
            if length >= 0 {
                let mut body = vec![0; length as usize + 2];
                stream.read_exact(&mut body).unwrap();
                reply.extend_from_slice(&body);
            }
        }
        other => panic!("unsupported reply prefix {other}"),
    }
    reply
}

#[test]
fn imports_types_binary_values_ttls_and_transaction_wrappers() {
    let root = temp_dir("types");
    let input = root.join("input.aof");
    let out = root.join("out");
    std::fs::create_dir(&out).unwrap();
    let stream = aof(&[
        &[b"SELECT", b"0"],
        &[b"SET", b"str", b"value"],
        &[b"SET", b"bin", b"\x00\xff"],
        &[b"HSET", b"hash", b"a", b"1", b"b", b"2"],
        &[b"RPUSH", b"list", b"x", b"y"],
        &[b"SADD", b"set", b"m", b"n"],
        &[b"ZADD", b"z", b"1", b"one", b"2", b"two"],
        &[b"PEXPIREAT", b"str", b"4102444800000"],
        &[b"MULTI"],
        &[b"INCR", b"counter"],
        &[b"EXEC"],
    ]);
    std::fs::write(&input, stream).unwrap();
    let output = import(&input, &out);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("imported 8 commands"));

    let server = Server::bind(Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        appendonly: true,
        dir: out.clone(),
        ..Config::default()
    })
    .unwrap()
    .spawn()
    .unwrap();
    let mut client = connect(&server);
    assert_eq!(request(&mut client, &[b"GET", b"str"]), b"$5\r\nvalue\r\n");
    assert_eq!(
        request(&mut client, &[b"GET", b"bin"]),
        b"$2\r\n\x00\xff\r\n"
    );
    assert_eq!(
        request(&mut client, &[b"HGET", b"hash", b"b"]),
        b"$1\r\n2\r\n"
    );
    assert_eq!(request(&mut client, &[b"LLEN", b"list"]), b":2\r\n");
    assert_eq!(
        request(&mut client, &[b"SISMEMBER", b"set", b"n"]),
        b":1\r\n"
    );
    assert_eq!(request(&mut client, &[b"SCARD", b"set"]), b":2\r\n");
    assert_eq!(request(&mut client, &[b"ZCARD", b"z"]), b":2\r\n");
    assert_eq!(request(&mut client, &[b"GET", b"counter"]), b"$1\r\n1\r\n");
    assert_eq!(request(&mut client, &[b"DBSIZE"]), b":7\r\n");
    let ttl = request(&mut client, &[b"TTL", b"str"]);
    assert!(ttl.starts_with(b":"), "{ttl:?}");
    assert_ne!(ttl, b":-1\r\n", "TTL was not imported");
    assert_ne!(ttl, b":-2\r\n", "key without TTL");
    drop(server);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn resumes_from_an_earlier_verified_prefix() {
    let root = temp_dir("resume");
    let input = root.join("input.aof");
    let out = root.join("out");
    std::fs::create_dir(&out).unwrap();
    let first = aof(&[&[b"SET", b"a", b"1"]]);
    let full = aof(&[
        &[b"SET", b"a", b"1"],
        &[b"INCR", b"a"],
        &[b"SET", b"b", b"2"],
    ]);
    std::fs::write(&input, &first).unwrap();
    let output = import(&input, &out);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    std::fs::write(&input, &full).unwrap();
    let output = import(&input, &out);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("imported 3 commands"));

    let server = Server::bind(Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        appendonly: true,
        dir: out.clone(),
        ..Config::default()
    })
    .unwrap()
    .spawn()
    .unwrap();
    let mut client = connect(&server);
    assert_eq!(request(&mut client, &[b"GET", b"a"]), b"$1\r\n2\r\n");
    assert_eq!(request(&mut client, &[b"GET", b"b"]), b"$1\r\n2\r\n");
    drop(server);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn rejects_admin_read_only_and_database_wide_commands() {
    for command in [
        vec![b"GET".as_slice(), b"k"],
        vec![b"CONFIG", b"SET", b"maxmemory", b"1"],
        vec![b"FLUSHALL"],
        vec![b"SELECT", b"1"],
    ] {
        let root = temp_dir("reject");
        let input = root.join("input.aof");
        let out = root.join("out");
        std::fs::create_dir(&out).unwrap();
        std::fs::write(&input, aof(&[&[b"SET", b"k", b"v"], &command])).unwrap();
        let output = import(&input, &out);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("unsupported or non-migration command")
                || stderr.contains("only SELECT 0 is supported"),
            "{stderr}"
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn rejects_a_checkpoint_whose_input_prefix_changed() {
    let root = temp_dir("crc");
    let input = root.join("input.aof");
    let out = root.join("out");
    std::fs::create_dir(&out).unwrap();
    std::fs::write(&input, aof(&[&[b"SET", b"a", b"1"]])).unwrap();
    assert!(import(&input, &out).status.success());
    std::fs::write(&input, aof(&[&[b"SET", b"a", b"9"]])).unwrap();
    let output = import(&input, &out);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("does not match the checkpoint CRC"),
        "{output:?}"
    );
    std::fs::remove_dir_all(root).unwrap();
}

fn round_trip_writer_export(command: &[u8], label: &str) {
    let root = temp_dir(label);
    let source = root.join("source");
    let out = root.join("out");
    std::fs::create_dir(&source).unwrap();
    std::fs::create_dir(&out).unwrap();

    let server = Server::bind(Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        dir: source.clone(),
        ..Config::default()
    })
    .unwrap()
    .spawn()
    .unwrap();
    let mut client = connect(&server);
    let deadline = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
        + 600_000;
    let deadline_text = deadline.to_string();
    assert_eq!(
        request(&mut client, &[b"SET", b"binary\0key", b"\xff\r\n\0"]),
        b"+OK\r\n"
    );
    assert_eq!(request(&mut client, &[b"SET", b"empty", b""]), b"+OK\r\n");
    assert_eq!(
        request(&mut client, &[b"RPUSH", b"list", b"first", b"", b"third"]),
        b":3\r\n"
    );
    assert_eq!(
        request(&mut client, &[b"SADD", b"set", b"b", b"a", b"\0"]),
        b":3\r\n"
    );
    assert_eq!(
        request(
            &mut client,
            &[b"HSET", b"hash", b"field", b"value", b"\0", b""]
        ),
        b":2\r\n"
    );
    assert_eq!(
        request(
            &mut client,
            &[
                b"ZADD", b"zset", b"1.5", b"m", b"2.25", b"a", b"-inf", b"neg", b"0", b"zero"
            ]
        ),
        b":4\r\n"
    );
    assert_eq!(
        request(
            &mut client,
            &[
                b"SET",
                b"expiring",
                b"soon",
                b"PXAT",
                deadline_text.as_bytes()
            ]
        ),
        b"+OK\r\n"
    );
    let save = request(&mut client, &[command]);
    assert_eq!(save.first(), Some(&b'+'), "{save:?}");
    let dump = source.join("dump.rdb");
    if command == b"BGSAVE" {
        let wait = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            let info = String::from_utf8_lossy(&request(&mut client, &[b"INFO", b"persistence"]))
                .into_owned();
            if dump.is_file()
                && info.contains("rdb_bgsave_in_progress:0\r\n")
                && info.contains("rdb_last_bgsave_status:ok\r\n")
            {
                break;
            }
            assert!(
                std::time::Instant::now() < wait,
                "BGSAVE did not finish: {info}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    assert!(dump.is_file(), "writer export did not produce dump.rdb");
    drop(client);
    server.shutdown().unwrap();

    let imported = rdb_import(&dump, &out);
    assert!(
        imported.status.success(),
        "rdb import failed: {}",
        String::from_utf8_lossy(&imported.stderr)
    );
    let stdout = String::from_utf8_lossy(&imported.stdout);
    assert!(stdout.contains("imported"), "{stdout}");

    let restart = |directory: &Path| {
        Server::bind(Config {
            bind_addr: "127.0.0.1:0".parse().unwrap(),
            appendonly: true,
            dir: directory.to_path_buf(),
            ..Config::default()
        })
        .unwrap()
        .spawn()
        .unwrap()
    };
    for attempt in 0..2 {
        let restored = restart(&out);
        let mut reader = connect(&restored);
        assert_eq!(
            request(&mut reader, &[b"GET", b"binary\0key"]),
            b"$4\r\n\xff\r\n\0\r\n",
            "{label} restart {attempt}"
        );
        assert_eq!(request(&mut reader, &[b"GET", b"empty"]), b"$0\r\n\r\n");
        assert_eq!(request(&mut reader, &[b"LLEN", b"list"]), b":3\r\n");
        assert_eq!(
            request(&mut reader, &[b"LINDEX", b"list", b"0"]),
            b"$5\r\nfirst\r\n"
        );
        assert_eq!(
            request(&mut reader, &[b"LINDEX", b"list", b"1"]),
            b"$0\r\n\r\n"
        );
        assert_eq!(
            request(&mut reader, &[b"LINDEX", b"list", b"2"]),
            b"$5\r\nthird\r\n"
        );
        assert_eq!(request(&mut reader, &[b"SCARD", b"set"]), b":3\r\n");
        assert_eq!(
            request(&mut reader, &[b"SISMEMBER", b"set", b"\0"]),
            b":1\r\n"
        );
        assert_eq!(
            request(&mut reader, &[b"HGET", b"hash", b"field"]),
            b"$5\r\nvalue\r\n"
        );
        assert_eq!(
            request(&mut reader, &[b"HGET", b"hash", b"\0"]),
            b"$0\r\n\r\n"
        );
        assert_eq!(request(&mut reader, &[b"ZCARD", b"zset"]), b":4\r\n");
        let score = bulk_text(request(&mut reader, &[b"ZSCORE", b"zset", b"m"]));
        assert_eq!(score.parse::<f64>().unwrap(), 1.5);
        let neg = bulk_text(request(&mut reader, &[b"ZSCORE", b"zset", b"neg"]));
        assert!(neg.parse::<f64>().unwrap().is_infinite() && neg.parse::<f64>().unwrap() < 0.0);
        assert_eq!(
            request(&mut reader, &[b"PEXPIRETIME", b"expiring"]),
            format!(":{deadline}\r\n").into_bytes()
        );
        assert_eq!(request(&mut reader, &[b"DBSIZE"]), b":7\r\n");
        drop(reader);
        restored.shutdown().unwrap();
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn round_trip_actual_save_and_bgsave_exports_through_conversion_and_restart() {
    round_trip_writer_export(b"SAVE", "rdb-save");
    round_trip_writer_export(b"BGSAVE", "rdb-bgsave");
}

#[test]
fn rdb_conversion_skips_expired_keys_and_preserves_live_deadlines() {
    let root = temp_dir("rdb-expired");
    let out = root.join("out");
    std::fs::create_dir(&out).unwrap();
    let mut rdb = rdb_prefix();
    let expired = 1_000i64;
    rdb.push(0xFC);
    rdb.extend_from_slice(&expired.to_le_bytes());
    rdb.push(0);
    rdb_blob(&mut rdb, b"old");
    rdb_blob(&mut rdb, b"gone");
    let deadline = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
        + 600_000;
    rdb.push(0xFC);
    rdb.extend_from_slice(&deadline.to_le_bytes());
    rdb.push(0);
    rdb_blob(&mut rdb, b"live");
    rdb_blob(&mut rdb, b"kept");
    let input = root.join("expired.rdb");
    std::fs::write(&input, rdb_finish(rdb)).unwrap();
    let imported = rdb_import(&input, &out);
    assert!(
        imported.status.success(),
        "{}",
        String::from_utf8_lossy(&imported.stderr)
    );
    assert!(String::from_utf8_lossy(&imported.stdout).contains("1 expired keys skipped"));
    let server = Server::bind(Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        appendonly: true,
        dir: out,
        ..Config::default()
    })
    .unwrap()
    .spawn()
    .unwrap();
    let mut client = connect(&server);
    assert_eq!(request(&mut client, &[b"GET", b"live"]), b"$4\r\nkept\r\n");
    assert_eq!(request(&mut client, &[b"EXISTS", b"old"]), b":0\r\n");
    assert_eq!(
        request(&mut client, &[b"PEXPIRETIME", b"live"]),
        format!(":{deadline}\r\n").into_bytes()
    );
    assert_eq!(request(&mut client, &[b"DBSIZE"]), b":1\r\n");
    drop(server);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn rdb_corruption_truncation_oversized_encodings_and_existing_targets_fail_closed() {
    let root = temp_dir("rdb-invalid");
    let mut valid = rdb_prefix();
    valid.push(0);
    rdb_blob(&mut valid, b"key");
    rdb_blob(&mut valid, b"value");
    let valid = rdb_finish(valid);

    let insert = |name: &str, bytes: &[u8]| {
        let path = root.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    };
    let fresh = |label: &str| {
        let path = root.join(label);
        std::fs::create_dir(&path).unwrap();
        path
    };

    // Corruption/truncation/trailing data fail before publishing a journal.
    let mut corrupt = valid.clone();
    let last = corrupt.len() - 1;
    corrupt[last] ^= 0x55;
    let mut truncated = valid.clone();
    truncated.truncate(truncated.len() - 4);
    let mut trailing = valid.clone();
    trailing.push(0xAA);
    for (name, bytes, expected) in [
        ("corrupt.rdb", corrupt, "checksum"),
        ("truncated.rdb", truncated, "truncated"),
        ("trailing.rdb", trailing, "trailing"),
    ] {
        let input = insert(name, &bytes);
        let out = fresh(&format!("{name}-out"));
        let output = rdb_import(&input, &out);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(expected), "{stderr}");
        assert!(
            !out.join("appendonly.aof").exists(),
            "{name} published a journal"
        );
    }

    // Oversized string length and collection count reject before allocation.
    let mut huge_string = rdb_prefix();
    huge_string.push(0);
    rdb_blob(&mut huge_string, b"k");
    huge_string.push(0x80);
    huge_string.extend_from_slice(&0x7FFF_FFFFu32.to_be_bytes());
    let input = insert("huge-string.rdb", &huge_string);
    let out = fresh("huge-string-out");
    let output = rdb_import(&input, &out);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("max-bulk-bytes") || stderr.contains("exceeds"),
        "{stderr}"
    );
    assert!(!out.join("appendonly.aof").exists());

    let mut huge_list = rdb_prefix();
    huge_list.push(1);
    rdb_blob(&mut huge_list, b"list");
    huge_list.push(0x80);
    huge_list.extend_from_slice(&0x7FFF_FFFFu32.to_be_bytes());
    let input = insert("huge-list.rdb", &huge_list);
    let out = fresh("huge-list-out");
    let output = rdb_import(&input, &out);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("collection count") || stderr.contains("bound"),
        "{stderr}"
    );
    assert!(!out.join("appendonly.aof").exists());

    // Unsupported types/encodings are named and rejected, never skipped.
    let mut unsupported_type = rdb_prefix();
    unsupported_type.push(14);
    let input = insert("type.rdb", &unsupported_type);
    let out = fresh("type-out");
    let output = rdb_import(&input, &out);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("unsupported RDB opcode/type"),
        "{output:?}"
    );
    let mut unsupported_encoding = rdb_prefix();
    unsupported_encoding.push(0);
    rdb_blob(&mut unsupported_encoding, b"k");
    unsupported_encoding.push(0xC0);
    let input = insert("encoding.rdb", &unsupported_encoding);
    let out = fresh("encoding-out");
    let output = rdb_import(&input, &out);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("unsupported RDB"),
        "{output:?}"
    );

    // Duplicate keys reject explicitly.
    let mut duplicate = rdb_prefix();
    duplicate.push(0);
    rdb_blob(&mut duplicate, b"dup");
    rdb_blob(&mut duplicate, b"1");
    duplicate.push(0);
    rdb_blob(&mut duplicate, b"dup");
    rdb_blob(&mut duplicate, b"2");
    let input = insert("duplicate.rdb", &rdb_finish(duplicate));
    let out = fresh("duplicate-out");
    let output = rdb_import(&input, &out);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("duplicate RDB key"),
        "{output:?}"
    );

    // Existing destinations are never overwritten.
    let input = insert("valid.rdb", &valid);
    let out = fresh("occupied-out");
    let target = out.join("appendonly.aof");
    std::fs::write(&target, b"occupied").unwrap();
    let output = rdb_import(&input, &out);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("already exists"),
        "{output:?}"
    );
    assert_eq!(std::fs::read(&target).unwrap(), b"occupied");

    // Mid-stream corruption after a valid record leaves no usable partial restore.
    let mut partial = rdb_prefix();
    partial.push(0);
    rdb_blob(&mut partial, b"first");
    rdb_blob(&mut partial, b"ok");
    partial.push(0);
    rdb_blob(&mut partial, b"second");
    partial.extend_from_slice(&[0x80, 0x00, 0x00, 0x00, 0x10]);
    let input = insert("partial.rdb", &partial);
    let out = fresh("partial-out");
    let output = rdb_import(&input, &out);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(!out.join("appendonly.aof").exists());
    assert!(
        !out.join("appendonly.aof").exists() && !out.join("appendonly.lock").exists(),
        "partial conversion left a destination"
    );

    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn interrupted_rdb_conversion_leaves_no_usable_partial_restore() {
    let root = temp_dir("rdb-interrupt");
    let out = root.join("out");
    std::fs::create_dir(&out).unwrap();
    let input = root.join("large.rdb");
    let mut rdb = rdb_prefix();
    let value = vec![b'x'; 64 * 1024];
    for index in 0..256 {
        rdb.push(0);
        rdb_blob(&mut rdb, format!("k-{index}").as_bytes());
        rdb_blob(&mut rdb, &value);
    }
    std::fs::write(&input, rdb_finish(rdb)).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_rillcache-migrate"))
        .args(["import-rdb", "--input"])
        .arg(&input)
        .arg("--dir")
        .arg(&out)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let temporary_present = std::fs::read_dir(&out)
            .unwrap()
            .flatten()
            .any(|entry| entry.file_name().to_string_lossy().contains(".rdb-import."));
        if temporary_present {
            break;
        }
        if let Some(status) = child.try_wait().unwrap() {
            panic!("conversion finished before interruption: {status:?}");
        }
        assert!(
            std::time::Instant::now() < deadline,
            "conversion did not start staging its temporary journal"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(
        !out.join("appendonly.aof").exists(),
        "interrupted conversion published a destination journal"
    );
    let server = Server::bind(Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        appendonly: true,
        dir: out,
        ..Config::default()
    })
    .unwrap()
    .spawn()
    .unwrap();
    let mut client = connect(&server);
    assert_eq!(request(&mut client, &[b"DBSIZE"]), b":0\r\n");
    drop(server);
    std::fs::remove_dir_all(root).unwrap();
}
