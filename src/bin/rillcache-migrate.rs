#![forbid(unsafe_code)]

//! Offline import of a standard Redis/Valkey append-only file into Rillcache's
//! private journal.
//!
//! This is deliberately an offline migration, not live replication. The input
//! is a bounded RESP command stream; only registered write commands plus
//! `SELECT 0`, `MULTI`, `EXEC` and `DISCARD` are accepted. Read-only,
//! administrative and database-wide destructive commands are rejected before
//! execution. The destination journal uses the normal exclusive ownership lock,
//! so a live server cannot share the directory.

use std::collections::HashSet;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use rillcache::engine::{Auth, FsyncPolicy, Store, migration_write_command};
use rillcache::protocol::{Limits, parse_request};

const MAGIC: &str = "RILLCACHE-AOF-IMPORT-V1";
const CHECKPOINT_INTERVAL_COMMANDS: u64 = 4096;
const CHECKPOINT_INTERVAL_BYTES: u64 = 4 * 1024 * 1024;
const READ_CHUNK: usize = 64 * 1024;
const MAX_INPUT_BYTES: u64 = 64 * 1024 * 1024 * 1024;
const DEFAULT_MAX_DATA_BYTES: usize = 64 * 1024 * 1024;
const RDB_HEADER: &[u8; 9] = b"REDIS0009";
const RDB_MAX_INPUT_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const RDB_MAX_COLLECTION_ELEMENTS: usize = 16 * 1024 * 1024;
const RDB_OPCODE_SELECTDB: u8 = 0xFE;
const RDB_OPCODE_EXPIRETIME_MS: u8 = 0xFC;
const RDB_OPCODE_EOF: u8 = 0xFF;
const RDB_TYPE_STRING: u8 = 0;
const RDB_TYPE_LIST: u8 = 1;
const RDB_TYPE_SET: u8 = 2;
const RDB_TYPE_ZSET: u8 = 3;
const RDB_TYPE_HASH: u8 = 4;

const HELP: &str = "rillcache-migrate — offline migration into Rillcache's private journal\n\nUsage:\n  rillcache-migrate import --input FILE --dir DIR [OPTIONS]\n  rillcache-migrate import-rdb --input FILE --dir DIR [OPTIONS]\n\nOptions:\n  --input FILE             Standard RESP AOF or Rillcache RDB v9 export\n  --dir DIR                Fresh destination directory for the private journal\n  --filename NAME          Journal basename (default appendonly.aof)\n  --checkpoint FILE        Resume checkpoint for import (default DIR/NAME.import.checkpoint)\n  --max-data-bytes N       Payload budget during import (default 67108864)\n  --max-frame-bytes N      Maximum input/command frame (default 2097152)\n  --max-bulk-bytes N       Maximum input/key/value bytes (default 1048576)\n  --max-arguments N        Maximum arguments per command\n\nimport accepts a bounded standard RESP AOF command stream (arrays of bulk strings,\nincluding binary values), flattens MULTI/EXEC wrappers, requires SELECT 0, applies\nTTL commands as they appear, syncs before each checkpoint and resumes a verified\nprefix. Read-only, administrative, scripting and FLUSHALL/FLUSHDB/SWAPDB/MOVE/SORT\ncommands are rejected.\n\nimport-rdb explicitly converts Rillcache's own RDB v9 DB 0 export (raw strings,\nlists, sets, hashes, sorted sets and absolute millisecond expiries only). It\nvalidates the header, types, lengths, duplicate keys, EOF, CRC64 and trailing\ndata, skips expired keys, rejects unsupported encodings/types, stages and replays\nthe journal, and publishes it to a fresh destination only after full validation.\nNo automatic startup loading, general Redis RDB compatibility or private journal\ninput is provided.";

#[derive(Debug)]
struct Options {
    rdb: bool,
    input: PathBuf,
    directory: PathBuf,
    filename: String,
    checkpoint: PathBuf,
    max_data_bytes: usize,
    limits: Limits,
}

fn parse_args() -> Result<Option<Options>, String> {
    let mut args = env::args_os().skip(1);
    let Some(action) = args.next() else {
        return Ok(None);
    };
    if action == "--help" || action == "-h" || action == "help" {
        println!("{HELP}");
        return Ok(None);
    }
    if action == "--version" || action == "version" {
        println!("rillcache-migrate {}", env!("CARGO_PKG_VERSION"));
        return Ok(None);
    }
    let action = action
        .into_string()
        .map_err(|_| "action is not UTF-8".to_owned())?;
    let rdb = match action.as_str() {
        "import" => false,
        "import-rdb" => true,
        _ => {
            return Err(format!(
                "unknown action {action:?}; use import or import-rdb"
            ));
        }
    };
    let mut input = None;
    let mut directory = None;
    let mut filename = "appendonly.aof".to_owned();
    let mut checkpoint = None;
    let mut checkpoint_requested = false;
    let mut max_data_bytes = DEFAULT_MAX_DATA_BYTES;
    let mut limits = Limits::default();
    while let Some(argument) = args.next() {
        let key = argument
            .into_string()
            .map_err(|_| "option is not UTF-8".to_owned())?;
        let value = args
            .next()
            .ok_or_else(|| format!("{key} requires a value"))?;
        match key.as_str() {
            "--input" => input = Some(PathBuf::from(value)),
            "--dir" => directory = Some(PathBuf::from(value)),
            "--filename" => {
                filename = value
                    .into_string()
                    .map_err(|_| "--filename is not UTF-8".to_owned())?;
            }
            "--checkpoint" => {
                checkpoint = Some(PathBuf::from(value));
                checkpoint_requested = true;
            }
            "--max-data-bytes" | "--max-frame-bytes" | "--max-bulk-bytes" | "--max-arguments" => {
                let raw = value
                    .into_string()
                    .map_err(|_| format!("{key} is not UTF-8"))?;
                let parsed = raw
                    .parse::<usize>()
                    .map_err(|_| format!("{key} must be a positive integer"))?;
                match key.as_str() {
                    "--max-data-bytes" => max_data_bytes = parsed,
                    "--max-frame-bytes" => limits.max_frame_bytes = parsed,
                    "--max-bulk-bytes" => limits.max_bulk_bytes = parsed,
                    "--max-arguments" => limits.max_arguments = parsed,
                    _ => unreachable!(),
                }
            }
            _ => return Err(format!("unknown option {key:?}")),
        }
    }
    let input = input.ok_or("import requires --input")?;
    let directory = directory.ok_or("import requires --dir")?;
    if input.as_os_str().is_empty() || directory.as_os_str().is_empty() {
        return Err("--input and --dir must be nonempty paths".into());
    }
    if filename.is_empty() || filename == "." || filename == ".." || filename.contains(['/', '\\'])
    {
        return Err("filename must be a single basename".into());
    }
    if max_data_bytes == 0
        || limits.max_frame_bytes < 8
        || limits.max_bulk_bytes == 0
        || limits.max_bulk_bytes > limits.max_frame_bytes
        || limits.max_arguments == 0
    {
        return Err("limits must be positive; max-frame-bytes must be at least 8 and max-bulk-bytes cannot exceed it".into());
    }
    if rdb && checkpoint_requested {
        return Err("--checkpoint is only supported for import".into());
    }
    let checkpoint = checkpoint
        .unwrap_or_else(|| journal_path(&directory, &filename).with_extension("import.checkpoint"));
    Ok(Some(Options {
        rdb,
        input,
        directory,
        filename,
        checkpoint,
        max_data_bytes,
        limits,
    }))
}

fn journal_path(directory: &Path, filename: &str) -> PathBuf {
    directory.join(filename)
}

fn sync_parent(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        File::open(parent)?.sync_all()?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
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

#[derive(Clone, Debug, Default)]
struct Checkpoint {
    input_bytes: u64,
    input_crc: u32,
    commands: u64,
    keys: u64,
    journal_bytes: u64,
}

fn read_checkpoint(path: &Path) -> io::Result<Option<Checkpoint>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if bytes.len() > 4096 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "checkpoint is too large",
        ));
    }
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "checkpoint is not UTF-8"))?;
    let mut lines = text.lines();
    if lines.next() != Some(MAGIC) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unrecognized checkpoint",
        ));
    }
    let mut checkpoint = Checkpoint::default();
    for line in lines {
        let (name, value) = line.split_once('=').ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "malformed checkpoint line")
        })?;
        match name {
            "input_bytes" => checkpoint.input_bytes = parse_u64(value)?,
            "input_crc" => {
                checkpoint.input_crc = u32::try_from(parse_u64(value)?).map_err(|_| {
                    io::Error::new(io::ErrorKind::InvalidData, "checkpoint CRC out of range")
                })?
            }
            "commands" => checkpoint.commands = parse_u64(value)?,
            "keys" => checkpoint.keys = parse_u64(value)?,
            "journal_bytes" => checkpoint.journal_bytes = parse_u64(value)?,
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "unknown checkpoint field",
                ));
            }
        }
    }
    Ok(Some(checkpoint))
}

fn parse_u64(value: &str) -> io::Result<u64> {
    value
        .parse()
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid checkpoint number"))
}

fn write_checkpoint(path: &Path, checkpoint: &Checkpoint) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing checkpoint filename"))?
        .to_string_lossy();
    let temporary = parent.join(format!(".{name}.{}.partial", std::process::id()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(&temporary)?;
    writeln!(
        file,
        "{MAGIC}\ninput_bytes={}\ninput_crc={}\ncommands={}\nkeys={}\njournal_bytes={}",
        checkpoint.input_bytes,
        checkpoint.input_crc,
        checkpoint.commands,
        checkpoint.keys,
        checkpoint.journal_bytes
    )?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temporary, path)?;
    sync_parent(path)
}

fn prefix_crc(input: &Path, bytes: u64) -> io::Result<u32> {
    let mut file = File::open(input)?;
    let mut remaining = bytes;
    let mut crc = !0u32;
    let mut buffer = vec![0u8; READ_CHUNK];
    while remaining > 0 {
        let want = usize::try_from(remaining.min(READ_CHUNK as u64)).unwrap_or(READ_CHUNK);
        let read = file.read(&mut buffer[..want])?;
        if read == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "input is shorter than the checkpoint prefix",
            ));
        }
        crc = crc32_update(crc, &buffer[..read]);
        remaining -= read as u64;
    }
    Ok(!crc)
}

fn dbsize(store: &Store) -> io::Result<u64> {
    let mut reply = Vec::new();
    store.execute(&[b"DBSIZE"], &mut reply);
    let text =
        std::str::from_utf8(&reply).map_err(|_| io::Error::other("DBSIZE reply is not text"))?;
    text.strip_prefix(':')
        .and_then(|value| value.strip_suffix("\r\n"))
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| io::Error::other("DBSIZE reply is malformed"))
}

struct Importer {
    options: Options,
    store: Store,
    checkpoint: Checkpoint,
    commands_since_sync: u64,
    bytes_since_sync: u64,
}

impl Importer {
    fn open(options: Options, mut checkpoint: Checkpoint) -> io::Result<Self> {
        fs::create_dir_all(&options.directory)?;
        let journal = journal_path(&options.directory, &options.filename);
        let journal_exists = fs::symlink_metadata(&journal).is_ok();
        if !journal_exists && checkpoint.input_bytes != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "checkpoint exists but the destination journal does not",
            ));
        }
        let checkpoint_exists = fs::symlink_metadata(&options.checkpoint).is_ok();
        if journal_exists {
            if checkpoint.input_bytes == 0
                && !checkpoint_exists
                && fs::metadata(&journal)?.len() != 0
            {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "destination journal already exists without a matching import checkpoint; remove it or choose another directory",
                ));
            }
            if checkpoint.input_bytes != 0 {
                let length = fs::metadata(&journal)?.len();
                if length < checkpoint.journal_bytes {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "destination journal is shorter than the checkpoint prefix",
                    ));
                }
                if length > checkpoint.journal_bytes {
                    let file = OpenOptions::new().write(true).open(&journal)?;
                    file.set_len(checkpoint.journal_bytes)?;
                    file.sync_all()?;
                    sync_parent(&journal)?;
                }
            }
        }
        let store = Store::with_auth_and_journal(
            options.max_data_bytes,
            Auth::default(),
            &journal,
            FsyncPolicy::EverySec,
            options.limits,
            None,
        )?;
        if !checkpoint_exists {
            checkpoint.journal_bytes = fs::metadata(&journal)?.len();
            write_checkpoint(&options.checkpoint, &checkpoint)?;
        }
        Ok(Self {
            options,
            store,
            checkpoint,
            commands_since_sync: 0,
            bytes_since_sync: 0,
        })
    }

    fn run(&mut self) -> io::Result<()> {
        let input_metadata = fs::metadata(&self.options.input)?;
        if !input_metadata.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "input must be a regular file",
            ));
        }
        if input_metadata.len() > MAX_INPUT_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "input exceeds the 64 GiB import limit",
            ));
        }
        if self.checkpoint.input_bytes > input_metadata.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "checkpoint prefix exceeds the input length",
            ));
        }
        let actual = prefix_crc(&self.options.input, self.checkpoint.input_bytes)?;
        if actual != self.checkpoint.input_crc {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "input prefix does not match the checkpoint CRC",
            ));
        }
        let mut file = BufReader::new(File::open(&self.options.input)?);
        file.seek(SeekFrom::Start(self.checkpoint.input_bytes))?;
        let mut crc = !self.checkpoint.input_crc;
        let mut buffer = Vec::with_capacity(READ_CHUNK);
        let mut chunk = [0u8; READ_CHUNK];
        loop {
            loop {
                match parse_request(&buffer, self.options.limits) {
                    Ok(Some(request)) => {
                        let consumed = request.consumed;
                        let disposition =
                            self.apply(&request.arguments, self.checkpoint.input_bytes)?;
                        crc = crc32_update(crc, &buffer[..consumed]);
                        self.checkpoint.input_bytes += consumed as u64;
                        self.bytes_since_sync += consumed as u64;
                        if disposition == Disposition::Applied {
                            self.checkpoint.commands += 1;
                            self.commands_since_sync += 1;
                        }
                        buffer.drain(..consumed);
                        self.maybe_checkpoint(crc)?;
                        continue;
                    }
                    Ok(None) => break,
                    Err(error) => {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            format!(
                                "invalid input at byte {}: {error}",
                                self.checkpoint.input_bytes + buffer.len() as u64
                            ),
                        ));
                    }
                }
            }
            let read = file.read(&mut chunk)?;
            if read == 0 {
                if buffer.is_empty() {
                    break;
                }
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    format!(
                        "truncated input frame at byte {}",
                        self.checkpoint.input_bytes
                    ),
                ));
            }
            buffer.extend_from_slice(&chunk[..read]);
            if buffer.len() > self.options.limits.max_frame_bytes {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "input frame exceeds {} bytes",
                        self.options.limits.max_frame_bytes
                    ),
                ));
            }
        }
        self.finish(crc)
    }

    fn apply(&self, args: &[&[u8]], offset: u64) -> io::Result<Disposition> {
        let Some(command) = args.first() else {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "empty command"));
        };
        if command.eq_ignore_ascii_case(b"SELECT") {
            if args.len() != 2 || args[1] != b"0" {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("only SELECT 0 is supported at byte {offset}"),
                ));
            }
            return Ok(Disposition::Ignored);
        }
        if command.eq_ignore_ascii_case(b"MULTI")
            || command.eq_ignore_ascii_case(b"EXEC")
            || command.eq_ignore_ascii_case(b"DISCARD")
        {
            return Ok(Disposition::Ignored);
        }
        if !migration_write_command(command) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "unsupported or non-migration command {:?} at byte {offset}; only data-writing commands are accepted",
                    String::from_utf8_lossy(command)
                ),
            ));
        }
        let mut reply = Vec::new();
        self.store.execute(args, &mut reply);
        if reply.starts_with(b"-") {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "replay of {:?} at byte {offset} failed: {}",
                    String::from_utf8_lossy(command),
                    String::from_utf8_lossy(&reply[..reply.len().min(160)])
                ),
            ));
        }
        Ok(Disposition::Applied)
    }

    fn maybe_checkpoint(&mut self, crc: u32) -> io::Result<()> {
        if self.commands_since_sync < CHECKPOINT_INTERVAL_COMMANDS
            && self.bytes_since_sync < CHECKPOINT_INTERVAL_BYTES
        {
            return Ok(());
        }
        self.store.journal_sync()?;
        let mut next = self.checkpoint.clone();
        next.input_crc = !crc;
        next.keys = dbsize(&self.store)?;
        next.journal_bytes = journal_size(&self.options.directory, &self.options.filename)?;
        write_checkpoint(&self.options.checkpoint, &next)?;
        self.checkpoint = next;
        self.commands_since_sync = 0;
        self.bytes_since_sync = 0;
        Ok(())
    }

    fn finish(&mut self, crc: u32) -> io::Result<()> {
        self.store.journal_flush()?;
        self.checkpoint.input_crc = !crc;
        self.checkpoint.keys = dbsize(&self.store)?;
        self.checkpoint.journal_bytes =
            journal_size(&self.options.directory, &self.options.filename)?;
        write_checkpoint(&self.options.checkpoint, &self.checkpoint)?;
        println!(
            "imported {} commands through byte {} ({} keys, crc32 {:08x})",
            self.checkpoint.commands,
            self.checkpoint.input_bytes,
            self.checkpoint.keys,
            self.checkpoint.input_crc
        );
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Disposition {
    Applied,
    Ignored,
}

fn journal_size(directory: &Path, filename: &str) -> io::Result<u64> {
    fs::metadata(journal_path(directory, filename)).map(|metadata| metadata.len())
}

fn invalid_data(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn unix_ms() -> io::Result<i64> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| io::Error::other("system clock is before the Unix epoch"))?;
    i64::try_from(elapsed.as_millis()).map_err(|_| io::Error::other("system clock is out of range"))
}

const RDB_CRC64_POLY: u64 = 0x95ac_9329_ac4b_c9b5;
const RDB_CRC64_TABLE: [u64; 256] = {
    let mut table = [0u64; 256];
    let mut index = 0usize;
    while index < 256 {
        let mut value = index as u64;
        let mut bit = 0u8;
        while bit < 8 {
            value = if value & 1 == 1 {
                (value >> 1) ^ RDB_CRC64_POLY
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

fn rdb_crc64_update(mut crc: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        crc = RDB_CRC64_TABLE[((crc ^ u64::from(*byte)) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc
}

struct RdbReader<R> {
    inner: R,
    crc: u64,
    consumed: u64,
    limit: u64,
}

fn input_read_error(error: io::Error, offset: u64) -> io::Error {
    if error.kind() == io::ErrorKind::UnexpectedEof {
        invalid_data(format!("truncated RDB input at byte {offset}"))
    } else {
        io::Error::new(
            error.kind(),
            format!("RDB read failed at byte {offset}: {error}"),
        )
    }
}

impl<R: Read> RdbReader<R> {
    fn new(inner: R, file_len: u64) -> io::Result<Self> {
        if file_len > RDB_MAX_INPUT_BYTES {
            return Err(invalid_data(format!(
                "RDB input exceeds the 4 GiB bound ({file_len} bytes)"
            )));
        }
        Ok(Self {
            inner,
            crc: 0,
            consumed: 0,
            limit: file_len,
        })
    }

    fn read_crc_exact(&mut self, buffer: &mut [u8]) -> io::Result<()> {
        let next = self
            .consumed
            .checked_add(buffer.len() as u64)
            .ok_or_else(|| invalid_data("RDB input offset overflow"))?;
        if next > self.limit {
            return Err(invalid_data(format!(
                "truncated RDB input at byte {}",
                self.consumed
            )));
        }
        let offset = self.consumed;
        self.inner
            .read_exact(buffer)
            .map_err(|error| input_read_error(error, offset))?;
        self.crc = rdb_crc64_update(self.crc, buffer);
        self.consumed = next;
        Ok(())
    }

    fn read_raw_exact(&mut self, buffer: &mut [u8]) -> io::Result<()> {
        let next = self
            .consumed
            .checked_add(buffer.len() as u64)
            .ok_or_else(|| invalid_data("RDB input offset overflow"))?;
        if next > self.limit {
            return Err(invalid_data(format!(
                "truncated RDB checksum at byte {}",
                self.consumed
            )));
        }
        let offset = self.consumed;
        self.inner
            .read_exact(buffer)
            .map_err(|error| input_read_error(error, offset))?;
        self.consumed = next;
        Ok(())
    }

    fn read_raw_optional(&mut self) -> io::Result<bool> {
        if self.consumed >= self.limit {
            return Ok(false);
        }
        let mut byte = [0u8; 1];
        loop {
            match self.inner.read(&mut byte) {
                Ok(0) => return Ok(false),
                Ok(_) => {
                    self.consumed += 1;
                    return Ok(true);
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(input_read_error(error, self.consumed)),
            }
        }
    }

    fn read_byte(&mut self) -> io::Result<u8> {
        let mut byte = [0u8; 1];
        self.read_crc_exact(&mut byte)?;
        Ok(byte[0])
    }

    fn remaining(&self) -> u64 {
        self.limit.saturating_sub(self.consumed)
    }
}

fn decode_rdb_len<R: Read>(reader: &mut RdbReader<R>, first: u8) -> io::Result<usize> {
    let offset = reader.consumed.saturating_sub(1);
    match first >> 6 {
        0 => Ok(usize::from(first & 0x3F)),
        1 => {
            let second = reader.read_byte()?;
            Ok((usize::from(first & 0x3F) << 8) | usize::from(second))
        }
        2 if first == 0x80 => {
            let mut raw = [0u8; 4];
            reader.read_crc_exact(&mut raw)?;
            usize::try_from(u32::from_be_bytes(raw))
                .map_err(|_| invalid_data(format!("RDB length is out of range at byte {offset}")))
        }
        2 => Err(invalid_data(format!(
            "unsupported RDB length encoding 0x{first:02x} at byte {offset}"
        ))),
        _ => Err(invalid_data(format!(
            "unsupported RDB string/collection encoding 0x{first:02x} at byte {offset}"
        ))),
    }
}

fn read_rdb_len<R: Read>(reader: &mut RdbReader<R>) -> io::Result<usize> {
    let first = reader.read_byte()?;
    decode_rdb_len(reader, first)
}

fn read_rdb_string<R: Read>(
    reader: &mut RdbReader<R>,
    limits: Limits,
    label: &str,
) -> io::Result<Vec<u8>> {
    let len = read_rdb_len(reader)?;
    if len > limits.max_bulk_bytes {
        return Err(invalid_data(format!(
            "RDB {label} length {len} exceeds --max-bulk-bytes {}",
            limits.max_bulk_bytes
        )));
    }
    if u64::try_from(len).unwrap_or(u64::MAX) > reader.remaining() {
        return Err(invalid_data(format!(
            "truncated RDB {label} at byte {}",
            reader.consumed
        )));
    }
    let mut bytes = vec![0u8; len];
    reader.read_crc_exact(&mut bytes)?;
    Ok(bytes)
}

fn read_rdb_score<R: Read>(reader: &mut RdbReader<R>, limits: Limits) -> io::Result<Vec<u8>> {
    let first = reader.read_byte()?;
    let offset = reader.consumed.saturating_sub(1);
    match first {
        254 => Ok(b"inf".to_vec()),
        255 => Ok(b"-inf".to_vec()),
        253 => Err(invalid_data(format!(
            "unsupported RDB NaN sorted-set score at byte {offset}"
        ))),
        _ => {
            let len = decode_rdb_len(reader, first)?;
            if len > limits.max_bulk_bytes {
                return Err(invalid_data(format!(
                    "RDB sorted-set score length {len} exceeds --max-bulk-bytes {}",
                    limits.max_bulk_bytes
                )));
            }
            if u64::try_from(len).unwrap_or(u64::MAX) > reader.remaining() {
                return Err(invalid_data(format!(
                    "truncated RDB sorted-set score at byte {offset}"
                )));
            }
            let mut bytes = vec![0u8; len];
            reader.read_crc_exact(&mut bytes)?;
            let text = std::str::from_utf8(&bytes).map_err(|_| {
                invalid_data(format!(
                    "RDB sorted-set score is not UTF-8 at byte {offset}"
                ))
            })?;
            let score = text.parse::<f64>().map_err(|_| {
                invalid_data(format!("invalid RDB sorted-set score at byte {offset}"))
            })?;
            if score.is_nan() {
                return Err(invalid_data(format!(
                    "unsupported RDB NaN sorted-set score at byte {offset}"
                )));
            }
            if score.is_infinite() {
                return Ok(if score.is_sign_positive() {
                    b"inf".to_vec()
                } else {
                    b"-inf".to_vec()
                });
            }
            Ok(bytes)
        }
    }
}

fn decimal_digits(mut value: usize) -> usize {
    let mut digits = 1;
    while value >= 10 {
        value /= 10;
        digits += 1;
    }
    digits
}

fn bulk_encoded_len(payload: usize) -> Option<usize> {
    decimal_digits(payload).checked_add(payload)?.checked_add(5)
}

fn command_frame_len(
    command: &[u8],
    key: &[u8],
    argument_count: usize,
    arguments_encoded: usize,
) -> Option<usize> {
    let count = argument_count.checked_add(2)?;
    let array_header = 1usize.checked_add(decimal_digits(count))?.checked_add(2)?;
    array_header
        .checked_add(bulk_encoded_len(command.len())?)?
        .checked_add(bulk_encoded_len(key.len())?)?
        .checked_add(arguments_encoded)
}

struct CommandChunk<'a> {
    command: &'static [u8],
    key: &'a [u8],
    limits: Limits,
    args: Vec<Vec<u8>>,
    args_encoded: usize,
}

impl<'a> CommandChunk<'a> {
    fn new(command: &'static [u8], key: &'a [u8], limits: Limits) -> Self {
        Self {
            command,
            key,
            limits,
            args: Vec::new(),
            args_encoded: 0,
        }
    }

    fn push_arg(&mut self, arg: Vec<u8>, importer: &mut RdbImporter<'_>) -> io::Result<()> {
        let encoded = bulk_encoded_len(arg.len())
            .ok_or_else(|| invalid_data("RDB element encoded length overflow"))?;
        let new_count = self
            .args
            .len()
            .checked_add(1)
            .ok_or_else(|| invalid_data("RDB collection is too large"))?;
        let new_payload = self
            .args_encoded
            .checked_add(encoded)
            .ok_or_else(|| invalid_data("RDB collection encoded size overflow"))?;
        let exceeds = new_count.saturating_add(2) > self.limits.max_arguments
            || command_frame_len(self.command, self.key, new_count, new_payload)
                .is_none_or(|len| len > self.limits.max_frame_bytes);
        if exceeds {
            if self.args.is_empty() {
                return Err(invalid_data(
                    "RDB record value exceeds --max-frame-bytes/--max-arguments",
                ));
            }
            self.flush(importer)?;
            if self.limits.max_arguments < 3 {
                return Err(invalid_data(
                    "RDB record cannot fit within --max-arguments with its key",
                ));
            }
            let single = command_frame_len(self.command, self.key, 1, encoded)
                .ok_or_else(|| invalid_data("RDB element encoded length overflow"))?;
            if single > self.limits.max_frame_bytes {
                return Err(invalid_data(format!(
                    "RDB element with its key exceeds --max-frame-bytes {}",
                    self.limits.max_frame_bytes
                )));
            }
            self.args_encoded = encoded;
        } else {
            self.args_encoded = new_payload;
        }
        self.args.push(arg);
        Ok(())
    }

    fn flush(&mut self, importer: &mut RdbImporter<'_>) -> io::Result<()> {
        if self.args.is_empty() {
            return Ok(());
        }
        let mut arguments: Vec<&[u8]> = Vec::with_capacity(self.args.len() + 2);
        arguments.push(self.command);
        arguments.push(self.key);
        for arg in &self.args {
            arguments.push(arg.as_slice());
        }
        importer.execute(&arguments)?;
        self.args.clear();
        self.args_encoded = 0;
        Ok(())
    }
}

struct RdbImporter<'a> {
    store: &'a Store,
    limits: Limits,
    now_ms: i64,
    seen_keys: HashSet<Vec<u8>>,
    commands: u64,
    keys: u64,
    skipped_expired: u64,
}

impl<'a> RdbImporter<'a> {
    fn new(store: &'a Store, limits: Limits, now_ms: i64) -> Self {
        Self {
            store,
            limits,
            now_ms,
            seen_keys: HashSet::new(),
            commands: 0,
            keys: 0,
            skipped_expired: 0,
        }
    }

    fn execute(&mut self, arguments: &[&[u8]]) -> io::Result<()> {
        let mut reply = Vec::new();
        self.store.execute(arguments, &mut reply);
        if reply.first() == Some(&b'-') {
            let command = arguments
                .first()
                .map(|value| String::from_utf8_lossy(value))
                .unwrap_or_default();
            return Err(invalid_data(format!(
                "RDB replay of {command:?} failed: {}",
                String::from_utf8_lossy(&reply[..reply.len().min(160)])
            )));
        }
        self.commands += 1;
        Ok(())
    }

    fn apply_expiry(&mut self, key: &[u8], deadline: i64) -> io::Result<()> {
        let value = deadline.to_string();
        self.execute(&[b"PEXPIREAT", key, value.as_bytes()])
    }
}

#[derive(Clone, Copy, Debug)]
struct RdbSummary {
    commands: u64,
    keys: u64,
    skipped_expired: u64,
    crc64: u64,
}

fn convert_rdb_records<R: Read>(
    reader: &mut RdbReader<R>,
    importer: &mut RdbImporter<'_>,
) -> io::Result<RdbSummary> {
    let mut header = [0u8; 9];
    reader.read_crc_exact(&mut header)?;
    if &header != RDB_HEADER {
        return if header.starts_with(b"REDIS") {
            Err(invalid_data(
                "unsupported RDB header/version; only Rillcache's REDIS0009 export is accepted",
            ))
        } else {
            Err(invalid_data("invalid RDB header; expected REDIS0009"))
        };
    }
    let limits = importer.limits;
    let mut pending_expiry: Option<i64> = None;
    loop {
        let record_offset = reader.consumed;
        let tag = reader.read_byte()?;
        match tag {
            RDB_OPCODE_EOF => {
                if pending_expiry.is_some() {
                    return Err(invalid_data(format!(
                        "RDB expiry opcode without a key at byte {record_offset}"
                    )));
                }
                break;
            }
            RDB_OPCODE_SELECTDB => {
                if pending_expiry.is_some() {
                    return Err(invalid_data(format!(
                        "RDB expiry opcode before SELECTDB at byte {record_offset}"
                    )));
                }
                let database = read_rdb_len(reader)?;
                if database != 0 {
                    return Err(invalid_data(format!(
                        "only database 0 is supported (found database {database} at byte {record_offset})"
                    )));
                }
            }
            RDB_OPCODE_EXPIRETIME_MS => {
                if pending_expiry.is_some() {
                    return Err(invalid_data(format!(
                        "consecutive RDB expiry opcodes at byte {record_offset}"
                    )));
                }
                let mut raw = [0u8; 8];
                reader.read_crc_exact(&mut raw)?;
                pending_expiry = Some(i64::from_le_bytes(raw));
            }
            RDB_TYPE_STRING | RDB_TYPE_LIST | RDB_TYPE_SET | RDB_TYPE_HASH | RDB_TYPE_ZSET => {
                let key = read_rdb_string(reader, limits, "key")?;
                if !importer.seen_keys.insert(key.clone()) {
                    return Err(invalid_data(format!(
                        "duplicate RDB key at byte {record_offset}"
                    )));
                }
                let expires = pending_expiry.take();
                let expired = expires.is_some_and(|deadline| importer.now_ms > deadline);
                if tag == RDB_TYPE_STRING {
                    let value = read_rdb_string(reader, limits, "string value")?;
                    if expired {
                        importer.skipped_expired += 1;
                        continue;
                    }
                    importer.keys += 1;
                    importer.execute(&[b"SET", &key, &value])?;
                    if let Some(deadline) = expires {
                        importer.apply_expiry(&key, deadline)?;
                    }
                    continue;
                }
                let count = read_rdb_len(reader)?;
                if count == 0 {
                    return Err(invalid_data(format!(
                        "empty RDB collection record at byte {record_offset} is not in the writer subset"
                    )));
                }
                if count > RDB_MAX_COLLECTION_ELEMENTS {
                    return Err(invalid_data(format!(
                        "RDB collection count {count} exceeds the {RDB_MAX_COLLECTION_ELEMENTS} element bound at byte {record_offset}"
                    )));
                }
                if u64::try_from(count).unwrap_or(u64::MAX) > reader.remaining() {
                    return Err(invalid_data(format!(
                        "RDB collection count {count} exceeds the remaining input at byte {record_offset}"
                    )));
                }
                if expired {
                    match tag {
                        RDB_TYPE_LIST | RDB_TYPE_SET => {
                            for _ in 0..count {
                                let _ = read_rdb_string(reader, limits, "collection element")?;
                            }
                        }
                        RDB_TYPE_HASH => {
                            for _ in 0..count {
                                let _ = read_rdb_string(reader, limits, "hash field")?;
                                let _ = read_rdb_string(reader, limits, "hash value")?;
                            }
                        }
                        RDB_TYPE_ZSET => {
                            for _ in 0..count {
                                let _ = read_rdb_string(reader, limits, "sorted-set member")?;
                                let _ = read_rdb_score(reader, limits)?;
                            }
                        }
                        _ => unreachable!(),
                    }
                    importer.skipped_expired += 1;
                    continue;
                }
                importer.keys += 1;
                let command: &'static [u8] = match tag {
                    RDB_TYPE_LIST => b"RPUSH",
                    RDB_TYPE_SET => b"SADD",
                    RDB_TYPE_HASH => b"HSET",
                    RDB_TYPE_ZSET => b"ZADD",
                    _ => unreachable!(),
                };
                let mut chunk = CommandChunk::new(command, &key, limits);
                match tag {
                    RDB_TYPE_LIST | RDB_TYPE_SET => {
                        for _ in 0..count {
                            let element = read_rdb_string(reader, limits, "collection element")?;
                            chunk.push_arg(element, importer)?;
                        }
                    }
                    RDB_TYPE_HASH => {
                        for _ in 0..count {
                            let field = read_rdb_string(reader, limits, "hash field")?;
                            let value = read_rdb_string(reader, limits, "hash value")?;
                            chunk.push_arg(field, importer)?;
                            chunk.push_arg(value, importer)?;
                        }
                    }
                    RDB_TYPE_ZSET => {
                        for _ in 0..count {
                            let member = read_rdb_string(reader, limits, "sorted-set member")?;
                            let score = read_rdb_score(reader, limits)?;
                            chunk.push_arg(score, importer)?;
                            chunk.push_arg(member, importer)?;
                        }
                    }
                    _ => unreachable!(),
                }
                chunk.flush(importer)?;
                if let Some(deadline) = expires {
                    importer.apply_expiry(&key, deadline)?;
                }
            }
            other => {
                return Err(invalid_data(format!(
                    "unsupported RDB opcode/type 0x{other:02x} at byte {record_offset}"
                )));
            }
        }
    }
    let expected = reader.crc;
    let mut checksum = [0u8; 8];
    reader.read_raw_exact(&mut checksum)?;
    if u64::from_le_bytes(checksum) != expected {
        return Err(invalid_data(format!(
            "RDB CRC64 checksum mismatch at byte {}",
            reader.consumed.saturating_sub(8)
        )));
    }
    if reader.read_raw_optional()? {
        return Err(invalid_data(format!(
            "trailing data after RDB checksum at byte {}",
            reader.consumed.saturating_sub(1)
        )));
    }
    Ok(RdbSummary {
        commands: importer.commands,
        keys: importer.keys,
        skipped_expired: importer.skipped_expired,
        crc64: expected,
    })
}

fn convert_rdb_to_journal(options: &Options, temporary: &Path) -> io::Result<RdbSummary> {
    let file = File::open(&options.input)?;
    let length = file.metadata()?.len();
    let now_ms = unix_ms()?;
    let mut reader = RdbReader::new(BufReader::new(file), length)?;
    let store = Store::with_auth_and_journal(
        options.max_data_bytes,
        Auth::default(),
        temporary,
        FsyncPolicy::EverySec,
        options.limits,
        None,
    )?;
    let summary = {
        let mut importer = RdbImporter::new(&store, options.limits, now_ms);
        let summary = convert_rdb_records(&mut reader, &mut importer)?;
        store.journal_flush()?;
        summary
    };
    drop(store);
    let verify = Store::with_auth_and_journal(
        options.max_data_bytes,
        Auth::default(),
        temporary,
        FsyncPolicy::EverySec,
        options.limits,
        None,
    )?;
    let replayed = dbsize(&verify)?;
    if replayed != summary.keys {
        return Err(io::Error::other(format!(
            "converted journal replayed {replayed} keys but the RDB imported {}",
            summary.keys
        )));
    }
    drop(verify);
    Ok(summary)
}

fn run_rdb_import(options: &Options) -> io::Result<()> {
    let metadata = fs::metadata(&options.input)?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "RDB input must be a regular file",
        ));
    }
    if metadata.len() > RDB_MAX_INPUT_BYTES {
        return Err(invalid_data(format!(
            "RDB input exceeds the 4 GiB bound ({} bytes)",
            metadata.len()
        )));
    }
    let target = journal_path(&options.directory, &options.filename);
    match fs::symlink_metadata(&target) {
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "destination journal already exists; choose a fresh destination directory",
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    fs::create_dir_all(&options.directory)?;
    let mut nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos() as u64)
        .unwrap_or(0);
    let temporary = loop {
        let candidate = options.directory.join(format!(
            ".{}.rdb-import.{}.{}.tmp",
            options.filename,
            std::process::id(),
            nonce
        ));
        match fs::symlink_metadata(&candidate) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => break candidate,
            _ => nonce = nonce.wrapping_add(1),
        }
    };
    match convert_rdb_to_journal(options, &temporary) {
        Ok(summary) => {
            if let Err(error) = fs::hard_link(&temporary, &target) {
                let _ = fs::remove_file(&temporary);
                return Err(if error.kind() == io::ErrorKind::AlreadyExists {
                    io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        "destination journal appeared during conversion; refusing to overwrite",
                    )
                } else {
                    error
                });
            }
            let _ = fs::remove_file(&temporary);
            sync_parent(&target)?;
            println!(
                "imported {} commands ({} keys, {} expired keys skipped, crc64 {:016x})",
                summary.commands, summary.keys, summary.skipped_expired, summary.crc64
            );
            Ok(())
        }
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            Err(error)
        }
    }
}

fn main() -> ExitCode {
    let options = match parse_args() {
        Ok(Some(options)) => options,
        Ok(None) => return ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("rillcache-migrate: {error}");
            return ExitCode::from(2);
        }
    };
    if options.rdb {
        return match run_rdb_import(&options) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("rillcache-migrate: {error}");
                ExitCode::FAILURE
            }
        };
    }
    let checkpoint_path = options.checkpoint.clone();
    let checkpoint = match read_checkpoint(&checkpoint_path) {
        Ok(Some(checkpoint)) => checkpoint,
        Ok(None) => Checkpoint::default(),
        Err(error) => {
            eprintln!("rillcache-migrate: cannot read checkpoint: {error}");
            return ExitCode::FAILURE;
        }
    };
    let mut importer = match Importer::open(options, checkpoint) {
        Ok(importer) => importer,
        Err(error) => {
            eprintln!("rillcache-migrate: {error}");
            return ExitCode::FAILURE;
        }
    };
    match importer.run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("rillcache-migrate: {error}");
            ExitCode::FAILURE
        }
    }
}
