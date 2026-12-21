//! Optional bounded I/O/execution lanes using only safe standard-library APIs.
//! Nonblocking round-robin polling is portable, not an epoll/kqueue substitute.

use super::*;
use crate::engine::{BridgeInbox, Execution, StoreHandle};
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::{self, Receiver, Sender, sync_channel};
use std::time::Instant;

use crate::session::Session;

const QUANTUM: usize = 64;
const OUTPUT_CHUNK: usize = 64 * 1024;

struct PollWindow {
    until: Instant,
    run_since: Instant,
}
impl PollWindow {
    fn new(now: Instant) -> Self {
        Self {
            until: now,
            run_since: now,
        }
    }
    fn active(&mut self, now: Instant, progress: bool) -> bool {
        if progress {
            self.until = now + Duration::from_micros(FIXED_WORKER_ACTIVE_POLL_US);
        }
        now < self.until
    }
    fn yield_due(&mut self, now: Instant, budget_us: u64, peers: bool) -> bool {
        if budget_us == 0
            || !peers
            || now.duration_since(self.run_since) < Duration::from_micros(budget_us)
        {
            return false;
        }
        self.run_since = now;
        true
    }
    fn resumed(&mut self, now: Instant) {
        self.run_since = now;
    }
}

pub(super) struct Client {
    pub(super) stream: TcpStream,
    pub(super) services: Arc<crate::engine::ServerServices>,
    pub(super) session: Session,
    pub(super) input: Vec<u8>,
    pub(super) output: Vec<u8>,
    pub(super) sent: usize,
    pub(super) closing: bool,
    pub(super) eof: bool,
    pub(super) shutdown_drain: bool,
    /// EINTR is not WouldBlock: readiness owners must retain their runnable token.
    pub(super) retry_io: bool,
    pub(super) activity: Instant,
    /// Set while pending reply bytes make no write progress, cleared by any
    /// successful write (or an empty output buffer). A non-reading peer leaves
    /// this set even though the socket itself never becomes writable again.
    pub(super) stall_since: Option<Instant>,
    pub(super) frame_deadline: crate::frame_deadline::FrameDeadline,
    pub(super) _permit: Option<Permit>,
    pub(super) shutdown_on_drop: bool,
    pub(super) pubsub: Receiver<Vec<u8>>,
}

impl Drop for Client {
    fn drop(&mut self) {
        // Shut down before close even with unread input, as in blocking mode.
        if self.shutdown_on_drop {
            let _ = self.stream.shutdown(Shutdown::Both);
        }
    }
}

impl Client {
    pub(super) fn flush(&mut self) -> io::Result<bool> {
        if self.sent == self.output.len() {
            self.output.clear();
            self.sent = 0;
            self.stall_since = None;
            return Ok(false);
        }
        let end = self.output.len().min(self.sent + OUTPUT_CHUNK);
        match self.stream.write(&self.output[self.sent..end]) {
            Ok(0) => Err(io::ErrorKind::WriteZero.into()),
            Ok(size) => {
                self.services.record_net_output(size as u64);
                self.sent += size;
                self.activity = Instant::now();
                self.stall_since = None;
                if self.sent == self.output.len() {
                    self.output.clear();
                    self.sent = 0;
                }
                Ok(true)
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                self.retry_io |= error.kind() == io::ErrorKind::Interrupted;
                if self.stall_since.is_none() {
                    self.stall_since = Some(Instant::now());
                }
                Ok(false)
            }
            Err(error) => Err(error),
        }
    }

    /// Whether the connection has left reply bytes unwritten for longer than the
    /// configured slow-reader deadline. The deadline is independent of read
    /// idleness, so a peer that stops draining replies is shed even when
    /// `idle_timeout` is long. The clock is read only while a stall is armed.
    pub(super) fn write_stalled(&self, timeout: Option<Duration>) -> bool {
        match (timeout, self.stall_since) {
            (Some(timeout), Some(since)) => since.elapsed() >= timeout,
            _ => false,
        }
    }

    pub(super) fn open(&self, progress: bool, timeout: Duration) -> Option<bool> {
        (progress || self.activity.elapsed() < timeout).then_some(progress)
    }

    /// At most one bounded socket read per client/pass.
    pub(super) fn receive(&mut self, limits: Limits, chunk: &mut [u8]) -> io::Result<bool> {
        let room = (limits.max_frame_bytes - self.input.len()).min(chunk.len());
        if room == 0 {
            self.output
                .extend_from_slice(b"-ERR Protocol error: request frame limit exceeded\r\n");
            self.closing = true;
            return Ok(true);
        }
        match self.stream.read(&mut chunk[..room]) {
            Ok(0) => {
                self.eof = true;
                Ok(true)
            }
            Ok(size) => {
                self.services.record_net_input(size as u64);
                self.input.extend_from_slice(&chunk[..size]);
                self.activity = Instant::now();
                Ok(true)
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                self.retry_io |= error.kind() == io::ErrorKind::Interrupted;
                Ok(false)
            }
            Err(error) => Err(error),
        }
    }

    /// None means closed; Some indicates whether this pass made progress.
    pub(super) fn poll<E: Execution>(
        &mut self,
        store: &E,
        config: &Config,
        chunk: &mut [u8],
    ) -> io::Result<Option<bool>> {
        // Already-complete buffered commands take precedence over deadlines.
        self.retry_io = false;
        if self
            .frame_deadline
            .expired_now(config.frame_assembly_timeout)
        {
            return Ok(None);
        }
        let mut progress = self.flush()?;
        if self.write_stalled(config.write_stall_timeout) {
            return Ok(None);
        }
        if self.eof && self.input.is_empty() && self.output.is_empty() {
            return Ok(None);
        }
        // A deferred command can have following pipeline bytes buffered and
        // therefore never read the local half-close. Stop polling it during
        // shutdown, but keep flushing replies produced before cancellation.
        if self.shutdown_drain && (self.session.is_blocked() || self.session.is_paused()) {
            self.closing = true;
        }
        if self.closing {
            return Ok(if self.output.is_empty() {
                None
            } else {
                self.open(progress, config.idle_timeout)
            });
        }
        if self.session.is_subscribed()
            || self.session.is_monitoring()
            || self.session.is_replicating()
        {
            let mut pushed = 0;
            while pushed < 64 {
                match self.pubsub.try_recv() {
                    Ok(frame) => {
                        self.output.extend_from_slice(&frame);
                        pushed += 1;
                        if self.output.len() >= OUTPUT_CHUNK {
                            break;
                        }
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected)
                        if self.session.is_replicating() =>
                    {
                        // The primary dropped this sink because the replica fell
                        // behind its bounded queue; close instead of diverging.
                        self.closing = true;
                        break;
                    }
                    Err(_) => break,
                }
            }
            if self.session.pump_replication(store, &mut self.output) {
                pushed += 1;
            }
            if pushed > 0 {
                progress |= self.flush()?;
            }
            if self.closing {
                return Ok(if self.output.is_empty() {
                    None
                } else {
                    self.open(progress, config.idle_timeout)
                });
            }
        }
        if self.session.is_blocked() {
            if let Some(reply) = self.session.poll_blocked_on(store) {
                self.output.extend_from_slice(&reply);
                progress = true;
            }
            if !self.output.is_empty() {
                progress |= self.flush()?;
            }
            if self.session.is_blocked() {
                if self.eof {
                    return Ok(None);
                }
                if self.input.is_empty() {
                    let received = self.receive(config.limits, chunk)?;
                    progress |= received;
                    if self.eof {
                        return Ok(None);
                    }
                }
                return Ok(Some(progress));
            }
        }
        if self.session.is_paused() {
            if let Some((reply, action)) = self.session.poll_paused_on(store) {
                self.output.extend_from_slice(&reply);
                progress = true;
                if action == Action::Close {
                    self.closing = true;
                }
            }
            if self.session.is_paused() || self.session.is_blocked() {
                if self.eof {
                    return Ok(None);
                }
                if self.input.is_empty() {
                    let received = self.receive(config.limits, chunk)?;
                    progress |= received;
                    if self.eof {
                        return Ok(None);
                    }
                }
                return Ok(Some(progress));
            }
        }
        if !self.output.is_empty() {
            return Ok(self.open(progress, config.idle_timeout)); // Backpressure.
        }
        if self.closing {
            return Ok(None);
        }
        let read_first = self.input.is_empty() && !self.eof;
        if read_first {
            progress |= self.receive(config.limits, chunk)?;
            if self.input.is_empty() || self.closing {
                return Ok(if self.eof && self.output.is_empty() {
                    None
                } else {
                    self.open(progress, config.idle_timeout)
                });
            }
        }
        let mut consumed = 0;
        let mut need_input = false;
        for _ in 0..QUANTUM {
            match dispatch_request(&self.input[consumed..], config.limits, |args| {
                if args.is_empty() {
                    Action::Continue // Redis ignores an empty inline line.
                } else {
                    self.session.execute_on(store, args, &mut self.output)
                }
            }) {
                Ok(Some((action, used))) => {
                    consumed += used;
                    progress = true;
                    if action == Action::Close {
                        self.closing = true;
                        break;
                    }
                    self.frame_deadline.clear();
                    if self.session.is_blocked() || self.session.is_paused() {
                        break;
                    }
                    // At most one bounded reply can take us beyond this soft limit.
                    if self.output.len() >= OUTPUT_CHUNK {
                        break;
                    }
                }
                Ok(None) => {
                    // An empty suffix needs another read, not a frame timer.
                    if consumed < self.input.len() {
                        let now = Instant::now();
                        self.frame_deadline.observe_incomplete(true, now);
                        if self
                            .frame_deadline
                            .expired_at(config.frame_assembly_timeout, now)
                        {
                            return Ok(None);
                        }
                    }
                    need_input = true;
                    break;
                }
                Err(error) => {
                    write!(self.output, "-ERR Protocol error: {error}\r\n")?;
                    self.closing = true;
                    progress = true;
                    break;
                }
            }
        }
        if consumed == self.input.len() {
            self.input.clear();
        } else if consumed > 0 {
            self.input.drain(..consumed);
        }
        progress |= self.flush()?;
        if self.closing || !self.output.is_empty() || !need_input {
            return Ok(self.open(progress, config.idle_timeout));
        }
        if self.eof {
            if self.input.is_empty() || self.shutdown_drain {
                self.input.clear();
                return Ok(None);
            }
            self.output
                .extend_from_slice(b"-ERR Protocol error: unexpected end of stream\r\n");
            self.closing = true;
            return Ok(Some(true));
        }
        if !read_first {
            progress |= self.receive(config.limits, chunk)?;
        }
        Ok(self.open(progress, config.idle_timeout))
    }

    /// Worker-reactor pass: execute only bare connection-local commands, stop
    /// before the first data command and report that the connection must move
    /// to the owner-local executor. Buffered replies are flushed first; a
    /// backpressured output keeps the connection here for one more pass.
    pub(super) fn poll_local<E: Execution>(
        &mut self,
        store: &E,
        config: &Config,
        chunk: &mut [u8],
    ) -> io::Result<LocalPoll> {
        self.retry_io = false;
        if self
            .frame_deadline
            .expired_now(config.frame_assembly_timeout)
        {
            return Ok(LocalPoll::Closed);
        }
        let mut progress = self.flush()?;
        if self.write_stalled(config.write_stall_timeout) {
            return Ok(LocalPoll::Closed);
        }
        if self.closing {
            return Ok(if self.output.is_empty() {
                LocalPoll::Closed
            } else {
                LocalPoll::Progress(progress)
            });
        }
        // A worker never owns transaction, subscription, blocking or pause
        // state; migrate before touching it.
        if self.session.has_transaction()
            || self.session.is_subscribed()
            || self.session.is_monitoring()
            || self.session.is_replicating()
            || self.session.is_blocked()
            || self.session.is_paused()
        {
            return Ok(if self.output.is_empty() {
                LocalPoll::Migrate
            } else {
                LocalPoll::Progress(progress)
            });
        }
        if !self.output.is_empty() {
            return Ok(LocalPoll::Progress(progress));
        }
        let read_first = self.input.is_empty() && !self.eof;
        if read_first {
            progress |= self.receive(config.limits, chunk)?;
            if self.input.is_empty() || self.closing {
                return Ok(match self.open(progress, config.idle_timeout) {
                    Some(progress) => LocalPoll::Progress(progress),
                    None => LocalPoll::Closed,
                });
            }
        }
        let mut consumed = 0;
        let mut migrate = false;
        let mut need_input = false;
        for _ in 0..QUANTUM {
            match dispatch_request(&self.input[consumed..], config.limits, |args| {
                if args.is_empty() {
                    return Action::Continue;
                }
                if !self.session.is_local_command(store, args) {
                    migrate = true;
                    return Action::Continue;
                }
                self.session.execute_on(store, args, &mut self.output)
            }) {
                Ok(Some((action, used))) => {
                    if migrate {
                        break;
                    }
                    self.frame_deadline.clear();
                    consumed += used;
                    progress = true;
                    if action == Action::Close {
                        self.closing = true;
                        break;
                    }
                    if self.output.len() >= OUTPUT_CHUNK {
                        break;
                    }
                }
                Ok(None) => {
                    // An empty suffix needs another read, not a frame timer.
                    if consumed < self.input.len() {
                        let now = Instant::now();
                        self.frame_deadline.observe_incomplete(true, now);
                        if self
                            .frame_deadline
                            .expired_at(config.frame_assembly_timeout, now)
                        {
                            return Ok(LocalPoll::Closed);
                        }
                    }
                    need_input = true;
                    break;
                }
                Err(error) => {
                    write!(self.output, "-ERR Protocol error: {error}\r\n")?;
                    self.closing = true;
                    progress = true;
                    break;
                }
            }
        }
        if consumed == self.input.len() {
            self.input.clear();
        } else if consumed > 0 {
            self.input.drain(..consumed);
        }
        progress |= self.flush()?;
        if migrate {
            return Ok(if self.output.is_empty() {
                LocalPoll::Migrate
            } else {
                LocalPoll::Progress(progress)
            });
        }
        if self.closing {
            return Ok(if self.output.is_empty() {
                LocalPoll::Closed
            } else {
                LocalPoll::Progress(progress)
            });
        }
        if !self.output.is_empty() || !need_input {
            return Ok(LocalPoll::Progress(progress));
        }
        if self.eof {
            if self.input.is_empty() || self.shutdown_drain {
                self.input.clear();
                return Ok(LocalPoll::Closed);
            }
            self.output
                .extend_from_slice(b"-ERR Protocol error: unexpected end of stream\r\n");
            self.closing = true;
            return Ok(LocalPoll::Progress(true));
        }
        if !read_first {
            progress |= self.receive(config.limits, chunk)?;
        }
        Ok(match self.open(progress, config.idle_timeout) {
            Some(progress) => LocalPoll::Progress(progress),
            None => LocalPoll::Closed,
        })
    }
}

pub(super) enum LocalPoll {
    Closed,
    Progress(bool),
    Migrate,
}

struct Lane {
    sender: Sender<Client>,
    thread: JoinHandle<()>,
}

pub(super) fn serve(
    listener: TcpListener,
    config: Config,
    stopping: Arc<AtomicBool>,
    policy: SchedulingPolicy,
    store: Arc<Store>,
) -> io::Result<()> {
    let count = config.worker_threads.expect("fixed worker configuration");
    let admitted = Arc::new(AtomicUsize::new(0));
    let mut lanes: Vec<Lane> = Vec::new();
    let result = (|| {
        for index in 0..count {
            // The shared admission counter bounds the sum of all channel queues,
            // active clients and in-flight transfers by max_clients.
            let (sender, receiver) = mpsc::channel::<Client>();
            let store = Arc::clone(&store);
            let admitted = Arc::clone(&admitted);
            let stop = Arc::clone(&stopping);
            let config = config.clone();
            let reaper = index == 0;
            let thread = thread::Builder::new()
                .name(format!("rillcache-io-{index}"))
                .spawn(move || {
                    if count == 1
                        && let Some((executor, inbox)) = store.install_local()
                    {
                        run_lane(
                            executor,
                            Some(inbox),
                            receiver,
                            config,
                            stop,
                            admitted,
                            policy,
                            reaper,
                        );
                        return;
                    }
                    run_lane(
                        StoreHandle(store),
                        None,
                        receiver,
                        config,
                        stop,
                        admitted,
                        policy,
                        reaper,
                    );
                    // Dropping clients and queued transfers closes every socket and permit.
                })?;
            lanes.push(Lane { sender, thread });
        }
        let mut next = 0;
        while !stopping.load(Ordering::Acquire) {
            if store.shutdown_requested() {
                stopping.store(true, Ordering::Release);
                break;
            }
            if lanes.iter().any(|lane| lane.thread.is_finished()) {
                // A worker may observe the protocol shutdown request and exit
                // before this accept loop publishes the stopping flag.
                if stopping.load(Ordering::Acquire) || store.shutdown_requested() {
                    stopping.store(true, Ordering::Release);
                    break;
                }
                return Err(io::Error::other("I/O worker exited unexpectedly"));
            }
            let (mut stream, peer) = match listener.accept() {
                Ok(connection) => connection,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            stream.set_nodelay(true)?;
            store.record_connection();
            if admitted.load(Ordering::Acquire) >= store.max_clients() {
                store.record_rejected_connection();
                stream.set_write_timeout(Some(config.idle_timeout))?;
                let _ = tls::write_stream_counted(
                    &mut stream,
                    b"-ERR max number of clients reached\r\n",
                    &store,
                );
                let _ = stream.shutdown(Shutdown::Both);
                continue;
            }
            stream.set_nonblocking(true)?;
            let control = stream.try_clone()?;
            let (sender, receiver) = sync_channel(Store::pubsub_queue_capacity());
            let mut session = Session::new();
            session.set_peer(peer);
            session.set_pubsub_sender(sender);
            store.register_client(session.id(), peer, stream.local_addr()?, control);
            let client = Client {
                stream,
                services: store.services_handle(),
                session,
                input: Vec::with_capacity(8192.min(config.limits.max_frame_bytes)),
                output: Vec::with_capacity(8192),
                sent: 0,
                closing: false,
                eof: false,
                shutdown_drain: false,
                retry_io: false,
                activity: Instant::now(),
                stall_since: None,
                frame_deadline: crate::frame_deadline::FrameDeadline::default(),
                _permit: Some(Permit::acquire(&admitted)),
                shutdown_on_drop: true,
                pubsub: receiver,
            };
            if lanes[next].sender.send(client).is_err() {
                // Shutdown may race an accept already in flight. Closed receiver
                // after a stop request is cancellation, not a worker failure.
                if stopping.load(Ordering::Acquire) {
                    break;
                }
                return Err(io::Error::other("I/O worker unavailable"));
            }
            lanes[next].thread.thread().unpark();
            next = (next + 1) % count;
        }
        Ok(())
    })();
    stopping.store(true, Ordering::Release);
    for lane in &lanes {
        lane.thread.thread().unpark();
    }
    let mut result = result;
    for lane in lanes {
        if let Err(error) = join(lane.thread) {
            result = result.and(Err(error));
        }
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn run_lane<E: Execution>(
    store: E,
    inbox: Option<BridgeInbox>,
    receiver: Receiver<Client>,
    config: Config,
    stop: Arc<AtomicBool>,
    admitted: Arc<AtomicUsize>,
    policy: SchedulingPolicy,
    reaper: bool,
) {
    let mut clients: Vec<Client> = Vec::new();
    let mut chunk = [0; 16 * 1024];
    let mut maintenance = Instant::now();
    let mut polling = PollWindow::new(maintenance);
    let mut draining = false;
    let mut drain_deadline = None;
    let mut forced = false;
    loop {
        if stop.load(Ordering::Acquire) && !draining {
            draining = true;
            drain_deadline = Some(Instant::now() + CLIENT_DRAIN_TIMEOUT);
            for client in &mut clients {
                client.shutdown_drain = true;
                let _ = client.stream.shutdown(Shutdown::Read);
            }
        }
        if store.shutdown_requested() {
            break;
        }
        if !forced && drain_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            forced = true;
            for client in &clients {
                let _ = client.stream.shutdown(Shutdown::Both);
            }
        }
        if draining && admitted.load(Ordering::Acquire) == 0 {
            break;
        }
        if let Some(inbox) = &inbox {
            inbox.drain(&store);
        }
        if reaper && maintenance.elapsed() >= Duration::from_millis(100) {
            let _ = store.journal_sync();
            store.purge_expired(128);
            store.auto_rewrite_if_due();
            maintenance = Instant::now();
        }
        let mut progress = false;
        while let Ok(mut client) = receiver.try_recv() {
            if draining {
                client.shutdown_drain = true;
                let mode = if forced {
                    Shutdown::Both
                } else {
                    Shutdown::Read
                };
                let _ = client.stream.shutdown(mode);
            }
            clients.push(client);
            progress = true;
        }
        let mut index = 0;
        while index < clients.len() {
            match clients[index].poll(&store, &config, &mut chunk) {
                Ok(Some(made_progress)) => {
                    progress |= made_progress;
                    index += 1;
                }
                _ => {
                    let id = clients[index].session.id();
                    store.pubsub_remove_client(id);
                    store.unregister_client(id);
                    clients.swap_remove(index);
                }
            }
        }
        if !forced && drain_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            forced = true;
            for client in &clients {
                let _ = client.stream.shutdown(Shutdown::Both);
            }
        }
        if draining && admitted.load(Ordering::Acquire) == 0 {
            break;
        }
        // Replies in flight are not an idle connection. Give the
        // next client request a short bounded window to arrive,
        // without rearming that window on empty/spurious scans.
        let now = Instant::now();
        if polling.active(now, progress) {
            if polling.yield_due(
                now,
                policy.run_quantum_us,
                admitted.load(Ordering::Relaxed) > 1,
            ) {
                thread::yield_now();
                polling.resumed(Instant::now());
            } else if !progress {
                std::hint::spin_loop();
            }
        } else {
            thread::park_timeout(Duration::from_millis(1));
            polling.resumed(Instant::now());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_polling_expires_and_empty_passes_never_rearm_it() {
        let now = Instant::now();
        let mut window = PollWindow::new(now);
        assert!(!window.active(now, false));
        assert!(window.active(now, true));
        let budget = Duration::from_micros(FIXED_WORKER_ACTIVE_POLL_US);
        assert!(window.active(now + budget / 2, false));
        assert!(!window.active(now + budget, false));
        assert!(!window.active(now + budget * 2, false));
        assert!(!window.active(now + Duration::from_secs(10), false));
        assert!(window.active(now + Duration::from_secs(10), true));
        assert!(!window.active(now + Duration::from_secs(10) + budget, false));
    }

    #[test]
    fn continuous_progress_never_rearms_the_cooperative_run_budget() {
        let now = Instant::now();
        let budget = FIXED_WORKER_RUN_QUANTUM_US;
        let mut window = PollWindow::new(now);
        for elapsed in 0..budget {
            let t = now + Duration::from_micros(elapsed);
            assert!(window.active(t, true));
            assert!(!window.yield_due(t, budget, true));
        }
        let due = now + Duration::from_micros(budget);
        assert!(window.active(due, true));
        assert!(window.yield_due(due, budget, true));
        assert!(!window.yield_due(due, budget, true));
        let later = due + Duration::from_secs(1);
        assert!(!window.yield_due(later, 0, true));
        assert!(!window.yield_due(later, budget, false));
        window.resumed(later);
        assert!(!window.yield_due(later, budget, true));
        assert!(window.yield_due(later + Duration::from_micros(budget), budget, true));
    }

    #[test]
    fn explicit_yield_wait_is_not_charged_to_the_next_run_budget() {
        let now = Instant::now();
        let budget = FIXED_WORKER_RUN_QUANTUM_US;
        let mut window = PollWindow::new(now);
        let due = now + Duration::from_micros(budget);
        assert!(window.active(due, true));
        assert!(window.yield_due(due, budget, true));
        let returned = due + Duration::from_secs(1);
        window.resumed(returned);
        assert!(!window.yield_due(returned, budget, true));
        assert!(
            !window.active(returned, false),
            "resumption must not rearm active polling"
        );
        assert!(!window.yield_due(returned + Duration::from_micros(budget - 1), budget, true));
        assert!(window.yield_due(returned + Duration::from_micros(budget), budget, true));
    }

    fn test_client(input: Vec<u8>) -> (Client, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        peer.set_nodelay(true).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let (stream, _) = listener.accept().unwrap();
        stream.set_nonblocking(true).unwrap();
        (
            Client {
                stream,
                services: Store::new(100).services_handle(),
                session: Session::new(),
                input,
                output: Vec::new(),
                sent: 0,
                closing: false,
                eof: false,
                shutdown_drain: false,
                retry_io: false,
                activity: Instant::now(),
                stall_since: None,
                frame_deadline: crate::frame_deadline::FrameDeadline::default(),
                _permit: Some(Permit(Arc::new(AtomicUsize::new(1)))),
                shutdown_on_drop: true,
                pubsub: std::sync::mpsc::sync_channel(1).1,
            },
            peer,
        )
    }

    #[test]
    fn complete_frames_leave_no_assembly_deadline() {
        let ping = b"*1\r\n$4\r\nPING\r\n";
        for worker in [false, true] {
            for input in [ping.to_vec(), b"PING\r\n".to_vec(), ping.repeat(16)] {
                let replies = if input == b"PING\r\n" {
                    1
                } else {
                    input.len() / ping.len()
                };
                let (mut client, mut peer) = test_client(input);
                let store = Store::new(1024);
                let config = Config::default();
                if worker {
                    assert!(matches!(
                        client.poll_local(&store, &config, &mut [0; 1024]).unwrap(),
                        LocalPoll::Progress(true)
                    ));
                } else {
                    assert_eq!(
                        client.poll(&store, &config, &mut [0; 1024]).unwrap(),
                        Some(true)
                    );
                }
                assert!(client.input.is_empty());
                assert!(
                    client
                        .frame_deadline
                        .deadline(config.frame_assembly_timeout)
                        .is_none(),
                    "a fully consumed request is not an incomplete frame (worker={worker})"
                );
                let mut reply = vec![0; replies * 7];
                peer.read_exact(&mut reply).unwrap();
                assert_eq!(reply, b"+PONG\r\n".repeat(replies));
            }
        }
    }

    #[test]
    fn completed_prefix_keeps_the_partial_suffix_deadline() {
        for worker in [false, true] {
            let (mut client, mut peer) =
                test_client(b"*1\r\n$4\r\nPING\r\n*1\r\n$4\r\nPI".to_vec());
            let store = Store::new(1024);
            let config = Config::default();
            let mut original_deadline = None;
            for pass in 0..2 {
                if worker {
                    assert!(matches!(
                        client.poll_local(&store, &config, &mut [0; 1024]).unwrap(),
                        LocalPoll::Progress(_)
                    ));
                } else {
                    assert!(
                        client
                            .poll(&store, &config, &mut [0; 1024])
                            .unwrap()
                            .is_some()
                    );
                }
                assert_eq!(client.input, b"*1\r\n$4\r\nPI");
                let deadline = client
                    .frame_deadline
                    .deadline(config.frame_assembly_timeout);
                assert!(deadline.is_some());
                if pass == 0 {
                    let mut reply = [0; 7];
                    peer.read_exact(&mut reply).unwrap();
                    assert_eq!(&reply, b"+PONG\r\n");
                    original_deadline = deadline;
                } else {
                    assert_eq!(deadline, original_deadline);
                }
            }
        }
    }

    #[test]
    fn a_fresh_complete_read_executes_in_the_same_pass_exactly_once() {
        let (mut client, mut peer) = test_client(Vec::new());
        let request = b"*2\r\n$4\r\nINCR\r\n$7\r\ncounter\r\n";
        peer.write_all(request).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut queued = [0; 128];
        loop {
            if client
                .stream
                .peek(&mut queued)
                .is_ok_and(|n| n == request.len())
            {
                break;
            }
            assert!(Instant::now() < deadline);
            thread::yield_now();
        }
        let store = Store::new(1024);
        let config = Config::default();
        assert_eq!(
            client.poll(&store, &config, &mut [0; 1024]).unwrap(),
            Some(true)
        );
        let mut reply = [0; 4];
        peer.read_exact(&mut reply).unwrap();
        assert_eq!(&reply, b":1\r\n");
        assert!(client.input.is_empty());
        assert_eq!(
            client.poll(&store, &config, &mut [0; 1024]).unwrap(),
            Some(false)
        );
        let mut output = Vec::new();
        store.execute(&[b"GET", b"counter"], &mut output);
        assert_eq!(output, b"$1\r\n1\r\n");
    }

    #[test]
    fn ready_input_still_obeys_the_command_quantum() {
        let request = b"*2\r\n$4\r\nINCR\r\n$7\r\ncounter\r\n";
        let (mut client, mut peer) = test_client(request.repeat(QUANTUM + 1));
        let store = Store::new(1024);
        let config = Config::default();
        assert_eq!(
            client.poll(&store, &config, &mut [0; 1024]).unwrap(),
            Some(true)
        );
        assert_eq!(client.input, request);
        let expected: Vec<u8> = (1..=QUANTUM)
            .flat_map(|n| format!(":{n}\r\n").into_bytes())
            .collect();
        let mut reply = vec![0; expected.len()];
        peer.read_exact(&mut reply).unwrap();
        assert_eq!(reply, expected);
        assert_eq!(
            client.poll(&store, &config, &mut [0; 1024]).unwrap(),
            Some(true)
        );
        let expected = format!(":{}\r\n", QUANTUM + 1);
        let mut reply = vec![0; expected.len()];
        peer.read_exact(&mut reply).unwrap();
        assert_eq!(reply, expected.as_bytes());
        assert!(client.input.is_empty());
    }

    #[test]
    fn write_stall_deadline_measures_time_since_last_write_progress() {
        let (mut client, mut peer) = test_client(Vec::new());
        client.output = vec![b'x'; 1024];
        client.sent = 0;
        client.stall_since = None;
        assert!(!client.write_stalled(Some(Duration::from_millis(50))));
        // A successful write clears the mark: progress is not a stall.
        assert!(client.flush().unwrap());
        assert!(client.output.is_empty());
        assert!(client.stall_since.is_none());

        // A reply larger than every kernel send/receive buffer stops making
        // progress and arms the stall clock.
        client.output = vec![b'x'; 32 * 1024 * 1024];
        let mut blocked = false;
        for _ in 0..10_000 {
            if !client.flush().unwrap() {
                blocked = true;
                break;
            }
        }
        assert!(blocked, "a 32 MiB backlog to a non-reading peer must block");
        client
            .stall_since
            .expect("blocked writes arm the stall clock");
        assert!(!client.write_stalled(Some(Duration::from_secs(60))));
        assert!(!client.write_stalled(None));
        client.stall_since = Some(Instant::now() - Duration::from_millis(5));
        assert!(client.write_stalled(Some(Duration::from_millis(1))));

        // Draining the peer restores progress and clears the stall clock.
        let mut buffer = vec![0; 256 * 1024];
        peer.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        peer.read_exact(&mut buffer).unwrap();
        let mut resumed = false;
        for _ in 0..500 {
            if client.flush().unwrap() {
                resumed = true;
                break;
            }
            thread::sleep(Duration::from_millis(2));
        }
        assert!(
            resumed,
            "draining the peer must allow the backlog to resume"
        );
        assert!(
            client.stall_since.is_none(),
            "resumed write progress must clear the stall clock"
        );
    }

    #[test]
    fn poll_sheds_a_client_after_the_write_stall_deadline() {
        let (mut client, _peer) = test_client(Vec::new());
        client.output = vec![b'x'; 32 * 1024 * 1024];
        for _ in 0..10_000 {
            if !client.flush().unwrap() {
                break;
            }
        }
        client.stall_since = Some(Instant::now() - Duration::from_secs(2));
        let config = Config {
            write_stall_timeout: Some(Duration::from_millis(100)),
            ..Config::default()
        };
        assert_eq!(
            client
                .poll(&Store::new(100), &config, &mut [0; 128])
                .unwrap(),
            None
        );
    }

    #[test]
    fn buffered_work_is_not_dropped_because_the_worker_was_descheduled() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let (stream, _) = listener.accept().unwrap();
        stream.set_nonblocking(true).unwrap();
        let mut client = Client {
            stream,
            services: Store::new(100).services_handle(),
            session: Session::new(),
            input: b"*1\r\n$4\r\nPING\r\n".to_vec(),
            output: Vec::new(),
            sent: 0,
            closing: false,
            eof: false,
            shutdown_drain: false,
            retry_io: false,
            activity: Instant::now() - Duration::from_secs(2),
            stall_since: None,
            frame_deadline: crate::frame_deadline::FrameDeadline::default(),
            _permit: Some(Permit(Arc::new(AtomicUsize::new(1)))),
            shutdown_on_drop: true,
            pubsub: std::sync::mpsc::sync_channel(1).1,
        };
        let config = Config {
            idle_timeout: Duration::from_secs(1),
            ..Config::default()
        };
        assert_eq!(
            client
                .poll(&Store::new(100), &config, &mut [0; 128])
                .unwrap(),
            Some(true)
        );
        let mut reply = [0; 7];
        peer.read_exact(&mut reply).unwrap();
        assert_eq!(&reply, b"+PONG\r\n");
        client.activity = Instant::now() - Duration::from_secs(2);
        assert_eq!(
            client
                .poll(&Store::new(100), &config, &mut [0; 128])
                .unwrap(),
            None
        );
    }
}
