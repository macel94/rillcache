#![forbid(unsafe_code)]

//! Offline standard-AOF import contract: type/TTL fidelity, checkpoint resume,
//! destructive-command rejection and prefix verification.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Duration;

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
