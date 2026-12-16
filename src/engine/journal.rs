//! Bounded append-only persistence in RESP command form.
//!
//! Every mutating command is translated into a compact, deterministic rebuild of
//! the keys it changed (`DEL` plus `SET`/`RPUSH`/`SADD`/`HSET`/`ZADD`/`XADD` and
//! an absolute `PEXPIREAT`). Replaying the file is ordinary Redis command
//! execution, so the log is readable by a Redis-compatible tool and does not
//! require binary-format compatibility. Compaction is a cooperative rewrite: the
//! owner materialises the key list, then maintenance encodes bounded slices
//! between client commands and swaps in the synced snapshot under a short gate.

use super::data::{Collection, Data, Lifecycle, StreamId};
use super::notify::{Category as NotifyCategory, NotifyFlags};
use super::{Action, ShardExecutor};
use crate::protocol::{Limits, dispatch_request, encode_request};
use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const SYNC_INTERVAL: Duration = Duration::from_secs(1);
pub(super) const CHUNK_BUDGET: usize = 256 * 1024;
const CHECKSUM_HEADER: &[u8] = b"__RILLCACHE_AOF_CRC32_V1__:";
const CHECKSUM_RECORD: &[u8] = b"__RILLCACHE_RECORD_CRC32_V1__:";
const AUTH_ANCHOR: &[u8] = b"__RILLCACHE_AOF_HMAC256_V1__:";
const AUTH_RECORD: &[u8] = b"__RILLCACHE_RECORD_HMAC256_V1__:";
const CONSUMER_SEEN: &[u8] = b"__RILLCACHE_CONSUMER_SEEN_V1__:";
const CONSUMER_ACTIVE: &[u8] = b"__RILLCACHE_CONSUMER_ACTIVE_V1__:";
const AUTH_ANCHOR_DOMAIN: &[u8] = b"rillcache-aof-auth-anchor-v1\0";
const AUTH_RECORD_DOMAIN: &[u8] = b"rillcache-aof-auth-record-v1\0";
const MAX_AUTH_KEY_BYTES: usize = 1024;

/// Upper bound for the bounded, text-encoded rollback anchor file.
pub const AOF_ANCHOR_MAX_BYTES: usize = 512;
const AOF_ANCHOR_MAGIC: &[u8] = b"rillcache-aof-anchor-v1\n";
const AOF_ANCHOR_DOMAIN: &[u8] = b"rillcache-aof-anchor-mac-v1\0";

/// External commitment to an authenticated journal prefix.
///
/// The anchor records the verified byte length and the keyed chain tag at that
/// exact boundary, plus a MAC over both. A later start with the same key must
/// find that boundary and tag, so a whole-journal rollback or a truncation of a
/// durable suffix fails closed. Anchors are read-only server input: an operator
/// creates one with `rillcache-backup anchor` after a verified checkpoint and
/// pins it outside the data directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JournalAnchor {
    verified_len: u64,
    tag: [u8; 32],
    mac: [u8; 32],
}

impl JournalAnchor {
    pub fn create(key: &[u8], verified_len: u64, tag: [u8; 32]) -> Self {
        let mac = anchor_mac(key, verified_len, &tag);
        Self {
            verified_len,
            tag,
            mac,
        }
    }

    pub fn verified_len(&self) -> u64 {
        self.verified_len
    }

    pub fn tag(&self) -> [u8; 32] {
        self.tag
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(160);
        out.extend_from_slice(AOF_ANCHOR_MAGIC);
        out.extend_from_slice(format!("length {}\n", self.verified_len).as_bytes());
        out.extend_from_slice(format!("tag {}\n", super::sha256::hex32(&self.tag)).as_bytes());
        out.extend_from_slice(format!("mac {}\n", super::sha256::hex32(&self.mac)).as_bytes());
        out
    }

    pub fn decode(key: &[u8], bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() > AOF_ANCHOR_MAX_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "journal rollback anchor exceeds its size bound",
            ));
        }
        let text = bytes.strip_prefix(AOF_ANCHOR_MAGIC).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "file is not a Rillcache journal rollback anchor",
            )
        })?;
        let text = std::str::from_utf8(text)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "anchor is not valid UTF-8"))?;
        let mut lengths = text.lines().filter(|line| !line.is_empty());
        let length = lengths.next().and_then(|line| line.strip_prefix("length "));
        let tag = lengths.next().and_then(|line| line.strip_prefix("tag "));
        let mac = lengths.next().and_then(|line| line.strip_prefix("mac "));
        let (Some(length), Some(tag), Some(mac)) = (length, tag, mac) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "anchor must contain exactly length, tag and mac lines",
            ));
        };
        if lengths.next().is_some() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "anchor contains trailing data",
            ));
        }
        let verified_len = length.parse::<u64>().map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidData, "anchor length is not a u64")
        })?;
        let tag = super::sha256::parse_hex32(tag).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "anchor tag is not a sha256 digest",
            )
        })?;
        let stored = super::sha256::parse_hex32(mac).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "anchor mac is not a sha256 digest",
            )
        })?;
        let computed = anchor_mac(key, verified_len, &tag);
        if !super::sha256::constant_time_eq(&computed, &stored) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "journal rollback anchor does not authenticate under the configured key",
            ));
        }
        Ok(Self {
            verified_len,
            tag,
            mac: stored,
        })
    }

    /// Read a bounded anchor file; an oversized or unreadable file fails closed.
    pub fn load(key: &[u8], path: &Path) -> io::Result<Self> {
        let bytes = File::open(path)
            .and_then(|file| {
                let mut bytes = Vec::new();
                file.take((AOF_ANCHOR_MAX_BYTES + 2) as u64)
                    .read_to_end(&mut bytes)?;
                Ok(bytes)
            })
            .map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!(
                        "cannot read journal rollback anchor {}: {error}",
                        path.display()
                    ),
                )
            })?;
        Self::decode(key, &bytes)
    }
}

fn anchor_mac(key: &[u8], verified_len: u64, tag: &[u8; 32]) -> [u8; 32] {
    let mut hmac = super::sha256::HmacSha256::new(key);
    hmac.update(AOF_ANCHOR_DOMAIN);
    hmac.update(&verified_len.to_le_bytes());
    hmac.update(tag);
    hmac.finish()
}

/// Optional keyed authentication for journal transactions.
#[derive(Clone)]
pub struct JournalAuth {
    key: Vec<u8>,
    pub(crate) migrate: bool,
    anchor: Option<JournalAnchor>,
}

impl JournalAuth {
    pub fn new(key: Vec<u8>, migrate: bool) -> io::Result<Self> {
        if !(16..=MAX_AUTH_KEY_BYTES).contains(&key.len()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "journal authentication key must be 16..=1024 bytes",
            ));
        }
        Ok(Self {
            key,
            migrate,
            anchor: None,
        })
    }

    /// Require startup to verify this external rollback anchor.
    pub fn with_anchor(mut self, anchor: JournalAnchor) -> Self {
        self.anchor = Some(anchor);
        self
    }

    pub fn anchor(&self) -> Option<&JournalAnchor> {
        self.anchor.as_ref()
    }
}

pub fn read_auth_key_file(path: &Path) -> io::Result<Vec<u8>> {
    let mut key = File::open(path)
        .and_then(read_auth_key_file_bytes)
        .map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "cannot read journal authentication key file {}: {error:?}",
                    path.display()
                ),
            )
        })?;
    if key.ends_with(b"\n") {
        key.pop();
        if key.ends_with(b"\r") {
            key.pop();
        }
    }
    if !(16..=MAX_AUTH_KEY_BYTES).contains(&key.len()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "journal authentication key must be 16..=1024 bytes",
        ));
    }
    Ok(key)
}

fn read_auth_key_file_bytes(reader: impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    // Allow CRLF plus a sentinel byte. Even after stripping CRLF, a read
    // that reaches the sentinel is too long and cannot pass as a prefix.
    reader
        .take((MAX_AUTH_KEY_BYTES + 3) as u64)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FsyncPolicy {
    Always,
    EverySec,
    No,
}

impl FsyncPolicy {
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "always" => Some(Self::Always),
            "everysec" => Some(Self::EverySec),
            "no" => Some(Self::No),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Always => "always",
            Self::EverySec => "everysec",
            Self::No => "no",
        }
    }
}

/// Startup journal mode plus the fsync policy that can be changed at runtime.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AofConfig {
    pub appendonly: bool,
    pub appendfilename: String,
    pub policy: FsyncPolicy,
}

impl Default for AofConfig {
    fn default() -> Self {
        Self {
            appendonly: false,
            appendfilename: "appendonly.aof".to_string(),
            policy: FsyncPolicy::EverySec,
        }
    }
}

const REWRITE_STEP_KEYS: usize = 512;
const REWRITE_STEP_BYTES: usize = 1024 * 1024;

fn new_checksum_nonce() -> io::Result<String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    Ok(format!("{:x}-{:x}", std::process::id(), now))
}

fn checksum_header(nonce: &str) -> Vec<u8> {
    let payload = format!("{}{nonce}", String::from_utf8_lossy(CHECKSUM_HEADER));
    let mut out = Vec::new();
    encode_request(&[b"ECHO", payload.as_bytes()], &mut out);
    out
}

fn checksum_record(nonce: &str, len: u64, crc: u32) -> Vec<u8> {
    let payload = format!(
        "{}{nonce}:{len}:{crc:08x}",
        String::from_utf8_lossy(CHECKSUM_RECORD)
    );
    let mut out = Vec::new();
    encode_request(&[b"ECHO", payload.as_bytes()], &mut out);
    out
}

fn crc32_update(mut crc: u32, bytes: &[u8]) -> u32 {
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    crc
}

fn parse_checksum_header(value: &[u8]) -> Option<String> {
    let suffix = value.strip_prefix(CHECKSUM_HEADER)?;
    let nonce = std::str::from_utf8(suffix).ok()?;
    (!nonce.is_empty()
        && nonce.len() <= 96
        && nonce.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
    .then(|| nonce.to_owned())
}

fn parse_checksum_record(value: &[u8]) -> Option<(String, u64, u32)> {
    let suffix = value.strip_prefix(CHECKSUM_RECORD)?;
    let text = std::str::from_utf8(suffix).ok()?;
    let mut parts = text.split(':');
    let nonce = parts.next()?;
    let len = parts.next()?.parse().ok()?;
    let crc_text = parts.next()?;
    if crc_text.len() != 8 {
        return None;
    }
    let crc = u32::from_str_radix(crc_text, 16).ok()?;
    if parts.next().is_some()
        || nonce.is_empty()
        || nonce.len() > 96
        || !nonce
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
    {
        return None;
    }
    Some((nonce.to_owned(), len, crc))
}

fn auth_anchor_record(nonce: &str, prefix_len: u64, tag: &[u8; 32]) -> Vec<u8> {
    let payload = format!(
        "{}{nonce}:{prefix_len}:{}",
        String::from_utf8_lossy(AUTH_ANCHOR),
        super::sha256::hex32(tag)
    );
    let mut out = Vec::new();
    encode_request(&[b"ECHO", payload.as_bytes()], &mut out);
    out
}

fn auth_mac_record(tag: &[u8; 32]) -> Vec<u8> {
    let payload = format!(
        "{}{}",
        String::from_utf8_lossy(AUTH_RECORD),
        super::sha256::hex32(tag)
    );
    let mut out = Vec::new();
    encode_request(&[b"ECHO", payload.as_bytes()], &mut out);
    out
}

fn parse_auth_anchor(value: &[u8]) -> Option<(String, u64, [u8; 32])> {
    let suffix = value.strip_prefix(AUTH_ANCHOR)?;
    let text = std::str::from_utf8(suffix).ok()?;
    let mut parts = text.split(':');
    let nonce = parts.next()?;
    let prefix_len = parts.next()?.parse().ok()?;
    let tag = super::sha256::parse_hex32(parts.next()?)?;
    if parts.next().is_some()
        || nonce.is_empty()
        || nonce.len() > 96
        || !nonce
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
    {
        return None;
    }
    Some((nonce.to_owned(), prefix_len, tag))
}

fn parse_auth_record(value: &[u8]) -> Option<[u8; 32]> {
    let suffix = value.strip_prefix(AUTH_RECORD)?;
    super::sha256::parse_hex32(std::str::from_utf8(suffix).ok()?)
}

fn auth_anchor_tag(key: &[u8], nonce: &str, prefix_len: u64, prefix: &[u8]) -> [u8; 32] {
    let mut hmac = super::sha256::HmacSha256::new(key);
    hmac.update(AUTH_ANCHOR_DOMAIN);
    hmac.update(prefix);
    hmac.update(nonce.as_bytes());
    hmac.update(&prefix_len.to_le_bytes());
    hmac.finish()
}

fn auth_record_tag(key: &[u8], previous: &[u8; 32], bytes: &[u8]) -> [u8; 32] {
    let mut hmac = super::sha256::HmacSha256::new(key);
    hmac.update(previous);
    hmac.update(AUTH_RECORD_DOMAIN);
    hmac.update(bytes);
    hmac.finish()
}

fn auth_record_hasher(key: &[u8], previous: &[u8; 32]) -> super::sha256::HmacSha256 {
    let mut hmac = super::sha256::HmacSha256::new(key);
    hmac.update(previous);
    hmac.update(AUTH_RECORD_DOMAIN);
    hmac
}

enum AofMarker {
    ChecksumHeader(String),
    ChecksumRecord(String, u64, u32),
    Authenticated,
    Unknown,
}

fn parse_aof_marker(command: &[u8], payload: &[u8]) -> Option<AofMarker> {
    if !command.eq_ignore_ascii_case(b"ECHO") {
        return None;
    }
    if let Some(nonce) = parse_checksum_header(payload) {
        return Some(AofMarker::ChecksumHeader(nonce));
    }
    if let Some((nonce, len, crc)) = parse_checksum_record(payload) {
        return Some(AofMarker::ChecksumRecord(nonce, len, crc));
    }
    if payload.starts_with(AUTH_ANCHOR) || payload.starts_with(AUTH_RECORD) {
        return Some(AofMarker::Authenticated);
    }
    if payload.starts_with(b"__RILLCACHE_AOF_") || payload.starts_with(b"__RILLCACHE_RECORD_") {
        return Some(AofMarker::Unknown);
    }
    None
}

enum AuthMarker {
    Anchor(String, u64, [u8; 32]),
    Record([u8; 32]),
    Malformed,
}

fn consumer_seen_record(key: &[u8], group: &[u8], consumer: &[u8], seen_at: i64) -> Vec<u8> {
    let mut payload =
        Vec::with_capacity(CONSUMER_SEEN.len() + key.len() + group.len() + consumer.len() + 32);
    payload.extend_from_slice(CONSUMER_SEEN);
    for field in [key, group, consumer] {
        payload.extend_from_slice(&(field.len() as u32).to_be_bytes());
        payload.extend_from_slice(field);
    }
    payload.extend_from_slice(&seen_at.to_le_bytes());
    let mut out = Vec::new();
    encode_request(&[b"ECHO", &payload], &mut out);
    out
}

fn consumer_active_record(key: &[u8], group: &[u8], consumer: &[u8], active_at: i64) -> Vec<u8> {
    let mut payload =
        Vec::with_capacity(CONSUMER_ACTIVE.len() + key.len() + group.len() + consumer.len() + 32);
    payload.extend_from_slice(CONSUMER_ACTIVE);
    for field in [key, group, consumer] {
        payload.extend_from_slice(&(field.len() as u32).to_be_bytes());
        payload.extend_from_slice(field);
    }
    payload.extend_from_slice(&active_at.to_le_bytes());
    let mut out = Vec::new();
    encode_request(&[b"ECHO", &payload], &mut out);
    out
}

fn take_binary<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (length, tail) = rest.split_at_checked(4)?;
    let length = u32::from_be_bytes(length.try_into().ok()?) as usize;
    let (field, tail) = tail.split_at_checked(length)?;
    *rest = tail;
    Some(field)
}

type ConsumerSeen<'a> = (&'a [u8], &'a [u8], &'a [u8], i64);

fn parse_consumer_seen(value: &[u8]) -> Option<ConsumerSeen<'_>> {
    let mut rest = value.strip_prefix(CONSUMER_SEEN)?;
    let key = take_binary(&mut rest)?;
    let group = take_binary(&mut rest)?;
    let consumer = take_binary(&mut rest)?;
    let (timestamp, tail) = rest.split_at_checked(8)?;
    if !tail.is_empty() {
        return None;
    }
    Some((
        key,
        group,
        consumer,
        i64::from_le_bytes(timestamp.try_into().ok()?),
    ))
}

fn parse_consumer_active(value: &[u8]) -> Option<ConsumerSeen<'_>> {
    let mut rest = value.strip_prefix(CONSUMER_ACTIVE)?;
    let key = take_binary(&mut rest)?;
    let group = take_binary(&mut rest)?;
    let consumer = take_binary(&mut rest)?;
    let (timestamp, tail) = rest.split_at_checked(8)?;
    if !tail.is_empty() {
        return None;
    }
    Some((
        key,
        group,
        consumer,
        i64::from_le_bytes(timestamp.try_into().ok()?),
    ))
}

fn parse_auth_marker(command: &[u8], payload: &[u8]) -> Option<AuthMarker> {
    if !command.eq_ignore_ascii_case(b"ECHO") {
        return None;
    }
    if let Some((nonce, prefix_len, tag)) = parse_auth_anchor(payload) {
        return Some(AuthMarker::Anchor(nonce, prefix_len, tag));
    }
    if let Some(tag) = parse_auth_record(payload) {
        return Some(AuthMarker::Record(tag));
    }
    if payload.starts_with(AUTH_ANCHOR) || payload.starts_with(AUTH_RECORD) {
        return Some(AuthMarker::Malformed);
    }
    None
}

pub(super) struct RewriteJob {
    keys: Vec<Vec<u8>>,
    cursor: usize,
    pending: VecDeque<Vec<u8>>,
    synced: bool,
    rounds: usize,
}

impl RewriteJob {
    fn progress(&self) -> (&'static str, u64, u64) {
        let total = u64::try_from(self.keys.len()).unwrap_or(u64::MAX);
        let done = u64::try_from(self.cursor).unwrap_or(u64::MAX).min(total);
        let phase = if self.cursor < self.keys.len() {
            "snapshot"
        } else if !self.pending.is_empty() {
            "reconcile"
        } else if !self.synced {
            "sync"
        } else {
            "commit"
        };
        (phase, done, total)
    }
}

/// Exclusive local-filesystem ownership of one append-only journal.
///
/// Two processes pointed at the same journal would interleave appends and corrupt
/// the history, so startup claims `<journal>.lock` with `create_new`. A stale lock
/// from a crashed process is reclaimed only when its recorded PID is gone or has
/// been reused (start-time mismatch). Shared filesystems are not supported: this
/// is an advisory local lock, not a distributed one.
struct Ownership {
    path: PathBuf,
    contents: String,
}

impl Ownership {
    fn acquire(journal: &Path) -> io::Result<Self> {
        let path = journal.with_extension(format!(
            "{}lock",
            journal
                .extension()
                .and_then(|extension| extension.to_str())
                .map(|extension| format!("{extension}."))
                .unwrap_or_default()
        ));
        #[cfg(target_os = "linux")]
        let start = process_start_ticks(std::process::id())?
            .ok_or_else(|| io::Error::other("cannot read this process start time"))?;
        // On platforms without /proc we still enforce one writer, but cannot
        // prove a stale lock's owner is dead; startup therefore fails closed and
        // an operator removes the lock after confirming the prior process exited.
        #[cfg(not(target_os = "linux"))]
        let start = 0u64;
        let contents = format!("{} {start}\n", std::process::id());
        for attempt in 0..2 {
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt as _;
                options.mode(0o600);
            }
            match options.open(&path) {
                Ok(mut file) => {
                    if let Err(error) = file
                        .write_all(contents.as_bytes())
                        .and_then(|()| file.sync_all())
                    {
                        drop(file);
                        let _ = fs::remove_file(&path);
                        return Err(error);
                    }
                    return Ok(Self { path, contents });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists && attempt == 0 => {
                    let held = fs::read_to_string(&path).unwrap_or_default();
                    let mut fields = held.split_whitespace();
                    let pid = fields.next().and_then(|value| value.parse::<u32>().ok());
                    let start = fields.next().and_then(|value| value.parse::<u64>().ok());
                    let live = match (pid, start) {
                        (Some(pid), Some(start)) => {
                            #[cfg(target_os = "linux")]
                            {
                                match process_start_ticks(pid) {
                                    // A live owner with the same start time blocks startup.
                                    Ok(Some(current)) if current == start => true,
                                    // Gone or reused: the lock is stale.
                                    Ok(Some(_)) | Ok(None) => false,
                                    // Cannot inspect the process: fail closed.
                                    Err(_) => true,
                                }
                            }
                            #[cfg(not(target_os = "linux"))]
                            {
                                let _ = (pid, start);
                                true
                            }
                        }
                        // Unreadable or malformed lock: fail closed and let an
                        // operator inspect it rather than guessing ownership.
                        _ => true,
                    };
                    if live {
                        return Err(io::Error::other(format!(
                            "append-only journal {} is already owned by process {}; stop it or use a different --dir",
                            journal.display(),
                            pid.map(|pid| pid.to_string()).unwrap_or_else(|| "?".into())
                        )));
                    }
                    fs::remove_file(&path)?;
                }
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::other(
            "could not claim append-only journal ownership",
        ))
    }
}

impl Drop for Ownership {
    fn drop(&mut self) {
        // Only remove the lock if it still records this process, so a reclaimed
        // lock from another instance is never deleted.
        if fs::read_to_string(&self.path).is_ok_and(|held| held == self.contents) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Kernel start time of `pid` (clock ticks since boot), used to distinguish a
/// live owner from PID reuse. `Ok(None)` means the process is gone; errors mean
/// ownership could not be verified and callers must fail closed.
#[cfg(target_os = "linux")]
fn process_start_ticks(pid: u32) -> io::Result<Option<u64>> {
    let stat = match fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => stat,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        // Permission or I/O failure is not proof that the owner is dead. Fail
        // closed so a second process never steals a lock we cannot inspect.
        Err(error) => return Err(error),
    };
    let (_, fields) = stat
        .rsplit_once(") ")
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "malformed proc stat"))?;
    let fields: Vec<&str> = fields.split_whitespace().collect();
    let start = fields
        .get(19)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "proc stat lacks start time"))?
        .parse()
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid proc start time"))?;
    Ok(Some(start))
}

#[cfg(not(target_os = "linux"))]
fn process_start_ticks(_pid: u32) -> io::Result<Option<u64>> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "process start-time verification requires Linux /proc",
    ))
}

struct RewriteState {
    file: File,
    temporary: PathBuf,
    nonce: String,
    crc: u32,
    record_len: u64,
    bytes: u64,
    auth_tag: Option<[u8; 32]>,
}

pub(super) struct Journal {
    file: File,
    path: PathBuf,
    policy: FsyncPolicy,
    limits: Limits,
    dirty: bool,
    last_sync: Instant,
    failed: bool,
    last_rewrite_failed: bool,
    last_rewrite_start_usec: Option<u64>,
    last_rewrite_finish_usec: Option<u64>,
    rewrite: Option<RewriteState>,
    _ownership: Ownership,
    checksum_nonce: Option<String>,
    auth_key: Option<Vec<u8>>,
    auth_migrate: bool,
    auth_anchor: Option<JournalAnchor>,
    repair_tail: bool,
    auth_tag: Option<[u8; 32]>,
    auth_commit: Option<(u64, [u8; 32])>,
    size: u64,
    rewrite_base: u64,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct PersistenceStatus {
    pub aof_enabled: bool,
    pub current_size: Option<u64>,
    pub write_failed: bool,
    pub rewrite_failed: bool,
    pub rewrite_in_progress: bool,
    pub rewrite_phase: &'static str,
    pub rewrite_keys_done: u64,
    pub rewrite_keys_total: u64,
    pub rewrite_bytes_written: Option<u64>,
    pub last_rewrite_start_usec: Option<u64>,
    pub last_rewrite_finish_usec: Option<u64>,
}

impl Journal {
    /// Open (or create) the log, replay it into a fresh store, discard a partial
    /// tail and leave the file positioned for appends.
    pub(super) fn open(
        path: &Path,
        policy: FsyncPolicy,
        limits: Limits,
        auth: Option<JournalAuth>,
    ) -> io::Result<Self> {
        Self::open_with_repair(path, policy, limits, auth, true)
    }

    pub(super) fn open_backup_source(
        path: &Path,
        limits: Limits,
        auth: Option<JournalAuth>,
    ) -> io::Result<Self> {
        Self::open_with_repair(path, FsyncPolicy::Always, limits, auth, false)
    }

    fn open_with_repair(
        path: &Path,
        policy: FsyncPolicy,
        limits: Limits,
        auth: Option<JournalAuth>,
        repair_tail: bool,
    ) -> io::Result<Self> {
        // Use the same ownership lock as startup and hold it through the copy.
        let ownership = Ownership::acquire(path)?;
        let mut options = OpenOptions::new();
        // Keep the write-capable handle for the forced sync before copying. Do
        // not create a missing source or repair its contents in backup mode.
        options
            .read(true)
            .write(true)
            .create(repair_tail)
            .truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let file = options.open(path)?;
        let size = file.metadata().map(|metadata| metadata.len()).unwrap_or(0);
        let (auth_key, auth_migrate, auth_anchor) = match auth {
            Some(auth) => (Some(auth.key), auth.migrate, auth.anchor),
            None => (None, false, None),
        };
        Ok(Self {
            file,
            path: path.to_path_buf(),
            policy,
            limits,
            dirty: false,
            last_sync: Instant::now(),
            failed: false,
            last_rewrite_failed: false,
            last_rewrite_start_usec: None,
            last_rewrite_finish_usec: None,
            rewrite: None,
            _ownership: ownership,
            checksum_nonce: None,
            auth_key,
            auth_migrate: auth_migrate && repair_tail,
            auth_anchor,
            repair_tail,
            auth_tag: None,
            auth_commit: None,
            size,
            rewrite_base: size,
        })
    }

    fn recover_torn_tail(&self, valid_end: u64) -> io::Result<()> {
        if !self.repair_tail {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "source journal has a torn tail; backup will not truncate it",
            ));
        }
        self.file.set_len(valid_end)
    }

    /// Validate checksummed transaction groups before executing any record. Legacy
    /// AOFs without the header remain readable; the first subsequent append starts
    /// a checksummed segment. A torn final group is truncated to the last verified
    /// boundary, while any complete-but-mismatched group fails closed.
    fn validate_checksums(&mut self) -> io::Result<()> {
        self.file.seek(SeekFrom::Start(0))?;
        let mut buffer = Vec::new();
        let mut consumed = 0usize;
        let mut chunk = [0u8; 64 * 1024];
        let mut eof = false;
        let mut offset = 0u64;
        let mut valid_end = 0u64;
        let mut nonce: Option<String> = None;
        let mut crc = !0u32;
        let mut record_len = 0u64;
        let mut group_start = 0u64;
        let mut group_open = false;
        while !eof {
            while consumed < buffer.len() {
                let marker = dispatch_request(&buffer[consumed..], self.limits, |args| {
                    if args.len() == 2 {
                        parse_aof_marker(args[0], args[1])
                    } else {
                        None
                    }
                });
                match marker {
                    Ok(Some((marker, used))) => {
                        let raw = &buffer[consumed..consumed + used];
                        consumed += used;
                        offset = offset.saturating_add(used as u64);
                        match marker {
                            Some(AofMarker::ChecksumHeader(header_nonce)) => {
                                if nonce.is_some() {
                                    return Err(io::Error::new(
                                        io::ErrorKind::InvalidData,
                                        format!(
                                            "invalid or mismatched AOF checksum marker at byte {}",
                                            offset - used as u64
                                        ),
                                    ));
                                }
                                nonce = Some(header_nonce);
                                group_start = offset;
                                valid_end = offset;
                                crc = !0u32;
                                record_len = 0;
                                group_open = true;
                            }
                            Some(AofMarker::ChecksumRecord(
                                marker_nonce,
                                expected_len,
                                expected_crc,
                            )) => {
                                if nonce.as_deref() != Some(marker_nonce.as_str()) {
                                    return Err(io::Error::new(
                                        io::ErrorKind::InvalidData,
                                        format!(
                                            "invalid or mismatched AOF checksum marker at byte {}",
                                            offset - used as u64
                                        ),
                                    ));
                                }
                                if expected_len != record_len || expected_crc != !crc {
                                    return Err(io::Error::new(
                                        io::ErrorKind::InvalidData,
                                        format!("AOF checksum mismatch at byte {group_start}"),
                                    ));
                                }
                                valid_end = offset;
                                group_start = offset;
                                crc = !0u32;
                                record_len = 0;
                                group_open = false;
                            }
                            // Authentication markers are inert for checksum framing:
                            // they are excluded from the group CRC and length. A
                            // completed transaction's marker is a recoverable
                            // boundary, so a torn following append keeps it.
                            Some(AofMarker::Authenticated) => {
                                if !group_open {
                                    valid_end = offset;
                                }
                            }
                            Some(AofMarker::Unknown) => {
                                return Err(io::Error::new(
                                    io::ErrorKind::InvalidData,
                                    format!(
                                        "invalid or mismatched AOF checksum marker at byte {}",
                                        offset - used as u64
                                    ),
                                ));
                            }
                            _ => {
                                if nonce.is_some() {
                                    crc = crc32_update(crc, raw);
                                    record_len = record_len.saturating_add(raw.len() as u64);
                                    group_open = true;
                                } else {
                                    // Legacy records before a format marker retain
                                    // the original partial-tail recovery behavior.
                                    valid_end = offset;
                                }
                            }
                        }
                    }
                    Ok(None) => break,
                    Err(error) => {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            format!("corrupt AOF checksum framing at byte {offset}: {error}"),
                        ));
                    }
                }
            }
            if consumed > 0 {
                buffer.drain(..consumed);
                consumed = 0;
            }
            let count = self.file.read(&mut chunk)?;
            if count == 0 {
                eof = true;
            } else {
                buffer.extend_from_slice(&chunk[..count]);
            }
        }
        if nonce.is_some() && (record_len > 0 || !buffer.is_empty()) {
            self.recover_torn_tail(valid_end)?;
            self.size = valid_end;
        }
        self.checksum_nonce = nonce;
        self.file.seek(SeekFrom::Start(0))?;
        Ok(())
    }

    /// Verify the optional keyed hash chain before any command is replayed.
    ///
    /// The chain starts at an anchor that seals every byte written before
    /// authentication was enabled, then links each later transaction. An anchor
    /// is mandatory once a key is configured unless this startup was explicitly
    /// allowed to migrate an existing checksum-verified journal. A torn final
    /// unauthenticated group is truncated to the last verified marker, matching
    /// the existing crash-tail recovery rule; a complete group with a missing or
    /// mismatched marker fails closed.
    fn validate_authentication(&mut self) -> io::Result<()> {
        let Some(key) = self.auth_key.clone() else {
            self.auth_tag = None;
            return Ok(());
        };
        let size = self.file.metadata().map(|meta| meta.len()).unwrap_or(0);
        if size == 0 {
            if let Some(anchor) = self.auth_anchor {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "append-only journal is empty but the rollback anchor commits {} verified bytes; refusing a rolled-back journal",
                        anchor.verified_len()
                    ),
                ));
            }
            self.auth_tag = None;
            self.auth_commit = None;
            self.file.seek(SeekFrom::Start(0))?;
            return Ok(());
        }
        self.file.seek(SeekFrom::Start(0))?;
        let mut buffer = Vec::new();
        let mut consumed = 0usize;
        let mut chunk = [0u8; 64 * 1024];
        let mut eof = false;
        let mut offset = 0u64;
        let mut last_marker_end = 0u64;
        let mut anchor_tag: Option<[u8; 32]> = None;
        let mut previous_tag: Option<[u8; 32]> = None;
        let mut anchored_tag: Option<[u8; 32]> = None;
        let mut anchor_hasher = Some({
            let mut hmac = super::sha256::HmacSha256::new(&key);
            hmac.update(AUTH_ANCHOR_DOMAIN);
            hmac
        });
        let mut record_hasher: Option<super::sha256::HmacSha256> = None;
        while !eof {
            while consumed < buffer.len() {
                let parsed = dispatch_request(&buffer[consumed..], self.limits, |args| {
                    if args.len() == 2 {
                        parse_auth_marker(args[0], args[1])
                    } else {
                        None
                    }
                });
                match parsed {
                    Ok(Some((marker, used))) => {
                        let raw = &buffer[consumed..consumed + used];
                        match marker {
                            None => {
                                if let Some(hasher) = record_hasher.as_mut() {
                                    hasher.update(raw);
                                } else if let Some(hasher) = anchor_hasher.as_mut() {
                                    hasher.update(raw);
                                }
                                consumed += used;
                                offset = offset.saturating_add(used as u64);
                            }
                            Some(AuthMarker::Anchor(nonce, prefix_len, tag)) => {
                                if anchor_tag.is_some() {
                                    return Err(io::Error::new(
                                        io::ErrorKind::InvalidData,
                                        format!(
                                            "multiple AOF authentication anchors at byte {offset}"
                                        ),
                                    ));
                                }
                                if prefix_len != offset {
                                    return Err(io::Error::new(
                                        io::ErrorKind::InvalidData,
                                        format!(
                                            "AOF authentication anchor declares {prefix_len} prefix bytes at byte {offset}"
                                        ),
                                    ));
                                }
                                let Some(mut hasher) = anchor_hasher.take() else {
                                    return Err(io::Error::new(
                                        io::ErrorKind::InvalidData,
                                        "unexpected AOF authentication anchor",
                                    ));
                                };
                                hasher.update(nonce.as_bytes());
                                hasher.update(&prefix_len.to_le_bytes());
                                let computed = hasher.finish();
                                if !super::sha256::constant_time_eq(&computed, &tag) {
                                    return Err(io::Error::new(
                                        io::ErrorKind::InvalidData,
                                        format!(
                                            "AOF authentication anchor does not match at byte {offset}"
                                        ),
                                    ));
                                }
                                anchor_tag = Some(computed);
                                previous_tag = Some(computed);
                                record_hasher = Some(auth_record_hasher(&key, &computed));
                                consumed += used;
                                offset = offset.saturating_add(used as u64);
                                last_marker_end = offset;
                                if self
                                    .auth_anchor
                                    .is_some_and(|anchor| anchor.verified_len() == offset)
                                {
                                    anchored_tag = Some(computed);
                                }
                            }
                            Some(AuthMarker::Record(tag)) => {
                                if anchor_tag.is_none() {
                                    return Err(io::Error::new(
                                        io::ErrorKind::InvalidData,
                                        format!(
                                            "AOF authentication record precedes the anchor at byte {offset}"
                                        ),
                                    ));
                                }
                                let Some(hasher) = record_hasher.take() else {
                                    return Err(io::Error::new(
                                        io::ErrorKind::InvalidData,
                                        "missing AOF authentication chain state",
                                    ));
                                };
                                let computed = hasher.finish();
                                if !super::sha256::constant_time_eq(&computed, &tag) {
                                    return Err(io::Error::new(
                                        io::ErrorKind::InvalidData,
                                        format!(
                                            "AOF authentication chain mismatch at byte {offset}"
                                        ),
                                    ));
                                }
                                previous_tag = Some(computed);
                                record_hasher = Some(auth_record_hasher(&key, &computed));
                                consumed += used;
                                offset = offset.saturating_add(used as u64);
                                last_marker_end = offset;
                                if self
                                    .auth_anchor
                                    .is_some_and(|anchor| anchor.verified_len() == offset)
                                {
                                    anchored_tag = Some(computed);
                                }
                            }
                            Some(AuthMarker::Malformed) => {
                                return Err(io::Error::new(
                                    io::ErrorKind::InvalidData,
                                    format!("malformed AOF authentication marker at byte {offset}"),
                                ));
                            }
                        }
                    }
                    Ok(None) => break,
                    Err(error) => {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            format!("corrupt AOF authentication framing at byte {offset}: {error}"),
                        ));
                    }
                }
            }
            if consumed > 0 {
                buffer.drain(..consumed);
                consumed = 0;
            }
            let count = self.file.read(&mut chunk)?;
            if count == 0 {
                eof = true;
            } else {
                buffer.extend_from_slice(&chunk[..count]);
            }
        }
        if anchor_tag.is_none() {
            if !self.auth_migrate {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "append-only journal is not authenticated; start once with --aof-hmac-migrate after stopping the server",
                ));
            }
            self.write_auth_anchor(&key)?;
            return Ok(());
        }
        if let Some(anchor) = self.auth_anchor {
            let Some(observed) = anchored_tag else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "journal is shorter than the rollback anchor: no authenticated boundary at {} bytes (last verified boundary is {last_marker_end}); refusing a truncated or rolled-back journal",
                        anchor.verified_len()
                    ),
                ));
            };
            if !super::sha256::constant_time_eq(&observed, &anchor.tag()) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "journal authentication chain differs from the rollback anchor at {} bytes; the journal was replaced or rewritten, so review it and re-create the anchor",
                        anchor.verified_len()
                    ),
                ));
            }
        }
        if size > last_marker_end {
            // A crash can tear the final transaction/marker after its checksum
            // group. Discard that unacknowledged suffix; authenticated history up
            // to the previous marker remains intact.
            self.recover_torn_tail(last_marker_end)?;
            self.size = last_marker_end;
        }
        self.auth_tag = previous_tag;
        self.auth_commit = previous_tag.map(|tag| (last_marker_end, tag));
        self.file.seek(SeekFrom::End(0))?;
        Ok(())
    }

    /// Verified authenticated boundary and chain tag of this journal, if any.
    ///
    /// This is read-only evidence for the offline anchor tool: it is the exact
    /// (length, tag) pair a rollback anchor must commit to.
    pub(super) fn auth_commitment(&self) -> Option<(u64, [u8; 32])> {
        self.auth_commit
    }

    /// Seal the existing checksum-verified prefix once, enabling authentication
    /// for a journal created before a key was configured.
    fn write_auth_anchor(&mut self, key: &[u8]) -> io::Result<()> {
        let prefix_len = self.file.metadata().map(|meta| meta.len()).unwrap_or(0);
        let nonce = new_checksum_nonce()?;
        let tag = {
            let mut hmac = super::sha256::HmacSha256::new(key);
            hmac.update(AUTH_ANCHOR_DOMAIN);
            self.file.seek(SeekFrom::Start(0))?;
            let mut chunk = [0u8; 64 * 1024];
            let mut total = 0u64;
            loop {
                let read = self.file.read(&mut chunk)?;
                if read == 0 {
                    break;
                }
                total = total.saturating_add(read as u64);
                hmac.update(&chunk[..read]);
            }
            if total != prefix_len {
                return Err(io::Error::other(
                    "journal changed while creating the authentication anchor",
                ));
            }
            hmac.update(nonce.as_bytes());
            hmac.update(&prefix_len.to_le_bytes());
            hmac.finish()
        };
        let record = auth_anchor_record(&nonce, prefix_len, &tag);
        self.file.seek(SeekFrom::End(0))?;
        if let Err(error) = self
            .file
            .write_all(&record)
            .and_then(|()| self.file.sync_all())
        {
            self.failed = true;
            return Err(error);
        }
        self.size = prefix_len.saturating_add(record.len() as u64);
        self.auth_tag = Some(tag);
        Ok(())
    }

    pub(super) fn replay(&mut self, store: &ShardExecutor) -> io::Result<()> {
        self.validate_checksums()?;
        self.validate_authentication()?;
        self.file.seek(SeekFrom::Start(0))?;
        let mut buffer = Vec::new();
        let mut consumed = 0usize;
        let mut good_total = 0u64;
        let mut chunk = [0u8; 64 * 1024];
        let mut eof = false;
        loop {
            while consumed < buffer.len() {
                let parsed = dispatch_request(&buffer[consumed..], self.limits, |arguments| {
                    if arguments.len() == 2
                        && arguments[0].eq_ignore_ascii_case(b"ECHO")
                        && arguments[1].starts_with(CONSUMER_ACTIVE)
                    {
                        let Some((key, group, consumer, active_at)) =
                            parse_consumer_active(arguments[1])
                        else {
                            return Err(());
                        };
                        if !store.restore_consumer_active(key, group, consumer, active_at) {
                            return Err(());
                        }
                        return Ok(Action::Continue);
                    }
                    if arguments.len() == 2
                        && arguments[0].eq_ignore_ascii_case(b"ECHO")
                        && arguments[1].starts_with(CONSUMER_SEEN)
                    {
                        let Some((key, group, consumer, seen_at)) =
                            parse_consumer_seen(arguments[1])
                        else {
                            return Err(());
                        };
                        if !store.restore_consumer_seen(key, group, consumer, seen_at) {
                            return Err(());
                        }
                        return Ok(Action::Continue);
                    }
                    let mut output = Vec::new();
                    let action = store.execute_command(arguments, &mut output);
                    if output.first() == Some(&b'-') {
                        Err(())
                    } else {
                        Ok(action)
                    }
                });
                match parsed {
                    Ok(Some((Ok(_), used))) => {
                        consumed += used;
                        good_total = good_total.saturating_add(used as u64);
                    }
                    Ok(Some((Err(()), _))) => {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            format!("AOF command failed during replay at byte {}", good_total),
                        ));
                    }
                    Ok(None) => break,
                    Err(error) => {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            format!("corrupt AOF at byte {}: {error}", good_total),
                        ));
                    }
                }
            }
            if consumed > 0 {
                buffer.drain(..consumed);
                consumed = 0;
            }
            if eof {
                break;
            }
            let read = self.file.read(&mut chunk)?;
            if read == 0 {
                eof = true;
            } else {
                buffer.extend_from_slice(&chunk[..read]);
            }
        }
        if !buffer.is_empty() {
            // A crash can leave one incomplete trailing command; Redis's default
            // is to load everything before it. Truncate so future appends do not
            // follow garbage.
            self.recover_torn_tail(good_total)?;
        }
        self.file.seek(SeekFrom::End(0))?;
        self.size = self
            .file
            .metadata()
            .map(|metadata| metadata.len())
            .unwrap_or(0);
        self.rewrite_base = self.size;
        Ok(())
    }

    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.failed {
            return Err(io::Error::other("append-only file is in a failed state"));
        }
        let (nonce, new_header) = match self.checksum_nonce.clone() {
            Some(nonce) => (nonce, Vec::new()),
            None => {
                let nonce = new_checksum_nonce()?;
                let header = checksum_header(&nonce);
                (nonce, header)
            }
        };
        let crc = !crc32_update(!0u32, bytes);
        let mut transaction = Vec::with_capacity(new_header.len() + bytes.len() + 256);
        let mut authenticated_tag = None;
        if let Some(key) = self.auth_key.as_deref() {
            let previous = match self.auth_tag {
                Some(tag) => tag,
                None => {
                    if self.size != 0 {
                        return Err(io::Error::other(
                            "append-only journal authentication is not initialized",
                        ));
                    }
                    let anchor_nonce = new_checksum_nonce()?;
                    let tag = auth_anchor_tag(key, &anchor_nonce, 0, &[]);
                    transaction.extend_from_slice(&auth_anchor_record(&anchor_nonce, 0, &tag));
                    tag
                }
            };
            let link_start = transaction.len();
            transaction.extend_from_slice(&new_header);
            transaction.extend_from_slice(bytes);
            transaction.extend_from_slice(&checksum_record(&nonce, bytes.len() as u64, crc));
            let tag = auth_record_tag(key, &previous, &transaction[link_start..]);
            transaction.extend_from_slice(&auth_mac_record(&tag));
            authenticated_tag = Some(tag);
        } else {
            transaction.extend_from_slice(&new_header);
            transaction.extend_from_slice(bytes);
            transaction.extend_from_slice(&checksum_record(&nonce, bytes.len() as u64, crc));
        }
        if let Err(error) = self.file.write_all(&transaction) {
            self.failed = true;
            return Err(error);
        }
        if let Some(tag) = authenticated_tag {
            self.auth_tag = Some(tag);
        }
        self.checksum_nonce = Some(nonce);
        self.dirty = true;
        self.size = self.size.saturating_add(transaction.len() as u64);
        if self.policy == FsyncPolicy::Always {
            if let Err(error) = self.file.sync_data() {
                self.failed = true;
                return Err(error);
            }
            self.dirty = false;
            self.last_sync = Instant::now();
        } else if self.policy == FsyncPolicy::No {
            self.dirty = false;
        }
        Ok(())
    }

    /// Whether the current log has grown enough to justify a rewrite.
    fn auto_rewrite_due(&self, percentage: u64, min_size: u64) -> bool {
        if percentage == 0 || self.size < min_size {
            return false;
        }
        let growth = self.size.saturating_sub(self.rewrite_base);
        u128::from(growth) * 100 >= u128::from(self.rewrite_base) * u128::from(percentage)
    }

    fn sync_if_due(&mut self) -> io::Result<()> {
        if self.policy != FsyncPolicy::EverySec || !self.dirty {
            return Ok(());
        }
        if self.last_sync.elapsed() < SYNC_INTERVAL {
            return Ok(());
        }
        if let Err(error) = self.file.sync_data() {
            self.failed = true;
            return Err(error);
        }
        self.dirty = false;
        self.last_sync = Instant::now();
        Ok(())
    }

    pub(super) fn sync_all(&mut self) -> io::Result<()> {
        if let Err(error) = self.file.flush().and_then(|()| self.file.sync_all()) {
            self.failed = true;
            return Err(error);
        }
        self.dirty = false;
        Ok(())
    }
}

impl Journal {
    /// Create the same-directory temporary file that will replace the live
    /// journal once a consistent snapshot has been synced.
    fn begin_rewrite(&mut self) -> io::Result<()> {
        self.abort_rewrite();
        let directory = self.path.parent().unwrap_or_else(|| Path::new("."));
        let temporary = directory.join(format!(
            ".{}.rewrite-{}",
            self.path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("appendonly.aof"),
            std::process::id()
        ));
        let state = (|| -> io::Result<RewriteState> {
            #[cfg(unix)]
            let file = {
                use std::os::unix::fs::OpenOptionsExt as _;
                OpenOptions::new()
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .mode(0o600)
                    .open(&temporary)?
            };
            #[cfg(not(unix))]
            let file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&temporary)?;
            let nonce = new_checksum_nonce()?;
            let mut file = file;
            let mut bytes_written = 0u64;
            let mut auth_tag = None;
            if let Some(key) = self.auth_key.as_deref() {
                let anchor_nonce = new_checksum_nonce()?;
                let tag = auth_anchor_tag(key, &anchor_nonce, 0, &[]);
                let anchor = auth_anchor_record(&anchor_nonce, 0, &tag);
                file.write_all(&anchor)?;
                bytes_written = bytes_written.saturating_add(anchor.len() as u64);
                auth_tag = Some(tag);
            }
            let header = checksum_header(&nonce);
            file.write_all(&header)?;
            bytes_written = bytes_written.saturating_add(header.len() as u64);
            if let (Some(key), Some(previous)) = (self.auth_key.as_deref(), auth_tag) {
                let tag = auth_record_tag(key, &previous, &header);
                let marker = auth_mac_record(&tag);
                file.write_all(&marker)?;
                bytes_written = bytes_written.saturating_add(marker.len() as u64);
                auth_tag = Some(tag);
            }
            Ok(RewriteState {
                file,
                temporary: temporary.clone(),
                nonce,
                crc: !0u32,
                record_len: 0,
                bytes: bytes_written,
                auth_tag,
            })
        })();
        match state {
            Ok(state) => {
                self.rewrite = Some(state);
                Ok(())
            }
            Err(error) => {
                self.last_rewrite_failed = true;
                let _ = fs::remove_file(&temporary);
                Err(error)
            }
        }
    }
    /// Append encoded snapshot records to the temporary file. The caller holds
    /// the data gate only while encoding, never while these writes block.
    fn write_rewrite(&mut self, bytes: &[u8]) -> io::Result<()> {
        let Some(state) = self.rewrite.as_mut() else {
            return Err(io::Error::other("no rewrite in progress"));
        };
        if let Err(error) = state.file.write_all(bytes) {
            self.last_rewrite_failed = true;
            self.abort_rewrite();
            return Err(error);
        }
        state.crc = crc32_update(state.crc, bytes);
        state.record_len = state.record_len.saturating_add(bytes.len() as u64);
        state.bytes = state.bytes.saturating_add(bytes.len() as u64);
        if let Some(key) = self.auth_key.as_deref() {
            let Some(previous) = state.auth_tag else {
                self.last_rewrite_failed = true;
                self.abort_rewrite();
                return Err(io::Error::other(
                    "rewrite journal authentication is not initialized",
                ));
            };
            let tag = auth_record_tag(key, &previous, bytes);
            let marker = auth_mac_record(&tag);
            if let Err(error) = state.file.write_all(&marker) {
                self.last_rewrite_failed = true;
                self.abort_rewrite();
                return Err(error);
            }
            state.auth_tag = Some(tag);
            state.bytes = state.bytes.saturating_add(marker.len() as u64);
        }
        Ok(())
    }

    fn sync_rewrite(&mut self) -> io::Result<()> {
        let Some(state) = self.rewrite.as_mut() else {
            return Err(io::Error::other("no rewrite in progress"));
        };
        if let Err(error) = state.file.flush().and_then(|()| state.file.sync_all()) {
            self.last_rewrite_failed = true;
            self.abort_rewrite();
            return Err(error);
        }
        Ok(())
    }

    /// Atomically replace the live journal with the synced snapshot. The caller
    /// holds the exclusive data gate, so no append can interleave with the swap.
    fn commit_rewrite(&mut self) -> io::Result<u64> {
        let Some(mut state) = self.rewrite.take() else {
            return Err(io::Error::other("no rewrite in progress"));
        };
        let trailer = (|| -> io::Result<()> {
            let marker = checksum_record(&state.nonce, state.record_len, !state.crc);
            state.file.write_all(&marker)?;
            state.bytes = state.bytes.saturating_add(marker.len() as u64);
            if let Some(key) = self.auth_key.as_deref() {
                let Some(previous) = state.auth_tag else {
                    return Err(io::Error::other(
                        "rewrite journal authentication is not initialized",
                    ));
                };
                let tag = auth_record_tag(key, &previous, &marker);
                let record = auth_mac_record(&tag);
                state.file.write_all(&record)?;
                state.auth_tag = Some(tag);
                state.bytes = state.bytes.saturating_add(record.len() as u64);
            }
            Ok(())
        })();
        if let Err(error) = trailer {
            self.last_rewrite_failed = true;
            let _ = fs::remove_file(&state.temporary);
            return Err(error);
        }
        let result = (|| -> io::Result<u64> {
            state.file.flush()?;
            state.file.sync_all()?;
            drop(state.file);
            fs::rename(&state.temporary, &self.path)?;
            let directory = self.path.parent().unwrap_or_else(|| Path::new("."));
            if let Ok(directory) = fs::File::open(directory) {
                let _ = directory.sync_all();
            }
            let mut replacement = OpenOptions::new().read(true).write(true).open(&self.path)?;
            replacement.seek(SeekFrom::End(0))?;
            self.file = replacement;
            self.checksum_nonce = Some(state.nonce.clone());
            self.auth_tag = state.auth_tag;
            self.dirty = false;
            self.failed = false;
            self.last_sync = Instant::now();
            Ok(state.bytes)
        })();
        self.last_rewrite_failed = result.is_err();
        match &result {
            Ok(size) => {
                self.size = *size;
                self.rewrite_base = *size;
            }
            Err(_) => {
                let _ = fs::remove_file(&state.temporary);
            }
        }
        result
    }

    fn abort_rewrite(&mut self) {
        if let Some(state) = self.rewrite.take() {
            drop(state.file);
            let _ = fs::remove_file(&state.temporary);
        }
    }

    pub(super) fn status(&self) -> PersistenceStatus {
        PersistenceStatus {
            aof_enabled: true,
            current_size: self.file.metadata().ok().map(|metadata| metadata.len()),
            write_failed: self.failed,
            rewrite_failed: self.last_rewrite_failed,
            rewrite_in_progress: self.rewrite.is_some(),
            rewrite_phase: "none",
            rewrite_keys_done: 0,
            rewrite_keys_total: 0,
            rewrite_bytes_written: Some(self.rewrite.as_ref().map_or(0, |state| state.bytes)),
            last_rewrite_start_usec: self.last_rewrite_start_usec,
            last_rewrite_finish_usec: self.last_rewrite_finish_usec,
        }
    }

    #[cfg(test)]
    pub(super) fn policy(&self) -> FsyncPolicy {
        self.policy
    }

    /// Apply a new runtime fsync policy. Leaving `no` first syncs writes that
    /// were previously only handed to the operating system, so the stronger
    /// policy takes effect for records already acknowledged under the old one.
    pub(super) fn set_policy(&mut self, policy: FsyncPolicy) -> io::Result<()> {
        if self.policy != policy {
            if self.policy == FsyncPolicy::No && policy != FsyncPolicy::No {
                self.sync_all()?;
            }
            self.policy = policy;
        }
        Ok(())
    }
}

impl Drop for Journal {
    fn drop(&mut self) {
        self.abort_rewrite();
        let _ = self.sync_all();
    }
}

pub(super) struct JournalMarks {
    sequence: u64,
    flush_sequence: u64,
    collection_delta_reply: Option<u8>,
}

impl ShardExecutor {
    pub(super) fn journal_marks(&self, arguments: &[&[u8]]) -> Option<JournalMarks> {
        self.refresh_data_config();
        if self.journal.is_none()
            && !self.notifications_enabled()
            && !self.services.replication_capture()
        {
            return None;
        }
        let data = self.data.try_borrow().ok()?;
        Some(JournalMarks {
            sequence: data.journal_seq(),
            flush_sequence: data.flush_seq(),
            collection_delta_reply: self
                .journal
                .as_ref()
                .and_then(|_| collection_delta_reply(&data, arguments)),
        })
    }

    pub(super) fn commit_journal(
        &self,
        marks: Option<JournalMarks>,
        arguments: &[&[u8]],
        output: &mut Vec<u8>,
        start: usize,
    ) {
        let Some(JournalMarks {
            sequence,
            flush_sequence,
            collection_delta_reply,
        }) = marks
        else {
            return;
        };
        let journaled = self.journal.is_some();
        let notified = self.notifications_enabled();
        let replicated = self.services.replication_capture();
        if !journaled && !notified && !replicated {
            return;
        }
        let (records, events, lifecycle, keys) = {
            let Ok(mut data) = self.data.try_borrow_mut() else {
                if journaled {
                    output.truncate(start);
                    output.extend_from_slice(b"-ERR internal journal error\r\n");
                }
                return;
            };
            let flushed = data.flush_seq() != flush_sequence;
            let (keys, full) = if flushed {
                (Vec::new(), true)
            } else {
                data.changes_since(sequence)
            };
            if keys.is_empty() && !full {
                let lifecycle = if notified {
                    data.drain_lifecycle()
                } else {
                    Lifecycle::default()
                };
                (Vec::new(), Vec::new(), lifecycle, keys)
            } else {
                let now = self.clock.now_ms().max(0);
                let keys = if full && journaled {
                    let mut all: Vec<Vec<u8>> = data.entries.keys().cloned().collect();
                    all.sort_unstable();
                    all
                } else {
                    keys
                };
                let events = if notified && !full {
                    notification_events(
                        &data,
                        arguments,
                        &keys,
                        now,
                        self.notify_flags(),
                        &output[start..],
                    )
                } else {
                    Vec::new()
                };
                let lifecycle = if notified {
                    data.drain_lifecycle()
                } else {
                    Lifecycle::default()
                };
                let records = if journaled || replicated {
                    let mut records = Vec::new();
                    if full {
                        encode_request(&[b"FLUSHALL"], &mut records);
                    }
                    let budget = self
                        .journal_limits
                        .max_frame_bytes
                        .saturating_sub(4096)
                        .clamp(1024, CHUNK_BUDGET);
                    let compact = !full
                        && (encode_collection_delta(
                            arguments,
                            &keys,
                            output.get(start).copied(),
                            collection_delta_reply,
                            self.journal_limits,
                            &mut records,
                        ) || xadd_delta(&data, arguments, &keys, now).is_some_and(|delta| {
                            records.extend_from_slice(&delta);
                            true
                        }));
                    if !compact {
                        for key in &keys {
                            encode_key(&data, key, now, budget, &mut records);
                        }
                    }
                    records
                } else {
                    Vec::new()
                };
                (records, events, lifecycle, keys)
            }
        };
        if journaled && !records.is_empty() {
            let Some(journal) = self.journal.as_ref() else {
                return;
            };
            let Ok(mut journal) = journal.lock() else {
                output.truncate(start);
                output.extend_from_slice(b"-ERR internal journal error\r\n");
                return;
            };
            if let Err(error) = journal.append(&records) {
                output.truncate(start);
                let _ = std::io::Write::write_fmt(
                    output,
                    format_args!("-ERR append-only write failed: {error}\r\n"),
                );
                return;
            }
            // Mark only versions actually appended. Expiry or a write outside
            // this journal capture changes the version and invalidates the mark.
            if let Ok(mut data) = self.data.try_borrow_mut() {
                for key in keys {
                    let version = data.version(&key).unwrap_or(0);
                    if let Some(entry) = data.entries.get_mut(&key)
                        && entry.expires.is_none()
                        && entry.field_ttl.is_empty()
                        && entry
                            .collection
                            .as_ref()
                            .is_some_and(|c| c.is_list() || c.is_hash())
                    {
                        entry.journaled_version = version;
                    }
                }
            }
        }
        if replicated {
            self.services.replication_publish(&records);
        }
        self.publish_lifecycle(lifecycle);
        for (channel, payload) in events {
            self.publish(&channel, &payload);
        }
    }

    /// Evict down to the payload budget during an idle owner turn.
    ///
    /// Write-path eviction is journaled by the command turn's own capture, but an
    /// idle server has no turn to piggyback on: without this, an over-budget store
    /// would either stay above the bound or evict keys that replay would resurrect.
    /// The removals are journaled as `DEL` records for exactly the evicted keys.
    pub(crate) fn evict_over_budget(&self) -> usize {
        use std::sync::atomic::Ordering;
        let limit = self.max_payload_bytes.load(Ordering::Relaxed);
        if limit == 0 {
            return 0;
        }
        let now = self.clock.now_ms().max(0);
        let (records, lifecycle, count) = {
            let Ok(mut data) = self.data.try_borrow_mut() else {
                return 0;
            };
            if data.payload_bytes <= limit {
                return 0;
            }
            let before = data.evicted_keys;
            data.enforce_budget(limit, now);
            let count = data.evicted_keys.saturating_sub(before) as usize;
            let lifecycle = data.drain_lifecycle();
            let mut records = Vec::new();
            if (self.journal.is_some() || self.services.replication_capture()) && count > 0 {
                let budget = self
                    .journal_limits
                    .max_frame_bytes
                    .saturating_sub(4096)
                    .clamp(1024, CHUNK_BUDGET);
                // A removed key encodes as a bare `DEL`, so replay drops the same
                // survivors instead of resurrecting them from earlier records.
                for key in &lifecycle.evicted {
                    encode_key(&data, key, now, budget, &mut records);
                }
            }
            (records, lifecycle, count)
        };
        if !records.is_empty()
            && let Some(journal) = self.journal.as_ref()
            && let Ok(mut journal) = journal.lock()
            && let Err(error) = journal.append(&records)
        {
            let _ = error;
        }
        if !records.is_empty() {
            self.services.replication_publish(&records);
        }
        self.publish_lifecycle(lifecycle);
        count
    }

    pub(super) fn publish_lifecycle(&self, lifecycle: Lifecycle) {
        for key in lifecycle.expired {
            self.notify_event("expired", &key, NotifyCategory::Expired);
        }
        for key in lifecycle.evicted {
            self.notify_event("evicted", &key, NotifyCategory::Evicted);
        }
        for key in lifecycle.expired_fields {
            self.notify_event("hexpired", &key, NotifyCategory::Hash);
        }
        for key in lifecycle.deleted {
            self.notify_event("del", &key, NotifyCategory::Generic);
        }
        // Read misses precede any keys created in response to those lookups.
        for key in lifecycle.key_miss {
            self.notify_event("keymiss", &key, NotifyCategory::KeyMiss);
        }
        for key in lifecycle.new_keys {
            self.notify_event("new", &key, NotifyCategory::NewKey);
        }
        for (event, key) in lifecycle.hash_events {
            let (name, category) = match event.as_slice() {
                b"del" => ("del", NotifyCategory::Generic),
                b"hdel" => ("hdel", NotifyCategory::Hash),
                b"hset" => ("hset", NotifyCategory::Hash),
                b"hexpire" => ("hexpire", NotifyCategory::Hash),
                b"hpersist" => ("hpersist", NotifyCategory::Hash),
                _ => continue,
            };
            self.notify_event(name, &key, category);
        }
    }

    pub(super) fn notify_event(&self, event: &str, key: &[u8], category: NotifyCategory) {
        let flags = self.notify_flags();
        if !flags.category(category) {
            return;
        }
        for (channel, payload) in build_event(flags, event.as_bytes(), key) {
            self.publish(&channel, &payload);
        }
    }

    /// Redis-compatible keyspace notifications for LMOVE/RPOPLPUSH and their
    /// blocking forms: a push event on the destination, a pop event on the
    /// source, and a generic `del` when moving emptied the source.
    pub(super) fn notify_list_move(
        &self,
        source: &[u8],
        destination: &[u8],
        from_left: bool,
        to_left: bool,
        source_emptied: bool,
    ) {
        let flags = self.notify_flags();
        for (channel, payload) in list_move_events(
            flags,
            source,
            destination,
            from_left,
            to_left,
            source_emptied,
        ) {
            self.publish(&channel, &payload);
        }
    }

    /// Cheap probe for the multi-owner router: never builds a snapshot when no
    /// rewrite is configured or due.
    pub(crate) fn auto_rewrite_due(&self) -> bool {
        let percentage = self.auto_aof_rewrite_percentage();
        if percentage == 0 {
            return false;
        }
        let min_size = self.auto_aof_rewrite_min_size();
        let Some(journal) = self.journal.as_ref() else {
            return false;
        };
        journal
            .lock()
            .is_ok_and(|journal| journal.auto_rewrite_due(percentage, min_size))
    }

    /// Rewrite the journal as a complete state snapshot within a synchronous
    /// compatibility-owner turn; no append can interleave with replacement.
    pub fn auto_rewrite_if_due(&self) -> bool {
        if !self.auto_rewrite_due() {
            return false;
        }
        let percentage = self.auto_aof_rewrite_percentage();
        let min_size = self.auto_aof_rewrite_min_size();
        let Some(journal) = self.journal.as_ref() else {
            return false;
        };
        let due = journal
            .lock()
            .is_ok_and(|journal| journal.auto_rewrite_due(percentage, min_size));
        if !due {
            return false;
        }
        self.rewrite_journal().is_ok()
    }

    fn rewrite_budget(&self) -> usize {
        self.journal_limits
            .max_frame_bytes
            .saturating_sub(4096)
            .clamp(1024, CHUNK_BUDGET)
    }

    /// Encode one bounded slice and append it to the in-progress rewrite file.
    fn rewrite_write_slice(
        &self,
        journal: &std::sync::Mutex<Journal>,
        keys: &[Vec<u8>],
    ) -> io::Result<usize> {
        let now = self.clock.now_ms().max(0);
        let budget = self.rewrite_budget();
        let mut records = Vec::new();
        {
            let data = self
                .data
                .try_borrow()
                .map_err(|_| io::Error::other("data busy during rewrite"))?;
            for key in keys {
                encode_key(&data, key, now, budget, &mut records);
            }
        }
        journal
            .lock()
            .map_err(|_| io::Error::other("poisoned journal lock"))?
            .write_rewrite(&records)?;
        Ok(keys.len())
    }

    /// Start a cooperative rewrite. It returns immediately; maintenance advances
    /// one bounded slice per tick so client commands interleave with it.
    pub(super) fn rewrite_journal(&self) -> Result<u64, ()> {
        let Some(journal) = self.journal.as_ref() else {
            return Err(());
        };
        if self.rewrite_job.borrow().is_some() {
            return Ok(0);
        }
        let start = Instant::now();
        let keys = {
            let Ok(mut data) = self.data.try_borrow_mut() else {
                return Err(());
            };
            data.begin_rewrite_tracking();
            data.entries.keys().cloned().collect::<Vec<_>>()
        };
        let mut header = Vec::new();
        encode_request(&[b"FLUSHALL"], &mut header);
        let started = (|| -> std::io::Result<()> {
            let mut journal = journal
                .lock()
                .map_err(|_| io::Error::other("poisoned journal lock"))?;
            journal.begin_rewrite()?;
            journal.write_rewrite(&header)?;
            journal.last_rewrite_start_usec =
                Some(u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX));
            Ok(())
        })();
        if started.is_err() {
            if let Ok(mut data) = self.data.try_borrow_mut() {
                data.end_rewrite_tracking();
            }
            if let Ok(mut journal) = journal.lock() {
                journal.abort_rewrite();
            }
            return Err(());
        }
        *self.rewrite_job.borrow_mut() = Some(RewriteJob {
            keys,
            cursor: 0,
            pending: VecDeque::new(),
            synced: false,
            rounds: 0,
        });
        Ok(0)
    }

    /// Advance the cooperative rewrite by at most [`REWRITE_STEP_BYTES`] of
    /// encoded state and one bounded batch of changed keys. Called from
    /// maintenance, so clients are served between slices.
    pub(super) fn rewrite_step(&self) -> io::Result<()> {
        let Some(journal) = self.journal.as_ref() else {
            return Ok(());
        };
        let finished = {
            let mut guard = self.rewrite_job.borrow_mut();
            let Some(job) = guard.as_mut() else {
                return Ok(());
            };
            // Phase 1: snapshot keys in bounded slices.
            if job.cursor < job.keys.len() {
                let mut end = job.cursor;
                let mut bytes = 0usize;
                while end < job.keys.len() && end - job.cursor < REWRITE_STEP_KEYS {
                    bytes += job.keys[end].len() + 64;
                    end += 1;
                    if bytes >= REWRITE_STEP_BYTES {
                        break;
                    }
                }
                let slice: Vec<Vec<u8>> = job.keys[job.cursor..end].to_vec();
                self.rewrite_write_slice(journal, &slice)?;
                job.cursor = end;
                return Ok(());
            }
            // Phase 2: re-encode whole values for keys changed since the last
            // round. Whole-value records are idempotent, so a key visited twice
            // cannot duplicate collection members.
            if !job.pending.is_empty() {
                let take = job.pending.len().min(REWRITE_STEP_KEYS);
                let slice: Vec<Vec<u8>> = job.pending.drain(..take).collect();
                self.rewrite_write_slice(journal, &slice)?;
                return Ok(());
            }
            let (mut changed, overflow) = match self.data.try_borrow_mut() {
                Ok(mut data) => data.take_rewrite_changes(),
                Err(_) => return Err(io::Error::other("data busy during rewrite")),
            };
            if overflow {
                let data = self
                    .data
                    .try_borrow()
                    .map_err(|_| io::Error::other("data busy during rewrite"))?;
                changed = data.entries.keys().cloned().collect();
            }
            if !changed.is_empty() {
                job.rounds = job.rounds.saturating_add(1);
                job.pending.extend(changed);
                return Ok(());
            }
            if !job.synced {
                // Bulk durability happens outside the data gate.
                journal
                    .lock()
                    .map_err(|_| io::Error::other("poisoned journal lock"))?
                    .sync_rewrite()?;
                job.synced = true;
                return Ok(());
            }
            // Phase 3: the snapshot matches the live state; commit under the gate.
            let Ok(mut data) = self.data.try_borrow_mut() else {
                return Err(io::Error::other("data busy during rewrite commit"));
            };
            let finish_started = Instant::now();
            let (mut tail, overflow) = data.take_rewrite_changes();
            if overflow {
                tail = data.entries.keys().cloned().collect();
            }
            let now = self.clock.now_ms().max(0);
            let budget = self.rewrite_budget();
            let mut records = Vec::new();
            for key in &tail {
                encode_key(&data, key, now, budget, &mut records);
            }
            let mut journal = journal
                .lock()
                .map_err(|_| io::Error::other("poisoned journal lock"))?;
            if !records.is_empty() {
                journal.write_rewrite(&records)?;
            }
            journal.sync_rewrite()?;
            journal.commit_rewrite()?;
            data.journal_reset();
            data.end_rewrite_tracking();
            journal.last_rewrite_finish_usec =
                Some(u64::try_from(finish_started.elapsed().as_micros()).unwrap_or(u64::MAX));
            true
        };
        if finished {
            *self.rewrite_job.borrow_mut() = None;
        }
        Ok(())
    }

    pub(super) fn rewrite_in_progress(&self) -> bool {
        self.rewrite_job.borrow().is_some()
    }

    /// Snapshot progress for `INFO persistence`. Reconciliation may revisit keys
    /// written during the snapshot, so `keys_done` counts only stable snapshot
    /// keys and stops at `keys_total`; the phase distinguishes later work.
    fn rewrite_progress(&self) -> (&'static str, u64, u64) {
        let Ok(job) = self.rewrite_job.try_borrow() else {
            return ("unavailable", 0, 0);
        };
        job.as_ref().map_or(("none", 0, 0), RewriteJob::progress)
    }

    fn abort_rewrite_job(&self) {
        if self.rewrite_job.borrow_mut().take().is_some() {
            if let Ok(mut data) = self.data.try_borrow_mut() {
                data.end_rewrite_tracking();
            }
            if let Some(journal) = self.journal.as_ref()
                && let Ok(mut journal) = journal.lock()
            {
                journal.abort_rewrite();
            }
        }
    }

    pub(super) fn persistence_status(&self) -> PersistenceStatus {
        let (rewrite_phase, rewrite_keys_done, rewrite_keys_total) = self.rewrite_progress();
        let Some(journal) = self.journal.as_ref() else {
            return PersistenceStatus {
                aof_enabled: false,
                current_size: None,
                write_failed: false,
                rewrite_failed: false,
                rewrite_in_progress: false,
                rewrite_phase: "none",
                rewrite_keys_done: 0,
                rewrite_keys_total: 0,
                rewrite_bytes_written: None,
                last_rewrite_start_usec: None,
                last_rewrite_finish_usec: None,
            };
        };
        let in_progress = self.rewrite_in_progress();
        journal.lock().map_or(
            PersistenceStatus {
                aof_enabled: true,
                current_size: None,
                write_failed: true,
                rewrite_failed: true,
                rewrite_in_progress: in_progress,
                rewrite_phase,
                rewrite_keys_done,
                rewrite_keys_total,
                rewrite_bytes_written: None,
                last_rewrite_start_usec: None,
                last_rewrite_finish_usec: None,
            },
            |journal| {
                let mut status = journal.status();
                status.rewrite_in_progress = in_progress;
                status.rewrite_phase = rewrite_phase;
                status.rewrite_keys_done = rewrite_keys_done;
                status.rewrite_keys_total = rewrite_keys_total;
                status
            },
        )
    }

    pub fn journal_sync(&self) -> io::Result<()> {
        // A background rewrite is best effort: abort it on failure instead of
        // turning maintenance into an error for unrelated client commands.
        if self.rewrite_step().is_err() {
            self.abort_rewrite_job();
        }
        let Some(journal) = self.journal.as_ref() else {
            return Ok(());
        };
        let Ok(mut journal) = journal.lock() else {
            return Err(io::Error::other("poisoned journal lock"));
        };
        journal.sync_if_due()
    }

    /// Validate WAITAOF arguments and synchronously fsync the local journal when
    /// the AOF is enabled. Returns `(local acknowledgements, replica
    /// acknowledgements)`; this standalone server never has replicas.
    pub(crate) fn waitaof_probe(
        &self,
        numlocal: i64,
        numreplicas: i64,
    ) -> Result<(u64, u64), &'static [u8]> {
        if !(0..=1).contains(&numlocal) {
            return Err(b"-ERR numlocal can't be greater than 1\r\n");
        }
        if numreplicas < 0 {
            return Err(b"-ERR numreplicas can't be negative\r\n");
        }
        let enabled = self.aof_config().is_some_and(|config| config.appendonly);
        if numlocal > 0 && !enabled {
            return Err(
                b"-ERR WAITAOF cannot be used when numlocal is set to 1 but the AOF is not enabled.\r\n",
            );
        }
        if !enabled {
            return Ok((0, 0));
        }
        self.journal_flush()
            .map_err(|_| &b"-ERR append-only journal sync failed\r\n"[..])?;
        Ok((1, 0))
    }

    /// Force a durable flush before process shutdown, regardless of fsync policy.
    pub fn journal_flush(&self) -> io::Result<()> {
        let Some(journal) = self.journal.as_ref() else {
            return Ok(());
        };
        let Ok(mut journal) = journal.lock() else {
            return Err(io::Error::other("poisoned journal lock"));
        };
        journal.sync_all()
    }
}

/// Replay may observe a different clock, so only an already journaled, unchanged
/// key with neither key nor field expiry can be the base for a collection delta.
fn collection_delta_reply(data: &Data, args: &[&[u8]]) -> Option<u8> {
    let (op, key) = (*args.first()?, *args.get(1)?);
    let hash = op.eq_ignore_ascii_case(b"HSET");
    let trim = op.eq_ignore_ascii_case(b"LTRIM");
    if !(hash || trim || op.eq_ignore_ascii_case(b"LPUSH") || op.eq_ignore_ascii_case(b"RPUSH")) {
        return None;
    }
    let entry = data.entries.get(key)?;
    let collection = entry.collection.as_ref()?;
    if entry.expires.is_some()
        || !entry.field_ttl.is_empty()
        || entry.journaled_version == 0
        || data.version(key) != Some(entry.journaled_version)
    {
        return None;
    }
    if hash && collection.is_hash() && args.len() >= 4 && args.len().is_multiple_of(2) {
        Some(b':')
    } else if trim && collection.is_list() && args.len() == 4 {
        Some(b'+')
    } else if !hash && !trim && collection.is_list() && args.len() >= 3 {
        Some(b':')
    } else {
        None
    }
}

/// Eviction and other side effects on different keys still require final states.
/// The canonical encoding may be larger than an equivalent inline request.
fn encode_collection_delta(
    args: &[&[u8]],
    keys: &[Vec<u8>],
    reply: Option<u8>,
    expected: Option<u8>,
    limits: Limits,
    records: &mut Vec<u8>,
) -> bool {
    if expected.is_none()
        || reply != expected
        || keys.len() != 1
        || args.get(1).copied() != Some(keys[0].as_slice())
        || args.iter().any(|arg| arg.len() > limits.max_bulk_bytes)
    {
        return false;
    }
    debug_assert!(records.is_empty());
    encode_request(args, records);
    if !matches!(dispatch_request(records, limits, |_| ()), Ok(Some(((), _)))) {
        records.clear();
        return false;
    }
    true
}

/// Journal record for an append-only `XADD`, or `None` when the generic
/// whole-key re-encode must be used.
///
/// Only the plain form `XADD key id field value [field value ...]` (auto or
/// explicit id, no NOMKSTREAM/MAXLEN/MINID/LIMIT) qualifies: the command then
/// appends exactly one entry and replaying it reproduces the same stream state
/// (new id, fields, `entries_added`, `last_id`) without rewriting history.
fn xadd_delta(data: &Data, arguments: &[&[u8]], keys: &[Vec<u8>], now: i64) -> Option<Vec<u8>> {
    if arguments.len() < 5 || !arguments[0].eq_ignore_ascii_case(b"XADD") {
        return None;
    }
    if keys.len() != 1 || keys[0] != arguments[1] {
        return None;
    }
    for token in &arguments[2..] {
        if token.eq_ignore_ascii_case(b"NOMKSTREAM")
            || token.eq_ignore_ascii_case(b"MAXLEN")
            || token.eq_ignore_ascii_case(b"MINID")
            || token.eq_ignore_ascii_case(b"LIMIT")
            || *token == b"~"
            || *token == b"="
        {
            return None;
        }
    }
    // XADD key id field value ... => 3 + 2k arguments.
    if arguments.len().is_multiple_of(2) {
        return None;
    }
    let entry = data.entries.get(&keys[0])?;
    if !entry.alive(now) {
        return None;
    }
    let stream = entry.stream.as_ref()?;
    let (id, appended) = stream.entries.iter().next_back()?;
    let id = id_text(*id);
    let mut argv: Vec<&[u8]> = vec![b"XADD", &keys[0], &id];
    for (field, value) in &appended.fields {
        argv.push(field);
        argv.push(value);
    }
    let mut record = Vec::new();
    encode_request(&argv, &mut record);
    Some(record)
}

/// Encode the final state of one key as a bounded sequence of RESP commands.
pub(super) fn encode_key(data: &Data, key: &[u8], now: i64, budget: usize, output: &mut Vec<u8>) {
    encode_request(&[b"DEL", key], output);
    let Some(entry) = data.entries.get(key) else {
        return;
    };
    if !entry.alive(now) {
        return;
    }
    if let Some(collection) = &entry.collection {
        match collection {
            Collection::ListPack(values) => encode_chunks(
                b"RPUSH",
                key,
                values.iter().map(Vec::as_slice),
                budget,
                output,
            ),
            Collection::ListQuick(nodes) => encode_chunks(
                b"RPUSH",
                key,
                nodes.iter().flatten().map(Vec::as_slice),
                budget,
                output,
            ),
            Collection::Set(values) => encode_chunks(
                b"SADD",
                key,
                values.iter().map(Vec::as_slice),
                budget,
                output,
            ),
            Collection::SetPack(values) => encode_chunks(
                b"SADD",
                key,
                values.iter().map(Vec::as_slice),
                budget,
                output,
            ),
            Collection::SetInt(values) => {
                let owned: Vec<Vec<u8>> = values
                    .iter()
                    .map(|value| value.to_string().into_bytes())
                    .collect();
                encode_chunks(
                    b"SADD",
                    key,
                    owned.iter().map(Vec::as_slice),
                    budget,
                    output,
                );
            }
            Collection::Hash(values) => {
                let mut fields: Vec<(&[u8], &[u8])> = values
                    .iter()
                    .map(|(field, value)| (field.as_slice(), value.as_slice()))
                    .collect();
                fields.sort_unstable_by(|a, b| a.0.cmp(b.0));
                let mut arguments: Vec<&[u8]> = vec![b"HSET", key];
                let mut bytes = key.len() + 4;
                for (field, value) in fields {
                    if arguments.len() > 2 && bytes + field.len() + value.len() > budget {
                        encode_request(&arguments, output);
                        arguments = vec![b"HSET", key];
                        bytes = key.len() + 4;
                    }
                    arguments.push(field);
                    arguments.push(value);
                    bytes += field.len() + value.len();
                }
                if arguments.len() > 2 {
                    encode_request(&arguments, output);
                }
            }
            Collection::HashPack(values) => {
                let mut fields: Vec<(&[u8], &[u8])> = values
                    .iter()
                    .map(|(field, value)| (field.as_slice(), value.as_slice()))
                    .collect();
                fields.sort_unstable_by(|a, b| a.0.cmp(b.0));
                let mut arguments: Vec<&[u8]> = vec![b"HSET", key];
                let mut bytes = key.len() + 4;
                for (field, value) in fields {
                    if arguments.len() > 2 && bytes + field.len() + value.len() > budget {
                        encode_request(&arguments, output);
                        arguments = vec![b"HSET", key];
                        bytes = key.len() + 4;
                    }
                    arguments.push(field);
                    arguments.push(value);
                    bytes += field.len() + value.len();
                }
                if arguments.len() > 2 {
                    encode_request(&arguments, output);
                }
            }
            Collection::ZSet(values) => {
                let mut members: Vec<(&[u8], f64)> = values
                    .iter()
                    .map(|(member, score)| (member.as_slice(), *score))
                    .collect();
                members.sort_unstable_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(b.0)));
                let scores: Vec<String> =
                    members.iter().map(|(_, score)| score.to_string()).collect();
                let mut arguments: Vec<&[u8]> = vec![b"ZADD", key];
                let mut bytes = key.len() + 4;
                for ((member, _), score) in members.iter().zip(&scores) {
                    if arguments.len() > 2 && bytes + member.len() + score.len() > budget {
                        encode_request(&arguments, output);
                        arguments = vec![b"ZADD", key];
                        bytes = key.len() + 4;
                    }
                    arguments.push(score.as_bytes());
                    arguments.push(member);
                    bytes += member.len() + score.len();
                }
                if arguments.len() > 2 {
                    encode_request(&arguments, output);
                }
            }
            Collection::ZSetPack(values) => {
                let mut members: Vec<(&[u8], f64)> = values
                    .iter()
                    .map(|(member, score)| (member.as_slice(), *score))
                    .collect();
                members.sort_unstable_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(b.0)));
                let scores: Vec<String> =
                    members.iter().map(|(_, score)| score.to_string()).collect();
                let mut arguments: Vec<&[u8]> = vec![b"ZADD", key];
                let mut bytes = key.len() + 4;
                for ((member, _), score) in members.iter().zip(&scores) {
                    if arguments.len() > 2 && bytes + member.len() + score.len() > budget {
                        encode_request(&arguments, output);
                        arguments = vec![b"ZADD", key];
                        bytes = key.len() + 4;
                    }
                    arguments.push(score.as_bytes());
                    arguments.push(member);
                    bytes += member.len() + score.len();
                }
                if arguments.len() > 2 {
                    encode_request(&arguments, output);
                }
            }
        }
        for (field, deadline) in &entry.field_ttl {
            let deadline = deadline.to_string();
            encode_request(
                &[
                    b"HPEXPIREAT",
                    key,
                    deadline.as_bytes(),
                    b"FIELDS",
                    b"1",
                    field,
                ],
                output,
            );
        }
    } else if let Some(stream) = &entry.stream {
        // A PEL can outlive its stream entry after XDEL or trimming. Recreate
        // those ids as short-lived placeholders in ascending order, claim every
        // pending id, then delete only the placeholders. This uses standard RESP
        // commands and leaves the PEL metadata attached to the surviving key.
        let mut tombstones: Vec<StreamId> = stream
            .groups
            .values()
            .flat_map(|group| group.pending.keys().copied())
            .filter(|id| !stream.entries.contains_key(id))
            .collect();
        tombstones.sort_unstable();
        tombstones.dedup();
        let mut next_tombstone = 0usize;
        let mut last_added = StreamId::default();
        for (id, record) in &stream.entries {
            while let Some(tombstone) = tombstones.get(next_tombstone)
                && *tombstone < *id
            {
                let text = id_text(*tombstone);
                encode_request(&[b"XADD", key, &text, b"", b""], output);
                last_added = last_added.max(*tombstone);
                next_tombstone += 1;
            }
            let text = id_text(*id);
            let mut arguments: Vec<&[u8]> = vec![b"XADD", key, &text];
            for (field, value) in &record.fields {
                arguments.push(field);
                arguments.push(value);
            }
            encode_request(&arguments, output);
            last_added = *id;
        }
        for tombstone in &tombstones[next_tombstone..] {
            let text = id_text(*tombstone);
            encode_request(&[b"XADD", key, &text, b"", b""], output);
            last_added = last_added.max(*tombstone);
        }
        let max_group_id = stream
            .groups
            .values()
            .map(|group| group.last_delivered)
            .max()
            .unwrap_or_default();
        let sentinel = stream.last_generated.max(max_group_id).max(last_added);
        // A nonzero last-generated id with no visible entry needs a sentinel to
        // make XSETID possible. An entirely empty stream that only has groups is
        // created by the first XGROUP CREATE ... MKSTREAM instead, avoiding an
        // invalid XADD 0-0.
        let needs_sentinel = stream.last_generated > last_added;
        if needs_sentinel {
            let id = id_text(sentinel);
            encode_request(&[b"XADD", key, &id, b"_", b"_"], output);
            encode_request(&[b"XDEL", key, &id], output);
        }
        for (index, (name, group)) in stream.groups.iter().enumerate() {
            let id = id_text(group.last_delivered);
            let mkstream =
                index == 0 && stream.entries.is_empty() && tombstones.is_empty() && !needs_sentinel;
            let entries_read = group.entries_read.map(|value| value.to_string());
            let mut arguments: Vec<&[u8]> = vec![b"XGROUP", b"CREATE", key, name, &id];
            if mkstream {
                arguments.push(b"MKSTREAM");
            }
            if let Some(entries_read) = entries_read.as_deref() {
                arguments.push(b"ENTRIESREAD");
                arguments.push(entries_read.as_bytes());
            }
            encode_request(&arguments, output);
            // Consumers and their pending entries are delivery state, not just
            // stream data: recreate the consumer object, then claim each pending
            // id back to its owner with the recorded delivery time and count.
            // XCLAIM FORCE creates the PEL entry; XGROUP CREATECONSUMER keeps a
            // consumer that currently has no pending entries. Placeholder entries
            // make deleted or trimmed pending ids claimable; they are removed
            // after every group has restored its PEL.
            let mut consumers: Vec<&Vec<u8>> = group.consumers.keys().collect();
            consumers.sort();
            for consumer in &consumers {
                encode_request(
                    &[b"XGROUP", b"CREATECONSUMER", key, name, consumer.as_slice()],
                    output,
                );
            }
            for (id, pending) in &group.pending {
                let id = id_text(*id);
                let delivered_at = pending.delivered_at.max(0).to_string();
                let deliveries = pending.deliveries.to_string();
                encode_request(
                    &[
                        b"XCLAIM",
                        key,
                        name,
                        pending.consumer.as_slice(),
                        b"0",
                        &id,
                        b"TIME",
                        delivered_at.as_bytes(),
                        b"RETRYCOUNT",
                        deliveries.as_bytes(),
                        b"JUSTID",
                        b"FORCE",
                    ],
                    output,
                );
            }
            // XCLAIM/XGROUP update activity to replay time; restore the recorded
            // absolute value afterwards. The record is inert ECHO for other
            // Redis-compatible readers and is intercepted only during replay.
            for consumer in &consumers {
                if let Some(details) = group.consumers.get(*consumer) {
                    output.extend_from_slice(&consumer_seen_record(
                        key,
                        name,
                        consumer.as_slice(),
                        details.seen_at,
                    ));
                    output.extend_from_slice(&consumer_active_record(
                        key,
                        name,
                        consumer.as_slice(),
                        details.active_at,
                    ));
                }
            }
        }
        for tombstone in &tombstones {
            let id = id_text(*tombstone);
            encode_request(&[b"XDEL", key, &id], output);
        }
        if needs_sentinel || !stream.entries.is_empty() || !stream.groups.is_empty() {
            let last = id_text(stream.last_generated);
            let entries_added = stream.entries_added.to_string();
            let max_deleted = id_text(stream.max_deleted);
            encode_request(
                &[
                    b"XSETID",
                    key,
                    &last,
                    b"ENTRIESADDED",
                    entries_added.as_bytes(),
                    b"MAXDELETEDID",
                    &max_deleted,
                ],
                output,
            );
        }
    } else {
        encode_request(&[b"SET", key, entry.value.as_slice()], output);
    }
    if let Some(deadline) = entry.expires {
        let deadline = deadline.to_string();
        encode_request(&[b"PEXPIREAT", key, deadline.as_bytes()], output);
    }
}

fn encode_chunks<'a>(
    command: &'static [u8],
    key: &[u8],
    values: impl Iterator<Item = &'a [u8]>,
    budget: usize,
    output: &mut Vec<u8>,
) {
    let mut arguments: Vec<&[u8]> = vec![command, key];
    let mut bytes = command.len() + key.len();
    for value in values {
        if arguments.len() > 2 && bytes + value.len() > budget {
            encode_request(&arguments, output);
            arguments = vec![command, key];
            bytes = command.len() + key.len();
        }
        arguments.push(value);
        bytes += value.len();
    }
    if arguments.len() > 2 {
        encode_request(&arguments, output);
    }
}

fn id_text(id: super::data::StreamId) -> Vec<u8> {
    format!("{}-{}", id.ms, id.seq).into_bytes()
}

fn notification_events(
    data: &Data,
    arguments: &[&[u8]],
    keys: &[Vec<u8>],
    now: i64,
    flags: NotifyFlags,
    reply: &[u8],
) -> Vec<(Vec<u8>, Vec<u8>)> {
    let Some(command) = arguments.first() else {
        return Vec::new();
    };
    // DELREF can change only pending references. Redis publishes xdel only
    // when at least one per-ID result reports a removed message.
    if command.eq_ignore_ascii_case(b"XDELEX") && !reply.windows(4).any(|w| w == b":1\r\n") {
        return Vec::new();
    }
    if command.eq_ignore_ascii_case(b"MSETEX") {
        return msetex_notification_events(data, arguments, keys, flags, reply);
    }
    if command.eq_ignore_ascii_case(b"HDEL") || command.eq_ignore_ascii_case(b"HGETDEL") {
        return hash_delete_events(command, data, keys, flags, reply);
    }
    let hsetex = command.eq_ignore_ascii_case(b"HSETEX");
    if hsetex && reply != b":1\r\n" {
        return Vec::new();
    }
    if let Some((from_left, to_left)) = list_move_sides(command, arguments) {
        if !reply.starts_with(b"$") || reply == b"$-1\r\n" {
            return Vec::new();
        }
        let source = arguments[1];
        return list_move_events(
            flags,
            source,
            arguments[2],
            from_left,
            to_left,
            !data.entries.contains_key(source),
        );
    }
    let mut events = Vec::new();
    for key in keys {
        // Admission/lazy expiry can change unrelated keys even when HSETEX
        // succeeds. Only its supplied target can receive its write event.
        if hsetex && arguments.get(1).copied() != Some(key.as_slice()) {
            continue;
        }
        if data.was_evicted(key) {
            continue;
        }
        let Some((event, category)) = event_for(data, command, arguments, key, now) else {
            continue;
        };
        if !flags.category(category) {
            continue;
        }
        events.extend(build_event(flags, event.as_bytes(), key));
    }
    events
}

/// Final-state journal keys are sorted/deduplicated, but MSETEX notifications
/// follow every supplied pair (including duplicates), with set then expire.
fn msetex_notification_events(
    data: &Data,
    arguments: &[&[u8]],
    keys: &[Vec<u8>],
    flags: NotifyFlags,
    reply: &[u8],
) -> Vec<(Vec<u8>, Vec<u8>)> {
    // Reaping may change keys even when NX/XX rejects the write or admission
    // fails. Those removals belong only to the separate lifecycle events.
    if reply != b":1\r\n" {
        return Vec::new();
    }
    let Some(pair_end) = arguments
        .get(1)
        .and_then(|raw| super::options::parse_integer(raw))
        .and_then(|count| usize::try_from(count).ok())
        .and_then(|count| count.checked_mul(2)?.checked_add(2))
        .filter(|end| *end <= arguments.len())
    else {
        return Vec::new();
    };
    let Ok(options) = super::options::SetOptions::parse(&arguments[pair_end..], false) else {
        return Vec::new();
    };
    let mut events = Vec::new();
    for pair in arguments[2..pair_end].as_chunks::<2>().0 {
        let key = pair[0];
        // changes_since supplies sorted keys when the log has not overflowed;
        // full/overflow snapshots never enter notification_events.
        if keys
            .binary_search_by(|changed| changed.as_slice().cmp(key))
            .is_err()
            || data.was_evicted(key)
        {
            continue;
        }
        if flags.string {
            events.extend(build_event(flags, b"set", key));
        }
        // KEEPTTL retains the existing deadline but does not assign a new one.
        if flags.generic && options.expiry.is_some() {
            events.extend(build_event(flags, b"expire", key));
        }
    }
    events
}

fn list_move_sides(command: &[u8], arguments: &[&[u8]]) -> Option<(bool, bool)> {
    let side = |raw: &[u8]| {
        if raw.eq_ignore_ascii_case(b"LEFT") {
            Some(true)
        } else if raw.eq_ignore_ascii_case(b"RIGHT") {
            Some(false)
        } else {
            None
        }
    };
    if command.eq_ignore_ascii_case(b"LMOVE") || command.eq_ignore_ascii_case(b"BLMOVE") {
        Some((side(arguments.get(3)?)?, side(arguments.get(4)?)?))
    } else if command.eq_ignore_ascii_case(b"RPOPLPUSH")
        || command.eq_ignore_ascii_case(b"BRPOPLPUSH")
    {
        Some((false, true))
    } else {
        None
    }
}

fn list_move_events(
    flags: NotifyFlags,
    source: &[u8],
    destination: &[u8],
    from_left: bool,
    to_left: bool,
    source_emptied: bool,
) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut events = Vec::new();
    if flags.list {
        let push = if to_left {
            b"lpush".as_slice()
        } else {
            b"rpush"
        };
        let pop = if from_left {
            b"lpop".as_slice()
        } else {
            b"rpop"
        };
        events.extend(build_event(flags, push, destination));
        events.extend(build_event(flags, pop, source));
    }
    if flags.generic && source_emptied {
        events.extend(build_event(flags, b"del", source));
    }
    events
}

/// `HDEL`/`HGETDEL` publish `hdel` for a real removal and a generic `del` when
/// that removal emptied and deleted the hash. A command that merely observed
/// lazy field expiry deleted nothing and must not look like a successful delete.
fn hash_delete_events(
    command: &[u8],
    data: &Data,
    keys: &[Vec<u8>],
    flags: NotifyFlags,
    reply: &[u8],
) -> Vec<(Vec<u8>, Vec<u8>)> {
    let deleted = if command.eq_ignore_ascii_case(b"HDEL") {
        reply != b":0\r\n"
    } else {
        hash_getdel_has_value(reply)
    };
    if !deleted {
        return Vec::new();
    }
    let mut events = Vec::new();
    for key in keys {
        if data.was_evicted(key) {
            continue;
        }
        if flags.hash {
            events.extend(build_event(flags, b"hdel", key));
        }
        if flags.generic && !data.entries.contains_key(key) {
            events.extend(build_event(flags, b"del", key));
        }
    }
    events
}

/// True when the HGETDEL array reply contains at least one non-null bulk value.
fn hash_getdel_has_value(reply: &[u8]) -> bool {
    if !reply.starts_with(b"*") {
        return false;
    }
    let Some(end) = reply.iter().position(|byte| *byte == b'\n') else {
        return false;
    };
    let mut offset = end + 1;
    while offset < reply.len() {
        if reply[offset] != b'$' {
            return false;
        }
        let Some(end) = reply[offset..].iter().position(|byte| *byte == b'\n') else {
            return false;
        };
        let header_end = offset + end;
        let Ok(length) = std::str::from_utf8(&reply[offset + 1..header_end.saturating_sub(1)])
            .unwrap_or("")
            .parse::<i64>()
        else {
            return false;
        };
        offset = header_end + 1;
        if length < 0 {
            continue;
        }
        let Ok(length) = usize::try_from(length) else {
            return false;
        };
        return offset.saturating_add(length).saturating_add(2) <= reply.len();
    }
    false
}

fn build_event(flags: NotifyFlags, event: &[u8], key: &[u8]) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut events = Vec::with_capacity(2);
    if flags.keyspace {
        let mut channel = b"__keyspace@0__:".to_vec();
        channel.extend_from_slice(key);
        events.push((channel, event.to_vec()));
    }
    if flags.keyevent {
        let mut channel = b"__keyevent@0__:".to_vec();
        channel.extend_from_slice(event);
        events.push((channel, key.to_vec()));
    }
    events
}

fn event_for(
    data: &Data,
    command: &[u8],
    arguments: &[&[u8]],
    key: &[u8],
    now: i64,
) -> Option<(&'static str, NotifyCategory)> {
    let name = std::str::from_utf8(command).ok()?.to_ascii_lowercase();
    let category = match name.as_str() {
        "del" | "delex" | "delifeq" | "unlink" => {
            return Some(("del", NotifyCategory::Generic));
        }
        "expire" | "pexpire" | "expireat" | "pexpireat" => {
            let exists = data.entries.get(key).is_some_and(|entry| entry.alive(now));
            return Some((
                if exists { "expire" } else { "del" },
                NotifyCategory::Generic,
            ));
        }
        "persist" => return Some(("persist", NotifyCategory::Generic)),
        "rename" | "renamenx" => {
            let source = arguments.get(1).copied();
            if source == Some(key) {
                return Some(("rename_from", NotifyCategory::Generic));
            }
            return Some(("rename_to", NotifyCategory::Generic));
        }
        "copy" => {
            if arguments
                .get(2)
                .is_some_and(|destination| *destination == key)
            {
                return Some(("copy_to", NotifyCategory::Generic));
            }
            return None;
        }
        "getdel" => return Some(("del", NotifyCategory::Generic)),
        "set" | "setex" | "psetex" | "setnx" | "getset" | "mset" | "msetnx" | "msetex"
        | "getex" => ("set", NotifyCategory::String),
        "incr" | "incrby" | "incrbyfloat" => ("incrby", NotifyCategory::String),
        "decr" | "decrby" => ("decrby", NotifyCategory::String),
        "append" => ("append", NotifyCategory::String),
        "setrange" => ("setrange", NotifyCategory::String),
        "setbit" => ("setbit", NotifyCategory::String),
        "geoadd" => ("zadd", NotifyCategory::Zset),
        "geosearchstore" => {
            let stored = data
                .entries
                .get(key)
                .is_some_and(|entry| entry.collection.as_ref().is_some_and(Collection::is_zset));
            return Some(if stored {
                ("geosearchstore", NotifyCategory::Zset)
            } else {
                ("del", NotifyCategory::Generic)
            });
        }
        "pfadd" => ("pfadd", NotifyCategory::String),
        "pfmerge" => ("pfadd", NotifyCategory::String),
        "lpush" => ("lpush", NotifyCategory::List),
        "rpush" => ("rpush", NotifyCategory::List),
        "lpop" => ("lpop", NotifyCategory::List),
        "rpop" => ("rpop", NotifyCategory::List),
        "linsert" => ("linsert", NotifyCategory::List),
        "lset" => ("lset", NotifyCategory::List),
        "ltrim" => ("ltrim", NotifyCategory::List),
        "lrem" => ("lrem", NotifyCategory::List),
        "blmpop" | "lmpop" => ("lmpop", NotifyCategory::List),
        "sadd" => ("sadd", NotifyCategory::Set),
        "srem" => ("srem", NotifyCategory::Set),
        "spop" => ("spop", NotifyCategory::Set),
        "smove" => ("smove", NotifyCategory::Set),
        "sinterstore" => ("sinterstore", NotifyCategory::Set),
        "sunionstore" => ("sunionstore", NotifyCategory::Set),
        "sdiffstore" => ("sdiffstore", NotifyCategory::Set),
        "hset" | "hsetnx" | "hmset" => ("hset", NotifyCategory::Hash),
        "hexpire" | "hpexpire" | "hexpireat" | "hpexpireat" => ("hexpire", NotifyCategory::Hash),
        "hpersist" => ("hpersist", NotifyCategory::Hash),
        "hdel" => ("hdel", NotifyCategory::Hash),
        "hincrby" => ("hincrby", NotifyCategory::Hash),
        "hincrbyfloat" => ("hincrbyfloat", NotifyCategory::Hash),
        "zunionstore" | "zinterstore" | "zdiffstore" => {
            if !arguments
                .get(1)
                .is_some_and(|destination| *destination == key)
            {
                return None;
            }
            if !data.entries.contains_key(key) {
                return Some(("del", NotifyCategory::Generic));
            }
            let event = match name.as_str() {
                "zunionstore" => "zunionstore",
                "zinterstore" => "zinterstore",
                _ => "zdiffstore",
            };
            return Some((event, NotifyCategory::Zset));
        }
        "zadd" => ("zadd", NotifyCategory::Zset),
        "zrem" => ("zrem", NotifyCategory::Zset),
        "zincrby" => ("zincrby", NotifyCategory::Zset),
        "sort" => {
            let stored = data
                .entries
                .get(key)
                .is_some_and(|entry| entry.collection.as_ref().is_some_and(Collection::is_list));
            return Some(if stored {
                ("sortstore", NotifyCategory::List)
            } else {
                ("del", NotifyCategory::Generic)
            });
        }
        "zpopmin" | "bzpopmin" => ("zpopmin", NotifyCategory::Zset),
        "zpopmax" | "bzpopmax" => ("zpopmax", NotifyCategory::Zset),
        "zmpop" | "bzmpop" => {
            let numkeys_index = if name == "bzmpop" { 2 } else { 1 };
            let numkeys = arguments
                .get(numkeys_index)
                .and_then(|raw| std::str::from_utf8(raw).ok())
                .and_then(|raw| raw.parse::<usize>().ok())
                .unwrap_or(0);
            let direction = arguments.get(numkeys_index.saturating_add(1).saturating_add(numkeys));
            if direction.is_some_and(|value| value.eq_ignore_ascii_case(b"MAX")) {
                return Some(("zpopmax", NotifyCategory::Zset));
            }
            return Some(("zpopmin", NotifyCategory::Zset));
        }
        "zremrangebyrank" => ("zremrangebyrank", NotifyCategory::Zset),
        "zremrangebyscore" => ("zremrangebyscore", NotifyCategory::Zset),
        "zremrangebylex" => ("zremrangebylex", NotifyCategory::Zset),
        "xadd" => ("xadd", NotifyCategory::Stream),
        "xdel" | "xdelex" => ("xdel", NotifyCategory::Stream),
        "xgroup" => ("xgroup", NotifyCategory::Stream),
        "xreadgroup" => ("xreadgroup", NotifyCategory::Stream),
        "xack" => ("xack", NotifyCategory::Stream),
        "xclaim" => ("xclaim", NotifyCategory::Stream),
        "xautoclaim" => ("xautoclaim", NotifyCategory::Stream),
        "xtrim" => ("xtrim", NotifyCategory::Stream),
        _ => return None,
    };
    Some(category)
}

#[cfg(test)]
#[path = "journal_tests.rs"]
mod tests;
