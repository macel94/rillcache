//! Async transport over the published local-owner / Store compatibility APIs.

#[cfg(test)]
#[path = "tokio_io_tests.rs"]
mod tests;

use super::*;
use crate::engine::{ServerServices, ShardExecutor};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Mutex;
use std::task::Poll;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener as TokioListener, TcpStream as TokioStream};
use tokio::sync::{Semaphore, mpsc, oneshot};
use tokio::task::JoinSet;

const ROUTE_CAPACITY: usize = 32;
const COMMAND_QUANTUM: usize = 64;
const OUTPUT_QUANTUM: usize = 64 * 1024;
const MAX_READ: usize = 16 * 1024;
const POLL_TICK: Duration = Duration::from_millis(10);

type Controls = Arc<Mutex<HashMap<u64, TcpStream>>>;
type Tasks = JoinSet<io::Result<()>>;
type AcceptedSocket = (
    TokioStream,
    std::net::SocketAddr,
    Option<Arc<super::tls::TlsAcceptor>>,
);
type ColdJob = Box<dyn FnOnce() + Send>;

struct Accepted {
    stream: TcpStream,
    session: Session,
    pubsub: Receiver<Vec<u8>>,
    registration: ClientRegistration,
}

pub(crate) struct TlsAccepted {
    stream: TcpStream,
    acceptor: Arc<super::tls::TlsAcceptor>,
    session: Session,
    pubsub: Receiver<Vec<u8>>,
    control: TcpStream,
    registration: ClientRegistration,
}

pub(crate) struct ClientRegistration {
    id: u64,
    store: Arc<ServerServices>,
    controls: Option<Controls>,
}

impl ClientRegistration {
    pub(crate) fn untracked(id: u64, store: Arc<ServerServices>) -> Self {
        Self {
            id,
            store,
            controls: None,
        }
    }

    fn track(&mut self, controls: Controls, control: TcpStream) -> io::Result<()> {
        controls
            .lock()
            .map_err(|_| io::Error::other("Tokio client registry poisoned"))?
            .insert(self.id, control);
        self.controls = Some(controls);
        Ok(())
    }
}

impl Drop for ClientRegistration {
    fn drop(&mut self) {
        self.store.pubsub_remove_client(self.id);
        self.store.unregister_client(self.id);
        if let Some(controls) = &self.controls
            && let Ok(mut controls) = controls.lock()
        {
            controls.remove(&self.id);
        }
    }
}

struct Lane {
    sender: mpsc::Sender<Accepted>,
    thread: JoinHandle<io::Result<()>>,
}

// Tokio catches task panics. Publish fail-stop while unwinding, before another
// local task can observe Data after a partially executed owner turn.
struct FailureStop {
    stopping: Arc<AtomicBool>,
    controls: Controls,
}
impl Drop for FailureStop {
    fn drop(&mut self) {
        if thread::panicking() {
            self.stopping.store(true, Ordering::Release);
            close_controls(&self.controls);
        }
    }
}

struct Context {
    config: Config,
    store: Arc<Store>,
    stopping: Arc<AtomicBool>,
    controls: Controls,
    cold: ColdExecutor,
    task_limit: Option<usize>,
}

impl Context {
    fn tasks_at_capacity(&self, active: usize) -> bool {
        if let Some(limit) = self.task_limit {
            return active >= limit;
        }
        // Registration includes queued clients. Honor increases and let
        // already-admitted work start after a decrease. The accept loop
        // still rejects new sockets at the lower limit.
        active >= self.store.max_clients() && active >= self.store.connected_clients()
    }

    fn failure_guard(&self) -> FailureStop {
        FailureStop {
            stopping: Arc::clone(&self.stopping),
            controls: Arc::clone(&self.controls),
        }
    }

    async fn maintain_cold(&self) -> io::Result<bool> {
        let result = self
            .cold
            .run(
                &mut Session::new(),
                &mut Vec::new(),
                self,
                ColdOperation::Maintenance,
            )
            .await;
        match result {
            Ok(_) => Ok(!self.stopped()),
            // SHUTDOWN can finish while maintenance waits for the single cold
            // permit. This is cancellation, not a failed network runtime.
            Err(error) if error.kind() == io::ErrorKind::Interrupted && self.stopped() => Ok(false),
            Err(error) => Err(error),
        }
    }

    fn stopped(&self) -> bool {
        self.stopping.load(Ordering::Acquire) || self.store.shutdown_requested()
    }

    fn reply_timeout(&self) -> Duration {
        let stalled = self
            .config
            .write_stall_timeout
            .unwrap_or(self.config.idle_timeout)
            .min(self.config.idle_timeout);
        if self.stopped() {
            stalled.min(CLIENT_DRAIN_TIMEOUT)
        } else {
            stalled
        }
    }

    fn stop(&self) {
        self.stopping.store(true, Ordering::Release);
        shutdown_read_controls(&self.controls);
    }

    fn spawn(
        self: &Arc<Self>,
        tasks: &mut Tasks,
        accepted: Accepted,
        executor: Option<Rc<ShardExecutor>>,
    ) {
        let context = Arc::clone(self);
        tasks.spawn_local(async move {
            let _failure = context.failure_guard();
            let _registration = accepted.registration;
            let stream = TokioStream::from_std(accepted.stream)?;
            let mut stream = stream;
            let result = serve_connection(
                &mut stream,
                accepted.session,
                accepted.pubsub,
                &context,
                executor,
            )
            .await;
            result.and(stream.shutdown().await)
        });
    }

    fn spawn_tls(
        self: &Arc<Self>,
        tasks: &mut Tasks,
        accepted: TlsAccepted,
        executor: Option<Rc<ShardExecutor>>,
    ) {
        let context = Arc::clone(self);
        tasks.spawn_local(async move {
            let TlsAccepted {
                stream: socket,
                acceptor,
                session,
                pubsub,
                control,
                mut registration,
            } = accepted;
            registration.track(Arc::clone(&context.controls), control)?;
            let handshake = tokio::task::spawn_blocking(move || {
                socket.set_nonblocking(false)?;
                let (connection, mapped_user) = acceptor.accept(socket)?;
                let (conn, socket) = connection.into_async_parts()?;
                Ok::<_, io::Error>((socket, conn, mapped_user))
            })
            .await
            .map_err(|error| io::Error::other(format!("TLS handshake task failed: {error}")))?;
            let (socket, conn, mapped_user) = handshake?;
            let result = serve_tls_client(
                socket,
                conn,
                mapped_user,
                session,
                pubsub,
                &context,
                executor,
            )
            .await;
            drop(registration);
            result
        });
    }
}

fn close_controls(controls: &Controls) {
    if let Ok(controls) = controls.lock() {
        for control in controls.values() {
            let _ = control.shutdown(Shutdown::Both);
        }
    }
}

fn shutdown_read_controls(controls: &Controls) {
    if let Ok(controls) = controls.lock() {
        for control in controls.values() {
            let _ = control.shutdown(Shutdown::Read);
        }
    }
}

// One cold executor, not Tokio's unbounded blocking-task queue. Its single
// permit is acquired BEFORE copying a request or moving session/output state,
// and is owned by the job until completion even if its receiver disappears.
// This keeps ACL/paused disk-capable commands off network runtimes without
// introducing a hop for ordinary commands or changing Session's epilogue.
struct ColdExecutor {
    sender: mpsc::Sender<ColdJob>,
    permit: Arc<Semaphore>,
}

enum ColdOperation<'a> {
    Command(&'a [u8]),
    ClientCertificate { client_id: u64, username: &'a [u8] },
    Paused,
    Blocked,
    Maintenance,
}

impl ColdExecutor {
    async fn run(
        &self,
        session: &mut Session,
        output: &mut Vec<u8>,
        context: &Context,
        operation: ColdOperation<'_>,
    ) -> io::Result<Option<Action>> {
        let permit = Arc::clone(&self.permit)
            .acquire_owned()
            .await
            .map_err(|_| io::Error::other("cold executor stopped"))?;
        if context.stopped() && !matches!(&operation, ColdOperation::Command(_)) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "server stopping",
            ));
        }
        let frame = match operation {
            ColdOperation::Command(frame) => Some(frame.to_vec()),
            ColdOperation::ClientCertificate { .. }
            | ColdOperation::Paused
            | ColdOperation::Blocked
            | ColdOperation::Maintenance => None,
        };
        let client_certificate = match operation {
            ColdOperation::ClientCertificate {
                client_id,
                username,
            } => Some((client_id, username.to_vec())),
            _ => None,
        };
        let blocked = matches!(operation, ColdOperation::Blocked);
        let maintenance = matches!(operation, ColdOperation::Maintenance);
        let mut owned_session = std::mem::take(session);
        let mut owned_output = std::mem::take(output);
        let store = Arc::clone(&context.store);
        let limits = context.config.limits;
        let (sender, receiver) = oneshot::channel();
        let job = Box::new(move || {
            let _permit = permit;
            let action = if let Some(frame) = frame {
                dispatch_request(&frame, limits, |args| {
                    owned_session.execute(&store, args, &mut owned_output)
                })
                .expect("previously validated cold frame")
                .map(|(action, _)| action)
            } else if let Some((client_id, username)) = client_certificate {
                match store.authenticate_client_certificate_user(client_id, &username) {
                    Ok(canonical) => {
                        owned_session.set_tls_client_user(canonical);
                        Some(Action::Continue)
                    }
                    Err(_) => Some(Action::Close),
                }
            } else if maintenance {
                store.purge_expired(128);
                store.evict_over_budget();
                None
            } else if blocked {
                owned_session.poll_blocked(&store).map(|reply| {
                    owned_output.extend_from_slice(&reply);
                    Action::Continue
                })
            } else {
                owned_session.poll_paused(&store).map(|(reply, action)| {
                    owned_output.extend_from_slice(&reply);
                    action
                })
            };
            let _ = sender.send((owned_session, owned_output, action));
        });
        if self.sender.send(job).await.is_err() {
            context.stop();
            return Err(io::Error::other("cold executor exited unexpectedly"));
        }
        match receiver.await {
            Ok((returned_session, returned_output, action)) => {
                *session = returned_session;
                *output = returned_output;
                Ok(action)
            }
            Err(_) => {
                context.stop();
                Err(io::Error::other("cold command panicked"))
            }
        }
    }
}

pub(super) fn serve(
    listener: TcpListener,
    config: Config,
    store: Arc<Store>,
    stopping: Arc<AtomicBool>,
    workers: usize,
) -> io::Result<()> {
    serve_with_task_limit(listener, None, config, store, stopping, workers, None)
}

pub(super) fn serve_with_tls(
    listener: TcpListener,
    tls_listener: TcpListener,
    acceptor: Arc<super::tls::TlsAcceptor>,
    config: Config,
    store: Arc<Store>,
    stopping: Arc<AtomicBool>,
) -> io::Result<()> {
    serve_with_task_limit(
        listener,
        Some((tls_listener, acceptor)),
        config,
        store,
        stopping,
        1,
        None,
    )
}

fn serve_with_task_limit(
    listener: TcpListener,
    tls: Option<(TcpListener, Arc<super::tls::TlsAcceptor>)>,
    config: Config,
    store: Arc<Store>,
    stopping: Arc<AtomicBool>,
    workers: usize,
    task_limit: Option<usize>,
) -> io::Result<()> {
    let cores = core_affinity::get_core_ids().unwrap_or_default();
    let workers = workers.clamp(1, 64);
    let controls = Arc::new(Mutex::new(HashMap::new()));
    // Compatibility modes have one published synchronous Store owner. Start it
    // outside any async runtime; all later bridge calls use the cold service.
    if workers > 1 || (config.tls_bind_addr.is_some() && tls.is_none()) {
        store.ensure_external_owner();
    }
    let (sender, mut receiver) = mpsc::channel::<ColdJob>(1);
    let cold_failure = FailureStop {
        stopping: Arc::clone(&stopping),
        controls: Arc::clone(&controls),
    };
    let cold_thread = thread::Builder::new()
        .name("rillcache-cold-io".into())
        .spawn(move || {
            let _failure = cold_failure;
            while let Some(job) = receiver.blocking_recv() {
                job();
            }
        })?;
    let context = Arc::new(Context {
        config,
        store,
        stopping,
        controls,
        cold: ColdExecutor {
            sender,
            permit: Arc::new(Semaphore::new(1)),
        },
        task_limit: task_limit.map(|limit| limit.max(1)),
    });
    // Runtime zero accepts AND serves clients. Exactly N network runtime
    // threads, plus one separately accounted cold-service thread; no N+1
    // accept-runtime topology. Affinity never wraps or duplicates logical IDs.
    let mut lanes = Vec::with_capacity(workers - 1);
    let result = (|| {
        for worker_index in 1..workers {
            let (sender, receiver) = mpsc::channel(ROUTE_CAPACITY);
            let worker_context = Arc::clone(&context);
            let core = cores.get(worker_index).copied();
            let thread = thread::Builder::new()
                .name(format!("rillcache-tokio-{worker_index}"))
                .spawn(move || {
                    pin_remote_worker(worker_index, core);
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()?;
                    tokio::task::LocalSet::new()
                        .block_on(&runtime, worker(receiver, worker_context))
                })?;
            lanes.push(Lane { sender, thread });
        }
        // Runtime zero can be the CLI process leader. Its affinity belongs to
        // the launcher: narrowing it changes the externally observed cpuset
        // contract (and also changes this calling thread after run returns).
        // Only remote network threads attempt per-worker affinity.
        let _ = writeln!(
            io::stderr().lock(),
            "rillcache: Tokio runtime 0 preserves launcher affinity"
        );
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        tokio::task::LocalSet::new().block_on(
            &runtime,
            accept_with_storage(listener, tls, Arc::clone(&context), &lanes),
        )
    })();
    context.stop();
    let mut result = result;
    // Even startup failure joins every already-started worker and the service.
    for lane in lanes {
        drop(lane.sender);
        result = result.and(join_result(lane.thread));
    }
    drop(context); // close the cold queue only after every client has joined
    result.and(join(cold_thread))
}

fn pin_remote_worker(index: usize, core: Option<core_affinity::CoreId>) {
    debug_assert!(index > 0, "runtime zero preserves its launcher's affinity");
    let applied = core.is_some_and(core_affinity::set_for_current);
    // Diagnostics must not crash a server whose launcher's stderr pipe closed.
    let _ = writeln!(
        io::stderr().lock(),
        "rillcache: Tokio runtime {index} affinity cpu={:?} applied={applied}",
        core.map(|core| core.id)
    );
}

fn reap(tasks: &mut Tasks) -> io::Result<()> {
    let mut result = Ok(());
    while let Some(task) = tasks.try_join_next() {
        if let Err(error) = task {
            result = result.and(Err(io::Error::other(format!(
                "Tokio client task failed: {error}"
            ))));
        }
        // Network/protocol io::Errors are connection-local; task panics are not.
    }
    result
}

async fn join_tasks(tasks: &mut Tasks) -> io::Result<()> {
    let mut result = Ok(());
    while let Some(task) = tasks.join_next().await {
        if let Err(error) = task {
            result = result.and(Err(io::Error::other(format!(
                "Tokio client task failed: {error}"
            ))));
        }
    }
    result
}

async fn join_tasks_bounded(context: &Context, tasks: &mut Tasks) -> io::Result<()> {
    let deadline = Instant::now() + CLIENT_DRAIN_TIMEOUT;
    let mut result = Ok(());
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        match tokio::time::timeout(remaining, tasks.join_next()).await {
            Ok(Some(Err(error))) => {
                result = result.and(Err(io::Error::other(format!(
                    "Tokio client task failed: {error}"
                ))));
            }
            Ok(Some(Ok(_))) => {}
            Ok(None) => return result,
            Err(_) => break,
        }
    }
    // Do not let an unread/slow client keep a network lane alive indefinitely.
    close_controls(&context.controls);
    result.and(join_tasks(tasks).await)
}

async fn accept_with_storage(
    listener: TcpListener,
    tls: Option<(TcpListener, Arc<super::tls::TlsAcceptor>)>,
    context: Arc<Context>,
    lanes: &[Lane],
) -> io::Result<()> {
    // Install !Send Data on runtime zero; integrated TLS sessions share this
    // executor. Multiple network runtimes retain the compatibility owner.
    let local = if lanes.is_empty() {
        context.store.install_local()
    } else {
        None
    };
    let (executor, driver) = if let Some((executor, inbox)) = local {
        let executor = Rc::new(executor);
        let owner = Rc::clone(&executor);
        let finished = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&finished);
        let failure_context = Arc::clone(&context);
        let driver = tokio::task::spawn_local(async move {
            let _failure = failure_context.failure_guard();
            // Cold paused-command resumption can use the external bridge.
            // Service it on this same owner without blocking a network task,
            // including while client tasks are being joined on shutdown.
            while !stop.load(Ordering::Acquire) {
                inbox.drain(owner.as_ref());
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            inbox.drain(owner.as_ref());
        });
        (Some(executor), Some((finished, driver)))
    } else {
        (None, None)
    };
    let mut result = accept_loop(listener, tls, Arc::clone(&context), lanes, executor).await;
    if let Some((finished, driver)) = driver {
        // A task panic/cancellation can drop its reply receiver while a cold
        // job still owns session state. Keep the local bridge/Data alive until
        // that job releases its permit, not merely until socket tasks join.
        let drained = context.cold.permit.acquire().await;
        if drained.is_err() {
            result = result.and(Err(io::Error::other(
                "cold service admission closed during drain",
            )));
        }
        finished.store(true, Ordering::Release);
        if let Err(error) = driver.await {
            result = result.and(Err(io::Error::other(format!(
                "local Store bridge task failed: {error}"
            ))));
        }
    }
    result
}

fn poll_accept(
    listener: &TokioListener,
    cx: &mut std::task::Context<'_>,
    acceptor: Option<&Arc<super::tls::TlsAcceptor>>,
) -> Poll<io::Result<AcceptedSocket>> {
    match listener.poll_accept(cx) {
        Poll::Ready(Ok((stream, peer))) => Poll::Ready(Ok((stream, peer, acceptor.cloned()))),
        Poll::Ready(Err(error)) => Poll::Ready(Err(error)),
        Poll::Pending => Poll::Pending,
    }
}

async fn accept_next(
    listener: &TokioListener,
    tls: Option<&(TokioListener, Arc<super::tls::TlsAcceptor>)>,
    prefer_tls: bool,
) -> io::Result<AcceptedSocket> {
    std::future::poll_fn(|cx| match (prefer_tls, tls) {
        (true, Some((tls_listener, acceptor))) => {
            let first = poll_accept(tls_listener, cx, Some(acceptor));
            if first.is_ready() {
                first
            } else {
                poll_accept(listener, cx, None)
            }
        }
        (false, Some((tls_listener, acceptor))) => {
            let first = poll_accept(listener, cx, None);
            if first.is_ready() {
                first
            } else {
                poll_accept(tls_listener, cx, Some(acceptor))
            }
        }
        (_, None) => poll_accept(listener, cx, None),
    })
    .await
}

async fn accept_loop(
    listener: TcpListener,
    tls: Option<(TcpListener, Arc<super::tls::TlsAcceptor>)>,
    context: Arc<Context>,
    lanes: &[Lane],
    executor: Option<Rc<ShardExecutor>>,
) -> io::Result<()> {
    let listener = TokioListener::from_std(listener)?;
    let tls = tls
        .map(|(listener, acceptor)| {
            TokioListener::from_std(listener).map(|listener| (listener, acceptor))
        })
        .transpose()?;
    let mut tasks = Tasks::new();
    let mut pending = None;
    let mut next_lane = 0;
    let mut prefer_tls = false;
    let mut turns = 0usize;
    let mut maintenance = Instant::now();
    let result = async {
        loop {
            reap(&mut tasks)?;
            if context.stopped() {
                return Ok(());
            }
            if lanes.iter().any(|lane| lane.thread.is_finished()) {
                return Err(io::Error::other("Tokio network worker exited unexpectedly"));
            }
            if maintenance.elapsed() >= context.config.maintenance_interval {
                // Journal/audit configurations use the proven fallback. No
                // sync/rewrite or other filesystem maintenance runs here.
                if let Some(executor) = &executor {
                    executor.purge_expired(128);
                } else if !context.maintain_cold().await? {
                    return Ok(());
                }
                maintenance = Instant::now();
            }
            turns += 1;
            if turns.is_multiple_of(COMMAND_QUANTUM) {
                tokio::task::yield_now().await;
            }
            if let Some(accepted) = pending.take() {
                // Try each lane once. Retain ownership on saturation, service
                // maintenance/stop each tick, and NEVER drop a pending client
                // just because another task finished. Do not await join_next
                // while sockets are open: idle clients might never finish.
                let count = lanes.len() + 1;
                pending = Some(accepted);
                for offset in 0..count {
                    let index = (next_lane + offset) % count;
                    if index == 0 {
                        if context.tasks_at_capacity(tasks.len()) {
                            continue;
                        }
                        context.spawn(
                            &mut tasks,
                            pending.take().expect("pending client"),
                            executor.clone(),
                        );
                    } else {
                        match lanes[index - 1]
                            .sender
                            .try_send(pending.take().expect("pending client"))
                        {
                            Ok(()) => {}
                            Err(mpsc::error::TrySendError::Full(value)) => {
                                pending = Some(value);
                                continue;
                            }
                            Err(mpsc::error::TrySendError::Closed(_)) => {
                                return Err(io::Error::other("Tokio network worker stopped"));
                            }
                        }
                    }
                    next_lane = (index + 1) % count;
                    break;
                }
                if pending.is_some() {
                    tokio::time::sleep(POLL_TICK).await;
                }
                continue;
            }
            let (mut stream, peer, acceptor) = match tokio::time::timeout(
                POLL_TICK,
                accept_next(&listener, tls.as_ref(), prefer_tls),
            )
            .await
            {
                Err(_) => continue,
                Ok(Ok(pair)) => pair,
                Ok(Err(error)) if error.kind() == io::ErrorKind::Interrupted => continue,
                Ok(Err(error)) => return Err(error),
            };
            prefer_tls = !prefer_tls;
            context.store.record_connection();
            if context.store.connected_clients() >= context.store.max_clients() {
                context.store.record_rejected_connection();
                if acceptor.is_none() {
                    let reply = b"-ERR max number of clients reached\r\n";
                    if matches!(
                        tokio::time::timeout(POLL_TICK, stream.write_all(reply)).await,
                        Ok(Ok(()))
                    ) {
                        context.store.record_net_output(reply.len() as u64);
                    }
                }
                continue;
            }
            stream.set_nodelay(true)?;
            let local = stream.local_addr()?;
            let stream = stream.into_std()?;
            let control = stream.try_clone()?;
            let (sender, pubsub) = sync_channel(Store::pubsub_queue_capacity());
            let mut session = Session::new();
            session.set_peer(peer);
            session.set_pubsub_sender(sender);
            let id = session.id();
            let store = context.store.services_handle();
            context
                .store
                .register_client(id, peer, local, control.try_clone()?);
            if let Some(acceptor) = acceptor {
                context.spawn_tls(
                    &mut tasks,
                    TlsAccepted {
                        stream,
                        acceptor,
                        session,
                        pubsub,
                        control,
                        registration: ClientRegistration::untracked(id, store),
                    },
                    executor.clone(),
                );
            } else {
                let mut registration = ClientRegistration::untracked(id, store);
                registration.track(Arc::clone(&context.controls), control)?;
                pending = Some(Accepted {
                    stream,
                    session,
                    pubsub,
                    registration,
                });
            }
        }
    }
    .await;
    // Stop and close BEFORE joining: read/write/paused/blocked tasks, and remote
    // lanes saturated with admitted clients, must all observe cancellation.
    context.stop();
    drop(pending);
    drop(listener);
    result.and(join_tasks_bounded(&context, &mut tasks).await)
}

async fn worker(mut receiver: mpsc::Receiver<Accepted>, context: Arc<Context>) -> io::Result<()> {
    let mut tasks = Tasks::new();
    let result = async {
        loop {
            reap(&mut tasks)?;
            if context.stopped() {
                return Ok(());
            }
            if context.tasks_at_capacity(tasks.len()) {
                // Capacity includes active tasks, not just the routing mailbox.
                // Poll stop even if every active client is idle/backpressured.
                tokio::time::sleep(POLL_TICK).await;
                continue;
            }
            match tokio::time::timeout(POLL_TICK, receiver.recv()).await {
                Ok(Some(accepted)) => context.spawn(&mut tasks, accepted, None),
                Ok(None) => return Ok(()),
                Err(_) => {}
            }
        }
    }
    .await;
    context.stop();
    drop(receiver); // drop queued registrations before joining active tasks
    result.and(join_tasks_bounded(&context, &mut tasks).await)
}

async fn write_reply<S: AsyncWrite + Unpin>(
    stream: &mut S,
    reply: &[u8],
    timeout: Duration,
    services: &crate::engine::ServerServices,
) -> io::Result<()> {
    // The deadline is per write-progress step, not per reply: a slow but
    // continuously draining reader must survive arbitrarily long replies, while
    // a peer that stops draining is shed after one full timeout without any
    // progress. Each cancelled write is terminal (the connection is dropped).
    let mut rest = reply;
    while !rest.is_empty() {
        let chunk = &rest[..rest.len().min(OUTPUT_QUANTUM)];
        let written = tokio::time::timeout(timeout, stream.write(chunk))
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "client write timeout"))??;
        if written == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        services.record_net_output(written as u64);
        rest = &rest[written..];
        if !rest.is_empty() {
            tokio::task::yield_now().await;
        }
    }
    Ok(())
}

async fn close_after_reply<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    reply: &[u8],
    timeout: Duration,
    services: &crate::engine::ServerServices,
) -> io::Result<()> {
    write_reply(stream, reply, timeout, services).await?;
    stream.shutdown().await?;
    // A single total drain deadline, not a fresh deadline per incoming chunk.
    let _ = tokio::time::timeout(POLL_TICK, async {
        let mut discard = [0u8; MAX_READ];
        loop {
            match stream.read(&mut discard).await {
                Ok(0) => return Ok(()),
                Ok(size) => services.record_net_input(size as u64),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
    })
    .await;
    Ok(())
}

// ACL GENPASS reads /dev/urandom without holding a data/auth lock. ACL-file
// configurations use the fallback because SAVE/LOAD hold auth during disk I/O.
// Session::queue rejects ACL inside MULTI; EXEC therefore stays synchronous and
// cannot perform ACL disk I/O. Paused resumption also uses the cold executor.
fn cold_command(args: &[&[u8]]) -> bool {
    args.first()
        .is_some_and(|name| name.eq_ignore_ascii_case(b"ACL"))
}

async fn serve_tls_client(
    socket: TcpStream,
    conn: rustls::ServerConnection,
    mapped_user: Option<Vec<u8>>,
    mut session: Session,
    pubsub: Receiver<Vec<u8>>,
    context: &Context,
    executor: Option<Rc<ShardExecutor>>,
) -> io::Result<()> {
    let stream = TokioStream::from_std(socket)?;
    let mut stream = crate::server::tls::AsyncTlsStream::new(stream, conn);
    if let Some(username) = mapped_user {
        let mut output = Vec::new();
        let client_id = session.id();
        if context
            .cold
            .run(
                &mut session,
                &mut output,
                context,
                ColdOperation::ClientCertificate {
                    client_id,
                    username: &username,
                },
            )
            .await?
            == Some(Action::Close)
        {
            return Ok(());
        }
    }
    serve_connection(&mut stream, session, pubsub, context, executor).await?;
    match tokio::time::timeout(context.reply_timeout(), stream.shutdown()).await {
        Ok(result) => result,
        Err(_) => Err(io::Error::new(io::ErrorKind::TimedOut, "TLS close timeout")),
    }
}

async fn serve_connection<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: &mut S,
    mut session: Session,
    pubsub: Receiver<Vec<u8>>,
    context: &Context,
    executor: Option<Rc<ShardExecutor>>,
) -> io::Result<()> {
    let config = &context.config;
    let mut input = Vec::with_capacity(8192.min(config.limits.max_frame_bytes));
    let mut output = Vec::with_capacity(8192);
    let mut chunk = [0u8; MAX_READ];
    let mut activity = Instant::now();
    let mut frame_deadline = crate::frame_deadline::FrameDeadline::default();
    loop {
        if context.stopped() && input.is_empty() && output.is_empty() {
            return Ok(());
        }
        let mut pushed = 0;
        while pushed < COMMAND_QUANTUM && output.len() < OUTPUT_QUANTUM {
            match pubsub.try_recv() {
                Ok(frame) => {
                    output.extend_from_slice(&frame);
                    pushed += 1;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) if session.is_replicating() => {
                    // The primary dropped this sink after the replica fell behind.
                    return Ok(());
                }
                Err(_) => break,
            }
        }
        if session.is_replicating() {
            match &executor {
                Some(executor) => session.pump_replication(executor.as_ref(), &mut output),
                None => session.pump_replication(&*context.store, &mut output),
            };
        }
        if session.is_blocked() {
            if let Some(executor) = &executor {
                if let Some(reply) = session.poll_blocked_on(executor.as_ref()) {
                    output.extend_from_slice(&reply);
                }
            } else {
                context
                    .cold
                    .run(&mut session, &mut output, context, ColdOperation::Blocked)
                    .await?;
            }
        }
        if session.is_paused()
            && let Some(Action::Close) = context
                .cold
                .run(&mut session, &mut output, context, ColdOperation::Paused)
                .await?
        {
            write_reply(
                &mut stream,
                &output,
                context.reply_timeout(),
                context.store.as_ref(),
            )
            .await?;
            return Ok(());
        }
        if !output.is_empty() {
            write_reply(
                &mut stream,
                &output,
                context.reply_timeout(),
                context.store.as_ref(),
            )
            .await?;
            output.clear();
            activity = Instant::now();
            if context.stopped() && input.is_empty() {
                return Ok(());
            }
        }

        if !session.is_blocked() && !session.is_paused() {
            let mut consumed = 0usize;
            let mut need_input = false;
            for _ in 0..COMMAND_QUANTUM {
                let mut cold = false;
                match dispatch_request(&input[consumed..], config.limits, |args| {
                    cold = executor.is_none() || cold_command(args);
                    if cold || args.is_empty() {
                        Action::Continue
                    } else {
                        session.execute_on(
                            executor.as_ref().expect("local executor").as_ref(),
                            args,
                            &mut output,
                        )
                    }
                }) {
                    Ok(Some((mut action, used))) => {
                        if cold {
                            action = context
                                .cold
                                .run(
                                    &mut session,
                                    &mut output,
                                    context,
                                    ColdOperation::Command(&input[consumed..consumed + used]),
                                )
                                .await?
                                .expect("complete cold command");
                        }
                        consumed += used;
                        if action == Action::Close {
                            write_reply(
                                &mut stream,
                                &output,
                                context.reply_timeout(),
                                context.store.as_ref(),
                            )
                            .await?;
                            return Ok(());
                        }
                        if session.is_blocked()
                            || session.is_paused()
                            || output.len() >= OUTPUT_QUANTUM
                        {
                            break;
                        }
                    }
                    Ok(None) => {
                        need_input = true;
                        break;
                    }
                    Err(error) => {
                        write!(output, "-ERR Protocol error: {error}\r\n")?;
                        close_after_reply(
                            &mut stream,
                            &output,
                            context.reply_timeout(),
                            context.store.as_ref(),
                        )
                        .await?;
                        return Ok(());
                    }
                }
            }
            if consumed > 0 {
                input.drain(..consumed);
            }
            if need_input && !input.is_empty() {
                let now = Instant::now();
                frame_deadline.observe_incomplete(true, now);
                if frame_deadline.expired_at(config.frame_assembly_timeout, now) {
                    return Ok(());
                }
            } else {
                frame_deadline.clear();
            }
            // No new dispatch/read while reply bytes are backpressured. The
            // 64 KiB batch bound can be exceeded by ONE existing atomic reply;
            // it is not a dishonest hard maximum or a change to wire semantics.
            if !output.is_empty() {
                write_reply(
                    &mut stream,
                    &output,
                    context.reply_timeout(),
                    context.store.as_ref(),
                )
                .await?;
                output.clear();
                activity = Instant::now();
            }
            if context.stopped() && input.is_empty() {
                return Ok(());
            }
            if !need_input && !input.is_empty() && !session.is_blocked() && !session.is_paused() {
                tokio::task::yield_now().await;
                continue;
            }
        }

        let room = config
            .limits
            .max_frame_bytes
            .saturating_sub(input.len())
            .min(chunk.len());
        if room == 0 {
            close_after_reply(
                &mut stream,
                b"-ERR Protocol error: request frame limit exceeded\r\n",
                context.reply_timeout(),
                context.store.as_ref(),
            )
            .await?;
            return Ok(());
        }
        let asynchronous = session.is_subscribed()
            || session.is_monitoring()
            || session.is_replicating()
            || session.is_blocked()
            || session.is_paused();
        let mut wait = if asynchronous {
            POLL_TICK.min(config.idle_timeout)
        } else {
            config.idle_timeout.saturating_sub(activity.elapsed())
        };
        if let Some(remaining) = frame_deadline.remaining_now(config.frame_assembly_timeout) {
            wait = wait.min(remaining);
        }
        if wait.is_zero() {
            return Ok(());
        }
        let read = stream.read(&mut chunk[..room]);
        #[cfg(test)]
        let read = tests::observe_read_wait(read);
        match tokio::time::timeout(wait, read).await {
            Err(_) if frame_deadline.expired_now(config.frame_assembly_timeout) => {
                return Ok(());
            }
            Err(_) if asynchronous => continue,
            Err(_) => return Ok(()),
            Ok(Ok(0)) => {
                if !input.is_empty() && !context.stopped() {
                    write_reply(
                        &mut stream,
                        b"-ERR Protocol error: unexpected end of stream\r\n",
                        context.reply_timeout(),
                        context.store.as_ref(),
                    )
                    .await?;
                }
                return Ok(());
            }
            Ok(Ok(size)) => {
                context.store.record_net_input(size as u64);
                input.extend_from_slice(&chunk[..size]);
                activity = Instant::now();
            }
            Ok(Err(error)) if error.kind() == io::ErrorKind::Interrupted => continue,
            Ok(Err(error)) => return Err(error),
        }
    }
}
