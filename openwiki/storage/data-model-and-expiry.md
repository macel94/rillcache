---
type: storage
title: Data model and expiry
description: Owner-local entries share one keyspace and account for key and logical payload bytes. Covers collection representations, absolute key and field TTLs, bounded expiry maintenance, payload admission, memory-bound derivation, eviction, lifecycle notifications, and WATCH or journal invariants.
tags: [storage, expiry, ttl, accounting, eviction, watch]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T21:01:29.744Z
sources:
  - id: openwiki-source-25016b93f9cf5f97ffcc38b0
    resource: repo://docs/collections.md
  - id: openwiki-source-b1fffd486916f9c015825d3d
    resource: repo://docs/eviction.md
  - id: openwiki-source-14edd632e05711377b527b45
    resource: repo://docs/keyspace.md
  - id: openwiki-source-ccfe8cc4504f25c304787a46
    resource: repo://src/engine.rs
  - id: openwiki-source-12ab7a91ef7f9dab50faaff1
    resource: repo://src/engine/collection_commands.rs
  - id: openwiki-source-a2e0fa8cf10aa5bb38d8c447
    resource: repo://src/engine/collection_config.rs
  - id: openwiki-source-30674e3164247caba35d0590
    resource: repo://src/engine/collections.rs
  - id: openwiki-source-b156f0c5004fc1ca4c6d7464
    resource: repo://src/engine/data.rs
  - id: openwiki-source-bd650e00cd7b5e0604f48bac
    resource: repo://src/engine/eviction.rs
  - id: openwiki-source-8c8ffef1dc5c6d8b8898d899
    resource: repo://src/engine/expiry_tests.rs
  - id: openwiki-source-769885e43c99fd9856ae84e7
    resource: repo://src/engine/hash_expiry_model_tests.rs
  - id: openwiki-source-bf29b82edaf42d2255c8c96c
    resource: repo://src/engine/keyspace.rs
  - id: openwiki-source-91490506fb475e263ea9c0a2
    resource: repo://src/engine/notify.rs
  - id: openwiki-source-1873045dd0db32850e322c32
    resource: repo://src/engine/owner_actor.rs
  - id: openwiki-source-c705f67bddee0ab9f486f1ec
    resource: repo://src/engine/process_memory.rs
  - id: openwiki-source-ff46390327e8b07fc9fcf698
    resource: repo://src/engine/scan.rs
  - id: openwiki-source-6e0f976f17448d8c76977167
    resource: repo://src/memory_bound.rs
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-879290b4e204edae388f4406
    resource: repo://src/server/multi.rs
  - id: openwiki-source-c2ebcdb8436eca5e8dd3652a
    resource: repo://src/server/reactor.rs
  - id: openwiki-source-a0714dfdfeb616719c1a0319
    resource: repo://src/server/tokio_io.rs
  - id: openwiki-source-50b66817086ee4a3e2826bb0
    resource: repo://tests/expiry_eviction_pause.rs
  - id: openwiki-source-534548ac2339e948948c2b7c
    resource: repo://tests/hash_combined_atomicity.rs
  - id: openwiki-source-4f636ae1f06000923f0e6f89
    resource: repo://tests/hash_field_expiry.rs
  - id: openwiki-source-7d8e5118b8a3765a540ebded
    resource: repo://tests/memory_bound.rs
  - id: openwiki-source-93028ce421de3bbafcd1debd
    resource: repo://tests/memory_stats.rs
  - id: openwiki-source-c2771999110ca1c32a1e6b67
    resource: repo://tests/subkey_stats.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T21:01:29.744Z" }
---

# Data model and expiry

Rillcache stores each key in the owner responsible for it; within that owner,
strings, collections and streams share one `Data::entries` map. Ownership and
routing are described in [ownership and sharding](../architecture/ownership-and-sharding.md).
An entry is removed from command-visible state after its absolute deadline has
passed (`now > deadline`), even if bounded physical reclamation has not yet caught
up; at the deadline tick itself it is still alive and may report zero TTL. In multi-owner mode,
admission still uses one shared committed-payload budget: an owner may spend only
its current payload plus the uncommitted remainder, never another owner's already
committed bytes. This keeps the accounting decision local to the owner lock while
preserving a process-wide bound. The owner publishes its contribution after the
turn; a single owner instead enforces the full configured limit locally
([`ShardExecutor::payload_limit`](../../src/engine.rs#L1629-L1658),
[`ShardExecutor::sync_payload_credit`](../../src/engine.rs#L1605-L1628)).

## Entries and owner-local accounting

```mermaid
erDiagram
    Data ||--o{ Entry : owns
    Entry ||--o| Collection : contains
    Entry ||--o| Stream : contains
    Entry ||--o{ FieldDeadline : indexes
    Data ||--o{ KeyDeadline : indexes
    Data ||--o{ WatchVersion : tracks
    Data ||--o{ JournalEvent : queues
```

This diagram shows the owner-local map and the metadata indexes associated with entries.

`Entry` contains a raw string `value`, or one `Collection`, or one `Stream`, plus
`payload_len`, an absolute `expires` deadline, the per-hash-field `field_ttl`
map, and `last_access`. The latter is a mutation sequence used by LRU selection,
not a read clock. `Data` additionally owns `payload_bytes`, the peak payload
high-water mark, the sorted `(deadline, key)` expiry index, WATCH versions and
sequence/epoch state, bounded journal and lifecycle queues, field-expiry counts,
and expiry/eviction counters. There is no second keyspace per data type.

Collection payload is the sum of stored member bytes; hashes count field and
value bytes, sorted sets count member bytes (their numeric scores are excluded),
and streams count field and value bytes. Empty collections are not retained. The
key itself is counted once in addition to `payload_len`; expiry maps, collection
nodes and representation capacity are not. A committed mutation records the
payload high-water mark and mutation sequence, even when the logical value is
unchanged; conditional no-ops are not committed mutations and do not invalidate
`WATCH`.

Each owner runs its command turn synchronously on the owner thread; the actor
only awaits between turns, and a reserved control fence disables data work while
still allowing control work. After a turn, the owner publishes its current payload
contribution in multi-owner mode. This is the execution boundary behind the
owner-local accounting below, not a second copy of the keyspace
([`OwnerActor::run`](../../src/engine/owner_actor.rs#L384-L414),
[`OwnerCore::apply_scoped`](../../src/engine/owner_actor.rs#L270-L298),
[`ShardExecutor::sync_payload_credit`](../../src/engine.rs#L1617-L1639)).

The payload budget and process-memory observation are intentionally separate:
`max-data-bytes` (and its `maxmemory` compatibility setting) limits the counted
logical payload, while `/proc/self/status` `VmRSS` includes allocator metadata,
thread stacks, socket buffers and shared pages and is observational only. A
configured `--memory-bound-bytes` with positive
`--memory-bound-headroom-bytes` is the bridge between them: startup validates the
bound against the readable cgroup limit and baseline RSS, then derives
`min(max-data-bytes, bound - headroom - baseline)` as the payload limit. It is a
bounded-RSS design rather than a hard RSS cap; an unreadable baseline or invalid
bound fails closed. In multi-owner mode, each owner admits against its current
payload plus only the uncommitted remainder of the shared budget, then publishes
its contribution; a single owner enforces the full budget locally.

Accounting is deliberately not a promise that every command has the same
mutation shape. Large hash/set updates can mutate an existing representation in
place after admission, while compact representations and many collection
operations stage a rebuilt candidate. The invariant is the same: compute the
candidate's final counted payload under the owner lock, admit it, then publish it;
a rejected operation must not leave a partial value or a changed TTL. See
[data types and commands](../features/data-types-and-commands.md) for command
semantics and [ownership and sharding](../architecture/ownership-and-sharding.md)
for the owner boundary.

## Collection representations

The logical collection type is independent of its physical representation. Lists
start as compact listpacks and promote to quicklists when the configured
`list-max-listpack-size` limit is exceeded. Sets use an integer set when all
members are integers and the count is within `set-max-intset-entries`; otherwise
they may use a compact set pack while count and member length remain within
`set-max-listpack-entries` and `set-max-listpack-value`, or a normal set. Hashes
and sorted sets similarly use packs while their entry-count and value/member
limits hold, then promote to hash-table representations. The thresholds are
runtime `CONFIG` settings (the legacy `*-ziplist-*` names are accepted aliases).
Promotion changes representation, not the logical key, TTL, or counted payload;
mutations stage or rebuild the candidate before payload admission where needed.

```mermaid
flowchart LR
    Logical["logical collection"] --> Compact{"within configured compact limits"}
    Compact -->|yes| Packed["listpack, set pack, intset, or hash/zset pack"]
    Compact -->|no| Expanded["quicklist, set, hash, or zset table"]
    Packed --> Admission["count key plus member or field bytes"]
    Expanded --> Admission
    Admission --> Publish["publish only after budget admission"]
```

This shows that representation promotion is an implementation detail inside the same payload-admission boundary.

## Absolute key and field deadlines

`EX`, `PX` and relative `EXPIRE` forms are converted to absolute Unix
milliseconds at command time; absolute forms store their supplied deadline.
`Entry::alive` uses `now <= deadline`: at the deadline tick a key remains readable
and `TTL` or `PTTL` can return zero; it expires one millisecond later. Injected
clock tests cover this boundary without sleeps.

Hash field TTLs are also absolute deadlines. On hash access, the lazy expiry pass
removes every field whose deadline is `<= now`, updates the field indexes and
`expired_subkeys`, and recalculates payload. If the last hash field disappears,
the key is removed. A field expiry queues the bounded field lifecycle notification;
if the hash becomes empty, a deletion notification is queued as well. Field TTLs
do not make a non-hash entry meaningful.

## Expiry control flow

```mermaid
flowchart TD
    Request["command touches key"] --> Touch["lazy key and field expiry check"]
    Touch --> Live{"deadline still alive"}
    Live -->|yes| Execute["read or stage mutation"]
    Live -->|no| Remove["remove entry and update indexes"]
    Remove --> Notify["queue bounded expired lifecycle event"]
    Execute --> Admission{"write needs payload space"}
    Admission -->|no| Reply["return result"]
    Admission -->|yes| Reap["reap due keys up to 128 per step"]
    Reap --> Evict{"eligible victims remain"}
    Evict -->|yes| Victim["evict under owner lock"]
    Victim --> Admission
    Evict -->|no| OOM["return OOM without partial write"]
    Maintenance["maintenance tick at configured interval"] --> ReapBatch["purge_expired(128)"]
```

Each server transport's maintenance loop calls `purge_expired(128)` and then
`evict_over_budget()` when the configured `maintenance_interval` elapses. The
default is about 100 ms, and the configuration accepts an interval from 10 ms to
600 s. A single admission also reaps due keys in bounded batches, stopping when
the candidate fits; maintenance therefore handles both expiry backlog and a
runtime budget reduction without making RSS itself an eviction trigger. `DBSIZE`
reaps one bounded batch. `KEYS`, `RANDOMKEY` and `SCAN`-family commands filter
logically dead entries while traversing rather than necessarily reclaiming the
whole backlog. A backlog can therefore still occupy payload memory until a
command or maintenance pass removes it. Observed expiry removes the index entry,
so a later wall-clock rollback cannot resurrect that key; the injected-clock tests
explicitly verify this. `CLIENT PAUSE ... WRITE` does not suspend reads: a read
that arrives after a key's deadline observes a miss, while a write held by the
pause is replied to only after the pause and cannot replay the expired value. The
expiry/eviction pause integration test also checks that blocked list operations
keep their position and that eviction maintains the payload budget while a
client is blocked ([`tests/expiry_eviction_pause.rs`](../../tests/expiry_eviction_pause.rs#L135-L241)).

Expiry and eviction enqueue bounded lifecycle state and publish it after the
command that observed the removal. The owner turn drains that state only after
command execution and journal capture, so a failed admission does not publish a
lifecycle event for an uncommitted write ([`ShardExecutor::execute`](../../src/engine.rs#L1663-L1690),
[`Data::drain_lifecycle`](../../src/engine/data.rs#L470-L489)). Key expiry and
eviction increment their respective counters; field expiry increments
`expired_subkeys`. Notification classes control delivery, and queues are bounded
rather than an unbounded audit log: each lifecycle queue retains at most 1,024
pending keys or compound events and drops its oldest item on overflow. `K` and `E`
select keyspace and key-event channels; data-type classes include
`g`, `$`, `l`, `s`, `h`, `z` and `t`; `x` and `e` select expired and evicted
keys, while `m` and `n` select key misses and newly created keys. `A` enables the
ordinary data and lifecycle classes but deliberately excludes `m` and `n`.
A lazy hash-field expiry emits one bounded `hexpired` event per affected key and
batch, followed by `del` if the hash disappears.

## Collection metadata and keyspace statistics

`Data` maintains metadata counters for live keys with key TTLs, keys with at least
one field TTL, total field TTLs and the signed sum of absolute key deadlines.
`INFO keyspace` derives live keys, expiring keys, subexpiry keys and average
remaining key TTL from those counters. It subtracts already-due entries while
reporting, so statistics can exclude a logically dead key before the next reap;
reporting itself does not reclaim that entry. Replacing a hash with a string,
deleting a key, copying or renaming an entry, and `PERSIST`/`HPERSIST` update the
corresponding metadata, so old field deadlines cannot resurface on the new value.
`INFO memory` reports counted payload and its peak separately from process RSS.

A hash field deadline belongs only to that hash entry. `HSET` on an existing
field removes that field's deadline; `HPERSIST` removes it explicitly; a missing
field reports no field TTL, and a non-hash key is a wrong-type operation. When a
lazy pass removes all fields, the hash key itself is deleted. These semantics are
covered across single-, one-worker and multi-worker modes by
[`tests/hash_field_expiry.rs`](../../tests/hash_field_expiry.rs) and
[`tests/subkey_stats.rs`](../../tests/subkey_stats.rs).

## Mutation, WATCH and journal invariants

`Data::touch` is the common mutation path. It updates the peak payload, increments
the global `version_seq`, records the key's WATCH version, and—when collection is
enabled—adds a key event to the bounded journal. Removing or replacing an entry
also updates payload and deadline indexes before the result is published.

The WATCH version table is bounded by 65,536 keys and by 4 MiB of retained key
bytes. When a limit would be exceeded it is cleared and `epoch` advances;
transaction/watch checks fail closed rather than silently missing a change. The
journal event queue is bounded at 65,536 events. Overflow clears incremental
history and makes the next journal change collection return a full current-entry
snapshot. A rewrite tracker has the same bounded-overflow-to-full-state behaviour.

Same-value writes still advance the version. Multi-owner transaction scratch data
is assembled from cloned entries and scattered back to the owning keys, so an
owner remains the authority for its key.

## Payload admission and eviction

The configured `max_data_bytes` budget is:

```text
key bytes + string bytes
key bytes + collection member/field/value bytes
key bytes + stream field/value bytes
```

It excludes map and node capacity, spare vector capacity, allocator slack,
expiry/version indexes, metadata, thread stacks, sockets, network buffers and
journal buffers. It is therefore an exact counted-payload budget, not RSS.

An optional `--memory-bound-bytes` plus `--memory-bound-headroom-bytes` is a
different operational guard. At startup the process checks the cgroup limit and
resident-set baseline, then derives `bound - headroom - baseline` and caps the
payload budget at that value. Headroom covers non-payload resident memory and the
cgroup remains the kernel backstop; this is a bounded RSS design, not a hard RSS
cap. If the resident set cannot be read, or the bound/headroom is invalid, startup
fails closed. `INFO memory` reports both the counted payload limit and the
memory-bound derivation.

Admission computes the complete candidate final payload under the owner lock. If
it does not fit, due keys are reaped first. `noeviction` then returns `OOM`; an
eviction policy may remove eligible victims until the candidate fits. Before doing
so, the implementation proves that all eligible victims together could make it
fit; if not, it returns `OOM` before deleting anything. The target key is never a
victim, and multi-key writes validate the entire final state before publishing.
Collection and stream mutations stage replacement values, so a rejected write
leaves the old value, TTL, payload and expiry index unchanged. The combined hash
commands apply the same rule to value and field-TTL changes: `HSETEX` evaluates
its condition and due-delete behavior on a staged hash, admits the final payload,
and only then publishes the representation and field deadlines. `HGETEX` builds
and bounds the complete reply before changing live field deadlines; an oversized
reply therefore leaves values and TTLs unchanged. Duplicate fields in a due
operation are observed once for the first returned value and then as missing, and
a conditional no-op does not invalidate `WATCH` or emit a mutation event.

| Policy | Eligible victims |
| --- | --- |
| `noeviction` | none |
| `allkeys-random` | any key except the target |
| `allkeys-lru` | any key, least recently mutated |
| `volatile-random` | keys with a key TTL |
| `volatile-lru` | TTL keys, least recently mutated |
| `volatile-ttl` | TTL key with the nearest absolute deadline |

LRU is mutation recency because reads do not take the write lock. Random policies
rotate a counter over hash-map iteration order, so selection is not uniform
sampling. Volatile policies never delete persistent keys and may leave the store
above budget and return `OOM`. Eviction is immediate, process-local and blocking
under the store lock; there is no background RSS evictor, LFU or defragmenter.

## Keyspace traversal and lifecycle observations

`TYPE`, `RENAME`, `COPY`, `DBSIZE`, `KEYS` and `RANDOMKEY` operate under the
owner's exclusive data lock. `DBSIZE` removes a bounded batch before counting.
`KEYS` sorts matching live keys; `RANDOMKEY` probes for a live key and falls back
to a live-key scan. `COPY` deep-clones the value and preserves TTL after admission;
`RENAME` moves the owned entry and its expiry index state.

`SCAN` has no retained cursor object. It builds and sorts a current snapshot by a
stable FNV-1a hash, then uses the decimal cursor as an exclusive hash lower bound;
collection scans use the same hash ordering and break member hash ties by raw
bytes. `COUNT` defaults to 10 and is capped at 10,000, but is only a bounded work
hint: filters and hash collisions can produce short or empty pages. Concurrent
insertions and deletions can change a traversal; the cursor is not a stable key
identity and there is no restart guarantee.

## Implementation anchors

The primary invariants are implemented in [`Entry` and `Data`](../../src/engine/data.rs#L347-L477), including the inclusive `alive` boundary, payload counters, expiry index, field-TTL counters and bounded lifecycle queues. Expiration and bounded reaping are in [`Data::expire_key` and `Data::reap`](../../src/engine/data.rs#L779-L911); candidate sizing and the admission hook are in [`Data::reserve`](../../src/engine/data.rs#L947-L1015). The owner publishes queued lifecycle effects only after the command turn in [`ShardExecutor::execute`](../../src/engine.rs#L1663-L1734). Multi-owner payload credit and local admission limits are defined beside [`sync_payload_credit` and `payload_limit`](../../src/engine.rs#L1610-L1661).

Collection commands use the same reserve-before-publish boundary; for example, the in-place set path admits the delta before applying it ([`set_add`](../../src/engine/collections.rs#L133-L238)). The supported policy set is the enum in [`eviction.rs`](../../src/engine/eviction.rs#L8-L49), and notification classes are parsed by [`NotifyFlags`](../../src/engine/notify.rs#L8-L84). Startup memory-bound derivation and fail-closed validation are in [`memory_bound::resolve`](../../src/memory_bound.rs#L45-L106).

## Tests and related contracts

The injected-clock tests in [`src/engine/expiry_tests.rs`](../../src/engine/expiry_tests.rs)
cover inclusive deadlines, observed-expiry cleanup, conditional TTL preservation,
absolute forms, bounded reaping and payload accounting. The model test in
[`src/engine/hash_expiry_model_tests.rs`](../../src/engine/hash_expiry_model_tests.rs)
compares randomised command sequences with an independent absolute-deadline map.
Integration coverage in [`tests/avg_ttl.rs`](../../tests/avg_ttl.rs),
[`tests/eviction.rs`](../../tests/eviction.rs) and
[`tests/expiry_eviction_pause.rs`](../../tests/expiry_eviction_pause.rs) checks
average TTL, atomic no-eviction OOM, random eviction, persistent-key protection,
nearest-deadline `volatile-ttl`, mutation-LRU selection, and correctness while
writes are paused. [`tests/hash_combined_atomicity.rs`](../../tests/hash_combined_atomicity.rs)
checks staged `HSETEX`/`HGETEX` value, deadline, duplicate-field and reply-limit
behavior, including preservation after failed admission. [`tests/memory_bound.rs`](../../tests/memory_bound.rs)
keeps the declared RSS bound/headroom distinct from the counted payload admission budget;
[`tests/memory_stats.rs`](../../tests/memory_stats.rs) and
[`tests/subkey_stats.rs`](../../tests/subkey_stats.rs) check the reported memory
and expiry counters.

For persistence and replay implications, see [persistence and recovery](persistence-and-recovery.md).
For transactions and WATCH usage, see [transactions, blocking and pubsub](../features/transactions-blocking-and-pubsub.md).
