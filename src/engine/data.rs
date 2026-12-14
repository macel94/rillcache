use super::eviction::{
    EvictionPolicy, LFU_INIT_VAL, LFU_UNSET_MINUTE, lfu_effective, lfu_log_incr, lfu_minutes,
    lfu_random,
};
use super::options::parse_integer;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;

/// Expired keys reclaimed by one bounded admission step. Commands that must not
/// stall on an unrelated mass-expiry backlog reclaim at most this many keys per
/// invocation and expire the keys they actually touch.
pub(crate) const COMMAND_REAP_LIMIT: usize = 128;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Collection {
    ListPack(VecDeque<Vec<u8>>),
    ListQuick(VecDeque<VecDeque<Vec<u8>>>),
    Set(BTreeSet<Vec<u8>>),
    SetPack(Vec<Vec<u8>>),
    SetInt(BTreeSet<i64>),
    Hash(HashMap<Vec<u8>, Vec<u8>>),
    HashPack(Vec<(Vec<u8>, Vec<u8>)>),
    ZSet(HashMap<Vec<u8>, f64>),
    ZSetPack(Vec<(Vec<u8>, f64)>),
}
fn take_list_slice<'a>(
    iter: impl Iterator<Item = &'a Vec<u8>>,
    offset: usize,
    count: usize,
) -> Vec<&'a [u8]> {
    let mut out = Vec::new();
    let mut skipped = 0usize;
    for value in iter {
        if skipped < offset {
            skipped += 1;
            continue;
        }
        if out.len() >= count {
            break;
        }
        out.push(value.as_slice());
    }
    out
}

impl Collection {
    pub fn is_list(&self) -> bool {
        matches!(self, Self::ListPack(_) | Self::ListQuick(_))
    }

    pub fn is_set(&self) -> bool {
        matches!(self, Self::Set(_) | Self::SetPack(_) | Self::SetInt(_))
    }

    pub fn is_hash(&self) -> bool {
        matches!(self, Self::Hash(_) | Self::HashPack(_))
    }

    pub fn is_zset(&self) -> bool {
        matches!(self, Self::ZSet(_) | Self::ZSetPack(_))
    }

    /// Element count without materializing or sorting the collection. A list
    /// sums its node lengths, so this is O(nodes); the other forms are O(1).
    /// Used by `HLEN` and `LLEN`; the dedicated set/zset lengths are the
    /// `set_len` and `zset_len` probes below.
    pub fn len(&self) -> usize {
        match self {
            Self::ListPack(values) => values.len(),
            Self::ListQuick(nodes) => nodes.iter().map(VecDeque::len).sum(),
            Self::Set(values) => values.len(),
            Self::SetPack(values) => values.len(),
            Self::SetInt(values) => values.len(),
            Self::Hash(values) => values.len(),
            Self::HashPack(values) => values.len(),
            Self::ZSet(values) => values.len(),
            Self::ZSetPack(values) => values.len(),
        }
    }

    pub fn list_items(&self) -> Option<Vec<&[u8]>> {
        match self {
            Self::ListPack(values) => Some(values.iter().map(Vec::as_slice).collect()),
            Self::ListQuick(nodes) => Some(nodes.iter().flatten().map(Vec::as_slice).collect()),
            _ => None,
        }
    }

    /// Borrow at most `count` elements from `offset`, in stored or reversed
    /// order, without flattening the chunks. `count == usize::MAX` means all
    /// remaining elements.
    pub fn list_slice(&self, offset: usize, count: usize, reverse: bool) -> Option<Vec<&[u8]>> {
        match self {
            Self::ListPack(values) => {
                if reverse {
                    Some(take_list_slice(values.iter().rev(), offset, count))
                } else {
                    Some(take_list_slice(values.iter(), offset, count))
                }
            }
            Self::ListQuick(nodes) => {
                if reverse {
                    Some(take_list_slice(
                        nodes.iter().rev().flat_map(|node| node.iter().rev()),
                        offset,
                        count,
                    ))
                } else {
                    Some(take_list_slice(
                        nodes.iter().flat_map(|node| node.iter()),
                        offset,
                        count,
                    ))
                }
            }
            _ => None,
        }
    }

    pub fn list_values(&self) -> Option<VecDeque<Vec<u8>>> {
        match self {
            Self::ListPack(values) => Some(values.clone()),
            Self::ListQuick(nodes) => Some(nodes.iter().flatten().cloned().collect()),
            _ => None,
        }
    }

    pub fn set_items(&self) -> Option<Vec<Vec<u8>>> {
        let mut items = match self {
            Self::Set(values) => values.iter().cloned().collect(),
            Self::SetPack(values) => values.clone(),
            Self::SetInt(values) => values
                .iter()
                .map(ToString::to_string)
                .map(String::into_bytes)
                .collect(),
            _ => return None,
        };
        items.sort_unstable();
        Some(items)
    }

    pub fn set_len(&self) -> Option<usize> {
        match self {
            Self::Set(values) => Some(values.len()),
            Self::SetPack(values) => Some(values.len()),
            Self::SetInt(values) => Some(values.len()),
            _ => None,
        }
    }

    pub fn contains_member(&self, member: &[u8]) -> bool {
        match self {
            Self::Set(values) => values.contains(member),
            Self::SetPack(values) => values.iter().any(|value| value.as_slice() == member),
            Self::SetInt(values) => {
                parse_integer(member).is_some_and(|value| values.contains(&value))
            }
            _ => false,
        }
    }

    pub fn zset_len(&self) -> Option<usize> {
        match self {
            Self::ZSet(values) => Some(values.len()),
            Self::ZSetPack(values) => Some(values.len()),
            _ => None,
        }
    }

    pub fn zset_score(&self, member: &[u8]) -> Option<f64> {
        match self {
            Self::ZSet(values) => values.get(member).copied(),
            Self::ZSetPack(values) => values
                .iter()
                .find(|(candidate, _)| candidate.as_slice() == member)
                .map(|(_, score)| *score),
            _ => None,
        }
    }

    pub fn hash_items(&self) -> Option<Vec<(&[u8], &[u8])>> {
        match self {
            Self::Hash(values) => Some(
                values
                    .iter()
                    .map(|(field, value)| (field.as_slice(), value.as_slice()))
                    .collect(),
            ),
            Self::HashPack(values) => Some(
                values
                    .iter()
                    .map(|(field, value)| (field.as_slice(), value.as_slice()))
                    .collect(),
            ),
            _ => None,
        }
    }

    /// Field/value pairs in byte order. `HashPack` is maintained sorted by
    /// construction, so this avoids re-sorting packed hashes on every read.
    pub fn hash_items_sorted(&self) -> Option<Vec<(&[u8], &[u8])>> {
        match self {
            Self::Hash(values) => {
                let mut items: Vec<(&[u8], &[u8])> = values
                    .iter()
                    .map(|(field, value)| (field.as_slice(), value.as_slice()))
                    .collect();
                items.sort_unstable_by(|a, b| a.0.cmp(b.0));
                Some(items)
            }
            Self::HashPack(values) => Some(
                values
                    .iter()
                    .map(|(field, value)| (field.as_slice(), value.as_slice()))
                    .collect(),
            ),
            _ => None,
        }
    }

    pub fn remove_hash_field(&mut self, field: &[u8]) {
        match self {
            Self::Hash(values) => {
                values.remove(field);
            }
            Self::HashPack(values) => values.retain(|(name, _)| name.as_slice() != field),
            _ => {}
        }
    }

    pub fn hash_is_empty(&self) -> bool {
        match self {
            Self::Hash(values) => values.is_empty(),
            Self::HashPack(values) => values.is_empty(),
            _ => false,
        }
    }

    pub fn hash_get(&self, field: &[u8]) -> Option<&[u8]> {
        match self {
            Self::Hash(values) => values.get(field).map(Vec::as_slice),
            Self::HashPack(values) => values
                .iter()
                .find(|(name, _)| name.as_slice() == field)
                .map(|(_, value)| value.as_slice()),
            _ => None,
        }
    }

    pub fn zset_items(&self) -> Option<Vec<(&[u8], f64)>> {
        match self {
            Self::ZSet(values) => Some(
                values
                    .iter()
                    .map(|(member, score)| (member.as_slice(), *score))
                    .collect(),
            ),
            Self::ZSetPack(values) => Some(
                values
                    .iter()
                    .map(|(member, score)| (member.as_slice(), *score))
                    .collect(),
            ),
            _ => None,
        }
    }

    pub fn payload_len(&self) -> usize {
        match self {
            Self::ListPack(values) => values.iter().map(Vec::len).sum(),
            Self::ListQuick(nodes) => nodes.iter().flatten().map(Vec::len).sum(),
            Self::Set(values) => values.iter().map(Vec::len).sum(),
            Self::SetPack(values) => values.iter().map(Vec::len).sum(),
            Self::SetInt(values) => values.iter().map(|value| value.to_string().len()).sum(),
            Self::Hash(values) => values
                .iter()
                .map(|(field, value)| field.len() + value.len())
                .sum(),
            Self::HashPack(values) => values
                .iter()
                .map(|(field, value)| field.len() + value.len())
                .sum(),
            Self::ZSet(values) => values.keys().map(Vec::len).sum(),
            Self::ZSetPack(values) => values.iter().map(|(member, _)| member.len()).sum(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct StreamId {
    pub ms: u64,
    pub seq: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StreamEntry {
    pub fields: Vec<(Vec<u8>, Vec<u8>)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pending {
    pub consumer: Vec<u8>,
    pub deliveries: u64,
    pub delivered_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Consumer {
    /// Last attempted interaction (XREADGROUP attempt, XCLAIM lookup).
    pub seen_at: i64,
    /// Last successful interaction (delivered entries or claimed IDs).
    pub active_at: i64,
    pub pending: BTreeMap<StreamId, Pending>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ConsumerGroup {
    pub last_delivered: StreamId,
    /// Entries read by the group when the count is known (created at `$` or
    /// `0`). `None` means unknown: an explicit non-zero start id, a `SETID` to
    /// such an id, or a journal-replayed group without the original counter.
    pub entries_read: Option<u64>,
    pub consumers: BTreeMap<Vec<u8>, Consumer>,
    pub pending: BTreeMap<StreamId, Pending>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Stream {
    pub entries: BTreeMap<StreamId, StreamEntry>,
    pub last_generated: StreamId,
    pub entries_added: u64,
    pub max_deleted: StreamId,
    pub groups: BTreeMap<Vec<u8>, ConsumerGroup>,
}

impl Stream {
    pub fn payload_bytes(&self) -> Option<usize> {
        self.entries.values().try_fold(0usize, |total, entry| {
            entry
                .fields
                .iter()
                .try_fold(total, |total, (field, value)| {
                    total.checked_add(field.len())?.checked_add(value.len())
                })
        })
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub value: Vec<u8>,
    pub collection: Option<Collection>,
    pub stream: Option<Stream>,
    pub payload_len: usize,
    pub expires: Option<i64>,
    pub field_ttl: BTreeMap<Vec<u8>, i64>,
    pub last_access: u64,
    /// Per-key WATCH version last encoded in the active journal; zero means unknown.
    pub(super) journaled_version: u64,
    /// Eight-bit logarithmic LFU access counter. Only maintained while an LFU
    /// eviction policy is active; `LFU_UNSET_MINUTE` means "not yet touched".
    pub lfu_freq: u8,
    /// Minute bucket of the last LFU counter refresh, or `LFU_UNSET_MINUTE`.
    pub lfu_minute: u32,
}

impl PartialEq for Entry {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
            && self.collection == other.collection
            && self.stream == other.stream
            && self.payload_len == other.payload_len
            && self.expires == other.expires
            && self.field_ttl == other.field_ttl
    }
}
impl Entry {
    pub fn is_string(&self) -> bool {
        self.collection.is_none() && self.stream.is_none()
    }

    pub fn payload_len(&self) -> usize {
        self.payload_len
    }

    pub fn alive(&self, now: i64) -> bool {
        // Redis keyIsExpired uses now > deadline; TTL may be zero for one tick.
        self.expires.is_none_or(|deadline| now <= deadline)
    }
}

/// Derived, immutable score index for one geo sorted set. Member bytes are
/// duplicated so queries never sort or copy the live collection; the cache is
/// bounded separately from the user payload budget.
pub(super) struct GeoIndex {
    /// `(score, member)` sorted by `score.total_cmp` then member bytes, matching
    /// the previous per-query scan order exactly.
    pub(super) entries: Vec<(f64, Vec<u8>)>,
    /// Conservative retained-byte estimate (vector slots plus member bytes).
    pub(super) bytes: usize,
}

pub(super) struct CachedGeoIndex {
    pub(super) epoch: u64,
    pub(super) version: u64,
    pub(super) index: Arc<GeoIndex>,
}

/// Total memory the derived geo index cache may retain across all keys.
pub(super) const GEO_INDEX_CACHE_BYTES: usize = 32 * 1024 * 1024;

/// Bounded per-key mutation versions for `WATCH`. A full table, retained-key
/// byte budget, or `FLUSHDB` advances `epoch`, conservatively aborting every
/// outstanding watch rather than silently forgetting a mutation.
pub(super) const MAX_TRACKED_VERSIONS: usize = 65_536;
/// Logical key bytes retained by one persistent owner's WATCH history.
pub(super) const MAX_TRACKED_VERSION_KEY_BYTES: usize = 4 * 1024 * 1024;
const MAX_JOURNAL_EVENTS: usize = 65_536;

#[derive(Default)]
pub(crate) struct Data {
    pub entries: HashMap<Vec<u8>, Entry>,
    pub payload_bytes: usize,
    /// Lazily built geo search indexes keyed by current `(epoch, version)`.
    pub(super) geo_index: HashMap<Vec<u8>, CachedGeoIndex>,
    pub(super) geo_index_bytes: usize,
    peak_payload_bytes: usize,
    pub expirations: BTreeSet<(i64, Vec<u8>)>,
    pub(super) versions: HashMap<Vec<u8>, u64>,
    tracked_version_key_bytes: usize,
    /// Transaction scratch versions live only for one bounded request and are
    /// also used as the exact changed-key set, so they retain request keys.
    scratch_versions: bool,
    version_seq: u64,
    epoch: u64,
    flush_seq: u64,
    journal_events: VecDeque<(u64, Vec<u8>)>,
    journal_overflow: bool,
    collect_events: bool,
    /// Keys mutated since the active rewrite started. Only filled while a rewrite
    /// is running, so steady-state mutation cost is unchanged.
    rewrite_events: VecDeque<(u64, Vec<u8>)>,
    rewrite_overflow: bool,
    rewrite_active: bool,
    expired_events: VecDeque<Vec<u8>>,
    evicted_events: VecDeque<Vec<u8>>,
    expired_field_events: VecDeque<Vec<u8>>,
    deleted_events: VecDeque<Vec<u8>>,
    hash_events: VecDeque<(Vec<u8>, Vec<u8>)>,
    key_miss_events: VecDeque<Vec<u8>>,
    new_key_events: VecDeque<Vec<u8>>,
    pub(in crate::engine) expired_keys: u64,
    pub(in crate::engine) expired_subkeys: u64,
    pub(in crate::engine) evicted_keys: u64,
    pub(in crate::engine) eviction: EvictionPolicy,
    pub field_ttls: usize,
    /// Maintained keyspace fields: live keys with a key deadline, keys with at
    /// least one field deadline, and the signed sum of absolute key deadlines.
    expiring_keys: usize,
    subexpiry_keys: usize,
    ttl_deadline_sum: i128,
    eviction_seq: u64,
    access_seq: u64,
    /// Deterministic increment-decision sequence for the LFU policies. Untouched
    /// while no LFU policy is active.
    lfu_seq: u64,
}
const MAX_LIFECYCLE_EVENTS: usize = 1024;

/// Bounded pending lifecycle notifications, published after the command that
/// observed them. Field expiry is reported once per key and batch, followed by
/// a generic `del` when the empty hash disappears.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Lifecycle {
    pub expired: Vec<Vec<u8>>,
    pub evicted: Vec<Vec<u8>>,
    pub expired_fields: Vec<Vec<u8>>,
    pub deleted: Vec<Vec<u8>>,
    /// Ordered `(event, key)` pairs for compound hash commands whose event set
    /// cannot be derived from the final state alone.
    pub hash_events: Vec<(Vec<u8>, Vec<u8>)>,
    pub key_miss: Vec<Vec<u8>>,
    pub new_keys: Vec<Vec<u8>>,
}

fn push_lifecycle(queue: &mut VecDeque<Vec<u8>>, key: &[u8]) {
    if queue.len() >= MAX_LIFECYCLE_EVENTS {
        queue.pop_front();
    }
    queue.push_back(key.to_vec());
}

impl Data {
    /// Build owner-local state from owned key entries. Used only by the
    /// multi-owner transaction scratch executor, which receives cloned entries
    /// for the keys one command may touch; no entry ever moves between owners.
    pub(super) fn from_entries(entries: Vec<(Vec<u8>, Entry)>, eviction: EvictionPolicy) -> Self {
        let mut data = Self {
            eviction,
            scratch_versions: true,
            ..Self::default()
        };
        for (key, entry) in entries {
            data.field_ttls = data.field_ttls.saturating_add(entry.field_ttl.len());
            if !entry.field_ttl.is_empty() {
                data.subexpiry_keys = data.subexpiry_keys.saturating_add(1);
            }
            if let Some(at) = entry.expires {
                data.expiring_keys = data.expiring_keys.saturating_add(1);
                data.ttl_deadline_sum = data.ttl_deadline_sum.saturating_add(i128::from(at));
                data.expirations.insert((at, key.clone()));
            }
            data.payload_bytes = data
                .payload_bytes
                .saturating_add(key.len() + entry.payload_len);
            data.entries.insert(key, entry);
        }
        data
    }

    /// Clone every key that is live at `now` for a standard RDB snapshot. The
    /// caller holds the data borrow, so the result is one consistent point even
    /// while other workers/socket threads keep serving between RDB slices. Keys
    /// already past their deadline are omitted rather than reaped here.
    pub(super) fn snapshot_entries(&self, now: i64) -> Vec<(Vec<u8>, Entry)> {
        let mut keys: Vec<&Vec<u8>> = self.entries.keys().collect();
        keys.sort_unstable();
        keys.into_iter()
            .filter_map(|key| {
                let entry = self.entries.get(key)?;
                entry.alive(now).then(|| (key.clone(), entry.clone()))
            })
            .collect()
    }

    /// Clone one key for a transaction gather. The owner keeps its entry and its
    /// version; gathering is a read and must not perturb expiry or accounting.
    pub(super) fn gather_entry(&self, key: &[u8]) -> Option<Entry> {
        self.entries.get(key).cloned()
    }

    /// Install the transaction result for exactly one key, advancing the
    /// version once so same-value writes still invalidate `WATCH`.
    pub(super) fn scatter_entry(&mut self, key: &[u8], entry: Option<Entry>, now: i64) {
        match entry {
            Some(entry) => {
                let previous = self
                    .entries
                    .get(key)
                    .map_or(0, |old| key.len() + old.payload_len);
                let total = self
                    .payload_bytes
                    .saturating_sub(previous)
                    .saturating_add(key.len() + entry.payload_len);
                self.put_owned(key, entry, total, now);
            }
            None => {
                self.remove(key);
            }
        }
    }

    /// Keys mutated since construction of a scratch executor, in stable order.
    /// The scratch executor starts empty, so a tracked version marks a key the
    /// command actually wrote, including a same-value write.
    pub(super) fn touched_keys(&self) -> Vec<Vec<u8>> {
        // A scratch executor starts with no versions, so every tracked version
        // marks a write, including a delete (the key is gone from `entries` but
        // its version was still advanced) and a same-value write.
        let mut keys: Vec<Vec<u8>> = self.versions.keys().cloned().collect();
        keys.sort_unstable();
        keys
    }

    /// True while a key evicted during the current command is pending publication.
    pub(super) fn was_evicted(&self, key: &[u8]) -> bool {
        self.evicted_events
            .iter()
            .any(|evicted| evicted.as_slice() == key)
    }

    /// Drain bounded lazy-expiration and eviction keys for notification delivery.
    pub(super) fn drain_lifecycle(&mut self) -> Lifecycle {
        Lifecycle {
            expired: self.expired_events.drain(..).collect(),
            evicted: self.evicted_events.drain(..).collect(),
            expired_fields: self.expired_field_events.drain(..).collect(),
            deleted: self.deleted_events.drain(..).collect(),
            hash_events: self.hash_events.drain(..).collect(),
            key_miss: self.key_miss_events.drain(..).collect(),
            new_keys: self.new_key_events.drain(..).collect(),
        }
    }

    /// Discard pending lifecycle notifications that were queued while their
    /// classes were disabled, so enabling them cannot deliver stale events.
    pub(super) fn clear_lifecycle(&mut self) {
        self.expired_events.clear();
        self.evicted_events.clear();
        self.expired_field_events.clear();
        self.deleted_events.clear();
        self.hash_events.clear();
        self.key_miss_events.clear();
        self.new_key_events.clear();
    }

    /// Queue one read miss for the command that is executing.
    pub fn record_key_miss(&mut self, key: &[u8]) {
        push_lifecycle(&mut self.key_miss_events, key);
    }

    /// Queue a newly created key for `n` class delivery.
    pub fn record_new_key(&mut self, key: &[u8]) {
        push_lifecycle(&mut self.new_key_events, key);
    }

    /// Queue one ordered hash notification for the command that is executing.
    pub fn record_hash_event(&mut self, event: &[u8], key: &[u8]) {
        if self.hash_events.len() >= MAX_LIFECYCLE_EVENTS {
            self.hash_events.pop_front();
        }
        self.hash_events.push_back((event.to_vec(), key.to_vec()));
    }

    /// Record a mutation visible to `WATCH`/`EXEC` conflict checks and to the
    /// optional append-only journal. The event log is bounded; overflow forces a
    /// full-state journal snapshot instead of allowing a missed key.
    pub fn touch(&mut self, key: &[u8]) {
        self.peak_payload_bytes = self.peak_payload_bytes.max(self.payload_bytes);
        self.version_seq = self.version_seq.wrapping_add(1);
        if let Some(version) = self.versions.get_mut(key) {
            *version = self.version_seq;
        } else {
            let exceeds_key_bytes = !self.scratch_versions
                && (key.len() > MAX_TRACKED_VERSION_KEY_BYTES
                    || self.tracked_version_key_bytes
                        > MAX_TRACKED_VERSION_KEY_BYTES.saturating_sub(key.len()));
            if self.versions.len() >= MAX_TRACKED_VERSIONS || exceeds_key_bytes {
                self.versions.clear();
                self.tracked_version_key_bytes = 0;
                self.epoch = self.epoch.wrapping_add(1);
            }
            if self.scratch_versions || key.len() <= MAX_TRACKED_VERSION_KEY_BYTES {
                self.tracked_version_key_bytes =
                    self.tracked_version_key_bytes.saturating_add(key.len());
                self.versions.insert(key.to_vec(), self.version_seq);
            }
        }
        if self.rewrite_active {
            if self.rewrite_events.len() >= MAX_JOURNAL_EVENTS {
                self.rewrite_events.clear();
                self.rewrite_overflow = true;
            } else {
                self.rewrite_events
                    .push_back((self.version_seq, key.to_vec()));
            }
        }
        // Persistence/notifications alone consume per-key history. Keep WATCH
        // versions current without allocating disabled or unusable events;
        // consuming the full snapshot resumes incremental collection.
        if !self.collect_events || self.journal_overflow {
            return;
        }
        if self.journal_events.len() >= MAX_JOURNAL_EVENTS {
            self.journal_events.clear();
            self.journal_overflow = true;
            return;
        }
        self.journal_events
            .push_back((self.version_seq, key.to_vec()));
    }

    /// Borrow a cached index only when it still matches the key's current
    /// mutation version and the data epoch. A cleared version table forces a
    /// rebuild rather than risking a stale result.
    pub(super) fn cached_geo_index(
        &self,
        key: &[u8],
        epoch: u64,
        version: u64,
    ) -> Option<Arc<GeoIndex>> {
        let cached = self.geo_index.get(key)?;
        (cached.epoch == epoch && cached.version == version).then(|| Arc::clone(&cached.index))
    }

    pub(super) fn store_geo_index(
        &mut self,
        key: Vec<u8>,
        epoch: u64,
        version: u64,
        index: Arc<GeoIndex>,
    ) {
        let bytes = index.bytes;
        if bytes > GEO_INDEX_CACHE_BYTES {
            return;
        }
        if self.geo_index_bytes.saturating_add(bytes) > GEO_INDEX_CACHE_BYTES {
            self.geo_index.clear();
            self.geo_index_bytes = 0;
        }
        if let Some(previous) = self.geo_index.remove(&key) {
            self.geo_index_bytes = self.geo_index_bytes.saturating_sub(previous.index.bytes);
        }
        self.geo_index_bytes = self.geo_index_bytes.saturating_add(bytes);
        self.geo_index.insert(
            key,
            CachedGeoIndex {
                epoch,
                version,
                index,
            },
        );
    }

    fn drop_geo_index(&mut self, key: &[u8]) {
        if self.geo_index.is_empty() {
            return;
        }
        if let Some(previous) = self.geo_index.remove(key) {
            self.geo_index_bytes = self.geo_index_bytes.saturating_sub(previous.index.bytes);
        }
    }

    pub(super) fn set_collect_events(&mut self, collect: bool) {
        self.collect_events = collect;
        if !collect {
            self.journal_events.clear();
            self.journal_overflow = false;
        }
    }

    pub(super) fn begin_rewrite_tracking(&mut self) {
        self.rewrite_active = true;
        self.rewrite_events.clear();
        self.rewrite_overflow = false;
    }

    /// Take the keys mutated since the previous call. The log is cleared, so a
    /// write that lands while the caller re-encodes those keys is reported again
    /// next round instead of being lost.
    pub(super) fn take_rewrite_changes(&mut self) -> (Vec<Vec<u8>>, bool) {
        let overflow = self.rewrite_overflow;
        self.rewrite_overflow = false;
        let mut keys: Vec<Vec<u8>> = if overflow {
            self.entries.keys().cloned().collect()
        } else {
            let mut seen = std::collections::BTreeSet::new();
            for (_, key) in self.rewrite_events.drain(..) {
                seen.insert(key);
            }
            seen.into_iter().collect()
        };
        keys.sort_unstable();
        (keys, overflow)
    }

    pub(super) fn end_rewrite_tracking(&mut self) {
        self.rewrite_active = false;
        self.rewrite_events.clear();
        self.rewrite_overflow = false;
    }

    pub(super) fn journal_seq(&self) -> u64 {
        self.version_seq
    }

    pub(super) fn flush_seq(&self) -> u64 {
        self.flush_seq
    }

    /// Keys mutated after `seq`, plus whether the bounded log overflowed and a
    /// full-state snapshot is required. Clears events that can no longer matter.
    pub(super) fn journal_reset(&mut self) {
        self.journal_events.clear();
        self.journal_overflow = false;
    }

    pub(super) fn changes_since(&mut self, seq: u64) -> (Vec<Vec<u8>>, bool) {
        if self.journal_overflow {
            self.journal_overflow = false;
            self.journal_events.clear();
            return (self.entries.keys().cloned().collect(), true);
        }
        let mut keys = BTreeSet::new();
        for (sequence, key) in &self.journal_events {
            if *sequence > seq {
                keys.insert(key.clone());
            }
        }
        self.journal_events.retain(|(sequence, _)| *sequence > seq);
        (keys.into_iter().collect(), false)
    }

    pub fn version(&self, key: &[u8]) -> Option<u64> {
        self.versions.get(key).copied()
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Clear every key and conservatively invalidate every outstanding watch.
    pub fn flush(&mut self) {
        self.entries.clear();
        self.expirations.clear();
        self.geo_index.clear();
        self.geo_index_bytes = 0;
        self.payload_bytes = 0;
        self.versions.clear();
        self.tracked_version_key_bytes = 0;
        self.epoch = self.epoch.wrapping_add(1);
        self.flush_seq = self.flush_seq.wrapping_add(1);
        self.journal_events.clear();
        self.journal_overflow = false;
        self.expired_events.clear();
        self.evicted_events.clear();
        self.field_ttls = 0;
        self.expiring_keys = 0;
        self.subexpiry_keys = 0;
        self.ttl_deadline_sum = 0;
    }

    pub(super) fn peak_payload_bytes(&self) -> usize {
        self.peak_payload_bytes
    }

    /// Exact live/expiring/subexpiry counts and average remaining key TTL.
    /// Counters are maintained on mutation; only already-due keys still present
    /// in the expiration index are walked, and they are not reaped here.
    pub(crate) fn keyspace_stats(&self, now: i64) -> (usize, usize, usize, u64) {
        let (mut due_live, mut due_expiring, mut due_subexpiry) = (0usize, 0usize, 0usize);
        let mut due_sum = 0i128;
        for (at, key) in &self.expirations {
            if *at >= now {
                break;
            }
            let Some(entry) = self.entries.get(key) else {
                continue;
            };
            if entry.alive(now) {
                continue;
            }
            due_live = due_live.saturating_add(1);
            if entry.expires.is_some() {
                due_expiring = due_expiring.saturating_add(1);
                due_sum = due_sum.saturating_add(i128::from(*at));
            }
            if !entry.field_ttl.is_empty() {
                due_subexpiry = due_subexpiry.saturating_add(1);
            }
        }
        let live = self.entries.len().saturating_sub(due_live);
        let expiring = self.expiring_keys.saturating_sub(due_expiring);
        let subexpiry = self.subexpiry_keys.saturating_sub(due_subexpiry);
        let sum = self.ttl_deadline_sum.saturating_sub(due_sum);
        let elapsed = i128::from(now).saturating_mul(i128::try_from(expiring).unwrap_or(i128::MAX));
        let remaining = sum.saturating_sub(elapsed).max(0);
        let avg_ttl = if expiring == 0 {
            0
        } else {
            u64::try_from(remaining / i128::try_from(expiring).unwrap_or(1)).unwrap_or(u64::MAX)
        };
        (live, expiring, subexpiry, avg_ttl)
    }

    pub fn remove(&mut self, key: &[u8]) -> Option<Entry> {
        self.drop_geo_index(key);
        let (key, entry) = self.entries.remove_entry(key)?;
        self.field_ttls = self.field_ttls.saturating_sub(entry.field_ttl.len());
        if !entry.field_ttl.is_empty() {
            self.subexpiry_keys = self.subexpiry_keys.saturating_sub(1);
        }
        self.touch(&key);
        self.payload_bytes -= key.len() + entry.payload_len;
        if let Some(at) = entry.expires {
            self.expiring_keys = self.expiring_keys.saturating_sub(1);
            self.ttl_deadline_sum = self.ttl_deadline_sum.saturating_sub(i128::from(at));
            self.expirations.remove(&(at, key));
        }
        Some(entry)
    }

    pub fn expire_key(&mut self, key: &[u8], now: i64) {
        if self.field_ttls != 0 {
            self.expire_hash_fields(key, now);
        }
        if self.entries.get(key).is_some_and(|entry| !entry.alive(now)) {
            self.remove(key);
            push_lifecycle(&mut self.expired_events, key);
            self.expired_keys = self.expired_keys.saturating_add(1);
        }
    }

    fn expire_hash_fields(&mut self, key: &[u8], now: i64) {
        let Some(entry) = self.entries.get_mut(key) else {
            return;
        };
        if entry.field_ttl.is_empty() {
            return;
        }
        let expired: Vec<Vec<u8>> = entry
            .field_ttl
            .iter()
            .filter(|(_, deadline)| **deadline <= now)
            .map(|(field, _)| field.clone())
            .collect();
        if expired.is_empty() {
            return;
        }
        // Redis batches a whole lazy field-expiry pass into one `hexpired`
        // notification and appends `del` if the hash became empty.
        push_lifecycle(&mut self.expired_field_events, key);
        for field in &expired {
            entry.field_ttl.remove(field);
            if let Some(collection) = entry.collection.as_mut() {
                collection.remove_hash_field(field);
            }
        }
        self.field_ttls = self.field_ttls.saturating_sub(expired.len());
        if entry.field_ttl.is_empty() {
            self.subexpiry_keys = self.subexpiry_keys.saturating_sub(1);
        }
        self.expired_subkeys = self
            .expired_subkeys
            .saturating_add(u64::try_from(expired.len()).unwrap_or(u64::MAX));
        let remove_key = entry
            .collection
            .as_ref()
            .is_some_and(|collection| collection.is_hash() && collection.hash_is_empty());
        if remove_key {
            push_lifecycle(&mut self.deleted_events, key);
            self.remove(key);
            return;
        }
        let previous = entry.payload_len;
        let bytes = entry
            .collection
            .as_ref()
            .map(|collection| collection.payload_len());
        if let Some(bytes) = bytes {
            entry.payload_len = bytes;
            self.payload_bytes = self.payload_bytes - previous + bytes;
        }
        self.touch(key);
    }

    pub fn remove_field_ttls(&mut self, key: &[u8], fields: &[&[u8]]) {
        if let Some(entry) = self.entries.get_mut(key) {
            let had_ttls = !entry.field_ttl.is_empty();
            for field in fields {
                if entry.field_ttl.remove(*field).is_some() {
                    self.field_ttls = self.field_ttls.saturating_sub(1);
                }
            }
            if had_ttls && entry.field_ttl.is_empty() {
                self.subexpiry_keys = self.subexpiry_keys.saturating_sub(1);
            }
        }
    }

    pub fn set_field_ttl(&mut self, key: &[u8], field: &[u8], deadline: i64) {
        if let Some(entry) = self.entries.get_mut(key) {
            let was_empty = entry.field_ttl.is_empty();
            if entry.field_ttl.insert(field.to_vec(), deadline).is_none() {
                self.field_ttls = self.field_ttls.saturating_add(1);
                if was_empty {
                    self.subexpiry_keys = self.subexpiry_keys.saturating_add(1);
                }
            }
        }
    }

    pub fn persist_field(&mut self, key: &[u8], field: &[u8]) -> bool {
        let (removed, now_empty) = self.entries.get_mut(key).map_or((false, false), |entry| {
            let removed = entry.field_ttl.remove(field).is_some();
            (removed, entry.field_ttl.is_empty())
        });
        if removed {
            self.field_ttls = self.field_ttls.saturating_sub(1);
            if now_empty {
                self.subexpiry_keys = self.subexpiry_keys.saturating_sub(1);
            }
        }
        removed
    }

    pub fn reap(&mut self, now: i64, limit: usize) -> usize {
        let mut count = 0;
        while count < limit {
            let Some((at, _)) = self.expirations.first() else {
                break;
            };
            if *at >= now {
                break;
            }
            let (_, key) = self.expirations.pop_first().expect("checked expiry entry");
            self.remove(&key);
            push_lifecycle(&mut self.expired_events, &key);
            self.expired_keys = self.expired_keys.saturating_add(1);
            count += 1;
        }
        count
    }

    pub fn set_expiry(&mut self, key: &[u8], expires: Option<i64>) {
        let changed = self.entries.get(key).expect("existing entry").expires != expires;
        if changed {
            self.touch(key);
        }
        let entry = self.entries.get_mut(key).expect("existing entry");
        let previous = entry.expires;
        Self::replace_expiry(&mut self.expirations, key, entry, expires);
        self.adjust_expiry(previous, expires);
    }

    fn adjust_expiry(&mut self, previous: Option<i64>, next: Option<i64>) {
        if previous == next {
            return;
        }
        if let Some(at) = previous {
            self.expiring_keys = self.expiring_keys.saturating_sub(1);
            self.ttl_deadline_sum = self.ttl_deadline_sum.saturating_sub(i128::from(at));
        }
        if let Some(at) = next {
            self.expiring_keys = self.expiring_keys.saturating_add(1);
            self.ttl_deadline_sum = self.ttl_deadline_sum.saturating_add(i128::from(at));
        }
    }

    fn replace_expiry(
        index: &mut BTreeSet<(i64, Vec<u8>)>,
        key: &[u8],
        entry: &mut Entry,
        expires: Option<i64>,
    ) {
        if entry.expires == expires {
            return;
        }
        if let Some(at) = entry.expires {
            index.remove(&(at, key.to_vec()));
        }
        entry.expires = expires;
        if let Some(at) = expires {
            index.insert((at, key.to_vec()));
        }
    }

    /// `previous` is the live value length already looked up under this write lock.
    /// Reaping cannot remove that key: callers have expired it at the same `now`.
    pub fn reserve(
        &mut self,
        key: &[u8],
        bytes: usize,
        previous: Option<usize>,
        maximum: usize,
        now: i64,
    ) -> Option<usize> {
        debug_assert_eq!(
            self.entries.get(key).map(|entry| entry.payload_len),
            previous
        );
        let size = |data: &Self| {
            (data.payload_bytes - previous.unwrap_or(0))
                .checked_add(if previous.is_none() { key.len() } else { 0 })?
                .checked_add(bytes)
                .filter(|&size| size <= maximum)
        };
        if let Some(bytes) = size(self) {
            return Some(bytes);
        }
        // A logically expired key must not cause a false OOM for a new write.
        // Reclaim in bounded steps and stop as soon as the write fits, so an
        // unrelated mass-expiry backlog cannot stall the admission.
        while self.reap(now, COMMAND_REAP_LIMIT) > 0 {
            if let Some(bytes) = size(self) {
                return Some(bytes);
            }
        }
        if self.eviction == EvictionPolicy::NoEviction {
            return None;
        }
        let own = if previous.is_none() { key.len() } else { 0 }.checked_add(bytes)?;
        if own > maximum {
            return None;
        }
        let current = self
            .payload_bytes
            .checked_sub(previous.unwrap_or(0))?
            .checked_add(if previous.is_none() { key.len() } else { 0 })?
            .checked_add(bytes)?;
        if current.saturating_sub(self.evictable_bytes(key)) > maximum {
            return None;
        }
        loop {
            if let Some(bytes) = size(self) {
                return Some(bytes);
            }
            if !self.evict_one(Some(key), now) {
                return None;
            }
        }
    }

    fn evictable_bytes(&self, target: &[u8]) -> usize {
        self.entries
            .iter()
            .filter(|(key, entry)| {
                key.as_slice() != target && (!self.eviction.volatile() || entry.expires.is_some())
            })
            .map(|(key, entry)| key.len().saturating_add(entry.payload_len))
            .fold(0usize, usize::saturating_add)
    }

    /// Evict down to `maximum` using the active policy. A noeviction or volatile
    /// policy can stop above the budget when no eligible key remains.
    pub fn enforce_budget(&mut self, maximum: usize, now: i64) {
        while self.payload_bytes > maximum {
            if !self.evict_one(None, now) {
                break;
            }
        }
    }

    /// Choose and remove one bounded candidate. Returns false when no eligible
    /// key exists, so a volatile policy can still fail without deleting persistent
    /// data. LRU is approximate mutation recency, not read recency; LFU ranks by
    /// the lazily decayed access frequency and breaks ties by least mutation
    /// recency and then the lexicographically smallest key.
    fn evict_one(&mut self, target: Option<&[u8]>, now: i64) -> bool {
        let volatile = self.eviction.volatile();
        let random = matches!(
            self.eviction,
            EvictionPolicy::AllKeysRandom | EvictionPolicy::VolatileRandom
        );
        let selectable = |data: &Self, key: &Vec<u8>| {
            target.is_none_or(|target| key.as_slice() != target)
                && (!volatile || data.entries[key].expires.is_some())
        };
        let count = self
            .entries
            .keys()
            .filter(|key| selectable(self, key))
            .count();
        if count == 0 {
            return false;
        }
        let chosen = if random {
            self.eviction_seq = self.eviction_seq.wrapping_add(1);
            let target_index = self.eviction_seq as usize % count;
            self.entries
                .keys()
                .filter(|key| selectable(self, key))
                .nth(target_index)
                .cloned()
        } else {
            let now_minute = lfu_minutes(now);
            type Rank<'a> = (i128, i128, &'a [u8]);
            let mut best: Option<(&[u8], Rank<'_>)> = None;
            for (key, entry) in &self.entries {
                if target == Some(key.as_slice()) || (volatile && entry.expires.is_none()) {
                    continue;
                }
                let rank = match self.eviction {
                    EvictionPolicy::VolatileTtl => {
                        (i128::from(entry.expires.unwrap_or(i64::MAX)), 0, &[][..])
                    }
                    EvictionPolicy::AllKeysLfu | EvictionPolicy::VolatileLfu => (
                        i128::from(lfu_effective(entry.lfu_freq, entry.lfu_minute, now_minute)),
                        i128::from(entry.last_access),
                        key.as_slice(),
                    ),
                    _ => (i128::from(entry.last_access), 0, &[][..]),
                };
                if best.is_none_or(|(_, current)| rank < current) {
                    best = Some((key.as_slice(), rank));
                }
            }
            best.map(|(key, _)| key.to_vec())
        };
        let Some(chosen) = chosen else {
            return false;
        };
        if self.remove(&chosen).is_some() {
            push_lifecycle(&mut self.evicted_events, &chosen);
            self.evicted_keys = self.evicted_keys.saturating_add(1);
            true
        } else {
            false
        }
    }

    /// Refresh one existing live key's LFU counter with the Redis logarithmic
    /// increment probability. Never creates a key and is a no-op for a missing or
    /// logically expired entry. Called at most once per read command per key.
    pub(crate) fn lfu_reinforce(&mut self, key: &[u8], now: i64) {
        let now_minute = lfu_minutes(now);
        let Some(entry) = self.entries.get_mut(key) else {
            return;
        };
        if !entry.alive(now) {
            return;
        }
        let effective = lfu_effective(entry.lfu_freq, entry.lfu_minute, now_minute);
        let incremented = lfu_log_incr(effective, lfu_random(self.lfu_seq));
        self.lfu_seq = self.lfu_seq.wrapping_add(1);
        entry.lfu_freq = incremented;
        entry.lfu_minute = now_minute;
    }

    /// Reset one existing live key's LFU counter to the documented initial value
    /// at `now` (any value write). Missing or expired keys are ignored.
    pub(crate) fn lfu_reset(&mut self, key: &[u8], now: i64) {
        if let Some(entry) = self.entries.get_mut(key)
            && entry.alive(now)
        {
            entry.lfu_freq = LFU_INIT_VAL;
            entry.lfu_minute = lfu_minutes(now);
        }
    }

    /// Current decayed LFU counter for a live key, or `None` for a missing or
    /// logically expired key. `OBJECT FREQ` reports this value without mutating.
    pub(crate) fn lfu_frequency(&self, key: &[u8], now: i64) -> Option<u8> {
        self.entries
            .get(key)
            .filter(|entry| entry.alive(now))
            .map(|entry| lfu_effective(entry.lfu_freq, entry.lfu_minute, lfu_minutes(now)))
    }

    pub fn put(
        &mut self,
        key: &[u8],
        value: &[u8],
        expires: Option<i64>,
        payload: usize,
        _now: i64,
    ) {
        self.access_seq = self.access_seq.wrapping_add(1);
        let access = self.access_seq;
        if let Some(entry) = self.entries.get_mut(key) {
            entry.collection = None;
            entry.stream = None;
            // A string replacement owns no hash fields; drop any field deadlines
            // inherited from a hash so INFO/expiry cannot see stale subkeys.
            if !entry.field_ttl.is_empty() {
                self.subexpiry_keys = self.subexpiry_keys.saturating_sub(1);
            }
            self.field_ttls = self.field_ttls.saturating_sub(entry.field_ttl.len());
            entry.field_ttl.clear();
            entry.payload_len = value.len();
            entry.last_access = access;
            let previous_expiry = entry.expires;
            // Reuse admitted overwrites, but release disproportionate old capacity
            // on shrink (and all capacity for an empty replacement).
            if entry.value.capacity() > value.len().saturating_mul(2) {
                entry.value = value.to_vec();
            } else {
                value.clone_into(&mut entry.value);
            }
            Self::replace_expiry(&mut self.expirations, key, entry, expires);
            self.adjust_expiry(previous_expiry, expires);
        } else {
            self.entries.insert(
                key.to_vec(),
                Entry {
                    value: value.to_vec(),
                    collection: None,
                    stream: None,
                    payload_len: value.len(),
                    expires,
                    field_ttl: Default::default(),
                    last_access: access,
                    journaled_version: 0,
                    lfu_freq: 0,
                    lfu_minute: LFU_UNSET_MINUTE,
                },
            );
            self.record_new_key(key);
            if let Some(at) = expires {
                self.expiring_keys = self.expiring_keys.saturating_add(1);
                self.ttl_deadline_sum = self.ttl_deadline_sum.saturating_add(i128::from(at));
                self.expirations.insert((at, key.to_vec()));
            }
        }
        self.payload_bytes = payload;
        self.touch(key);
    }

    /// Mutate an admitted string without rebuilding its unchanged bytes.
    /// Reserve before invoking `mutate`: an allocation failure must not alter the
    /// target or its mutation metadata. Callers validate type and final length.
    pub(super) fn mutate_string(
        &mut self,
        key: &[u8],
        length: usize,
        payload: usize,
        maximum: usize,
        mutate: impl FnOnce(&mut Vec<u8>),
    ) -> Result<(), std::collections::TryReserveError> {
        let prepare = |value: &mut Vec<u8>| -> Result<(), std::collections::TryReserveError> {
            if value.capacity() < length {
                // Amortize repeated growth, without requesting spare capacity
                // beyond the remaining logical payload budget.
                let capacity = value
                    .capacity()
                    .saturating_mul(2)
                    .max(length)
                    .min(length.saturating_add(maximum.saturating_sub(payload)));
                value.try_reserve_exact(capacity - value.len())?;
            }
            Ok(())
        };
        let access = self.access_seq.wrapping_add(1);
        if let Some(entry) = self.entries.get_mut(key) {
            debug_assert!(entry.is_string());
            prepare(&mut entry.value)?;
            mutate(&mut entry.value);
            debug_assert_eq!(entry.value.len(), length);
            entry.payload_len = length;
            entry.last_access = access;
        } else {
            let mut value = Vec::new();
            prepare(&mut value)?;
            mutate(&mut value);
            debug_assert_eq!(value.len(), length);
            self.entries.insert(
                key.to_vec(),
                Entry {
                    value,
                    collection: None,
                    stream: None,
                    payload_len: length,
                    expires: None,
                    field_ttl: Default::default(),
                    last_access: access,
                    journaled_version: 0,
                    lfu_freq: 0,
                    lfu_minute: LFU_UNSET_MINUTE,
                },
            );
            self.record_new_key(key);
        }
        self.access_seq = access;
        self.payload_bytes = payload;
        self.touch(key);
        Ok(())
    }

    /// Install an already admitted owned value without copying its buffers or tree.
    /// `payload` is the final total, including replacement of any destination.
    pub fn put_owned(&mut self, key: &[u8], mut entry: Entry, payload: usize, _now: i64) {
        let existed = self.entries.contains_key(key);
        self.remove(key);
        self.access_seq = self.access_seq.wrapping_add(1);
        entry.last_access = self.access_seq;
        entry.journaled_version = 0;
        if let Some(at) = entry.expires {
            self.expiring_keys = self.expiring_keys.saturating_add(1);
            self.ttl_deadline_sum = self.ttl_deadline_sum.saturating_add(i128::from(at));
            self.expirations.insert((at, key.to_vec()));
        }
        self.field_ttls = self.field_ttls.saturating_add(entry.field_ttl.len());
        if !entry.field_ttl.is_empty() {
            self.subexpiry_keys = self.subexpiry_keys.saturating_add(1);
        }
        self.entries.insert(key.to_vec(), entry);
        if !existed {
            self.record_new_key(key);
        }
        self.payload_bytes = payload;
        self.touch(key);
    }

    pub fn put_collection(
        &mut self,
        key: &[u8],
        collection: Collection,
        expires: Option<i64>,
        payload: usize,
        _now: i64,
    ) {
        self.drop_geo_index(key);
        self.access_seq = self.access_seq.wrapping_add(1);
        let access = self.access_seq;
        let collection_bytes = collection.payload_len();
        if let Some(entry) = self.entries.get_mut(key) {
            entry.last_access = access;
            entry.value.clear();
            let hash = collection.is_hash();
            entry.collection = Some(collection);
            entry.stream = None;
            entry.payload_len = collection_bytes;
            if !hash {
                if !entry.field_ttl.is_empty() {
                    self.subexpiry_keys = self.subexpiry_keys.saturating_sub(1);
                }
                self.field_ttls = self.field_ttls.saturating_sub(entry.field_ttl.len());
                entry.field_ttl.clear();
            }
            let previous_expiry = entry.expires;
            Self::replace_expiry(&mut self.expirations, key, entry, expires);
            self.adjust_expiry(previous_expiry, expires);
        } else {
            self.entries.insert(
                key.to_vec(),
                Entry {
                    value: Vec::new(),
                    collection: Some(collection),
                    stream: None,
                    payload_len: collection_bytes,
                    expires,
                    field_ttl: Default::default(),
                    last_access: access,
                    journaled_version: 0,
                    lfu_freq: 0,
                    lfu_minute: LFU_UNSET_MINUTE,
                },
            );
            self.record_new_key(key);
            if let Some(at) = expires {
                self.expiring_keys = self.expiring_keys.saturating_add(1);
                self.ttl_deadline_sum = self.ttl_deadline_sum.saturating_add(i128::from(at));
                self.expirations.insert((at, key.to_vec()));
            }
        }
        self.payload_bytes = payload;
        self.touch(key);
    }

    pub fn put_stream(
        &mut self,
        key: &[u8],
        stream: Stream,
        expires: Option<i64>,
        payload: usize,
        _now: i64,
    ) {
        self.drop_geo_index(key);
        self.access_seq = self.access_seq.wrapping_add(1);
        let access = self.access_seq;
        let stream_bytes = stream.payload_bytes().expect("admitted stream payload");
        if let Some(entry) = self.entries.get_mut(key) {
            entry.last_access = access;
            entry.value.clear();
            entry.collection = None;
            entry.stream = Some(stream);
            entry.payload_len = stream_bytes;
            if !entry.field_ttl.is_empty() {
                self.subexpiry_keys = self.subexpiry_keys.saturating_sub(1);
            }
            self.field_ttls = self.field_ttls.saturating_sub(entry.field_ttl.len());
            entry.field_ttl.clear();
            let previous_expiry = entry.expires;
            Self::replace_expiry(&mut self.expirations, key, entry, expires);
            self.adjust_expiry(previous_expiry, expires);
        } else {
            self.entries.insert(
                key.to_vec(),
                Entry {
                    value: Vec::new(),
                    collection: None,
                    stream: Some(stream),
                    payload_len: stream_bytes,
                    expires,
                    field_ttl: Default::default(),
                    last_access: access,
                    journaled_version: 0,
                    lfu_freq: 0,
                    lfu_minute: LFU_UNSET_MINUTE,
                },
            );
            self.record_new_key(key);
            if let Some(at) = expires {
                self.expiring_keys = self.expiring_keys.saturating_add(1);
                self.ttl_deadline_sum = self.ttl_deadline_sum.saturating_add(i128::from(at));
                self.expirations.insert((at, key.to_vec()));
            }
        }
        self.payload_bytes = payload;
        self.touch(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overflowed_mutation_history_retains_only_the_full_snapshot_marker() {
        let mut data = Data::default();
        data.set_collect_events(true);
        for index in 0..=MAX_JOURNAL_EVENTS {
            data.touch(&index.to_le_bytes());
        }
        data.put(b"live", b"new", None, 7, 0);
        assert!(data.journal_overflow);
        assert!(
            data.journal_events.is_empty(),
            "per-key events are unusable while a full snapshot is pending"
        );
        let sequence = data.journal_seq();
        assert_eq!(data.changes_since(0), (vec![b"live".to_vec()], true));
        assert!(!data.journal_overflow);
        data.put(b"live", b"next", None, 8, 0);
        assert_eq!(data.version(b"live"), Some(sequence + 1));
        assert_eq!(
            data.changes_since(sequence),
            (vec![b"live".to_vec()], false)
        );
        assert_eq!(data.entries[b"live".as_slice()].value, b"next");
        assert_eq!(data.payload_bytes, 8);
    }

    #[test]
    fn version_key_byte_budget_invalidates_watches_and_omits_oversized_keys() {
        let mut data = Data::default();
        let half_budget = MAX_TRACKED_VERSION_KEY_BYTES / 2;
        let mut first = vec![b'a'; half_budget];
        let mut second = vec![b'b'; half_budget];
        first[0] = b'c';
        second[0] = b'd';

        data.touch(&first);
        let watched_epoch = data.epoch();
        data.touch(&first);
        assert_eq!(data.tracked_version_key_bytes, half_budget);
        data.touch(&second);
        assert_eq!(
            data.tracked_version_key_bytes,
            MAX_TRACKED_VERSION_KEY_BYTES
        );

        data.touch(b"next");
        assert_eq!(data.epoch(), watched_epoch + 1);
        assert_eq!(data.versions.len(), 1);
        assert_eq!(data.version(&first), None);
        assert_eq!(data.version(b"next"), Some(data.journal_seq()));
        assert_eq!(data.tracked_version_key_bytes, b"next".len());

        let oversized = vec![b'z'; MAX_TRACKED_VERSION_KEY_BYTES + 1];
        let epoch = data.epoch();
        data.touch(&oversized);
        assert_eq!(data.epoch(), epoch + 1);
        assert!(data.versions.is_empty());
        assert_eq!(data.version(&oversized), None);
        assert_eq!(data.tracked_version_key_bytes, 0);

        data.touch(b"flush");
        assert_eq!(data.tracked_version_key_bytes, b"flush".len());
        data.flush();
        assert_eq!(data.tracked_version_key_bytes, 0);
    }

    #[test]
    fn scratch_versions_retain_changed_keys_beyond_the_persistent_byte_budget() {
        let mut data = Data::from_entries(Vec::new(), EvictionPolicy::NoEviction);
        let key_bytes = MAX_TRACKED_VERSION_KEY_BYTES / 2;
        let first = vec![b'a'; key_bytes];
        let second = vec![b'b'; key_bytes];
        data.touch(&first);
        data.touch(&second);
        data.touch(b"extra");
        assert_eq!(data.epoch(), 0);
        assert_eq!(data.versions.len(), 3);
        assert_eq!(data.touched_keys().len(), 3);
        assert!(data.tracked_version_key_bytes > MAX_TRACKED_VERSION_KEY_BYTES);
    }

    #[test]
    fn existing_version_at_capacity_updates_without_invalidating_other_watches() {
        let mut data = Data::default();
        for index in 0..MAX_TRACKED_VERSIONS {
            data.touch(&index.to_le_bytes());
        }
        let epoch = data.epoch();
        let key = 0usize.to_le_bytes();
        let other = 1usize.to_le_bytes();
        let other_version = data.version(&other);
        data.touch(&key);
        assert_eq!(data.epoch(), epoch);
        assert_eq!(data.versions.len(), MAX_TRACKED_VERSIONS);
        assert_eq!(data.version(&key), Some(data.journal_seq()));
        assert_eq!(data.version(&other), other_version);
        data.touch(b"a genuinely new key");
        assert_eq!(data.epoch(), epoch + 1);
        assert_eq!(data.versions.len(), 1);
        assert_eq!(data.tracked_version_key_bytes, b"a genuinely new key".len());
    }

    #[test]
    fn mutation_history_is_opt_in_and_cleared_when_disabled() {
        let mut data = Data::default();
        data.put(b"k", b"v", None, 0, 0);
        assert!(data.journal_events.is_empty());
        assert_eq!(data.changes_since(0), (Vec::new(), false));

        data.set_collect_events(true);
        data.put(b"k", b"v2", None, 0, 0);
        assert_eq!(data.changes_since(0), (vec![b"k".to_vec()], false));

        data.set_collect_events(false);
        assert!(data.journal_events.is_empty());
        assert!(!data.journal_overflow);
        data.put(b"k", b"v3", None, 0, 0);
        assert_eq!(data.changes_since(0), (Vec::new(), false));
    }

    #[test]
    fn peak_payload_tracks_the_high_water_mark() {
        let mut data = Data::default();
        data.put(b"k", b"value", None, 6, 0);
        let peak = data.peak_payload_bytes();
        assert_eq!(peak, data.payload_bytes);
        data.remove(b"k");
        assert_eq!(data.payload_bytes, 0);
        assert_eq!(data.peak_payload_bytes(), peak);
        data.put(b"small", b"v", None, 6, 0);
        assert_eq!(data.payload_bytes, 6);
        assert_eq!(data.peak_payload_bytes(), peak);
        data.flush();
        assert_eq!(data.payload_bytes, 0);
        assert_eq!(data.peak_payload_bytes(), peak);
    }

    #[test]
    fn collection_direct_probes_match_materialized_views() {
        let list = Collection::ListPack(VecDeque::from([b"a".to_vec(), b"b".to_vec()]));
        assert_eq!(list.len(), 2);
        assert_eq!(list.list_items().expect("list").len(), 2);
        let quick = Collection::ListQuick(VecDeque::from([
            VecDeque::from([b"a".to_vec()]),
            VecDeque::from([b"b".to_vec(), b"c".to_vec()]),
        ]));
        assert_eq!(quick.len(), 3);

        let set = Collection::Set(BTreeSet::from([b"a".to_vec(), b"10".to_vec()]));
        assert_eq!(set.len(), 2);
        assert!(set.contains_member(b"a"));
        assert!(!set.contains_member(b"b"));
        let pack = Collection::SetPack(vec![b"01".to_vec(), b"x".to_vec()]);
        assert_eq!(pack.len(), 2);
        assert!(pack.contains_member(b"01"));
        assert!(!pack.contains_member(b"1"));
        let integers = Collection::SetInt(BTreeSet::from([1, 2, 30]));
        assert_eq!(integers.len(), 3);
        assert!(integers.contains_member(b"1"));
        assert!(integers.contains_member(b"30"));
        assert!(!integers.contains_member(b"03"));
        assert!(!integers.contains_member(b"x"));

        let hash = Collection::Hash(HashMap::from([(b"f".to_vec(), b"v".to_vec())]));
        assert_eq!(hash.len(), 1);
        let unordered = Collection::Hash(HashMap::from([
            (b"b".to_vec(), b"2".to_vec()),
            (b"a".to_vec(), b"1".to_vec()),
        ]));
        let sorted = unordered.hash_items_sorted().expect("hash");
        assert_eq!(sorted[0].0, b"a");
        assert_eq!(sorted[1].0, b"b");
        let hash_pack = Collection::HashPack(vec![
            (b"a".to_vec(), b"1".to_vec()),
            (b"b".to_vec(), b"2".to_vec()),
        ]);
        assert_eq!(hash_pack.len(), 2);
        let packed_sorted = hash_pack.hash_items_sorted().expect("hash pack");
        assert_eq!(packed_sorted[0].0, b"a");
        assert_eq!(packed_sorted[1].0, b"b");

        let zset = Collection::ZSet(HashMap::from([(b"a".to_vec(), 1.5)]));
        assert_eq!(zset.len(), 1);
        assert_eq!(zset.zset_score(b"a"), Some(1.5));
        assert_eq!(zset.zset_score(b"missing"), None);
        let zset_pack = Collection::ZSetPack(vec![(b"a".to_vec(), -0.0), (b"b".to_vec(), 2.0)]);
        assert_eq!(zset_pack.len(), 2);
        assert_eq!(zset_pack.zset_score(b"b"), Some(2.0));
        assert_eq!(zset_pack.zset_score(b"c"), None);
    }

    #[test]
    fn lifecycle_queues_are_bounded_and_clearable() {
        let mut data = Data::default();
        push_lifecycle(&mut data.expired_events, b"a");
        push_lifecycle(&mut data.evicted_events, b"b");
        push_lifecycle(&mut data.expired_field_events, b"c");
        push_lifecycle(&mut data.deleted_events, b"d");
        data.record_hash_event(b"hset", b"e");
        data.record_key_miss(b"f");
        data.record_new_key(b"g");
        let lifecycle = data.drain_lifecycle();
        assert_eq!(lifecycle.expired, vec![b"a".to_vec()]);
        assert_eq!(lifecycle.evicted, vec![b"b".to_vec()]);
        assert_eq!(lifecycle.expired_fields, vec![b"c".to_vec()]);
        assert_eq!(lifecycle.deleted, vec![b"d".to_vec()]);
        assert_eq!(
            lifecycle.hash_events,
            vec![(b"hset".to_vec(), b"e".to_vec())]
        );

        push_lifecycle(&mut data.expired_events, b"stale");
        push_lifecycle(&mut data.expired_field_events, b"stale");
        push_lifecycle(&mut data.deleted_events, b"stale");
        data.record_hash_event(b"hset", b"stale");
        data.record_key_miss(b"stale");
        data.record_new_key(b"stale");
        data.clear_lifecycle();
        let lifecycle = data.drain_lifecycle();
        assert!(lifecycle.expired.is_empty());
        assert!(lifecycle.evicted.is_empty());
        assert!(lifecycle.expired_fields.is_empty());
        assert!(lifecycle.deleted.is_empty());
        assert!(lifecycle.hash_events.is_empty());
        assert!(lifecycle.key_miss.is_empty());
        assert!(lifecycle.new_keys.is_empty());

        for index in 0..MAX_LIFECYCLE_EVENTS + 10 {
            push_lifecycle(&mut data.expired_events, index.to_string().as_bytes());
        }
        assert_eq!(data.expired_events.len(), MAX_LIFECYCLE_EVENTS);
    }

    #[test]
    fn keyspace_counters_match_a_scan_across_mutations() {
        let scan = |data: &Data, now: i64| {
            let (mut live, mut expiring, mut subexpiry) = (0usize, 0usize, 0usize);
            let mut sum = 0i128;
            for entry in data.entries.values().filter(|entry| entry.alive(now)) {
                live += 1;
                if let Some(at) = entry.expires {
                    expiring += 1;
                    sum += i128::from(at);
                }
                subexpiry += usize::from(!entry.field_ttl.is_empty());
            }
            let avg = if expiring == 0 {
                0
            } else {
                u64::try_from((sum - i128::from(now) * expiring as i128).max(0) / expiring as i128)
                    .unwrap()
            };
            (live, expiring, subexpiry, avg)
        };

        let mut data = Data::default();
        data.put(b"a", b"v", Some(1000), 2, 0);
        data.put(b"b", b"v", Some(500), 4, 0);
        data.put_collection(
            b"h",
            Collection::Hash(HashMap::from([(b"f".to_vec(), b"v".to_vec())])),
            None,
            7,
            0,
        );
        data.set_field_ttl(b"h", b"f", 2000);
        for now in [0, 400, 600] {
            assert_eq!(data.keyspace_stats(now), scan(&data, now), "now {now}");
        }

        data.remove_field_ttls(b"h", &[b"f"]);
        data.set_expiry(b"b", None);
        assert_eq!(data.keyspace_stats(0), scan(&data, 0));

        data.set_field_ttl(b"h", b"f", 2000);
        data.persist_field(b"h", b"f");
        data.set_expiry(b"a", Some(1));
        assert_eq!(data.keyspace_stats(2), scan(&data, 2));

        data.remove(b"b");
        data.remove(b"a");
        assert_eq!(data.keyspace_stats(2), scan(&data, 2));

        data.flush();
        assert_eq!(data.keyspace_stats(0), (0, 0, 0, 0));
    }
}
