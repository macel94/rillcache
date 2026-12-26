# Payload-budget eviction policies

Rillcache can evict keys when admitting a write would exceed `--max-data-bytes`.
The budget is **key and value bytes**, not allocator overhead, maps, threads or
RSS. Eviction changes a hard OOM budget into a bounded cache budget but does not
make the process memory-safe or provide an RSS limit.

## Policies

| `--maxmemory-policy` | Candidates |
| --- | --- |
| `noeviction` (default) | none; over-budget writes return `OOM` unchanged |
| `allkeys-random` | any key except the key being written |
| `allkeys-lru` | any key, approximate least-recently-mutated |
| `volatile-random` | keys with a TTL only |
| `volatile-lru` | TTL keys, approximate least-recently-mutated |
| `volatile-ttl` | TTL key with the nearest absolute deadline |
| `allkeys-lfu` | any key except the key being written, lowest access frequency |
| `volatile-lfu` | TTL keys, lowest access frequency |

`CONFIG GET maxmemory-policy` reports the live policy and authenticated
`CONFIG SET maxmemory-policy <name>` changes it atomically with other supported
`CONFIG SET` pairs. `CONFIG GET maxmemory` reports the current key/value payload
budget and `CONFIG SET maxmemory <positive bytes>` lowers or raises it at runtime;
a lower budget evicts eligible keys immediately, while a policy that cannot evict
enough leaves the store above budget and rejects later writes with OOM. Zero
(unlimited) is rejected to preserve bounded operation. `INFO memory` includes
`maxmemory_policy`; `INFO stats` reports `evicted_keys`, which `CONFIG RESETSTAT`
zeroes.

## Admission sequence

For a write with a candidate final payload:

1. If it already fits, no eviction occurs.
2. Logically expired keys are reaped without counting as evictions.
3. If it still does not fit, `noeviction` returns OOM with no state change.
4. Otherwise the server proves the write can fit by evicting eligible candidates
   (excluding the target key, whose replacement bytes are already accounted). If
   even evicting every eligible candidate cannot fit, it returns OOM **before**
   deleting anything.
5. It evicts candidates one at a time until the final payload fits, then applies
   the write atomically. The target key is never selected, so an overwrite cannot
   evict itself.

A write that reaches admission therefore succeeds rather than leaving a partial
eviction. Multi-key writes evict only other keys and admit the entire final
payload. Eviction removes an entry completely, including its TTL index, and
records a WATCH conflict/version change; append-only journals capture the
deletion through the normal changed-key snapshot.

## Background reclamation

The owner maintenance tick (`--maintenance-interval-ms`, default 100 ms, in the
reactor, multi-owner and Tokio loops and the fallback accept loop) expires due keys, then evicts down to the payload budget
when the store is above it. Idle eviction happens in an owner turn, so it journals
one `DEL` per evicted key before publishing the `evicted` events; replay therefore
lands on exactly the survivors the eviction left behind instead of resurrecting
keys from earlier records. Lowering `maxmemory` at runtime uses the same journaling
path rather than a bare budget enforcement.

A `noeviction` or volatile policy that cannot find an eligible key still leaves the
store above budget and later writes are rejected with `OOM`; the tick does not
invent candidates. Eviction remains synchronous under the store write lock; the
tick bounds how long an over-budget idle store stays over budget, it is not a
latency or fairness guarantee.

## Candidate selection limits

- `allkeys-random`/`volatile-random` rotate a counter over HashMap iteration order;
  this is bounded, reproducible per process sequence but not cryptographic
  randomness or uniformly sampled.
- `allkeys-lru`/`volatile-lru` use the entry's last **mutation** sequence, not read
  recency. Reads do not take the store write lock, so read-based LRU is not
  implemented. Renames/copies receive a fresh mutation rank.
- `volatile-ttl` compares absolute deadlines, so expired keys are removed by the
  prior reaping step rather than counted as evictions.
- `allkeys-lfu`/`volatile-lfu` rank candidates by the lazily decayed 8-bit access
  frequency, then by the **oldest mutation** (`last_access`) and finally by the
  lexicographically smallest key, so the choice is deterministic. The key being
  written is never a candidate and `volatile-lfu` skips keys without a TTL.
- Selection scans the eligible key set, so a near-full keyspace can make an
  over-budget write O(number of keys) before admission. There is no sampled-LRU
  approximation.

## LFU access-frequency counter

`allkeys-lfu` and `volatile-lfu` maintain a per-entry eight-bit logarithmic
counter, matching Redis's `LFU_INIT_VAL`, `lfu-log-factor` and `lfu-decay-time`
defaults as **fixed constants** for this increment (there is no `CONFIG SET` for
`lfu-log-factor`/`lfu-decay-time`):

| Constant | Value | Meaning |
| --- | --- | --- |
| `LFU_INIT_VAL` | `5` | counter of a written/unset key |
| `LFU_LOG_FACTOR` | `10` | increment probability `1 / ((counter - 5) * 10 + 1)` for `counter > 5`; at or below 5 the probability is 1 |
| `LFU_DECAY_MINUTES` | `1` | one decrement per minute without an access, saturating at 0 |

- **Cost when inactive:** the counter is only touched while an LFU policy is
  active. The command fast path checks one cached `Cell<bool>` per command; in
  every other policy no per-entry counter is read, written, decayed or reset.
- **Reads:** a successful data-reading command refreshes the counter of each
  existing named key at most once per command (`GET`, `MGET`, `HGET`, `LRANGE`,
  `SMEMBERS`, `ZSCORE`, `XREAD`, `TOUCH`, ...). Commands that fail with an error
  reply do not refresh it. Metadata-only lookups do **not** refresh LRU/LFU in
  Redis (`LOOKUP_NOTOUCH`) and are excluded here too: `OBJECT`, `TYPE`, `TTL`,
  `PTTL`, `EXPIRETIME`, `PEXPIRETIME`, `EXISTS`, `MEMORY`, `DUMP`.
- **Decay:** a read (or `OBJECT FREQ`/eviction ranking) first subtracts one per
  minute elapsed since the counter was last refreshed, saturating at 0, then the
  read applies the logarithmic increment from that decayed value. A counter never
  wraps: it saturates at 255. A deterministic splitmix64 sequence drives the
  increment decision, so the same access sequence produces the same counters.
- **Per-connection suppression (`CLIENT NO-TOUCH ON`):** implicit read-side
  refreshes described above are skipped for that connection only, including
  optimized, pipelined, transactional and multi-owner deferred reads. Explicit
  `TOUCH` still refreshes the counter (matching Redis/Valkey's exception),
  writes still reset it, and other clients keep updating it. `OFF`, `RESET` or
  reconnect clears the suppression. Non-LFU policies accept the command too, but
  mutation-order LRU does not claim Redis's exact read-LRU behavior. See
  [client sessions](client-sessions.md) for reply, flag and reset details.
- **Writes:** any command with write (or read-write) access to a key resets that
  key's counter to `LFU_INIT_VAL` at the current minute: creating, overwriting,
  appending, incrementing, `COPY` destination and `RENAME` destination. `DEL`,
  expiry, eviction and re-creation drop the entry (and its counter) entirely;
  journal replay re-creates the counter from the replayed writes. TTL-only
  commands (`EXPIRE`, `PEXPIRE`, `EXPIREAT`, `PEXPIREAT`, `PERSIST`) leave the
  counter untouched. `CONFIG RESETSTAT` resets statistics only, never counters.
- **Runtime policy changes:** switching to or from an LFU policy needs no sweep.
  Keys written before LFU was enabled have no counter state and are treated as
  `LFU_INIT_VAL` the first time they are read, written, ranked for eviction or
  queried; switching away leaves the stored value unused and switching back
  reports the retained counter. This is the documented warm-up behavior.
- **`OBJECT FREQ key`:** under an LFU policy returns the decayed counter as an
  integer, or a **null bulk reply** (`$-1` in RESP2, null in RESP3) for a missing
  or expired key (matching this server's `OBJECT ENCODING` missing-key reply, not
  a fabricated 0). Under any other policy it keeps the Redis-compatible error
  `ERR An LFU maxmemory policy is not selected, access frequency not tracked. ...`.
- **Depth:** the counter lives on each entry (`lfu_freq` + `lfu_minute`, eight
  bytes) and is ignored by value equality, RDB snapshots and the journal; it is
  not persisted, matching an LFU approximation rather than a durable statistic.

### Measured eviction quality (bounded, deterministic)

`src/engine/eviction_tests.rs::lfu_beats_lru_hit_rate_on_a_bounded_skewed_workload`
runs 600 keys against a budget that holds about 150, using a deterministic
Zipf-like distribution (exponent 1.1) over 30,000 cache accesses where a miss
loads the key:

| Policy | Read hits (of 30,000) | Hit rate |
| --- | ---: | ---: |
| `allkeys-lru` (mutation order) | 22,179 | 73.9% |
| `allkeys-lfu` | 24,644 | 82.1% |

This compares eviction quality on that workload only; it is not a throughput
claim and `allkeys-lru` remains the mutation-order approximation documented
above.

## Deliberate gaps

- No true RSS/allocator accounting, memory fragmentation control, active
  defragmentation, object-size sampling, eviction pools, replica-aware eviction
  or durable/replayed eviction notifications. LFU's `lfu-log-factor` and
  `lfu-decay-time` are fixed constants, not runtime settings, and counters are
  not persisted in RDB snapshots or the journal. The runtime `maxmemory`
  value is the payload byte budget described above, not an RSS limit. An `evicted` keyspace event is published at-most-once to current
  subscribers when the `e` class is enabled.
- Eviction is process-local; cluster policies and persistence of eviction policy
  are absent. Evictions are propagated to attached replicas as `DEL` records. The CLI policy must be supplied again after restart;
  `CONFIG SET` is runtime-only.
- Evictions are immediate and blocking under the store write lock. The 100 ms
  maintenance tick reclaims an idle store, but there is no latency SLO, fairness
  guarantee or asynchronous deleter under sustained pressure.

## Evidence

Unit tests cover noeviction atomic OOM, allkeys random success, volatile policies
refusing to remove persistent keys, nearest-TTL selection, mutation-LRU selection
and journal replay with the same survivors. LFU tests cover the increment
probability at a fixed counter, saturation without wrap, decay with the injected
clock, reset on writes, at-most-once per-command increments, metadata-only
no-touch commands, `OBJECT FREQ` replies under LFU and non-LFU policies, lowest-
frequency eviction with its deterministic tie-break, `volatile-lfu` eligibility,
runtime policy switching and the bounded hit-rate comparison above. All-mode wire
tests cover policy configuration, eviction counting, `INFO memory`/`INFO stats`,
`CONFIG RESETSTAT`, runtime switching to noeviction, LFU configuration with
`OBJECT FREQ`, persistent-key protection, and `CLIENT NO-TOUCH` with two clients,
explicit `TOUCH`, reset/reconnect and non-LFU policies (`tests/eviction.rs`).
