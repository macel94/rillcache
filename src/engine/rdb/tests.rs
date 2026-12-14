use super::*;
use crate::engine::data::{Collection, Stream};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering as AtomicOrdering};

struct FixedClock(AtomicI64);

impl Clock for FixedClock {
    fn now_ms(&self) -> i64 {
        self.0.load(AtomicOrdering::Acquire)
    }
}

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "rillcache-rdb-unit-{label}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn string_entry(value: &[u8], expires: Option<i64>) -> Entry {
    Entry {
        value: value.to_vec(),
        collection: None,
        stream: None,
        payload_len: value.len(),
        expires,
        field_ttl: BTreeMap::new(),
        last_access: 0,
        journaled_version: 0,
        lfu_freq: 0,
        lfu_minute: crate::engine::eviction::LFU_UNSET_MINUTE,
    }
}

fn list_entry(values: &[&[u8]]) -> Entry {
    let collection = Collection::ListPack(values.iter().map(|value| value.to_vec()).collect());
    let payload = values.iter().map(|value| value.len()).sum();
    Entry {
        value: Vec::new(),
        collection: Some(collection),
        stream: None,
        payload_len: payload,
        expires: None,
        field_ttl: BTreeMap::new(),
        last_access: 0,
        journaled_version: 0,
        lfu_freq: 0,
        lfu_minute: crate::engine::eviction::LFU_UNSET_MINUTE,
    }
}

fn set_entry(values: &[&[u8]]) -> Entry {
    let collection = Collection::Set(values.iter().map(|value| value.to_vec()).collect());
    let payload = values.iter().map(|value| value.len()).sum();
    Entry {
        value: Vec::new(),
        collection: Some(collection),
        stream: None,
        payload_len: payload,
        expires: None,
        field_ttl: BTreeMap::new(),
        last_access: 0,
        journaled_version: 0,
        lfu_freq: 0,
        lfu_minute: crate::engine::eviction::LFU_UNSET_MINUTE,
    }
}

fn hash_entry(fields: &[(&[u8], &[u8])]) -> Entry {
    let collection = Collection::Hash(
        fields
            .iter()
            .map(|(field, value)| (field.to_vec(), value.to_vec()))
            .collect(),
    );
    let payload = fields
        .iter()
        .map(|(field, value)| field.len() + value.len())
        .sum();
    Entry {
        value: Vec::new(),
        collection: Some(collection),
        stream: None,
        payload_len: payload,
        expires: None,
        field_ttl: BTreeMap::new(),
        last_access: 0,
        journaled_version: 0,
        lfu_freq: 0,
        lfu_minute: crate::engine::eviction::LFU_UNSET_MINUTE,
    }
}

fn zset_entry(members: &[(&[u8], f64)]) -> Entry {
    let collection = Collection::ZSet(
        members
            .iter()
            .map(|(member, score)| (member.to_vec(), *score))
            .collect(),
    );
    let payload = members.iter().map(|(member, _)| member.len()).sum();
    Entry {
        value: Vec::new(),
        collection: Some(collection),
        stream: None,
        payload_len: payload,
        expires: None,
        field_ttl: BTreeMap::new(),
        last_access: 0,
        journaled_version: 0,
        lfu_freq: 0,
        lfu_minute: crate::engine::eviction::LFU_UNSET_MINUTE,
    }
}

#[derive(Debug, PartialEq)]
enum Decoded {
    String(Vec<u8>),
    List(Vec<Vec<u8>>),
    Set(Vec<Vec<u8>>),
    Hash(Vec<(Vec<u8>, Vec<u8>)>),
    ZSet(Vec<(Vec<u8>, f64)>),
}

#[derive(Debug, PartialEq)]
struct Record {
    key: Vec<u8>,
    expires: Option<i64>,
    value: Decoded,
}

struct Parser<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Parser<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        let end = self
            .at
            .checked_add(count)
            .ok_or_else(|| "length overflow".to_string())?;
        let value = self
            .bytes
            .get(self.at..end)
            .ok_or_else(|| "unexpected end of snapshot".to_string())?;
        self.at = end;
        Ok(value)
    }

    fn byte(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn len(&mut self) -> Result<usize, String> {
        let first = self.byte()?;
        match first >> 6 {
            0 => Ok(usize::from(first & 0x3F)),
            1 => {
                let second = self.byte()?;
                Ok((usize::from(first & 0x3F) << 8) | usize::from(second))
            }
            2 if first == 0x80 => {
                let raw: [u8; 4] = self.take(4)?.try_into().unwrap();
                Ok(u32::from_be_bytes(raw) as usize)
            }
            _ => Err(format!("unsupported length encoding {first:#04x}")),
        }
    }

    fn string(&mut self) -> Result<Vec<u8>, String> {
        let len = self.len()?;
        Ok(self.take(len)?.to_vec())
    }

    fn score(&mut self) -> Result<f64, String> {
        let tag = self.byte()?;
        match tag {
            255 => Ok(f64::NEG_INFINITY),
            254 => Ok(f64::INFINITY),
            253 => Err("NaN score".into()),
            len => {
                let text = std::str::from_utf8(self.take(usize::from(len))?)
                    .map_err(|_| "score is not UTF-8".to_string())?;
                text.parse::<f64>()
                    .map_err(|_| format!("invalid score {text:?}"))
            }
        }
    }

    fn records(mut self) -> Result<Vec<Record>, String> {
        if self.take(9)? != RDB_HEADER {
            return Err("bad header".into());
        }
        let mut records = Vec::new();
        let mut expires = None;
        loop {
            match self.byte()? {
                RDB_OPCODE_EOF => break,
                RDB_OPCODE_SELECTDB => {
                    let database = self.len()?;
                    if database != 0 {
                        return Err(format!("unexpected database {database}"));
                    }
                }
                RDB_OPCODE_EXPIRETIME_MS => {
                    let raw: [u8; 8] = self.take(8)?.try_into().unwrap();
                    expires = Some(i64::from_le_bytes(raw));
                }
                ty => {
                    let key = self.string()?;
                    let value = match ty {
                        RDB_TYPE_STRING => Decoded::String(self.string()?),
                        RDB_TYPE_LIST => {
                            let count = self.len()?;
                            let mut values = Vec::with_capacity(count.min(1024));
                            for _ in 0..count {
                                values.push(self.string()?);
                            }
                            Decoded::List(values)
                        }
                        RDB_TYPE_SET => {
                            let count = self.len()?;
                            let mut values = Vec::with_capacity(count.min(1024));
                            for _ in 0..count {
                                values.push(self.string()?);
                            }
                            Decoded::Set(values)
                        }
                        RDB_TYPE_HASH => {
                            let count = self.len()?;
                            let mut fields = Vec::with_capacity(count.min(1024));
                            for _ in 0..count {
                                let field = self.string()?;
                                let value = self.string()?;
                                fields.push((field, value));
                            }
                            Decoded::Hash(fields)
                        }
                        RDB_TYPE_ZSET => {
                            let count = self.len()?;
                            let mut members = Vec::with_capacity(count.min(1024));
                            for _ in 0..count {
                                let member = self.string()?;
                                let score = self.score()?;
                                members.push((member, score));
                            }
                            Decoded::ZSet(members)
                        }
                        other => return Err(format!("unsupported type {other}")),
                    };
                    records.push(Record {
                        key,
                        expires: expires.take(),
                        value,
                    });
                }
            }
        }
        let checksum: [u8; 8] = self.take(8)?.try_into().unwrap();
        if self.at != self.bytes.len() {
            return Err("trailing bytes".into());
        }
        let expected = crc64_update(0, &self.bytes[..self.bytes.len() - 8]);
        if u64::from_le_bytes(checksum) != expected {
            return Err("checksum mismatch".into());
        }
        Ok(records)
    }
}

fn encode(entries: &[(Vec<u8>, Entry)]) -> Vec<u8> {
    let mut writer = SnapshotWriter::new(Vec::new());
    encode_snapshot(&mut writer, entries).unwrap();
    writer.into_inner().unwrap()
}

fn parse(bytes: &[u8]) -> Result<Vec<Record>, String> {
    Parser::new(bytes).records()
}

#[test]
fn crc64_matches_the_pinned_redis_jones_vector() {
    assert_eq!(crc64_update(0, b"123456789"), 0xe9c6_d914_c4b8_d9ca);
    assert_eq!(crc64_update(0, b""), 0);
    let chained = crc64_update(crc64_update(0, b"1234"), b"56789");
    assert_eq!(chained, crc64_update(0, b"123456789"));
}

#[test]
fn round_trip_preserves_types_binary_values_order_scores_and_expiry() {
    let entries = vec![
        (
            b"binary\0\xff".to_vec(),
            string_entry(b"\0\xff\r\n", Some(4_102_444_800_123)),
        ),
        (b"empty".to_vec(), string_entry(b"", None)),
        (b"integer-looking".to_vec(), string_entry(b"00123", None)),
        (b"list".to_vec(), list_entry(&[b"first", b"", b"third"])),
        (b"set".to_vec(), set_entry(&[b"b", b"a", b"\0"])),
        (
            b"hash".to_vec(),
            hash_entry(&[(b"field", b"value"), (b"\0", b"")]),
        ),
        (
            b"zset".to_vec(),
            zset_entry(&[(b"m", 1.5), (b"a", f64::NEG_INFINITY), (b"z", 0.0)]),
        ),
    ];
    let mut sorted = entries.clone();
    sorted.sort_unstable_by(|left, right| left.0.cmp(&right.0));
    let bytes = encode(&sorted);
    let records = parse(&bytes).unwrap();
    assert_eq!(records.len(), sorted.len());
    for (record, (key, entry)) in records.iter().zip(sorted.iter()) {
        assert_eq!(&record.key, key);
        assert_eq!(record.expires, entry.expires);
        let expected = match entry.collection.as_ref() {
            None => Decoded::String(entry.value.clone()),
            Some(Collection::ListPack(values)) => Decoded::List(values.iter().cloned().collect()),
            Some(Collection::Set(values)) => Decoded::Set(values.iter().cloned().collect()),
            Some(Collection::Hash(values)) => {
                let mut fields: Vec<(Vec<u8>, Vec<u8>)> = values
                    .iter()
                    .map(|(field, value)| (field.clone(), value.clone()))
                    .collect();
                fields.sort_unstable_by(|left, right| left.0.cmp(&right.0));
                Decoded::Hash(fields)
            }
            Some(Collection::ZSet(values)) => {
                let mut members: Vec<(Vec<u8>, f64)> =
                    values.iter().map(|(m, s)| (m.clone(), *s)).collect();
                members.sort_unstable_by(|left, right| left.0.cmp(&right.0));
                Decoded::ZSet(members)
            }
            other => panic!("unexpected collection {other:?}"),
        };
        assert_eq!(record.value, expected);
    }
}

#[test]
fn length_encodings_cover_every_boundary() {
    for len in [0usize, 1, 62, 63, 64, 16_382, 16_383, 16_384] {
        let value = vec![b'v'; len];
        let entries = vec![(b"k".to_vec(), string_entry(&value, None))];
        let records = parse(&encode(&entries)).unwrap();
        assert_eq!(records[0].value, Decoded::String(value), "length {len}");
    }
    let mut output = Vec::new();
    let mut writer = SnapshotWriter::new(&mut output);
    assert!(matches!(
        write_len(&mut writer, usize::MAX),
        Err(RdbError::TooLarge)
    ));
}

#[test]
fn checksum_truncation_and_trailing_bytes_are_rejected() {
    let entries = vec![(b"k".to_vec(), string_entry(b"v", None))];
    let bytes = encode(&entries);
    let mut corrupt = bytes.clone();
    let last = corrupt.len() - 1;
    corrupt[last] ^= 0x01;
    assert_eq!(parse(&corrupt).unwrap_err(), "checksum mismatch");
    assert!(parse(&bytes[..bytes.len() - 1]).is_err());
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert_eq!(parse(&trailing).unwrap_err(), "trailing bytes");
    let mut bad_header = bytes.clone();
    bad_header[0] = b'X';
    assert_eq!(parse(&bad_header).unwrap_err(), "bad header");
}

#[test]
fn unsupported_streams_field_expiration_and_nan_scores_are_named() {
    let stream = string_entry(b"", None);
    let stream = Entry {
        stream: Some(Stream::default()),
        ..stream
    };
    let error = validate_entries(&[(b"s".to_vec(), stream)]).unwrap_err();
    assert!(matches!(error, RdbError::Unsupported(reason) if reason.contains("stream")));

    let mut hash = hash_entry(&[(b"f", b"v")]);
    hash.field_ttl.insert(b"f".to_vec(), 4_102_444_800_123);
    let error = validate_entries(&[(b"h".to_vec(), hash)]).unwrap_err();
    assert!(matches!(error, RdbError::Unsupported(reason) if reason.contains("field expiration")));

    let nan = zset_entry(&[(b"m", f64::NAN)]);
    let error = validate_entries(&[(b"z".to_vec(), nan)]).unwrap_err();
    assert!(matches!(error, RdbError::Unsupported(reason) if reason.contains("NaN")));
}

#[test]
fn empty_snapshot_is_valid_and_contains_only_the_header_and_footer() {
    let bytes = encode(&[]);
    assert!(bytes.starts_with(RDB_HEADER));
    assert_eq!(
        &bytes[RDB_HEADER.len()..RDB_HEADER.len() + 2],
        &[0xFE, 0x00]
    );
    assert_eq!(bytes[bytes.len() - 9], 0xFF);
    assert!(parse(&bytes).unwrap().is_empty());
}

fn executor_with_dir(dir: &Path) -> ShardExecutor {
    let store = ShardExecutor::new(16 * 1024 * 1024);
    store.services().set_rdb_config(dir, "dump.rdb");
    store
}

fn call(store: &ShardExecutor, args: &[&[u8]]) -> Vec<u8> {
    let mut output = Vec::new();
    store.execute(args, &mut output);
    output
}

#[test]
fn save_publishes_a_file_and_updates_lastsave() {
    let dir = temp_dir("save");
    let clock = Arc::new(FixedClock(AtomicI64::new(1_000_000)));
    let store = ShardExecutor::with_clock(16 * 1024 * 1024, clock.clone());
    store.services().set_rdb_config(&dir, "dump.rdb");
    assert_eq!(call(&store, &[b"SET", b"k", b"value"]), b"+OK\r\n");
    let before = store.rdb_status().last_save_time;
    clock.0.store(9_000_000, Ordering::Release);
    assert_eq!(call(&store, &[b"SAVE"]), b"+OK\r\n");
    let bytes = std::fs::read(dir.join("dump.rdb")).unwrap();
    let records = parse(&bytes).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].key, b"k");
    assert!(records[0].expires.is_none());
    assert_eq!(call(&store, &[b"LASTSAVE"]), b":9000\r\n");
    let status = store.rdb_status();
    assert_eq!(status.last_save_time, 9000);
    assert!(status.last_save_time > before);
    assert!(!status.bgsave_in_progress);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn save_excludes_keys_already_expired_at_capture() {
    let dir = temp_dir("expired");
    let clock = Arc::new(FixedClock(AtomicI64::new(2_000)));
    let store = ShardExecutor::with_clock(1024, clock);
    store.services().set_rdb_config(&dir, "dump.rdb");
    {
        let mut data = store.data.borrow_mut();
        data.entries
            .insert(b"gone".to_vec(), string_entry(b"old", Some(1_000)));
        data.entries
            .insert(b"live".to_vec(), string_entry(b"new", Some(3_000)));
    }
    assert_eq!(call(&store, &[b"SAVE"]), b"+OK\r\n");
    let records = parse(&std::fs::read(dir.join("dump.rdb")).unwrap()).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].key, b"live");
    assert_eq!(records[0].expires, Some(3_000));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn failed_publish_keeps_the_existing_output_and_removes_its_temporary_file() {
    let dir = temp_dir("failed");
    let store = executor_with_dir(&dir);
    std::fs::create_dir_all(dir.join("dump.rdb")).unwrap();
    std::fs::write(dir.join("dump.rdb/marker"), b"keep").unwrap();
    call(&store, &[b"SET", b"k", b"v"]);
    let reply = call(&store, &[b"SAVE"]);
    assert!(reply.starts_with(b"-ERR SAVE failed:"), "{reply:?}");
    assert_eq!(std::fs::read(dir.join("dump.rdb/marker")).unwrap(), b"keep");
    let leftovers: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp."))
        .collect();
    assert!(leftovers.is_empty(), "temporary file was not removed");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn background_state_machine_replies_when_a_save_is_already_active() {
    let dir = temp_dir("background");
    let store = executor_with_dir(&dir);
    store.rdb.in_progress.store(1, Ordering::Release);
    assert_eq!(
        call(&store, &[b"BGSAVE"]),
        b"-ERR Background save already in progress\r\n"
    );
    assert_eq!(
        call(&store, &[b"BGSAVE", b"SCHEDULE"]),
        b"+Background saving scheduled\r\n"
    );
    // The scheduled writer completes and clears only its own count.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while store.rdb.in_progress.load(Ordering::Acquire) > 1 {
        assert!(std::time::Instant::now() < deadline, "scheduled save hung");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(dir.join("dump.rdb").exists());
    store.rdb.in_progress.store(0, Ordering::Release);
    std::fs::remove_dir_all(&dir).unwrap();
}
