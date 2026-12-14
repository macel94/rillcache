#![forbid(unsafe_code)]

//! A1 replication boundary, end to end.
//!
//! The reviewed profile now implements one single-primary/one-level replica
//! topology between Rillcache processes. This drill pins the rest of the
//! boundary that has to keep holding:
//!
//! * `PSYNC`, `SYNC`, `REPLCONF` and `FAILOVER` still fail with the explicit
//!   unsupported error: there is no RDB transfer, partial resynchronisation,
//!   backlog acknowledgement or failover path;
//! * an unconfigured server reports `role:master`, zero replicas and a zero
//!   stream offset before and after local writes, and only exposes the
//!   documented `master_replid`/`repl_backlog_*` fields;
//! * `REPLICAOF NO ONE`/`SLAVEOF NO ONE` detach and keep the current dataset;
//! * a second *rillcache* instance attaches, full-resynchronises from the
//!   snapshot, rejects writes and reconnects after a detach;
//! * `WAIT` reports the connected-replica lower bound and never fabricates an
//!   acknowledgement.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use rillcache::protocol::encode_request;
use rillcache::{Config, Server, ServerHandle};

const REPLICATION_DISABLED: &[u8] =
    b"-ERR replication is not supported by this standalone server\r\n";
const READONLY: &[u8] = b"-READONLY You can't write against a read only replica.\r\n";

fn start(workers: Option<usize>) -> ServerHandle {
    Server::bind(Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        worker_threads: workers,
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
    stream.set_nodelay(true).unwrap();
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
    assert!(depth <= 8);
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
                let mut body = vec![0; usize::try_from(length).unwrap() + 2];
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

fn bulk_text(reply: &[u8]) -> String {
    assert_eq!(reply.first(), Some(&b'$'), "{reply:?}");
    let header_end = reply
        .windows(2)
        .position(|window| window == b"\r\n")
        .unwrap();
    let length = std::str::from_utf8(&reply[1..header_end])
        .unwrap()
        .parse::<usize>()
        .unwrap();
    std::str::from_utf8(&reply[header_end + 2..header_end + 2 + length])
        .unwrap()
        .to_string()
}

fn replication_info(stream: &mut TcpStream) -> String {
    bulk_text(&command(stream, &[b"INFO", b"replication"]))
}

fn assert_standalone(stream: &mut TcpStream) {
    expect(stream, &[b"ROLE"], b"*3\r\n$6\r\nmaster\r\n:0\r\n*0\r\n");
    let info = replication_info(stream);
    assert!(
        info.starts_with("# Replication\r\nrole:master\r\n"),
        "{info}"
    );
    assert!(info.contains("connected_slaves:0\r\n"), "{info}");
    assert!(
        info.contains("master_failover_state:no-failover\r\n"),
        "{info}"
    );
    assert!(info.contains("master_repl_offset:0\r\n"), "{info}");
    let replid = info
        .lines()
        .find_map(|line| line.strip_prefix("master_replid:"))
        .expect("standalone replid");
    assert_eq!(replid.len(), 40, "{info}");
    assert!(replid.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert!(info.contains("repl_backlog_active:0\r\n"), "{info}");
    assert!(!info.contains("slave0"), "{info}");
    assert!(!info.contains("master_link_status"), "{info}");
}

fn wait_for_link_up(stream: &mut TcpStream) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if replication_info(stream).contains("master_link_status:up\r\n") {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("replica link never came up");
}

fn attach(secondary: &mut TcpStream, primary: &ServerHandle) {
    let address = primary.local_addr();
    expect(
        secondary,
        &[
            b"REPLICAOF",
            address.ip().to_string().as_bytes(),
            address.port().to_string().as_bytes(),
        ],
        b"+OK\r\n",
    );
}

#[test]
fn replication_entry_points_keep_the_exclusion_boundary() {
    for workers in [None, Some(1), Some(4)] {
        let server = start(workers);
        let mut stream = connect(&server);
        assert_standalone(&mut stream);

        // A local write without a replica creates no replication stream.
        expect(&mut stream, &[b"SET", b"local", b"value"], b"+OK\r\n");
        assert_standalone(&mut stream);

        // Mixed-version transfer, partial resync and failover stay excluded.
        for args in [
            &[b"PSYNC".as_slice(), b"?", b"-1"] as &[&[u8]],
            &[b"PSYNC", b"some-replid", b"42"],
            &[b"SYNC"],
            &[b"REPLCONF", b"listening-port", b"6380"],
            &[b"REPLCONF", b"ACK", b"0"],
            &[b"FAILOVER"],
        ] {
            expect(&mut stream, args, REPLICATION_DISABLED);
            expect(&mut stream, &[b"PING"], b"+PONG\r\n");
            expect(&mut stream, &[b"GET", b"local"], b"$5\r\nvalue\r\n");
            assert_standalone(&mut stream);
        }

        // The declared detach form is acknowledged but changes nothing.
        expect(&mut stream, &[b"SLAVEOF", b"NO", b"ONE"], b"+OK\r\n");
        assert_standalone(&mut stream);

        // Arity stays the normal protocol error, not a fake replication state.
        expect(
            &mut stream,
            &[b"REPLICAOF", b"only-one-argument"],
            b"-ERR wrong number of arguments for 'replicaof' command\r\n",
        );
        expect(
            &mut stream,
            &[b"PSYNC", b"?"],
            b"-ERR wrong number of arguments for 'psync' command\r\n",
        );
        expect(
            &mut stream,
            &[b"SYNC", b"extra"],
            b"-ERR wrong number of arguments for 'sync' command\r\n",
        );

        // WAIT reports no connected replicas here and WAITAOF stays local.
        expect(&mut stream, &[b"WAIT", b"0", b"0"], b":0\r\n");
        expect(&mut stream, &[b"WAIT", b"1", b"10"], b":0\r\n");
        expect(
            &mut stream,
            &[b"WAITAOF", b"0", b"1", b"10"],
            b"*2\r\n:0\r\n:0\r\n",
        );

        server.shutdown().unwrap();
    }
}

#[test]
fn a_second_rillcache_instance_attaches_full_resyncs_and_rejects_writes() {
    let primary = start(None);
    let secondary = start(None);
    let mut primary_stream = connect(&primary);
    let mut secondary_stream = connect(&secondary);

    expect(
        &mut primary_stream,
        &[b"SET", b"snapshot-key", b"one"],
        b"+OK\r\n",
    );
    expect(
        &mut secondary_stream,
        &[b"SET", b"local-only", b"two"],
        b"+OK\r\n",
    );

    attach(&mut secondary_stream, &primary);
    wait_for_link_up(&mut secondary_stream);
    // The snapshot replaces the replica's previous dataset exactly.
    expect(
        &mut secondary_stream,
        &[b"GET", b"snapshot-key"],
        b"$3\r\none\r\n",
    );
    expect(&mut secondary_stream, &[b"GET", b"local-only"], b"$-1\r\n");

    // Reads stay available, writes are rejected with the standard error.
    expect(&mut secondary_stream, &[b"DEL", b"snapshot-key"], READONLY);
    expect(
        &mut primary_stream,
        &[b"SET", b"snapshot-key", b"two"],
        b"+OK\r\n",
    );
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if command(&mut secondary_stream, &[b"GET", b"snapshot-key"]) == b"$3\r\ntwo\r\n" {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    expect(
        &mut secondary_stream,
        &[b"GET", b"snapshot-key"],
        b"$3\r\ntwo\r\n",
    );

    // The primary reports its replica; WAIT reports the connected lower bound.
    let info = replication_info(&mut primary_stream);
    assert!(info.contains("connected_slaves:1\r\n"), "{info}");
    assert!(info.contains("slave0:ip=127.0.0.1,port="), "{info}");
    expect(&mut primary_stream, &[b"WAIT", b"5", b"0"], b":1\r\n");

    // Detach restores a writable master that keeps the replicated dataset.
    expect(
        &mut secondary_stream,
        &[b"REPLICAOF", b"NO", b"ONE"],
        b"+OK\r\n",
    );
    expect(
        &mut secondary_stream,
        &[b"SET", b"promoted", b"yes"],
        b"+OK\r\n",
    );
    expect(
        &mut secondary_stream,
        &[b"GET", b"snapshot-key"],
        b"$3\r\ntwo\r\n",
    );

    primary.shutdown().unwrap();
    secondary.shutdown().unwrap();
}
