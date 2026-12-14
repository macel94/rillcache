#![forbid(unsafe_code)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::Duration;

use rillcache::protocol::encode_request;
use rillcache::{Config, Server, ServerHandle};

fn start(workers: Option<usize>) -> ServerHandle {
    start_in(workers, PathBuf::from("."))
}

fn start_in(workers: Option<usize>, dir: PathBuf) -> ServerHandle {
    Server::bind(Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        worker_threads: workers,
        dir,
        ..Config::default()
    })
    .unwrap()
    .spawn()
    .unwrap()
}

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "rillcache-boundaries-{label}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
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

fn read_frame(stream: &mut TcpStream, depth: usize) -> Vec<u8> {
    assert!(depth <= 8);
    let mut output = Vec::new();
    let mut prefix = [0];
    stream.read_exact(&mut prefix).unwrap();
    output.push(prefix[0]);
    match prefix[0] {
        b'+' | b'-' | b':' => {
            read_line_value(stream, &mut output);
        }
        b'$' => {
            let length = read_line_value(stream, &mut output).parse::<i64>().unwrap();
            if length >= 0 {
                let mut body = vec![0; length as usize + 2];
                stream.read_exact(&mut body).unwrap();
                output.extend_from_slice(&body);
            }
        }
        b'*' => {
            let count = read_line_value(stream, &mut output).parse::<i64>().unwrap();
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

fn read_line_value(stream: &mut TcpStream, output: &mut Vec<u8>) -> String {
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

fn reply(stream: &mut TcpStream, args: &[&[u8]]) -> Vec<u8> {
    let mut request = Vec::new();
    encode_request(args, &mut request);
    stream.write_all(&request).unwrap();
    read_frame(stream, 0)
}

fn command(stream: &mut TcpStream, args: &[&[u8]], expected: &[u8]) {
    let mut request = Vec::new();
    encode_request(args, &mut request);
    stream.write_all(&request).unwrap();
    assert_eq!(read_frame(stream, 0), expected, "{args:?}");
}

#[test]
fn standalone_persistence_replica_and_database_boundaries_are_explicit() {
    for workers in [None, Some(1), Some(4)] {
        let dir = temp_dir("persistence");
        let server = start_in(workers, dir.clone());
        let mut stream = connect(&server);

        let lastsave = reply(&mut stream, &[b"LASTSAVE"]);
        assert!(lastsave.starts_with(b":"), "{lastsave:?}");
        assert!(
            std::str::from_utf8(&lastsave[1..lastsave.len() - 2])
                .unwrap()
                .parse::<i64>()
                .unwrap()
                > 0
        );
        command(&mut stream, &[b"SAVE"], b"+OK\r\n");
        command(
            &mut stream,
            &[b"SAVE", b"extra"],
            b"-ERR wrong number of arguments for 'save' command\r\n",
        );
        assert!(dir.join("dump.rdb").exists());
        let first_bgsave = reply(&mut stream, &[b"BGSAVE"]);
        assert!(
            first_bgsave == b"+Background saving started\r\n"
                || first_bgsave == b"-ERR Background save already in progress\r\n",
            "{first_bgsave:?}"
        );
        let scheduled = reply(&mut stream, &[b"BGSAVE".as_slice(), b"SCHEDULE".as_slice()]);
        assert!(
            scheduled == b"+Background saving scheduled\r\n"
                || scheduled == b"+Background saving started\r\n",
            "{scheduled:?}"
        );
        command(&mut stream, &[b"BGSAVE", b"BAD"], b"-ERR syntax error\r\n");

        command(&mut stream, &[b"REPLICAOF", b"NO", b"ONE"], b"+OK\r\n");
        // Host/port replication is implemented for Rillcache-to-Rillcache full
        // resynchronisation. Port 1 refuses the link, so the server reports a
        // down link and read-only writes until it is detached again.
        command(&mut stream, &[b"REPLICAOF", b"127.0.0.1", b"1"], b"+OK\r\n");
        command(
            &mut stream,
            &[b"SET", b"read-only", b"x"],
            b"-READONLY You can't write against a read only replica.\r\n",
        );
        command(&mut stream, &[b"REPLICAOF", b"NO", b"ONE"], b"+OK\r\n");
        command(
            &mut stream,
            &[b"REPLICAOF", b"NO"],
            b"-ERR wrong number of arguments for 'replicaof' command\r\n",
        );
        command(&mut stream, &[b"SLAVEOF", b"NO", b"ONE"], b"+OK\r\n");
        command(&mut stream, &[b"SLAVEOF", b"127.0.0.1", b"1"], b"+OK\r\n");
        command(&mut stream, &[b"REPLICAOF", b"NO", b"ONE"], b"+OK\r\n");
        command(
            &mut stream,
            &[b"SLAVEOF", b"127.0.0.1", b"not-a-port"],
            b"-ERR Invalid master port\r\n",
        );
        command(
            &mut stream,
            &[b"PSYNC", b"?", b"-1"],
            b"-ERR replication is not supported by this standalone server\r\n",
        );
        command(
            &mut stream,
            &[b"SYNC"],
            b"-ERR replication is not supported by this standalone server\r\n",
        );
        command(
            &mut stream,
            &[b"REPLCONF", b"listening-port", b"6379"],
            b"-ERR replication is not supported by this standalone server\r\n",
        );
        command(
            &mut stream,
            &[b"REPLCONF"],
            b"-ERR wrong number of arguments for 'replconf' command\r\n",
        );
        command(
            &mut stream,
            &[b"FAILOVER"],
            b"-ERR replication is not supported by this standalone server\r\n",
        );

        command(&mut stream, &[b"SET", b"k", b"v"], b"+OK\r\n");
        command(
            &mut stream,
            &[b"MOVE", b"k", b"1"],
            b"-ERR this server supports only database 0\r\n",
        );
        command(
            &mut stream,
            &[b"SWAPDB", b"0", b"1"],
            b"-ERR this server supports only database 0\r\n",
        );
        command(
            &mut stream,
            &[b"MOVE", b"k"],
            b"-ERR wrong number of arguments for 'move' command\r\n",
        );
        command(
            &mut stream,
            &[b"SWAPDB", b"0"],
            b"-ERR wrong number of arguments for 'swapdb' command\r\n",
        );
        command(&mut stream, &[b"GET", b"k"], b"$1\r\nv\r\n");
        command(&mut stream, &[b"PING"], b"+PONG\r\n");

        server.shutdown().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn cluster_surface_is_disabled_and_hash_tags_are_literal() {
    for workers in [None, Some(1), Some(4)] {
        let server = start(workers);
        let mut stream = connect(&server);
        let disabled = b"-ERR This instance has cluster support disabled\r\n";
        let probes: &[&[&[u8]]] = &[
            &[b"CLUSTER", b"INFO"],
            &[b"CLUSTER", b"MYID"],
            &[b"CLUSTER", b"SLOTS"],
            &[b"CLUSTER", b"SHARDS"],
            &[b"CLUSTER", b"NODES"],
            &[b"CLUSTER", b"KEYSLOT", b"{a}1"],
            &[b"CLUSTER", b"COUNTKEYSINSLOT", b"0"],
            &[b"CLUSTER", b"GETKEYSINSLOT", b"0", b"10"],
            &[b"CLUSTER", b"ADDSLOTS", b"0"],
            &[b"CLUSTER", b"DELSLOTS", b"0"],
            &[b"CLUSTER", b"SETSLOT", b"0", b"NODE", b"id"],
            &[b"CLUSTER", b"RESET"],
            &[b"CLUSTER", b"FAILOVER"],
            &[b"CLUSTER", b"REPLICATE", b"id"],
        ];
        for args in probes {
            command(&mut stream, args, disabled);
        }
        command(
            &mut stream,
            &[b"CLUSTER"],
            b"-ERR wrong number of arguments for 'cluster' command\r\n",
        );
        let help = {
            let mut request = Vec::new();
            encode_request(&[b"CLUSTER", b"HELP"], &mut request);
            stream.write_all(&request).unwrap();
            read_frame(&mut stream, 0)
        };
        assert!(help.starts_with(b"*1\r\n"), "{help:?}");

        // Hash tags are ordinary key bytes. Multi-key commands over different
        // tags therefore run locally: no CROSSSLOT refusal, no MOVED/ASK.
        command(&mut stream, &[b"SET", b"{a}1", b"one"], b"+OK\r\n");
        command(&mut stream, &[b"SET", b"{b}2", b"two"], b"+OK\r\n");
        let values = {
            let mut request = Vec::new();
            encode_request(&[b"MGET", b"{a}1", b"{b}2"], &mut request);
            stream.write_all(&request).unwrap();
            read_frame(&mut stream, 0)
        };
        assert_eq!(values, b"*2\r\n$3\r\none\r\n$3\r\ntwo\r\n");
        command(&mut stream, &[b"GET", b"{a}1"], b"$3\r\none\r\n");
        assert!(!values.windows(5).any(|window| window == b"MOVED"));
        assert!(!values.windows(3).any(|window| window == b"ASK"));
        server.shutdown().unwrap();
    }
}
