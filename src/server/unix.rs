//! Optional plaintext Unix-domain-socket listener (`--unixsocket PATH`).
//!
//! The Unix listener is an additional bound socket beside the TCP listener; it
//! never replaces `--bind` and it never changes the default behavior. Accepted
//! peers are served through the same `Session` + `Store` execution boundary as
//! TCP clients, with the same authentication, ACL, command, expiry, eviction,
//! journal and joined-shutdown behavior.
//!
//! Each Unix connection runs on its own bounded managed client thread in every
//! execution mode (`--threads N`, `--io-mode tokio`, `--tls-bind`), so the option
//! is never silently ignored. The listener file is created with the exact
//! `--unixsocketperm` mode (default `0700`), an existing path is refused rather
//! than unlinked, and the file this process created is removed on shutdown or
//! startup failure.
//!
//! Excluded: abstract sockets, systemd socket activation, TLS over a Unix socket,
//! multiple socket paths and non-Unix platforms.

use super::*;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::path::Path;

/// One bound Unix-domain socket and the file it owns. Dropping it removes that
/// file only if it is still a socket; a regular file that later replaced the
/// path is never deleted.
pub(super) struct UnixSocket {
    listener: UnixListener,
    path: PathBuf,
}

impl UnixSocket {
    pub(super) fn bind(path: PathBuf, mode: u32) -> io::Result<Self> {
        if path.as_os_str().is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "--unixsocket requires a nonempty filesystem path",
            ));
        }
        if mode > 0o777 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "--unixsocketperm must be an octal mode in 000..=777",
            ));
        }
        // `UnixListener::bind` fails with `AddrInUse` when the path already
        // exists (including a stale socket), so the server never unlinks a file
        // it did not create.
        let listener = UnixListener::bind(&path).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!(
                    "cannot bind Unix socket {}: {error} (an existing path is refused, never unlinked)",
                    path.display()
                ),
            )
        })?;
        let socket = Self { listener, path };
        // Create the file with the requested mode as early as possible so the
        // socket is never briefly world-accessible.
        std::fs::set_permissions(&socket.path, std::fs::Permissions::from_mode(mode))?;
        socket.listener.set_nonblocking(true)?;
        Ok(socket)
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for UnixSocket {
    fn drop(&mut self) {
        remove_socket_file(&self.path);
    }
}

fn remove_socket_file(path: &Path) {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return;
    };
    if metadata.file_type().is_socket() {
        let _ = std::fs::remove_file(path);
    }
}

struct UnixWorker {
    control: crate::engine::ControlSocket,
    thread: JoinHandle<()>,
}

fn stop_workers(workers: &[UnixWorker], drain: bool) {
    let mode = if drain {
        Shutdown::Read
    } else {
        Shutdown::Both
    };
    for worker in workers {
        let _ = worker.control.shutdown(mode);
    }
    if drain {
        let deadline = Instant::now() + CLIENT_DRAIN_TIMEOUT;
        while workers.iter().any(|worker| !worker.thread.is_finished()) && Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(1));
        }
        for worker in workers {
            let _ = worker.control.shutdown(Shutdown::Both);
        }
    }
}

/// Accept Unix-domain clients until `stopping` or protocol shutdown, joining
/// every per-connection worker. The bound socket file is removed when this
/// function returns.
pub(super) fn serve(
    socket: UnixSocket,
    config: Config,
    store: Arc<Store>,
    stopping: Arc<AtomicBool>,
    policy: SchedulingPolicy,
) -> io::Result<()> {
    let path_text = socket.path().to_string_lossy().into_owned();
    let admitted = Arc::new(AtomicUsize::new(0));
    let mut workers: Vec<UnixWorker> = Vec::new();
    let result = (|| {
        while !stopping.load(Ordering::Acquire) && !store.shutdown_requested() {
            let mut index = 0;
            while index < workers.len() {
                if workers[index].thread.is_finished() {
                    join(workers.swap_remove(index).thread)?;
                } else {
                    index += 1;
                }
            }
            let stream = match socket.listener.accept() {
                Ok((stream, _)) => stream,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            stream.set_nonblocking(false)?;
            stream.set_read_timeout(Some(config.idle_timeout))?;
            stream.set_write_timeout(Some(
                config
                    .write_stall_timeout
                    .map_or(config.idle_timeout, |stall| stall.min(config.idle_timeout)),
            ))?;
            store.record_connection();
            if store.connected_clients() >= store.max_clients() {
                store.record_rejected_connection();
                let _ = tls::write_stream_counted(
                    &mut &stream,
                    b"-ERR max number of clients reached\r\n",
                    &store,
                );
                let _ = stream.shutdown(Shutdown::Both);
                continue;
            }
            let control_stream = stream.try_clone()?;
            let store_handle = Arc::clone(&store);
            let limits = config.limits;
            let idle_timeout = config.idle_timeout;
            let frame_assembly_timeout = config.frame_assembly_timeout;
            // One admission slot per Unix client, shared with the global drain
            // bound. The single-CPU lease handoff is TCP-reactor specific, so
            // Unix peers keep their own bounded thread and never borrow one.
            let permit = Permit::acquire(&admitted);
            let (sender, receiver) = sync_channel(Store::pubsub_queue_capacity());
            let mut session = Session::new();
            session.set_pubsub_sender(sender);
            store.register_unix_client(session.id(), &path_text, control_stream.try_clone()?);
            let control = crate::engine::ControlSocket::Unix(control_stream);
            let client_stopping = Arc::clone(&stopping);
            let client_path = path_text.clone();
            let thread = thread::Builder::new()
                .name("rillcache-client".into())
                .stack_size(256 * 1024)
                .spawn(move || {
                    let mut connection = tls::Connection::unix(stream);
                    let context = ClientContext {
                        limits,
                        idle_timeout,
                        frame_assembly_timeout,
                        policy,
                        stopping: client_stopping,
                        permit: &permit,
                        sharing: None,
                    };
                    let _ =
                        serve_client(&mut connection, session, &store_handle, &context, receiver);
                    let _ = connection.shutdown(Shutdown::Both);
                    let _ = client_path;
                })?;
            workers.push(UnixWorker { control, thread });
        }
        Ok(())
    })();
    stop_workers(&workers, stopping.load(Ordering::Acquire));
    let mut result = result;
    for worker in workers {
        if let Err(error) = join(worker.thread) {
            result = result.and(Err(error));
        }
    }
    result
}
