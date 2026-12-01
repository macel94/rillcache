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

use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use rillcache::engine::{Auth, FsyncPolicy, Store, migration_write_command};
use rillcache::protocol::{Limits, parse_request};

const MAGIC: &str = "RILLCACHE-AOF-IMPORT-V1";
const CHECKPOINT_INTERVAL_COMMANDS: u64 = 4096;
const CHECKPOINT_INTERVAL_BYTES: u64 = 4 * 1024 * 1024;
const READ_CHUNK: usize = 64 * 1024;
const MAX_INPUT_BYTES: u64 = 64 * 1024 * 1024 * 1024;
const DEFAULT_MAX_DATA_BYTES: usize = 64 * 1024 * 1024;

const HELP: &str = "rillcache-migrate — offline standard-AOF import\n\nUsage:\n  rillcache-migrate import --input FILE --dir DIR [OPTIONS]\n\nOptions:\n  --input FILE             Standard RESP AOF to import\n  --dir DIR                Destination directory for the private journal\n  --filename NAME          Journal basename (default appendonly.aof)\n  --checkpoint FILE        Resume checkpoint (default DIR/NAME.import.checkpoint)\n  --max-data-bytes N       Payload budget during import (default 67108864)\n  --max-frame-bytes N      Maximum input command frame (default 2097152)\n  --max-bulk-bytes N       Maximum input argument bytes (default 1048576)\n  --max-arguments N        Maximum arguments per command\n\nSupported input: RESP arrays of bulk strings, including binary values. The tool\nflattens MULTI/EXEC wrappers, requires SELECT 0, applies TTL commands as they\nappear, syncs the destination journal before each checkpoint and verifies the\njournal by replaying it and comparing DBSIZE. Re-running with the same inputs\nresumes from the last verified prefix; an extended input continues from that\nprefix. Read-only, administrative, scripting and FLUSHALL/FLUSHDB/SWAPDB/MOVE/SORT\ncommands are rejected. RDB files and Rillcache's private journal format are not\naccepted.";

#[derive(Debug)]
struct Options {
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
    if action != "import" {
        return Err(format!("unknown action {action:?}; use import"));
    }
    let mut input = None;
    let mut directory = None;
    let mut filename = "appendonly.aof".to_owned();
    let mut checkpoint = None;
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
            "--checkpoint" => checkpoint = Some(PathBuf::from(value)),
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
    let checkpoint = checkpoint
        .unwrap_or_else(|| journal_path(&directory, &filename).with_extension("import.checkpoint"));
    Ok(Some(Options {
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

fn main() -> ExitCode {
    let options = match parse_args() {
        Ok(Some(options)) => options,
        Ok(None) => return ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("rillcache-migrate: {error}");
            return ExitCode::from(2);
        }
    };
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
