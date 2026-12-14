//! Standard RDB snapshot export for `SAVE`/`BGSAVE`.
//!
//! This module writes one Redis-loadable RDB file (database 0 only) using the
//! legacy type encodings accepted by the pinned Redis and Valkey loaders:
//! strings, lists, sets, hashes and sorted sets, with absolute millisecond
//! expiries. It deliberately does not import RDB files and refuses values it
//! cannot encode losslessly (streams and hash field expiration).
//!
//! The writer is bounded by [`MAX_RDB_BYTES`], writes a same-directory temporary
//! file, syncs it, verifies its header/footer/CRC64, renames it into place and
//! only then publishes the completed save epoch. A failed save never replaces
//! the previous dump.

use super::data::{Collection, Entry};
use super::{Clock, ShardExecutor};
use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// RDB format version 9. It is intentionally older than the pinned loaders'
/// current writers so every emitted opcode/encoding is a mature read path in
/// both Redis and Valkey.
const RDB_HEADER: &[u8] = b"REDIS0009";

/// Hard bound for one snapshot file. It is also below the RDB 32-bit length
/// ceiling, so no key or value needs the 64-bit length encoding introduced by a
/// newer RDB version.
pub(crate) const MAX_RDB_BYTES: u64 = 4 * 1024 * 1024 * 1024;

const RDB_TYPE_STRING: u8 = 0;
const RDB_TYPE_LIST: u8 = 1;
const RDB_TYPE_SET: u8 = 2;
const RDB_TYPE_ZSET: u8 = 3;
const RDB_TYPE_HASH: u8 = 4;

const RDB_OPCODE_SELECTDB: u8 = 0xFE;
const RDB_OPCODE_EXPIRETIME_MS: u8 = 0xFC;
const RDB_OPCODE_EOF: u8 = 0xFF;

const RDB_6BITLEN: u8 = 0;
const RDB_14BITLEN: u8 = 0x40;
const RDB_32BITLEN: u8 = 0x80;

/// The only failures `SAVE`/`BGSAVE` report. Unsupported types are named so a
/// caller can tell a fidelity refusal from ordinary I/O failure.
#[derive(Debug)]
pub(crate) enum RdbError {
    Unsupported(&'static str),
    TooLarge,
    Io(io::Error),
}

impl RdbError {
    fn message(&self) -> String {
        match self {
            Self::Unsupported(reason) => format!("{reason}; no snapshot was written"),
            Self::TooLarge => format!(
                "snapshot exceeds the {MAX_RDB_BYTES}-byte RDB bound; no snapshot was written"
            ),
            Self::Io(error) => format!("{error}; no snapshot was written"),
        }
    }

    /// Bounded single-line error body bytes, safe to embed in a RESP error.
    pub(crate) fn reply(&self, name: &str) -> Vec<u8> {
        let mut text = format!("-ERR {name} failed: {}", self.message());
        text.retain(|character| character != '\r' && character != '\n');
        if text.len() > 240 {
            text.truncate(240);
        }
        text.push_str("\r\n");
        text.into_bytes()
    }
}

impl From<io::Error> for RdbError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// Completed-save status for `LASTSAVE` and `INFO persistence`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RdbStatus {
    pub last_save_time: i64,
    pub bgsave_in_progress: bool,
    pub last_bgsave_ok: bool,
    pub last_bgsave_ms: Option<u64>,
    pub current_bgsave_ms: Option<u64>,
}

/// Shared status plus the writer/worker bookkeeping for one process.
pub(crate) struct RdbState {
    clock: Arc<dyn Clock>,
    dir: std::sync::RwLock<PathBuf>,
    dbfilename: std::sync::RwLock<String>,
    last_save_time: AtomicI64,
    last_bgsave_ok: AtomicBool,
    in_progress: AtomicUsize,
    scheduled: AtomicBool,
    last_bgsave_ms: AtomicI64,
    current_start: Mutex<Option<Instant>>,
    write_lock: Mutex<()>,
    workers: Mutex<Vec<std::thread::JoinHandle<()>>>,
}

impl RdbState {
    pub(crate) fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            last_save_time: AtomicI64::new(clock.now_ms().max(0) / 1000),
            clock,
            dir: std::sync::RwLock::new(PathBuf::from(".")),
            dbfilename: std::sync::RwLock::new("dump.rdb".to_string()),
            last_bgsave_ok: AtomicBool::new(true),
            in_progress: AtomicUsize::new(0),
            scheduled: AtomicBool::new(false),
            last_bgsave_ms: AtomicI64::new(-1),
            current_start: Mutex::new(None),
            write_lock: Mutex::new(()),
            workers: Mutex::new(Vec::new()),
        }
    }

    pub(crate) fn configure(&self, dir: &Path, dbfilename: &str) {
        if let Ok(mut guard) = self.dir.write() {
            *guard = dir.to_path_buf();
        }
        if let Ok(mut guard) = self.dbfilename.write() {
            *guard = dbfilename.to_string();
        }
    }

    pub(crate) fn dir(&self) -> PathBuf {
        self.dir
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_else(|_| PathBuf::from("."))
    }

    pub(crate) fn dbfilename(&self) -> String {
        self.dbfilename
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_else(|_| "dump.rdb".to_string())
    }

    pub(crate) fn last_save_time(&self) -> i64 {
        self.last_save_time.load(Ordering::Acquire)
    }

    pub(crate) fn in_progress(&self) -> bool {
        self.in_progress.load(Ordering::Acquire) > 0
    }

    pub(crate) fn status(&self) -> RdbStatus {
        let current = self
            .current_start
            .lock()
            .ok()
            .and_then(|guard| guard.map(|started| started.elapsed()));
        RdbStatus {
            last_save_time: self.last_save_time(),
            bgsave_in_progress: self.in_progress(),
            last_bgsave_ok: self.last_bgsave_ok.load(Ordering::Acquire),
            last_bgsave_ms: match self.last_bgsave_ms.load(Ordering::Acquire) {
                value if value < 0 => None,
                value => Some(value as u64),
            },
            current_bgsave_ms: current
                .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)),
        }
    }

    /// Join background writers that already finished so repeated `BGSAVE`
    /// commands cannot accumulate handles. The caller holds no other lock.
    fn reap_workers(&self) {
        let Ok(mut workers) = self.workers.lock() else {
            return;
        };
        let mut index = 0;
        while index < workers.len() {
            if workers[index].is_finished() {
                let handle = workers.swap_remove(index);
                let _ = handle.join();
            } else {
                index += 1;
            }
        }
    }

    /// Stop admitting saves and join every background writer. Called by the
    /// server shutdown path before the journal flush.
    pub(crate) fn join_workers(&self) {
        let workers = self
            .workers
            .lock()
            .map(|mut guard| std::mem::take(&mut *guard))
            .unwrap_or_default();
        for worker in workers {
            let _ = worker.join();
        }
    }

    /// Synchronous save used by `SAVE` and `SHUTDOWN SAVE`. Refuses to run while
    /// a background save owns the writer.
    fn save_sync(&self, entries: Vec<(Vec<u8>, Entry)>) -> Result<(), RdbError> {
        if self.in_progress() {
            return Err(RdbError::Unsupported("background save already in progress"));
        }
        validate_entries(&entries)?;
        self.write_snapshot(&entries)?;
        self.last_save_time
            .store(self.clock.now_ms().max(0) / 1000, Ordering::Release);
        Ok(())
    }

    fn spawn_background(
        self: &Arc<Self>,
        entries: Vec<(Vec<u8>, Entry)>,
        scheduled: bool,
    ) -> Result<BackgroundStart, RdbError> {
        if let Err(error) = validate_entries(&entries) {
            self.last_bgsave_ok.store(false, Ordering::Release);
            return Err(error);
        }
        let scheduled = if scheduled {
            if self.scheduled.swap(true, Ordering::AcqRel) {
                return Ok(BackgroundStart::AlreadyScheduled);
            }
            // Even if the previously active save finished while this snapshot
            // was captured, starting the scheduled snapshot is correct and
            // keeps the reply/state truthful.
            self.in_progress.fetch_add(1, Ordering::AcqRel);
            true
        } else {
            if self
                .in_progress
                .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                return Ok(BackgroundStart::AlreadyInProgress);
            }
            false
        };
        self.reap_workers();
        if let Ok(mut guard) = self.current_start.lock() {
            *guard = Some(Instant::now());
        }
        let state = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("rillcache-rdb".into())
            .spawn(move || state.run_background(entries, scheduled));
        match spawned {
            Ok(handle) => {
                if let Ok(mut workers) = self.workers.lock() {
                    workers.push(handle);
                }
                Ok(if scheduled {
                    BackgroundStart::StartedScheduled
                } else {
                    BackgroundStart::Started
                })
            }
            Err(error) => {
                self.in_progress.fetch_sub(1, Ordering::AcqRel);
                if scheduled {
                    self.scheduled.store(false, Ordering::Release);
                }
                if let Ok(mut guard) = self.current_start.lock() {
                    *guard = None;
                }
                self.last_bgsave_ok.store(false, Ordering::Release);
                Err(RdbError::Io(error))
            }
        }
    }

    fn run_background(self: Arc<Self>, entries: Vec<(Vec<u8>, Entry)>, scheduled: bool) {
        let started = Instant::now();
        let result = self.write_snapshot(&entries);
        let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.last_bgsave_ms.store(
            i64::try_from(elapsed).unwrap_or(i64::MAX),
            Ordering::Release,
        );
        self.last_bgsave_ok.store(result.is_ok(), Ordering::Release);
        match result {
            Ok(()) => {
                self.last_save_time
                    .store(self.clock.now_ms().max(0) / 1000, Ordering::Release);
            }
            Err(error) => {
                let _ = error;
            }
        }
        self.in_progress.fetch_sub(1, Ordering::AcqRel);
        if scheduled {
            self.scheduled.store(false, Ordering::Release);
        }
        if let Ok(mut guard) = self.current_start.lock() {
            *guard = None;
        }
    }

    fn write_snapshot(&self, entries: &[(Vec<u8>, Entry)]) -> Result<(), RdbError> {
        let _guard = self
            .write_lock
            .lock()
            .map_err(|_| RdbError::Io(io::Error::other("poisoned RDB write lock")))?;
        let dir = self.dir();
        let dbfilename = self.dbfilename();
        let target = dir.join(&dbfilename);
        let unique = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temporary = dir.join(format!("{dbfilename}.tmp.{}.{unique}", std::process::id()));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(&temporary)?;
        let result = (|| -> Result<(), RdbError> {
            {
                let mut writer = SnapshotWriter::new(BufWriter::new(file));
                encode_snapshot(&mut writer, entries)?;
                let buffer = writer.into_inner()?;
                let file = buffer
                    .into_inner()
                    .map_err(|error| RdbError::Io(error.into_error()))?;
                file.sync_all()?;
            }
            verify_snapshot_file(&temporary)?;
            std::fs::rename(&temporary, &target)?;
            #[cfg(unix)]
            if let Ok(directory) = File::open(&dir) {
                // Directory fsync is not a portable guarantee, but on Unix it
                // makes the rename durable when the filesystem supports it.
                let _ = directory.sync_all();
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        result
    }
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Result of asking for a background save.
pub(crate) enum BackgroundStart {
    Started,
    StartedScheduled,
    AlreadyInProgress,
    AlreadyScheduled,
}

/// Reject the values this first version cannot encode without losing state.
/// The byte bound is enforced exactly by [`SnapshotWriter`]; this pre-check keeps
/// unsupported-type failures independent of snapshot size.
fn validate_entries(entries: &[(Vec<u8>, Entry)]) -> Result<(), RdbError> {
    for (_, entry) in entries {
        if entry.stream.is_some() {
            return Err(RdbError::Unsupported(
                "RDB export does not support stream values",
            ));
        }
        if !entry.field_ttl.is_empty() {
            return Err(RdbError::Unsupported(
                "RDB export does not support hash field expiration",
            ));
        }
        if let Some(Collection::ZSet(values)) = entry.collection.as_ref()
            && values.values().any(|score| score.is_nan())
        {
            return Err(RdbError::Unsupported(
                "RDB export does not support NaN sorted-set scores",
            ));
        }
        if let Some(Collection::ZSetPack(values)) = entry.collection.as_ref()
            && values.iter().any(|(_, score)| score.is_nan())
        {
            return Err(RdbError::Unsupported(
                "RDB export does not support NaN sorted-set scores",
            ));
        }
    }
    Ok(())
}

/// CRC64/Jones exactly as the pinned Redis and Valkey RDB readers compute it:
/// reflected update, polynomial `0xad93d23594c935a9`, initial value zero and no
/// final xor.
fn crc64_update(mut crc: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        crc = CRC64_TABLE[((crc ^ u64::from(*byte)) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc
}

const CRC64_POLY_REFLECTED: u64 = 0x95ac_9329_ac4b_c9b5;

const CRC64_TABLE: [u64; 256] = {
    let mut table = [0u64; 256];
    let mut index = 0usize;
    while index < 256 {
        let mut value = index as u64;
        let mut bit = 0u8;
        while bit < 8 {
            value = if value & 1 == 1 {
                (value >> 1) ^ CRC64_POLY_REFLECTED
            } else {
                value >> 1
            };
            bit += 1;
        }
        table[index] = value;
        index += 1;
    }
    table
};

struct SnapshotWriter<W> {
    inner: W,
    crc: u64,
    bytes: u64,
}

impl<W: Write> SnapshotWriter<W> {
    fn new(inner: W) -> Self {
        Self {
            inner,
            crc: 0,
            bytes: 0,
        }
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), RdbError> {
        let next = self
            .bytes
            .checked_add(bytes.len() as u64)
            .ok_or(RdbError::TooLarge)?;
        if next > MAX_RDB_BYTES {
            return Err(RdbError::TooLarge);
        }
        self.crc = crc64_update(self.crc, bytes);
        self.inner.write_all(bytes).map_err(RdbError::Io)?;
        self.bytes = next;
        Ok(())
    }

    fn into_inner(mut self) -> Result<W, RdbError> {
        self.inner.flush()?;
        Ok(self.inner)
    }
}

fn write_len<W: Write>(writer: &mut SnapshotWriter<W>, len: usize) -> Result<(), RdbError> {
    let len = u32::try_from(len).map_err(|_| RdbError::TooLarge)?;
    if len < 64 {
        writer.write(&[(RDB_6BITLEN << 6) | len as u8])
    } else if len < 1 << 14 {
        writer.write(&[RDB_14BITLEN | ((len >> 8) as u8), (len & 0xFF) as u8])
    } else {
        writer.write(&[RDB_32BITLEN])?;
        writer.write(&len.to_be_bytes())
    }
}

fn write_string<W: Write>(writer: &mut SnapshotWriter<W>, value: &[u8]) -> Result<(), RdbError> {
    write_len(writer, value.len())?;
    writer.write(value)
}

fn write_zset_score<W: Write>(writer: &mut SnapshotWriter<W>, score: f64) -> Result<(), RdbError> {
    if score.is_nan() {
        return Err(RdbError::Unsupported(
            "RDB export does not support NaN sorted-set scores",
        ));
    }
    if score == f64::INFINITY {
        return writer.write(&[254]);
    }
    if score == f64::NEG_INFINITY {
        return writer.write(&[255]);
    }
    let text = format!("{score}");
    write_len(writer, text.len())?;
    writer.write(text.as_bytes())
}

fn encode_snapshot<W: Write>(
    writer: &mut SnapshotWriter<W>,
    entries: &[(Vec<u8>, Entry)],
) -> Result<(), RdbError> {
    writer.write(RDB_HEADER)?;
    writer.write(&[RDB_OPCODE_SELECTDB, 0])?;
    for (key, entry) in entries {
        if let Some(expires) = entry.expires {
            writer.write(&[RDB_OPCODE_EXPIRETIME_MS])?;
            writer.write(&expires.to_le_bytes())?;
        }
        match entry.collection.as_ref() {
            None => {
                writer.write(&[RDB_TYPE_STRING])?;
                write_string(writer, key)?;
                write_string(writer, &entry.value)?;
            }
            Some(collection) if collection.is_list() => {
                writer.write(&[RDB_TYPE_LIST])?;
                write_string(writer, key)?;
                let values: Vec<&[u8]> = match collection {
                    Collection::ListPack(values) => values.iter().map(Vec::as_slice).collect(),
                    Collection::ListQuick(nodes) => nodes
                        .iter()
                        .flat_map(|node| node.iter())
                        .map(Vec::as_slice)
                        .collect(),
                    _ => return Err(RdbError::Unsupported("RDB export list encoding")),
                };
                write_len(writer, values.len())?;
                for value in values {
                    write_string(writer, value)?;
                }
            }
            Some(collection) if collection.is_set() => {
                writer.write(&[RDB_TYPE_SET])?;
                write_string(writer, key)?;
                let mut members: Vec<Vec<u8>> = match collection {
                    Collection::Set(values) => values.iter().cloned().collect(),
                    Collection::SetPack(values) => values.clone(),
                    Collection::SetInt(values) => values
                        .iter()
                        .map(|value| value.to_string().into_bytes())
                        .collect(),
                    _ => return Err(RdbError::Unsupported("RDB export set encoding")),
                };
                members.sort_unstable();
                write_len(writer, members.len())?;
                for member in &members {
                    write_string(writer, member)?;
                }
            }
            Some(collection) if collection.is_hash() => {
                writer.write(&[RDB_TYPE_HASH])?;
                write_string(writer, key)?;
                let mut fields: Vec<(&[u8], &[u8])> = match collection {
                    Collection::Hash(values) => values
                        .iter()
                        .map(|(field, value)| (field.as_slice(), value.as_slice()))
                        .collect(),
                    Collection::HashPack(values) => values
                        .iter()
                        .map(|(field, value)| (field.as_slice(), value.as_slice()))
                        .collect(),
                    _ => return Err(RdbError::Unsupported("RDB export hash encoding")),
                };
                fields.sort_unstable_by(|left, right| left.0.cmp(right.0));
                write_len(writer, fields.len())?;
                for (field, value) in fields {
                    write_string(writer, field)?;
                    write_string(writer, value)?;
                }
            }
            Some(collection) if collection.is_zset() => {
                writer.write(&[RDB_TYPE_ZSET])?;
                write_string(writer, key)?;
                let mut members: Vec<(&[u8], f64)> = match collection {
                    Collection::ZSet(values) => values
                        .iter()
                        .map(|(member, score)| (member.as_slice(), *score))
                        .collect(),
                    Collection::ZSetPack(values) => values
                        .iter()
                        .map(|(member, score)| (member.as_slice(), *score))
                        .collect(),
                    _ => return Err(RdbError::Unsupported("RDB export sorted-set encoding")),
                };
                members.sort_unstable_by(|left, right| left.0.cmp(right.0));
                write_len(writer, members.len())?;
                for (member, score) in members {
                    write_string(writer, member)?;
                    write_zset_score(writer, score)?;
                }
            }
            Some(_) => return Err(RdbError::Unsupported("RDB export unknown collection")),
        }
    }
    writer.write(&[RDB_OPCODE_EOF])?;
    let checksum = writer.crc;
    writer.write(&checksum.to_le_bytes())
}

/// Stream-verify a written snapshot: header, EOF marker, fixed checksum and no
/// trailing bytes. It does not allocate from on-disk lengths and does not import
/// data; it only proves the file this process just wrote is structurally whole.
fn verify_snapshot_file(path: &Path) -> Result<(), RdbError> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    if len < (RDB_HEADER.len() as u64) + 9 {
        return Err(RdbError::Io(io::Error::other(
            "written RDB snapshot is shorter than its header and footer",
        )));
    }
    let mut header = [0u8; 9];
    file.read_exact(&mut header)?;
    if header != RDB_HEADER {
        return Err(RdbError::Io(io::Error::other(
            "written RDB snapshot has an invalid header",
        )));
    }
    let body_len = len - 8;
    let mut crc = crc64_update(0, &header);
    let mut remaining = body_len - header.len() as u64;
    let mut buffer = [0u8; 64 * 1024];
    let mut last = header[header.len() - 1];
    while remaining > 0 {
        let take = remaining.min(buffer.len() as u64) as usize;
        file.read_exact(&mut buffer[..take])?;
        crc = crc64_update(crc, &buffer[..take]);
        last = buffer[take - 1];
        remaining -= take as u64;
    }
    if last != RDB_OPCODE_EOF {
        return Err(RdbError::Io(io::Error::other(
            "written RDB snapshot has no EOF marker",
        )));
    }
    // `crc` now covers every byte before the checksum, including the EOF byte.
    let mut checksum = [0u8; 8];
    file.read_exact(&mut checksum)?;
    if u64::from_le_bytes(checksum) != crc {
        return Err(RdbError::Io(io::Error::other(
            "written RDB snapshot checksum does not match its contents",
        )));
    }
    let mut trailing = [0u8; 1];
    if file.read(&mut trailing)? != 0 {
        return Err(RdbError::Io(io::Error::other(
            "written RDB snapshot has trailing bytes",
        )));
    }
    Ok(())
}

impl ShardExecutor {
    /// Handle `SAVE`, `BGSAVE` and `LASTSAVE`. Returns false for every other
    /// command so the administration dispatcher can continue.
    pub(super) fn execute_rdb(&self, args: &[&[u8]], out: &mut Vec<u8>) -> bool {
        let Some(command) = args.first() else {
            return false;
        };
        if command.eq_ignore_ascii_case(b"LASTSAVE") {
            if args.len() != 1 {
                super::arity("lastsave", out);
            } else {
                super::integer(self.rdb.last_save_time(), out);
            }
            return true;
        }
        if command.eq_ignore_ascii_case(b"SAVE") {
            if args.len() != 1 {
                super::arity("save", out);
            } else if self.rdb.in_progress() {
                out.extend_from_slice(b"-ERR Background save already in progress\r\n");
            } else {
                let now = self.clock.now_ms().max(0);
                let entries = self.snapshot_entries(now);
                match self.rdb.save_sync(entries) {
                    Ok(()) => out.extend_from_slice(b"+OK\r\n"),
                    Err(error) => out.extend_from_slice(&error.reply("SAVE")),
                }
            }
            return true;
        }
        if command.eq_ignore_ascii_case(b"BGSAVE") {
            let schedule = match args.len() {
                1 => false,
                2 if args[1].eq_ignore_ascii_case(b"SCHEDULE") => true,
                2 => {
                    out.extend_from_slice(b"-ERR syntax error\r\n");
                    return true;
                }
                _ => {
                    super::arity("bgsave", out);
                    return true;
                }
            };
            let in_progress = self.rdb.in_progress();
            if in_progress && !schedule {
                out.extend_from_slice(b"-ERR Background save already in progress\r\n");
                return true;
            }
            let now = self.clock.now_ms().max(0);
            let entries = self.snapshot_entries(now);
            match self
                .services
                .rdb
                .spawn_background(entries, in_progress && schedule)
            {
                Ok(BackgroundStart::StartedScheduled) => {
                    out.extend_from_slice(b"+Background saving scheduled\r\n")
                }
                Ok(BackgroundStart::Started) => {
                    out.extend_from_slice(b"+Background saving started\r\n")
                }
                Ok(BackgroundStart::AlreadyScheduled) => {
                    out.extend_from_slice(b"+Background saving scheduled\r\n")
                }
                Ok(BackgroundStart::AlreadyInProgress) => {
                    out.extend_from_slice(b"-ERR Background save already in progress\r\n")
                }
                Err(error) => out.extend_from_slice(&error.reply("BGSAVE")),
            }
            return true;
        }
        false
    }

    fn snapshot_entries(&self, now: i64) -> Vec<(Vec<u8>, Entry)> {
        match self.data.try_borrow() {
            Ok(data) => data.snapshot_entries(now),
            Err(_) => Vec::new(),
        }
    }

    /// `SHUTDOWN SAVE` support. A multi-owner deployment cannot gather every
    /// owner's data from this single executor turn, so it fails closed instead of
    /// writing a partial dump.
    pub(super) fn shutdown_save_rdb(&self, out: &mut Vec<u8>) -> bool {
        if self.multi_owner.load(Ordering::Acquire) {
            out.extend_from_slice(
                b"-ERR SHUTDOWN SAVE requires one storage owner; run SAVE then SHUTDOWN NOSAVE\r\n",
            );
            return false;
        }
        if self.rdb.in_progress() {
            out.extend_from_slice(b"-ERR Background save already in progress\r\n");
            return false;
        }
        let now = self.clock.now_ms().max(0);
        let entries = self.snapshot_entries(now);
        match self.rdb.save_sync(entries) {
            Ok(()) => true,
            Err(error) => {
                out.extend_from_slice(&error.reply("SAVE"));
                false
            }
        }
    }
}

impl super::ServerServices {
    pub(crate) fn set_rdb_config(&self, dir: &Path, dbfilename: &str) {
        self.rdb.configure(dir, dbfilename);
    }

    pub(crate) fn rdb_status(&self) -> RdbStatus {
        self.rdb.status()
    }

    pub(crate) fn join_rdb_workers(&self) {
        self.rdb.join_workers();
    }

    pub(crate) fn rdb_in_progress(&self) -> bool {
        self.rdb.in_progress()
    }

    pub(crate) fn rdb_save_sync(&self, entries: Vec<(Vec<u8>, Entry)>) -> Result<(), RdbError> {
        self.rdb.save_sync(entries)
    }

    pub(crate) fn rdb_start_background(
        &self,
        entries: Vec<(Vec<u8>, Entry)>,
        scheduled: bool,
    ) -> Result<BackgroundStart, RdbError> {
        self.rdb.spawn_background(entries, scheduled)
    }
}

#[cfg(test)]
mod tests;
