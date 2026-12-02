#![forbid(unsafe_code)]

#[cfg(unix)]
#[path = "support/signal_cancellation.rs"]
mod signal_cancellation;

#[cfg(unix)]
mod unix {
    use super::signal_cancellation;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::sync::{Arc, mpsc};
    use std::thread;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use rustls::pki_types::CertificateDer;
    use rustls::pki_types::ServerName;
    use rustls::pki_types::pem::PemObject;
    use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};

    struct ServerProcess {
        child: Child,
        stderr_lines: mpsc::Receiver<std::io::Result<String>>,
        stderr_reader: Option<thread::JoinHandle<()>>,
    }

    impl Drop for ServerProcess {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
            if let Some(reader) = self.stderr_reader.take() {
                let _ = reader.join();
            }
        }
    }

    type TlsStream = StreamOwned<ClientConnection, TcpStream>;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/tls")
            .join(name)
    }

    fn start(directory: &Path) -> (ServerProcess, SocketAddr) {
        start_with_fsync(directory, "no")
    }

    fn start_with_fsync(directory: &Path, appendfsync: &str) -> (ServerProcess, SocketAddr) {
        start_with_options(directory, appendfsync, &[])
    }

    fn start_with_options(
        directory: &Path,
        appendfsync: &str,
        extra: &[&str],
    ) -> (ServerProcess, SocketAddr) {
        // Bind in the child to avoid releasing a port before it can use it.
        let mut command = Command::new(env!("CARGO_BIN_EXE_rillcache"));
        command
            .args([
                "--bind",
                "127.0.0.1:0",
                "--tls-bind",
                "127.0.0.1:0",
                "--tls-cert-file",
                fixture("server.crt").to_str().unwrap(),
                "--tls-key-file",
                fixture("server.key").to_str().unwrap(),
                "--appendonly",
                "yes",
                "--appendfsync",
                appendfsync,
                "--dir",
                directory.to_str().unwrap(),
                "--max-frame-bytes",
                "16777216",
                "--max-bulk-bytes",
                "8388608",
            ])
            .args(extra)
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        if let Ok(mode) = std::env::var("RILLCACHE_TEST_THREADS")
            && mode != "0"
        {
            command.args(["--threads", &mode]);
        }
        let mut child = command.spawn().unwrap();
        let stderr = child.stderr.take().unwrap();
        let (stderr_sender, stderr_lines) = mpsc::channel();
        let stderr_reader = thread::spawn(move || {
            let mut stderr = BufReader::new(stderr);
            loop {
                let mut line = String::new();
                match stderr.read_line(&mut line) {
                    Ok(0) => break,
                    Ok(_) => {
                        if stderr_sender.send(Ok(line)).is_err() {
                            break;
                        }
                    }
                    Err(error) => {
                        let _ = stderr_sender.send(Err(error));
                        break;
                    }
                }
            }
        });
        let server = ServerProcess {
            child,
            stderr_lines,
            stderr_reader: Some(stderr_reader),
        };
        let ready = server
            .stderr_lines
            .recv_timeout(Duration::from_secs(10))
            .expect("TLS server did not announce readiness")
            .expect("TLS server stderr read failed");
        assert!(ready.contains(" listening on "), "{ready}");
        let tls_ready = server
            .stderr_lines
            .recv_timeout(Duration::from_secs(10))
            .expect("TLS listener did not announce readiness")
            .expect("TLS server stderr read failed");
        let tls_address = tls_ready
            .trim_end()
            .strip_prefix("rillcache TLS 1.3 listening on ")
            .unwrap_or_else(|| panic!("unexpected TLS readiness line: {tls_ready:?}"))
            .parse()
            .expect("TLS listener socket address");
        (server, tls_address)
    }

    fn wait_for_success(server: &mut ServerProcess) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = server.child.try_wait().unwrap() {
                assert!(status.success(), "server exited with {status}");
                return;
            }
            if Instant::now() >= deadline {
                let _ = server.child.kill();
                panic!("TLS server did not finish graceful shutdown within 10 seconds");
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn connect(address: SocketAddr) -> TlsStream {
        let tcp = TcpStream::connect(address).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        tcp.set_write_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut roots = RootCertStore::empty();
        let reader = BufReader::new(std::fs::File::open(fixture("ca.crt")).unwrap());
        for certificate in CertificateDer::pem_reader_iter(reader) {
            roots.add(certificate.unwrap()).unwrap();
        }
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let connection = ClientConnection::new(
            Arc::new(config),
            ServerName::try_from("localhost".to_owned()).unwrap(),
        )
        .unwrap();
        StreamOwned::new(connection, tcp)
    }

    fn command(stream: &mut TlsStream, request: &[u8]) -> Vec<u8> {
        stream.write_all(request).unwrap();
        read_bulk(stream)
    }

    fn expect_ok(stream: &mut TlsStream, request: &[u8]) {
        stream.write_all(request).unwrap();
        let mut response = [0; 5];
        stream.read_exact(&mut response).unwrap();
        assert_eq!(&response, b"+OK\r\n");
    }

    fn read_bulk(stream: &mut impl Read) -> Vec<u8> {
        let mut header = Vec::new();
        loop {
            let mut byte = [0; 1];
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
        let mut value = vec![0; size];
        stream.read_exact(&mut value).unwrap();
        let mut crlf = [0; 2];
        stream.read_exact(&mut crlf).unwrap();
        assert_eq!(&crlf, b"\r\n");
        value
    }

    fn send_sigterm(server: &ServerProcess) {
        let status = Command::new("/bin/kill")
            .args(["-TERM", &server.child.id().to_string()])
            .status()
            .unwrap();
        assert!(status.success(), "kill command exited with {status}");
    }

    fn sigterm(server: &mut ServerProcess) {
        send_sigterm(server);
        wait_for_success(server);
    }

    fn read_shutdown_log(server: &mut ServerProcess) -> String {
        server
            .stderr_lines
            .recv_timeout(Duration::from_secs(5))
            .expect("server did not emit shutdown log")
            .expect("server stderr read failed")
    }

    fn wait_for_exit_by(server: &mut ServerProcess, deadline: Instant) -> std::process::ExitStatus {
        loop {
            if let Some(status) = server.child.try_wait().unwrap() {
                return status;
            }
            if Instant::now() >= deadline {
                let _ = server.child.kill();
                panic!("TLS server exceeded the five-second shutdown test budget");
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn tls_sigterm_cancels_pending_clients_without_replaying_their_mutations() {
        let directory = signal_cancellation::TestDirectory::new();
        let (mut server, address) = start(&directory.0);
        signal_cancellation::with_pending_clients(
            || connect(address),
            read_bulk,
            || sigterm(&mut server),
        );
        drop(server);

        let (mut restarted, address) = start(&directory.0);
        signal_cancellation::verify_cancelled_mutations_were_not_replayed(connect(address));
        sigterm(&mut restarted);
    }

    #[test]
    fn expired_tls_subscriber_closes_and_does_not_block_shutdown() {
        let directory = signal_cancellation::TestDirectory::new();
        let (mut server, address) =
            start_with_options(&directory.0, "no", &["--idle-timeout-ms", "500"]);
        let mut subscriber = connect(address);
        subscriber
            .sock
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        subscriber
            .write_all(b"*2\r\n$9\r\nSUBSCRIBE\r\n$4\r\nnews\r\n")
            .unwrap();
        let expected = b"*3\r\n$9\r\nsubscribe\r\n$4\r\nnews\r\n:1\r\n";
        let mut reply = [0; 31];
        subscriber.read_exact(&mut reply[..expected.len()]).unwrap();
        assert_eq!(&reply[..expected.len()], expected);
        assert_eq!(
            subscriber.read(&mut [0]).unwrap(),
            0,
            "idle subscriber stayed open"
        );

        let mut healthy = connect(address);
        healthy.write_all(b"*1\r\n$4\r\nPING\r\n").unwrap();
        let mut pong = [0; 7];
        healthy.read_exact(&mut pong).unwrap();
        assert_eq!(&pong, b"+PONG\r\n");
        sigterm(&mut server);
    }

    fn dispatch_large_reply(address: SocketAddr) -> (TlsStream, Vec<u8>) {
        expect_ok(
            &mut connect(address),
            b"*4\r\n$6\r\nCONFIG\r\n$3\r\nSET\r\n$20\r\ncommandstats-enabled\r\n$3\r\nyes\r\n",
        );
        let value = vec![b'x'; 8 * 1024 * 1024];
        let mut set = format!("*3\r\n$3\r\nSET\r\n$3\r\nkey\r\n${}\r\n", value.len()).into_bytes();
        set.extend_from_slice(&value);
        set.extend_from_slice(b"\r\n");
        expect_ok(&mut connect(address), &set);

        let mut pending = connect(address);
        pending
            .write_all(b"*2\r\n$3\r\nGET\r\n$3\r\nkey\r\n")
            .unwrap();
        let mut admin = connect(address);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let stats = command(&mut admin, b"*2\r\n$4\r\nINFO\r\n$12\r\ncommandstats\r\n");
            if stats
                .windows(b"cmdstat_get:calls=1".len())
                .any(|window| window == b"cmdstat_get:calls=1")
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "TLS GET was not dispatched before SIGTERM"
            );
            thread::sleep(Duration::from_millis(10));
        }

        (pending, value)
    }

    #[test]
    fn tls_sigterm_bounds_the_unread_reply_drain() {
        let directory = signal_cancellation::TestDirectory::new();
        let (mut server, address) = start(&directory.0);
        let (mut pending, value) = dispatch_large_reply(address);

        // No application bytes are read from this connection until after exit.
        let started = Instant::now();
        let budget = Duration::from_secs(5);
        send_sigterm(&server);
        let stopping = read_shutdown_log(&mut server);
        assert!(
            stopping.contains("received SIGTERM; stopping admission"),
            "{stopping:?}"
        );
        let status = wait_for_exit_by(&mut server, started + budget);
        let elapsed = started.elapsed();
        assert!(status.success(), "bounded TLS drain exited with {status}");
        assert!(
            (Duration::from_millis(800)..budget).contains(&elapsed),
            "unexpected TLS drain duration: {elapsed:?}"
        );
        let complete = read_shutdown_log(&mut server);
        assert!(
            complete.contains("workers joined and enabled journal flushed"),
            "{complete:?}"
        );

        pending.sock.set_read_timeout(Some(budget)).unwrap();
        let header = format!("${}\r\n", value.len());
        let reply_len = header.len() + value.len() + 2;
        let mut partial = Vec::new();
        if let Err(error) = (&mut pending)
            .take(reply_len as u64)
            .read_to_end(&mut partial)
        {
            // A timeout may close the socket without room for a TLS close_notify.
            assert!(
                matches!(
                    error.kind(),
                    std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::ConnectionReset
                ),
                "unexpected TLS read error: {error}"
            );
        }
        assert!(partial.starts_with(header.as_bytes()));
        assert!(
            partial.len() < reply_len,
            "the entire TLS reply fit before exit"
        );
        let body = &partial[header.len()..];
        let body_len = value.len().min(body.len());
        assert!(
            body[..body_len] == value[..body_len],
            "TLS reply prefix changed"
        );
        assert!(b"\r\n".starts_with(&body[body_len..]));
    }

    #[test]
    fn tls_second_sigterm_forces_nonzero_exit_with_reply_unread() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "rillcache-tls-signal-forced-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).unwrap();
        let (mut server, address) = start_with_fsync(&directory, "always");
        let (pending, value) = dispatch_large_reply(address);

        send_sigterm(&server);
        let stopping = read_shutdown_log(&mut server);
        assert!(
            stopping.contains("received SIGTERM; stopping admission and joining workers"),
            "unexpected first-signal log: {stopping:?}"
        );
        send_sigterm(&server);
        let forced = read_shutdown_log(&mut server);
        assert!(
            forced.contains("forced termination: SIGTERM"),
            "unexpected forced-shutdown log: {forced:?}"
        );
        let status = wait_for_exit_by(&mut server, Instant::now() + Duration::from_secs(5));
        assert!(!status.success(), "forced TLS shutdown exited successfully");
        drop(pending);
        drop(server);
        // Linux startup can reclaim the stale lock left by the forced exit.
        #[cfg(target_os = "linux")]
        {
            let (mut restarted, address) = start_with_fsync(&directory, "always");
            assert_eq!(
                command(&mut connect(address), b"*2\r\n$3\r\nGET\r\n$3\r\nkey\r\n"),
                value
            );
            sigterm(&mut restarted);
        }
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn tls_sigterm_drains_an_admitted_reply_and_flushes_aof_before_success_exit() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "rillcache-tls-signal-drain-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).unwrap();
        let (mut server, address) = start(&directory);
        let (mut pending, value) = dispatch_large_reply(address);

        send_sigterm(&server);
        assert_eq!(read_bulk(&mut pending), value);
        wait_for_success(&mut server);
        drop(server);

        let (mut restarted, restarted_address) = start(&directory);
        let mut recovery = connect(restarted_address);
        assert_eq!(
            command(&mut recovery, b"*2\r\n$3\r\nGET\r\n$3\r\nkey\r\n"),
            value
        );
        sigterm(&mut restarted);
        drop(restarted);
        std::fs::remove_dir_all(directory).unwrap();
    }
}
