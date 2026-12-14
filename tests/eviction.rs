#![forbid(unsafe_code)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use rillcache::engine::EvictionPolicy;
use rillcache::protocol::encode_request;
use rillcache::{Config, Server, ServerHandle};

fn start() -> ServerHandle {
    let workers = match std::env::var("RILLCACHE_TEST_THREADS").as_deref() {
        Ok("0") | Err(_) => None,
        Ok("1") => Some(1),
        Ok("4") => Some(4),
        Ok(value) => panic!("invalid test worker mode {value}"),
    };
    Server::bind(Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        worker_threads: workers,
        max_data_bytes: 11,
        maxmemory_policy: EvictionPolicy::AllKeysRandom,
        ..Config::default()
    })
    .unwrap()
    .spawn()
    .unwrap()
}

fn connect(server: &ServerHandle) -> TcpStream {
    let stream = TcpStream::connect(server.local_addr()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream.set_nodelay(true).unwrap();
    stream
}

fn send(stream: &mut TcpStream, arguments: &[&[u8]], reply: &[u8]) {
    let mut bytes = Vec::new();
    encode_request(arguments, &mut bytes);
    stream.write_all(&bytes).unwrap();
    let mut actual = vec![0; reply.len()];
    stream.read_exact(&mut actual).unwrap();
    assert_eq!(actual, reply, "command {arguments:?}");
}

const OOM: &[u8] = b"-OOM configured payload limit exceeded\r\n";

fn info(stream: &mut TcpStream, section: &[u8]) -> String {
    let mut bytes = Vec::new();
    encode_request(&[b"INFO", section], &mut bytes);
    stream.write_all(&bytes).unwrap();
    String::from_utf8(bulk(stream)).unwrap()
}

fn bulk(stream: &mut TcpStream) -> Vec<u8> {
    let mut header = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        stream.read_exact(&mut byte).unwrap();
        header.push(byte[0]);
        if header.ends_with(b"\r\n") {
            break;
        }
    }
    assert_eq!(header.first(), Some(&b'$'));
    let size: usize = std::str::from_utf8(&header[1..header.len() - 2])
        .unwrap()
        .parse()
        .unwrap();
    let mut body = vec![0; size + 2];
    stream.read_exact(&mut body).unwrap();
    body.truncate(size);
    body
}

#[test]
fn allkeys_random_eviction_keeps_the_budget_and_reports_stats() {
    let server = start();
    let mut stream = connect(&server);
    send(&mut stream, &[b"SET", b"a", b"1234"], b"+OK\r\n");
    send(&mut stream, &[b"SET", b"b", b"1234"], b"+OK\r\n");
    send(&mut stream, &[b"SET", b"c", b"v"], b"+OK\r\n");
    send(&mut stream, &[b"DBSIZE"], b":2\r\n");
    send(&mut stream, &[b"GET", b"c"], b"$1\r\nv\r\n");
    let text = info(&mut stream, b"stats");
    assert!(text.contains("evicted_keys:1"), "{text}");
    let memory = info(&mut stream, b"memory");
    assert!(
        memory.contains("maxmemory_policy:allkeys-random"),
        "{memory}"
    );
    send(
        &mut stream,
        &[b"CONFIG", b"GET", b"maxmemory-policy"],
        b"*2\r\n$16\r\nmaxmemory-policy\r\n$14\r\nallkeys-random\r\n",
    );
    send(
        &mut stream,
        &[b"CONFIG", b"SET", b"maxmemory-policy", b"noeviction"],
        b"+OK\r\n",
    );
    send(&mut stream, &[b"SET", b"d", b"1234"], OOM);
    send(&mut stream, &[b"CONFIG", b"RESETSTAT"], b"+OK\r\n");
    send(&mut stream, &[b"PING"], b"+PONG\r\n");
    server.shutdown().unwrap();
}

#[test]
fn volatile_policy_never_evicts_persistent_keys() {
    let server = Server::bind(Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        max_data_bytes: 11,
        maxmemory_policy: EvictionPolicy::VolatileRandom,
        ..Config::default()
    })
    .unwrap()
    .spawn()
    .unwrap();
    let mut stream = connect(&server);
    send(&mut stream, &[b"SET", b"a", b"1234"], b"+OK\r\n");
    send(&mut stream, &[b"SET", b"b", b"1234"], b"+OK\r\n");
    send(&mut stream, &[b"SET", b"c", b"v"], OOM);
    send(&mut stream, &[b"PING"], b"+PONG\r\n");
    server.shutdown().unwrap();
}

#[test]
fn runtime_maxmemory_is_configurable_and_keeps_the_budget_bounded() {
    let server = start();
    let mut stream = connect(&server);
    send(
        &mut stream,
        &[b"CONFIG", b"GET", b"maxmemory"],
        b"*2\r\n$9\r\nmaxmemory\r\n$2\r\n11\r\n",
    );
    send(&mut stream, &[b"SET", b"a", b"1234"], b"+OK\r\n");
    send(&mut stream, &[b"SET", b"b", b"1234"], b"+OK\r\n");
    send(
        &mut stream,
        &[b"CONFIG", b"SET", b"maxmemory", b"5"],
        b"+OK\r\n",
    );
    send(
        &mut stream,
        &[b"CONFIG", b"GET", b"maxmemory"],
        b"*2\r\n$9\r\nmaxmemory\r\n$1\r\n5\r\n",
    );
    let memory = info(&mut stream, b"memory");
    let payload = memory
        .lines()
        .find_map(|line| line.strip_prefix("rillcache_payload_bytes:"))
        .unwrap()
        .parse::<usize>()
        .unwrap();
    assert!(payload <= 5, "{memory}");
    send(&mut stream, &[b"SET", b"c", b"1234"], b"+OK\r\n");
    send(
        &mut stream,
        &[b"CONFIG", b"SET", b"maxmemory", b"0"],
        b"-ERR maxmemory must be a positive payload byte budget\r\n",
    );
    send(
        &mut stream,
        &[b"CONFIG", b"SET", b"maxmemory", b"nope"],
        b"-ERR maxmemory must be a positive payload byte budget\r\n",
    );
    send(&mut stream, &[b"PING"], b"+PONG\r\n");
    server.shutdown().unwrap();
}

const FREQ_NOT_SELECTED: &[u8] = b"-ERR An LFU maxmemory policy is not selected, access frequency not tracked. Please note that when switching between maxmemory policies at runtime LFU and LRU data will take some time to adjust.\r\n";

fn start_with(policy: EvictionPolicy, max_data_bytes: usize) -> ServerHandle {
    let workers = match std::env::var("RILLCACHE_TEST_THREADS").as_deref() {
        Ok("0") | Err(_) => None,
        Ok("1") => Some(1),
        Ok("4") => Some(4),
        Ok(value) => panic!("invalid test worker mode {value}"),
    };
    Server::bind(Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        worker_threads: workers,
        max_data_bytes,
        maxmemory_policy: policy,
        ..Config::default()
    })
    .unwrap()
    .spawn()
    .unwrap()
}

#[test]
fn lfu_policy_is_configurable_and_object_freq_reports_over_the_wire() {
    let server = start_with(EvictionPolicy::AllKeysLfu, 1024);
    let mut stream = connect(&server);
    assert!(
        info(&mut stream, b"memory").contains("maxmemory_policy:allkeys-lfu\r\n"),
        "INFO memory must report the selected policy"
    );
    send(
        &mut stream,
        &[b"CONFIG", b"GET", b"maxmemory-policy"],
        b"*2\r\n$16\r\nmaxmemory-policy\r\n$11\r\nallkeys-lfu\r\n",
    );
    send(&mut stream, &[b"SET", b"k", b"v"], b"+OK\r\n");
    send(&mut stream, &[b"OBJECT", b"FREQ", b"k"], b":5\r\n");
    send(&mut stream, &[b"GET", b"k"], b"$1\r\nv\r\n");
    send(&mut stream, &[b"OBJECT", b"FREQ", b"k"], b":6\r\n");
    send(&mut stream, &[b"SET", b"k", b"v2"], b"+OK\r\n");
    send(&mut stream, &[b"OBJECT", b"FREQ", b"k"], b":5\r\n");
    send(&mut stream, &[b"OBJECT", b"FREQ", b"missing"], b"$-1\r\n");
    send(
        &mut stream,
        &[b"OBJECT", b"FREQ"],
        b"-ERR unknown subcommand or wrong number of arguments for 'FREQ'. Try OBJECT HELP.\r\n",
    );
    send(
        &mut stream,
        &[b"CONFIG", b"SET", b"maxmemory-policy", b"bogus"],
        b"-ERR invalid maxmemory-policy\r\n",
    );
    // Switching away keeps the existing OBJECT FREQ error; switching to the
    // other LFU policy reports the retained counter again.
    send(
        &mut stream,
        &[b"CONFIG", b"SET", b"maxmemory-policy", b"allkeys-lru"],
        b"+OK\r\n",
    );
    send(&mut stream, &[b"OBJECT", b"FREQ", b"k"], FREQ_NOT_SELECTED);
    assert!(info(&mut stream, b"memory").contains("maxmemory_policy:allkeys-lru\r\n"));
    send(
        &mut stream,
        &[b"CONFIG", b"SET", b"maxmemory-policy", b"volatile-lfu"],
        b"+OK\r\n",
    );
    send(&mut stream, &[b"OBJECT", b"FREQ", b"k"], b":5\r\n");
    assert!(info(&mut stream, b"memory").contains("maxmemory_policy:volatile-lfu\r\n"));

    // Startup validation accepts both LFU policy names and rejects unknown ones.
    let binary = env!("CARGO_BIN_EXE_rillcache");
    for (policy, ok) in [
        ("allkeys-lfu", true),
        ("volatile-lfu", true),
        ("lfu", false),
    ] {
        let output = std::process::Command::new(binary)
            .args([
                "--check-config",
                "--bind",
                "127.0.0.1:0",
                "--maxmemory-policy",
                policy,
            ])
            .output()
            .unwrap();
        assert_eq!(output.status.success(), ok, "{policy}");
    }
    server.shutdown().unwrap();
}

#[test]
fn volatile_lfu_evicts_only_the_lowest_frequency_volatile_key() {
    let server = start_with(EvictionPolicy::VolatileLfu, 60);
    let mut stream = connect(&server);
    send(
        &mut stream,
        &[b"SET", b"p", b"1111111111111111"],
        b"+OK\r\n",
    );
    send(
        &mut stream,
        &[b"SET", b"v1", b"2222222222222222", b"PX", b"600000"],
        b"+OK\r\n",
    );
    send(
        &mut stream,
        &[b"SET", b"v2", b"3333333333333333", b"PX", b"600000"],
        b"+OK\r\n",
    );
    for _ in 0..200 {
        send(
            &mut stream,
            &[b"GET", b"v1"],
            b"$16\r\n2222222222222222\r\n",
        );
    }
    send(
        &mut stream,
        &[b"SET", b"v3", b"4444444444444444", b"PX", b"600000"],
        b"+OK\r\n",
    );
    send(&mut stream, &[b"EXISTS", b"p"], b":1\r\n");
    send(&mut stream, &[b"EXISTS", b"v1"], b":1\r\n");
    send(&mut stream, &[b"EXISTS", b"v2"], b":0\r\n");
    send(&mut stream, &[b"EXISTS", b"v3"], b":1\r\n");
    let stats = info(&mut stream, b"stats");
    assert!(stats.contains("evicted_keys:1\r\n"), "{stats}");
    server.shutdown().unwrap();
}
