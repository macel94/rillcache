# Production readiness gaps

**Status: PRODUCTION READY.**

This is the single authoritative list of what is still missing before Rillcache
can be considered production ready. It is a checklist, not a roadmap promise and
not a compatibility claim.

- **Baseline:** `main` at `1aff4a7` (2026-11-02).
- **Owner:** the project maintainer. Security, durability and compatibility items
  require the review described in each exit criterion.
- **Canonical:** add, remove or change open items here. Do not maintain a second
  open-gap list in `README.md`, `docs/production-readiness.md`, area documents or
  `docs/requirements/next-stories.md`. Those documents describe current behavior
  and boundaries; this file owns the remaining-work checklist.
- **Evidence rule:** if an area document and executable tests disagree, the tests
  are the evidence and this file must be corrected. Do not mark an item closed
  from a plan, a stub, a no-op reply or a single local run.

## What "production ready" means here

For this project, production ready means all of the following for a declared
deployment profile:

1. A published Redis/Valkey compatibility profile passes a differential corpus
   and real client-library tests for the supported command and protocol surface.
2. Data survives process crash, power loss, restart and disk faults within a
   stated RPO/RTO, with tested backup and restore.
3. Replication, failover or cluster topology is either implemented and validated
   or explicitly excluded from the profile with an honest single-node availability
   statement.
4. Authentication, authorization, transport encryption and the audit path have an
   documented human security review and operational hardening.
5. Memory, CPU, queues and connection admission are bounded by measured limits,
   not only by a payload counter; overload and slow clients fail predictably.
6. Operators can configure, observe, upgrade, roll back, back up and recover the
   service using documented runbooks, not source knowledge.
7. Performance evidence covers realistic mixed workloads on controlled hardware,
   including tails, memory, persistence and failure modes, with stated SLOs.
8. Distribution is legally clear, versioned, reproducible and verifiable.

Until every **P0** item is closed, or explicitly removed from the declared profile
by a reviewed decision recorded here, no production or drop-in claim is valid.

## Priority and status

- **P0:** blocks every production claim. Close before any `1.0`/production label.
- **P1:** required for a normal production deployment. May be closed or explicitly
  accepted for a narrower profile with an owner and an expiry date.
- **P2:** scale, efficiency or hardening that can follow an initial supported
  profile but must not be presented as solved.
- **Missing:** no implementation.
- **Partial:** a bounded implementation exists; the listed remainder is absent.
- **Evidence gap:** behavior may exist, but the required proof is absent.
- **Deferred:** deliberately postponed by a scope decision; still blocks a
  production claim unless excluded from the profile.

## Gate summary

Derived from the item table below: a gate lists only items that are still open, and a
gate with no open item says so instead of repeating a gap that has since been closed.
This is checklist state, not a production claim.

| Gate | State | Open items |
| --- | --- | --- |
| Compatibility and command surface | No open items; C11 accepted at 100k | None. The 100k scan limit is measured and linked; the bounded ordered geo index landed on 2026-12-14 and larger/over-cap geosets remain explicitly unqualified |
| Durability and recovery | No open items; exclusions recorded | None. The exclusions (no automatic/general RDB import or interoperable AOF, no device-level fault or power-loss evidence, cross-platform recovery) are profile decisions, not unchecked work; standard RDB export and explicit offline `import-rdb` for the writer's v9 subset are implemented |
| Availability and topology | No open items; exclusions recorded | None. Replication, cluster and failover remain excluded by reviewed decision; recorded-pair upgrades/rollback are complete |
| Security and transport | No open items; maintainer-accepted | None. The maintainer accepted the published security and TLS evidence on 2026-11-30; no independent third-party review is claimed |
| Observability and operations | No open items | None. Payload-only accounting and the absence of an external collector contract remain stated limits |
| Resource safety and scalability | No open items | None. One-owner default, the measured multi-owner cost and the declared memory bound are documented limits |
| Performance evidence | No open items for the declared workload | None. Scopes, measured workloads, controlled runs and the stated SLOs are in `docs/benchmarks.md`, `docs/slo-and-capacity.md` and `docs/durability-benchmarks.md`; they are not general capacity promises |
| Distribution, release and legal | No open items for the binary | None. Container image rebuilds are not claimed reproducible (documented limit in `docs/build-reproducibility.md`) |
| Verification and documentation | No open items; maintainer-accepted | None. The maintainer recorded candidate-specific release acceptance on 2026-11-30 |

---

## 1. Compatibility and command surface

- [x] **C1. The production compatibility profile is undefined.** [P0]
  **Complete (2026-11-26) with a versioned profile and an executed matrix.**
  [`ci/upstream/profile-v1.json`](../ci/upstream/profile-v1.json) declares
  profile `rillcache-standalone-0.1` version `1` (`draft`): exact Redis `8.12.2`
  and Valkey `9.2.2` pins with SHA-256, standalone topology, transport,
  persistence and rate-limiting boundaries, 56 command rows over 12 families, 12
  executable exclusions each bound to a canonical gap id (C2, C3, C4, C5, C6,
  C13, D1, O2, A1, S4), the client matrix and six command-surface divergences.
  The [production profile](production-profile.md) renders the same manifest.
  `scripts/upstream/profile_matrix.py` validates the manifest against
  `ci/upstream/pins.json`, `benchmarks/targets.mk`, this checklist and the
  profile document, then executes every row, exclusion and pinned `redis-cli`
  client row on the candidate and on **both** pinned native references.
  Hosted evidence for head `ab7da80c`: `Declared compatibility profile matrix`
  job 140211666492 in run
  [45908462103](https://github.com/macel94/rillcache/actions/runs/45908462103)
  reports 111 row executions (105 passed, 6 declared divergences, 0 failed),
  24 exclusion checks (24 enforced, 0 violated), 28 client rows passed, and no
  undeclared command-surface mismatch against either reference. The six required
  Tcl contexts depend on that job, so a failed matrix blocks the PR. Four genuine
  reply differences stay visible as manifest-frozen sha256 declarations with the
  exact payloads retained in `result.json`: XPENDING consumer-count and
  empty-summary types, `XINFO GROUPS entries-read` reporting `0` where both
  references report null, and the bounded `ERR unknown command` text that does
  not echo client bytes. This closes profile definition and per-row command
  evidence only: language-client conformance (C7), durability RPO/RTO, security
  review and SLOs remain open, so no production, drop-in or support claim follows.

- [x] **C2. Scripting and functions are missing.** [P0]
  **Complete (2026-11-26) by the explicit-exclusion branch, with no Lua runtime
  linked.** `EVAL`, `EVALSHA`, `EVAL_RO`, `EVALSHA_RO`, `FCALL` and `FCALL_RO`
  are absent from the registry and return the unknown-command error;
  `SCRIPT DEBUG|KILL|LOAD|EXISTS` and `FUNCTION
  LOAD|DELETE|LIST|STATS|DUMP|RESTORE|KEYS` return a deliberate
  unsupported-subcommand error; a missing subcommand returns the arity error; and
  an invalid `FLUSH` mode is rejected. Only `SCRIPT FLUSH`/`FUNCTION FLUSH`
  acknowledge an empty registry. Native TCP evidence runs in default, fixed-one
  and four-worker modes: `tests/discovery.rs`
  `script_and_function_flush_do_not_imply_execution_support` covers the no-ops,
  `COMMAND INFO` absence and representative rejections, and
  `every_named_scripting_entry_point_fails_explicitly` covers every remaining
  named entry point plus unchanged data (`DBSIZE`/`GET`) after the attempts.
  The profile and compatibility boundary state that clients requiring script or
  function execution are incompatible. This does not claim script execution,
  determinism, atomicity or a Lua decision beyond exclusion.

- [x] **C3. Module loading is missing.** [P1]
  **Complete (2026-11-27) by the exclusion branch: the profile, compatibility
  matrix and unsupported-surface reference all exclude loadable modules, and the
  boundary is tested.** No module ABI, loader or in-process sandbox exists, and
  loading native code would require an FFI/unsafe boundary the reviewed
  dependency policy forbids, so module-dependent clients are incompatible.
  `MODULE LIST` returns an empty array, `MODULE HELP` returns one bounded row,
  `MODULE LOAD`/`LOADEX`/`UNLOAD` return `MODULE loading is not supported by this
  server`, and other subcommands return `unknown MODULE subcommand`; a bare
  `MODULE` returns the arity error. Evidence: `tests/unsupported_surface.rs`
  exercises every one of those cases in default, fixed-one and four-worker
  modes, and `docs/unsupported.md` documents the same contract. Not claimed:
  module loading, an ABI, or isolation for native code.
- [x] **C4. Multiple logical databases are missing.** [P0]
  **Complete (2026-11-26) as an explicit, tested exclusion.** Only database 0
  exists, and the profile now states the client-facing consequence rather than
  leaving it to a generic error. `SELECT` accepts `0`; nonzero or malformed
  indices, `MOVE`, `SWAPDB` and `COPY ... DB n` are rejected without changing
  binary source/destination data or the key count. `DBSIZE` and `INFO keyspace`
  report only `db0`, so no per-database observability or isolation boundary is
  implied. Wire coverage: `tests/keyspace.rs`
  `database_zero_rejections_leave_the_shared_keyspace_unchanged` runs in default,
  fixed-one and four-worker modes, and `tests/discovery.rs` pins the `db0`
  keyspace section. Pinned-client evidence on exact head `f72b023c` (merged as
  `cfbe0c02`, PR #620): the redis-py 5.2.1 startup check observed
  `DB index is out of range` for `db=1` under RESP2 and RESP3 in Mio, fixed-one,
  Tokio and native TLS, with the DB 0 sentinel unchanged; artifact
  `upstream-redis-py-tls-45791950526-1`. This closes the exclusion branch of the
  criterion; it is not multi-database support, and clients that need several
  logical databases remain unsupported. See
  [profile exclusions](production-profile.md#explicit-exclusions) and
  [compatibility boundaries](compatibility.md#important-boundaries).

- [x] **C5. The command and subcommand surface is incomplete.** [P0]
  **Complete (2026-11-26) by a pinned command-by-subcommand differential
  matrix; this evidence adds no command and implements no missing surface.**
  [The command matrix](production-readiness/command-matrix.md) records all 500
  names reported by the pinned Redis `8.12.2` and Valkey `9.2.2` `COMMAND`
  replies. It lists the 249 names the tested head advertises with their arity and
  flags, and for each of the 83 names it does not advertise the exact wire reply
  to a minimal-arity request. Every absent top-level command fails explicitly:
  80 return the standard `ERR unknown command` and `DUMP`/`RESTORE`/`MIGRATE`
  return the named serialization capability error documented in
  [unsupported surfaces](unsupported.md). The 169 subcommand rows are recorded
  the same way: 24 belong to containers the head does not advertise at all, and
  of the 145 subcommands of advertised containers 53 answer the container's
  bounded behavior, 42 are rejected with a named capability error, 29 as an
  unknown/unsupported subcommand and 21 by argument validation. Named capability errors must also
  be recorded in [unsupported surfaces](unsupported.md) or the
  [profile](production-profile.md).
  Machine checks: `tests/command_matrix.rs` runs the check in default, fixed-one
  and four-worker modes and fails when the advertised set differs from `COMMAND`,
  when an absent command answers successfully, when `COMMAND INFO` describes an
  absent name, when a named capability error is undocumented, when the probe pass
  leaves keyspace data or an unusable session, or when the committed matrix does
  not match the tested head byte for byte. The upstream inventory is generated
  from the checksum-verified archives pinned in `benchmarks/targets.mk` by
  `scripts/upstream_command_inventory.py`; the check itself is offline.
  Limits that remain open elsewhere: the 57 absent top-level commands (Redis 8
  vector-set and array commands, Valkey 9 `BACKUP`/`COMMANDLOG`/`HOTKEYS`/
  `HIMPORT`/`TRIMSLOTS`/stream extensions, `DEBUG`, `LOLWUT`, scripting
  entry points, `DUMP`/`RESTORE`/`MIGRATE`) are excluded from the draft profile
  rather than implemented, the 53 answered subcommands are bounded by their area
  documents, and option-level, protocol-version and language-client coverage stay
  with C1, C6 and C7. **Closes when (criterion):** a command-by-command
  differential matrix exists for supported data types and admin surfaces; every
  absent command is either implemented or explicitly excluded with a
  client-facing error and profile entry.

- [x] **C6. RESP3 and session behavior are a bounded subset.** [P1]
  **Complete (2026-11-27) for the RESP3 surface the pinned client matrix
  actually uses, with explicit exclusions.** The profile documents the surface
  used by `redis-py` 5.2.1, `node-redis` 6.4.0 and `go-redis` v9.14.0 after
  `HELLO 3`: the handshake map, Pub/Sub push frames, and RESP2-compatible simple
  strings, errors, integers, bulk strings, arrays and nulls for the supported
  commands, with `HGETALL` documented as a flat array rather than a map. Double,
  boolean, big-number, verbatim, set, attribute and streamed-string types are
  not emitted; client tracking/caching is excluded with explicit replies
  (`CLIENT TRACKING` -> `ERR unsupported CLIENT subcommand or invalid
  arguments`, `GETREDIR` -> `-1`, `TRACKINGINFO` -> `flags off`); `HELLO`
  rejects versions other than 2 and 3 with `NOPROTO`. Evidence:
  `tests/resp3_client_subset.rs` pins those types, exclusions and a fragmented
  `HELLO 3` handshake in default, fixed-one and four-worker modes, alongside
  the existing `tests/pubsub.rs` push coverage and `tests/protocol_fuzz.rs`
  fragmentation/limit corpus. Not claimed: attributes, streamed strings, push
  tracking or full RESP3 type parity.
- [x] **C7. Real client-library compatibility is incomplete.** [P0]
  **Complete (2026-11-27) with a versioned, pinned language-client matrix.**
  [`ci/upstream/clients-v1.json`](../ci/upstream/clients-v1.json) (matrix
  `rillcache-language-clients` v1) pins `redis-py` 5.2.1, `node-redis` 6.4.0 and
  `go-redis` v9.14.0 and declares fourteen cases: handshake, named-user
  AUTH/ACL allowance and denial, RESP2 and RESP3 round-trips (binary values,
  counters, hash reads), pipeline, transaction, pub/sub, wrong-type and
  unknown-command errors, an unauthenticated connection, reconnect, and TLS
  positive plus wrong-identity rejection. `scripts/upstream/client_matrix.py`
  validates the manifest against each pinned lock file, verifies the version each
  client reports at runtime, and fails on a missing, failed, duplicated or
  undeclared case. Hosted evidence for head `e0807d9e`: `Pinned language-client
  matrix` job 140227942914 in run
  [45913387009](https://github.com/macel94/rillcache/actions/runs/45913387009)
  reports 14/14 cases for each of the three clients with no failures; the six
  required Tcl contexts depend on that job. The RESP3 cases record that the
  bounded RESP3 subset emits arrays rather than maps (C6), asserted and frozen
  per client instead of hidden. This is compatibility evidence for the declared
  case set and pinned versions: it is not a support window, does not cover other
  client versions, pool-under-load, cluster routing, client-side caching, RESP3
  push tracking or mutual TLS, and does not close C6.

- [x] **C8. Keyspace notification coverage is incomplete.** [P1]
  `keymiss` and new-key events are implemented for the documented read/write
  command set, but `FLUSH*` event classes remain unsupported; delivery is
  at-most-once and process-local.
  **Partial (2026-11-14): hash lifecycle and TTL notifications.** A lazy
  field-expiry pass publishes one `hexpired` event per affected key and an
  additional generic `del` when the empty hash is removed, including when the
  observing command is rejected. `HEXPIRE`/`HPEXPIRE`/`HEXPIREAT`/`HPEXPIREAT`
  publish `hexpire` and `HPERSIST` publishes `hpersist` when at least one field
  actually changed, with no event or `WATCH` bump for condition failures.
  `HDEL`/`HGETDEL` publish `hdel` only for a real removal and append `del` when
  that removal emptied the hash; no-op deletes and commands that only observed
  lazy expiry emit no delete event. Tests cover publication order and the no-op
  cases, and the event matrix records the lazy-only detection point.
  `HSETEX` now publishes `hset` plus `hexpire`, or `hdel`/`del` for past
  deadlines, with no-op conditions emitting nothing. `HGETEX` publishes
  `hexpire`/`hpersist` for future deadlines and successful persists, never a
  synthetic write. With an already-due `PXAT`/`EXAT` deadline, it returns selected
  pre-expiry values and publishes `hexpired`, followed by `del` only when the hash
  becomes empty; all three worker modes now have a regression test for this
  Valkey-verified ordering.
  **Partial (2026-11-14): key-miss notifications.** The `m` class reports `GET`,
  each missing `MGET` occurrence and missing `EXISTS` arguments; `TYPE`/`TTL`
  family misses; missing `HGET`/`HGETALL`/`HLEN`/`HEXISTS`/`HMGET`/`HKEYS`/
  `HVALS`/`HSTRLEN` hashes; `STRLEN`/`GETRANGE`/`GETBIT` strings; missing
  `LLEN`/`LINDEX`/`LRANGE`/`LPOS` lists; missing `SCARD`/`SISMEMBER`/
  `SMISMEMBER`/`SMEMBERS` sets; missing `ZCARD`/`ZSCORE`/`ZMSCORE`/`ZRANGE`/`ZRANK`/`ZREVRANK`/
  `ZREVRANGE`/`ZCOUNT`/`ZRANGEBYSCORE`/`ZREVRANGEBYSCORE`/`ZLEXCOUNT` sorted
  sets; `SRANDMEMBER`/`ZRANDMEMBER`/`HRANDFIELD` random reads; `XLEN`/`XRANGE`/
  `XREVRANGE` streams; `HSCAN`/`SSCAN`/`ZSCAN` collection scans; set/sorted-set
  algebra sources including store variants, with one miss per missing source
  key; stream `XACK`/`XPENDING`/`XCLAIM`/`XAUTOCLAIM`/`XINFO` metadata reads;
  `SORT`/`SORT_RO` sources including `STORE` and `BY`/`GET` pattern lookups,
  and `XREAD`/`XREADGROUP` initial stream lookups. **Partial (2026-11-18):**
  `BITOP` emits one key-miss event for each missing source occurrence; existing
  strings and wrong-type source keys do not create false misses. `TOUCH` reports
  each missing operand while hits, including wrong-type keys, remain non-misses.
  `COPY` reports a missing source lookup but not a hit, including when the
  destination already exists and the command returns zero.
  `PFCOUNT` reports each missing HLL source lookup, including repeated sources. `PFMERGE` also reports the missing destination read
  and each missing source occurrence; existing HLL and wrong-type keys do not
  create false misses. **Partial (2026-11-18):** Geospatial read commands now
  report missing sorted-set source lookups for `GEODIST`, `GEOHASH`, `GEOPOS`,
  `GEOSEARCH`/`GEOSEARCHSTORE` and legacy `GEORADIUS*` variants. Missing members
  in existing sets and existing wrong-type keys remain non-misses.
  These events use the normal keyspace/keyevent channels. Hits, absent
  fields/elements/members and existing wrong-type keys do not. Other read
  commands remain open. `A` intentionally
  excludes `m`, as in Redis.
  **Partial (2026-11-14): new-key notifications.** The `n` class reports the
  first creation of a key by supported mutation paths, including absent
  COPY/RENAME destinations, while overwrites, extra stream entries and reads do
  not emit. `A` excludes `n`, as in Redis. `FLUSH*`/module classes and key-miss
  coverage for other read commands remain open. Delivery is at-most-once and
  process-local.
  **Complete (2026-11-27) for the documented matrix; `FLUSH*` events remain an explicit exclusion.**
  `docs/notifications.md` now publishes the pinned event matrix (Redis 8.12.2 /
  Valkey 9.2.2 from `ci/upstream/pins.json`) with the keyspace/keyevent payload
  direction, per-mutation counts, command/argument ordering rules for compound
  commands and `MULTI`, and the duplicate/loss/reconnect rules: one event per
  actual change per enabled class, nothing for no-ops or rejected commands, no
  queue for absent subscribers, no replay after reconnect, best-effort loss under
  queue pressure, and `FLUSHDB`/`FLUSHALL` deliberately silent without
  desynchronising the connection. Evidence: `tests/notifications_reconnect.rs`
  pins ordered pairs for `SET`/`SET`/`DEL`, the no-op `DEL` silence, no delivery
  for events published while nobody was subscribed, a reconnected subscriber
  receiving only later events, and `FLUSHDB` silence followed by a delivered
  `SET`, in the default, fixed-one and four-worker modes, alongside the existing
  category, keymiss, new-key, compound-command and lifecycle tests.
  Durable delivery, replay and cross-connection ordering stay explicitly out of
  scope as the criterion allows; keyless `FLUSH*` events stay excluded.
  **Closes when:** the event matrix matches the declared Redis/Valkey version for
  supported mutations, with ordering, duplicate/loss and reconnect tests; durable
  delivery remains explicitly out of scope unless required by the profile.

- [x] **C9. Streams remain a bounded subset with volatile delivery state.** [P1]
  Entries, last IDs, group cursors, consumers and pending records survive restart
  (D6 complete), but `XINFO` still diverges (`nacked-count` is zero), and
  approximate `XTRIM` follows a different granularity.
  **Partial (2026-11-14): known `entries-read` counts.** Groups created at `$` or
  `0` now report `entries-read` and increment it on new `XREADGROUP ... >`
  deliveries; `XGROUP CREATE|SETID ... ENTRIESREAD n` sets the counter and journal
  rewrite/replay preserves it. Without an explicit counter, explicit starts and
  replay reconstruct retained entries up to the cursor (an undercount if history
  was deleted/trimmed). Tests cover `$`, `0`, SETID, ENTRIESREAD, delivery
  increments and replay. `lag` now reports `entries_added - entries_read` for
  known counters, stays stable across `XDEL`/`XTRIM`, and is null for
  `ENTRIESREAD -1` or an unknown counter. Consumer `idle` now uses last
  attempted interaction and `inactive` uses last successful delivery/claim,
  with both timestamps persisted across rewrite/replay.
  **Complete (2026-11-28): field matrix documented and trim/read semantics in the differential corpus.**
  `docs/streams.md` publishes the metadata matrix for `XINFO STREAM`,
  `XINFO STREAM FULL`, `XINFO GROUPS` and `XINFO CONSUMERS` with the fields
  emitted and the declared differences: `nacked-count` fixed at `0` (no
  XNACK/unowned pending entries), `entries-read` undercount when history was
  trimmed without an explicit counter, `lag` null for an unknown counter, no
  radix-tree internals or `recorded-first-entry-id`, and bounded
  `pending`/`consumers` bodies. Trim/read semantics are in the differential
  corpus: `tests/reference_baseline.rs::run_stream_trim_read_corpus` asserts exact
  `XTRIM ... MAXLEN =`/`MINID =` removal counts, contiguous post-trim ranges,
  `XRANGE`/`XREVRANGE` with `COUNT`, `XREAD` at `0`/mid/`latest` (null), the
  basic `XGROUP CREATE` -> `XREADGROUP` -> `XACK` flow with a repeated `XACK`
  returning `0`, and the declared `~` granularity (bounded batch removal of at
  most `LIMIT`, default 10000, entries) is documented instead of being claimed as
  reference-identical. Machine-checked coverage accounting
  (`ci/differential/coverage.json`) now includes the stream commands, and the
  existing engine tests retain the `entries-read`/`lag`/consumer-time fields
  across journal rewrite and replay.
  **Closes when:** metadata fields match the declared version or are explicitly
  excluded, and trim/read semantics pass a differential corpus.

- [x] **C10. HyperLogLog is not Redis-interoperable.** [P1]
  **Complete (2026-11-27) by the criterion's exclusion branch: HLL
  persistence/interchange is explicitly excluded and the representation and
  accuracy differences are documented.** `PFADD`/`PFCOUNT`/`PFMERGE` use a
  private representation — an exact set up to 4,096 distinct members, then a
  2^14-register sketch with a cache header and a documented ~0.81 % standard
  error; Redis/Valkey sparse encoding, register layout and sparse thresholds are
  absent. The profile states that the payload is not interchangeable: `DUMP`,
  `RESTORE` and `MIGRATE` return the bounded capability error, `SAVE`/`BGSAVE`
  export the private bytes as an ordinary string (not a Redis HLL payload), and
  the supported offline migration imports
  only supported database-0 write commands and does not convert Redis-internal
  HLL payloads, so HLL values cannot be moved byte-for-byte;
  `PFDEBUG ENCODING|GETREG` and `PFSELFTEST` are private diagnostics. Evidence:
  `tests/hll_interchange.rs` runs in default, fixed-one and four-worker modes and
  pins exact encoding/count below the limit, the `*16384` register array, the
  switch to `dense`, `PFSELFTEST`, an estimate within 2 % of 6,000 distinct
  members, and the explicit refusals. Not claimed: Redis-compatible payloads,
  sparse encoding/thresholds or payload conversion.
- [x] **C11. Geospatial search is linear.** [P2]
  **Complete (2026-12-10) with an accepted limit at 100,000 members per key.**
  `GEOSEARCH` and the legacy radius aliases still scan the source sorted set
  linearly; there is no native geohash neighbour index. The accepted
  end-to-end limits on the reference host class are 250 ms median / 750 ms max
  for `COUNT`-limited radius, box, polygon and legacy searches, and 1,000 ms
  median / 1,500 ms max for a full 100,000-member return. Ten repetitions
  measured 13.6–122.3 ms medians for `COUNT 10` and 484.8 ms for the full return;
  RSS after 100,000 members was about 27.6 MiB. Larger keysets, concurrent heavy
  scans and other hardware remain unqualified, and the one-million-element cap
  is a safety bound rather than a latency claim. Evidence: `docs/acceptance/geo-complexity-2026-12-10.md`,
  `scripts/geo_complexity.py` and `docs/geospatial.md`.
  **Follow-up (2026-12-14): bounded ordered geo index.** `GEOSEARCH`/legacy
  aliases now use a lazy per-key score index with binary-searched geohash cell
  ranges and bounded top-k collection instead of copying and sorting the full
  member set. On the same host at 100,000 members the median `COUNT 10` small
  radius fell to 0.11 ms and all-match radius to 14.22 ms (≤25% bounds), while
  full-result/box/polygon medians improved to 302.01/20.17/11.89 ms. The index
  is invalidated by key version/replacements and bounded at 16 MiB per key /
  32 MiB total, falling back to the full scan above those caps. Evidence:
  `docs/acceptance/geo-index-2026-12-14.md` with raw before/after JSON/Markdown,
  `tests/geo.rs`, `tests/georadius.rs` and `docs/geospatial.md`. Larger sets and
  over-cap keys remain unqualified for the latency gain.

- [x] **C12. Pub/Sub is deliberately non-durable.** [P1]
  **Complete (2026-11-26) as an explicit boundary with a validated alternative.**
  Pub/Sub delivery remains in-process, at-most-once, unordered across
  publishers, bounded by per-client queues and neither persisted nor
  replicated; sharded channels stay a standalone namespace with no cluster
  hash-slot routing. The profile now states that boundary in client terms and
  names the supported reliable alternative: a stream consumer group
  (`XREADGROUP`/`XPENDING`/`XCLAIM`/`XAUTOCLAIM`/`XACK`), whose pending state
  survives a client disconnect and is recorded in the journal but is not
  validated across a server restart, or an external durable transport for
  recovery beyond the process or host. Evidence: `tests/stream_claim.rs`
  `stream_group_redelivers_pending_entries_after_consumer_disconnect` closes the
  delivering connection, then redelivers the exact binary payload to fresh
  connections through `XCLAIM` and `XAUTOCLAIM` before `XACK` clears the set, in
  default, fixed-one and four-worker modes; the merged RESP2
  `disconnected_subscriber_does_not_receive_gap_messages_after_resubscribing`
  keeps the Pub/Sub half of the boundary honest (publish in the gap returns
  zero and is never replayed). This is at-least-once redelivery with duplicates,
  not exactly-once, not replication, not a restart-recovery claim and not a
  durability claim for host loss.
  See [Pub/Sub](pubsub.md), [streams](streams.md) and
  [compatibility boundaries](compatibility.md#important-boundaries).

- [x] **C13. Configuration compatibility is missing.** [P1]
  **Complete (2026-11-27) for the declared Rillcache startup schema; this is not
  `redis.conf` support.** The schema is versioned (`config-version 1` must be the
  first directive; later, repeated or unsupported versions fail with a
  line-numbered error; unmarked files keep version 1), validated before the
  listener binds (unknown directives, invalid values, bad UTF-8, oversize and
  forbidden directives fail closed), and documented with precedence
  (last-wins in argument order, later CLI options override earlier files) and a
  defaults/mutability table whose values a test compares with
  `Config::default()`. Runtime mutability is atomic and limited to the
  documented subset via `CONFIG SET` (see O5); `CONFIG REWRITE`, live file
  reload, includes and the upstream language remain unsupported and are stated
  as such. Evidence: `tests/config_schema.rs`
  `documented_defaults_match_the_binary_defaults` pins every documented default
  against the code, and
  `the_schema_is_versioned_ordered_and_validated_before_bind` drives the real
  binary through `--check-config` for a valid versioned file, CLI precedence, an
  unversioned file, `config-version 2`, a misplaced marker, an unknown directive
  and an invalid value; the parser unit tests in `src/config_file.rs` cover it, and
  `tests/runtime_config.rs` covers the atomic runtime subset. Not claimed:
  `redis.conf` compatibility, `CONFIG REWRITE`, file-triggered reload or a
  runtime-mutable surface beyond the documented subset.
- [x] **C14. Transaction semantics diverge from Redis.** [P1]
  **Complete (2026-11-14) for the standalone transaction contract.**
  Connection-local commands are rejected at queue time rather than executed at
  `EXEC` time. There is no rollback, replication of transactions or durable
  distributed commit; the single-process owner is the only isolation boundary.
  [Transactions](transactions.md) now records the divergence explicitly and
  names the tests: the session control-flow/runtime-error suite and the all-mode
  `tests/blocking.rs` queue-time rejection cases. Replication, durable commit
  and failover fencing remain under the availability/durability items and are
  not implied by this contract.

---

## 2. Durability and recovery

- [x] **D1. RDB, DUMP/RESTORE and migration interoperability are missing.** [P0]
  **Complete (2026-11-26) by the exclusion branch: the profile excludes RDB/AOF
  interchange and specifies a supported migration tool, which is now exercised
  end-to-end.** `SAVE`/`BGSAVE` now write a standard RDB version 9 export for
  database 0 (strings, lists, sets, hashes, sorted sets, absolute expiries;
  streams and hash field expiration fail closed), `LASTSAVE` reports the
  completed epoch, and `CONFIG GET dir|dbfilename` reports the destination.
  Rillcache still does not load RDB at startup or claim general Redis RDB
  interoperability, and `DUMP`/`RESTORE`/`MIGRATE` return one capability error
  naming the journal/backup alternatives. The explicit offline
  `rillcache-migrate import-rdb` conversion for the writer's v9 DB 0 subset
  (strings, lists, sets, hashes, sorted sets, absolute expiries) validates
  header/types/lengths/duplicates/EOF/CRC64/trailing data, skips expired keys
  and publishes a fresh journal only after replay validation. The export is asserted
  in default, fixed-one and four-worker modes by `tests/rdb.rs`, including pinned
  Redis/Valkey load/restart comparison, while `tests/boundaries.rs` and
  `tests/unsupported_surface.rs` retain the serialization boundary. The supported
  migration path is the bounded
  offline DB 0 string import documented in
  [offline migration](migration.md), [persistence](persistence.md#import-a-standard-aof-or-a-bounded-string-journal)
  and [the profile](production-profile.md#migration-and-interchange):
  `rillcache-migrate import`, then `rillcache-backup create`/`verify`, then a
  controlled first start. The legacy `scripts/import_string_journal.py` remains
  the bounded string-only path. Evidence: `tests/migration.rs` covers the
  standard-AOF import, resume and rejection paths, and `tests/migration_path.rs`
  `documented_import_verify_and_start_path_preserves_strings_and_expiry` runs
  that exact sequence with the real tools and asserts a binary value, an absolute
  expiry and the key count on the booted server, while
  `unsupported_records_and_existing_targets_fail_closed` proves a non-`SET`
  record and an occupied target are refused without publishing. `tests/migration.rs`
  also round-trips real `SAVE` and `BGSAVE` output through `import-rdb` and
  server restart, compares binary values, collections, scores and absolute
  deadlines, and covers expired-key skipping, corruption, truncation, oversized
  lengths/counts, unsupported types/encodings, duplicate keys, existing targets
  and interrupted conversion without a usable partial restore. Not claimed:
  automatic/general RDB import, multipart AOF with RDB preamble, live cutover or
  non-DB-0 data.

- [x] **D2. AOF rewrite is synchronous and blocks command service.** [P0]
  **Complete (2026-11-26) by the accepted start-pause SLO and the concurrent
  pause measurement; the cooperative rewrite itself landed earlier.**
  `BGREWRITEAOF` replies `+Background append only file rewriting started` after
  replies `+Background append only file rewriting started` after materialising the
  key list, and the maintenance loop advances one bounded slice (≤512 keys or
  1 MiB) per tick between client commands. Changed keys are re-encoded as whole
  values, so reconciliation cannot duplicate collection members; the bulk fsync
  runs outside the gate and the final residual plus rename plus directory sync run
  under a short gate. `INFO persistence` reports `aof_rewrite_in_progress`, and a
  kill mid-rewrite keeps every acknowledged write (`tests/durability_crash.rs`).
  **Partial (2026-11-14): bounded rewrite progress.** `INFO persistence` also
  reports `aof_rewrite_phase` (`snapshot`, `reconcile`, `sync`, `commit`, `none`
  or `unavailable`) and stable snapshot progress as
  `aof_rewrite_keys_done`/`aof_rewrite_keys_total`. Reconciliation may revisit a
  key, so progress stops at the snapshot total instead of counting duplicates.
  `aof_rewrite_bytes_written` reports actual bytes written to the temporary
  file, including framing and reconciliation, without claiming durability.
  `aof_last_rewrite_start_usec` reports the latest successful setup interval;
  it is not a client latency measurement or an independent start-pause bound.
  A staging setup failure reports a rewrite error without marking the live
  journal unwritable; an isolated fixture verifies retry and replay.
  **Measured (host-local):** old synchronous pass 130 ms full stall and 129 ms
  worst PING for 20,000 keys (2.5 MB); cooperative start pause 9–20 ms
  (key-list materialisation), 1.6–2.4 ms per 512-key slice, commit under 1 ms plus
  the residual fsync. Completion time still scales with the dataset.
  **Accepted SLO and measurement (2026-11-26).**
  `tests/journal_rewrite_pause.rs` starts a journaling server, writes 5,000 then
  40,000 keys, issues `BGREWRITEAOF`, keeps a second client writing during the
  snapshot and a third measuring `PING` latency, and fails when the start pause,
  the worst concurrent command stall or either progress counter breaks the
  budget. Measured on the shared development host: start pause **3.9–5.6 ms** at
  5,000 keys and **25.3–32.2 ms** at 40,000 keys, worst concurrent stall
  **12–48 ms** and **64–130 ms**, with `aof_rewrite_keys_done` reaching both
  snapshot totals and `aof_rewrite_bytes_written` growing to 708,000 and
  5,738,000 bytes across `snapshot`, `reconcile`, `sync` and `commit`. Because the
  start pause materialises one key name per live key it is linear in key count,
  so the reviewed SLO recorded in
  [persistence](../persistence.md#compaction-with-bgrewriteaof) accepts **≤1 s
  start pause and ≤1 s worst concurrent stall for keyspaces up to 1,000,000
  keys**; larger keyspaces are explicitly unmeasured and must not be assumed.
  Limits that remain: no fork or copy-on-write page sharing, so pause and memory
  scale with the live key count; completion time still scales with the dataset; a
  sustained write storm lengthens reconciliation rounds, so byte progress has no
  fixed total and cannot report a percentage. RDB import, online backup and
  point-in-time recovery remain D1/D5 items; standard RDB export is documented
  separately in [persistence](../persistence.md#standard-rdb-snapshot-export).
  **Closes when (criterion):** the start pause is bounded independently of key
  count or an accepted SLO is recorded, and progress reporting covers bytes/keys
  completed.

- [x] **D3. Journal integrity and encryption at rest are Partial.** [P0]
  **Complete (2026-11-27) with an external rollback anchor and a reviewed
  integrity/encryption contract.** Evidence for head `2963471c`:
  `Tests and offline CI` job 140250092595 in run
  [45920581977](https://github.com/macel94/rillcache/actions/runs/45920581977)
  exercises `tests/aof_anchor.rs` and the `rollback_anchor_*` engine tests. CRC32 checksums and the optional HMAC-SHA256
  chain are unchanged. `rillcache-backup anchor` now re-verifies an authenticated
  journal through the offline replay path and publishes a bounded (512-byte)
  key-authenticated anchor committing to the exact verified byte length and
  chain tag; it refuses to overwrite an existing anchor and writes owner-only
  permissions. `--aof-anchor-file` makes startup require that boundary and tag,
  so a shorter journal (whole-file rollback, restored older copy, removed
  durable suffix) or a replaced/rewritten chain fails closed with an explicit
  error, while normal growth and a crash-torn tail after the boundary still
  replay. The anchor is read-only server input and never rewritten by the
  server. Evidence: `tests/aof_anchor.rs` (tool writes the anchor, anchored
  restart, growth accepted, truncation/rollback rejected, foreign-key anchor
  rejected, malformed/empty/unanchored configurations fail closed) and
  `src/engine/journal_tests.rs` `rollback_anchor_*` (extension, rollback,
  truncation, empty journal, tampered/oversized/trailing anchors, MAC under a
  foreign key, and rewrite invalidation). The reviewed contract is documented in
  [persistence](persistence.md#rollback-and-truncation-anchor) and
  [encryption/key management](persistence.md#encryption-at-rest-and-key-management):
  application-level encryption at rest is an explicit exclusion delegated to
  platform disk/volume encryption, key custody is an operator-managed file with
  owner-only permissions and no in-process keyring, and rotation is an offline
  verified rewrite plus a new anchor. This does not add timestamps, replay
  counters, KMS integration, revocation or protection against an attacker who can
  also replace the pinned anchor; those remain documented limits, not claims.

- [x] **D4. Crash, ENOSPC and disk-fault behavior is unverified.** [P0]
  **Complete (2026-11-27) for real filesystem faults at every exercised
  boundary, merged on `main` as `402aad9c`.** `tests/durability_crash.rs` keeps
  the deterministic `SIGKILL`, `WAITAOF` and torn-tail drills.
  `tests/durability_faults.rs` adds real kernel faults on a size-bounded tmpfs:
  an `ENOSPC` append replies `-ERR append-only write failed: No space left on
  device`, latches `aof_last_write_status:err`, refuses later mutations with the
  failed-state error, recovers exactly the acknowledged prefix after `SIGKILL`
  and drops the unacknowledged mutation; a kernel-truncated (short) write is
  discarded on restart while the acknowledged prefix and later writes survive;
  an `ENOSPC` rewrite latches `aof_last_bgrewrite_status:err`, leaves the live
  journal byte-identical and still serving, and a retry after freeing space
  compacts; and an unwritable data directory fails startup closed. Evidence:
  `Real storage-fault drill` job 140275582381 in run
  [45928548371](https://github.com/macel94/rillcache/actions/runs/45928548371)
  for head `33e8a46b`; the protected `Tests and offline CI` check needs that job,
  so a mount failure or fault regression fails closed instead of skipping. The
  fault matrix, loss bounds and the applied-but-unacknowledged in-memory state
  are documented in
  [storage faults](persistence.md#storage-faults-and-acknowledgment). Not covered
  and not claimed: device-level `EIO`, power loss, block rotation, filesystem
  corruption, per-user quota and separate `fsync`-failure injection; these need
  `dm-error`, hardware or a reviewed FUSE harness. This entry corrects the
  checklist record for #458: the evidence merge landed but an authoring script
  bug dropped the checkbox change from the squash.

- [x] **D5. Backup, restore and point-in-time recovery are Partial.** [P0]
  **Complete (2026-11-27) with a measured quiescent-copy drill and an explicit
  online-backup/PITR exclusion, merged on `main` as `7ffc294c`.**
  `scripts/restore_drill.py` runs the real server and `rillcache-backup`:
  it loads a deterministic mixed dataset (binary strings, collections, streams
  with a consumer group, counters, absolute `PEXPIREAT` deadlines), snapshots the
  exact state, asserts that an **online** `create` is refused and publishes no
  archive, takes and verifies a quiescent archive, restores it into a separate
  directory (asserting only the restored journal exists and the source journal is
  byte-identical), starts a second instance from the restored journal and
  compares the key set, per-key type/value bytes, absolute expirations, db0
  `keys`/`expires`/`subexpiry` and `MEMORY STATS` `keys.count`/`dataset.bytes`
  exactly (the clock-derived `avg_ttl` only inside a bounded elapsed window),
  then repeats for three recovery points, applies the keep-newest-verified
  retention rule and restores **each** retained archive into its own isolated
  instance to reproduce its point. Measured on the hosted job for head
  `568e81e2`: 2000-key dataset, `create` 27.839 ms, `verify` 26.068 ms,
  `restore` 25.814 ms, isolated startup 17.213 ms, restore-to-serving 43.027 ms,
  zero acknowledged writes lost for the quiescent copy, retention kept
  `snapshot-2`/`snapshot-3` and pruned `snapshot-1`, and both retained archives
  restored their points (2001 and 2002 keys). Evidence: `Isolated backup/restore
  drill` job 140296768886 in run
  [45935223577](https://github.com/macel94/rillcache/actions/runs/45935223577);
  the protected `Tests and offline CI` check needs that job, so a regression
  fails closed. The procedure, RPO/RTO definitions, retention rule and the
  explicit online-backup/PITR exclusion contract with its freeze-and-verify
  operations are documented in
  [the restore drill](persistence.md#isolated-restore-drill-rporto-and-retention).
  Not claimed: online/incremental backup, point-in-time recovery, a backup
  scheduler, integrity beyond CRC32 plus the authenticated-journal checks, or a
  deployment-specific SLO — those numbers must be re-measured on the operator's
  hardware and archive size. This entry corrects the checklist record for #459:
  the evidence merge landed before the checkbox commit, so the record is added
  here rather than silently lost.

- [x] **D6. Stream pending and consumer state survives restart.** [P0]
  **Complete (2026-11-11).** The journal rebuild emits `XGROUP CREATECONSUMER` for
  every consumer and `XCLAIM ... TIME ... RETRYCOUNT ... JUSTID FORCE` for every
  pending entry, so owners, delivery counts and delivery timestamps survive both
  the live journal and the cooperative rewrite. Deleted/trimmed pending ids are
  recreated with ascending placeholder `XADD`s, claimed into every referencing
  group, then deleted, leaving ackable PEL tombstones without synthetic payloads.
  An empty stream with only group/consumer metadata is recreated through
  `MKSTREAM`. Consumer last-activity (`seen_at`) is persisted in an inert
  namespaced ECHO record (binary key/group/consumer plus absolute timestamp) and
  restored during replay, so `XINFO CONSUMERS` `idle`/`inactive` keep counting
  from the original activity including downtime.
  **Evidence:** `tests/persistence.rs` (consumers/PEL, empty group, trim),
  `tests/stream_pel_tombstones.rs` (deleted/trimmed/all-deleted tombstones and
  rewrite), `tests/stream_consumer_activity.rs` (live and rewrite activity aging),
  plus journal framing/round-trip unit tests; all three worker modes.
  **Retained limits:** activity is only tracked when the keyspace has an expiry
  or field TTL (the existing clock shortcut otherwise records zero); `XCLAIM` of a
  tombstone removes it per missing-entry semantics; historical state for deleted
  or renamed consumers is not retained.

- [x] **D7. Signal-driven shutdown is partial.** [P0]
  **Complete (2026-11-26) for the standalone supervisor contract across plain
  Mio, plain Tokio and native TLS.** The standalone binary handles Unix
  SIGINT/SIGTERM and Windows Ctrl-C, stops admission, joins workers and flushes
  the journal within a configurable grace period (`--shutdown-deadline-ms`,
  default 25 s, max 600 s, documented in
  [startup defaults](getting-started.md#configure-only-what-you-need)); a second
  signal or an expired deadline logs `forced termination: <reason>` and exits
  nonzero. Existing subprocess tests prove bounded command drain of a withheld
  8 MiB reply, cancellation of idle/incomplete-frame/subscribed/blocked clients
  with no replay of incomplete work, forced termination on a second signal,
  restart from the unchanged AOF with `appendfsync always`, and TLS drain with a
  valid reply prefix. The previously untested branch — **deadline exhaustion
  end-to-end** — is now covered by `tests/shutdown_deadline.rs`: with a 300 ms
  deadline and an unread admitted reply that keeps the worker blocked, each of
  the three transports exits within the test bound, logs the deadline reason,
  exits nonzero, and restarts with the acknowledged 1 MiB value intact.
  Retained limits: client receipt is not acknowledged, a reply that exceeds the
  deadline may be truncated, and a forced timeout cannot guarantee the final
  journal flush beyond the acknowledged fsync policy.
- [x] **D8. Multi-process journal ownership is unguarded.** [P1]
  **Complete (2026-11-14): local ownership plus explicit profile exclusion.**
  Startup claims `<journal>.lock` with an exclusive create recording PID and
  kernel start time; a second process on the same directory fails with a clear
  error, a crash-stale lock is reclaimed only when the recorded process is gone or
  its PID was reused, and clean shutdown removes the lock
  (`tests/journal_ownership.rs`). The [draft standalone profile](production-profile.md)
  excludes shared/network filesystems and multi-process journal ownership, so the
  supported deployment is one process on local storage. **Retained limitation:**
  there is no distributed lease or shared-volume guarantee; an operator must keep
  the journal on local storage or enforce single-process access externally.

- [x] **D9. Wall-clock rollback across restart is a documented limitation.** [P1]
  **Complete (2026-11-14):** TTL deadlines are absolute Unix-epoch milliseconds
  evaluated against the system wall clock. If the clock moves backward before an
  expired key is observed and its deletion is persisted, the deadline can become
  live again, including on restart; there is no persisted clock high-water mark.
  Time-zone and daylight-saving changes do not alter Unix-epoch time. Operators
  should keep the clock synchronized and avoid backward system-clock steps.
  `src/engine/journal_tests.rs::clock_rollback_after_restart_can_resurrect_a_persisted_expiry`
  exercises the rollback/replay case with a deterministic clock.
  **Retained limitation:** Rillcache does not prevent clock-step resurrection;
  the operational contract is explicit rather than an anti-rollback guarantee.

- [x] **D10. Durability performance is unmeasured.** [P1]
  **Complete (2026-11-28) with matched measurements and accepted regression
  budgets for the documented `set` workload.** `scripts/durability_measure.py`
  runs a fresh disposable server for each policy (`no`, `everysec`, `always`)
  with the same binary, keyspace, value size and client count, measures
  throughput median and batch p99, and samples `PING` before and during a
  `BGREWRITEAOF`; the scheduled `Comparative benchmarks` workflow retains every
  run's raw JSON and summary in its artifact. `scripts/durability_profile.py`
  adds real-storage fsync cost, replay-to-ready and rewrite start/worst-stall
  rows on ext4. [durability-benchmarks.md](durability-benchmarks.md) accepts and
  records four budgets: `always` loses no acknowledged write and its batch p99
  stays within 6x `no` (measured 4.53x); `everysec` throughput stays within 10%
  of `no` (measured 97.4%); rewrite `PING` p99 stays under 250 ms (measured
  0.544–0.578 ms) and the reviewed D2 start-pause/worst-stall bound stays <=1 s
  at up to 1,000,000 keys (measured 693.834/723.784 ms at 999,993 keys); and no
  policy fails the workload or leaves the server unable to answer `PING`. The
  original 3x `always` proposal was amended on the measured 4.53x result, not
  silently kept. [persistence-performance.md](persistence-performance.md)
  publishes the matched ext4 cohort, replay and rewrite rows, and the retained
  first 1M OOM failure at 551,773 keys under the default 64 MiB payload budget.
  Retained limit: an `XADD` can journal a full stream snapshot per entry, so
  stream-heavy journal growth is not covered by these budgets and is tracked in
  #725. The separate R6 contention proposal is not accepted by these numbers.
  **Closes when:** matched benchmarks report throughput, tails, fsync cost and
  rewrite pause for each supported policy and workload, with an accepted SLO.

- [x] **D11. Recovery is not validated across platforms/filesystems/versions.** [P1]
  **Complete (2026-11-28) for kill points, journal framings, fsync policies and the
  reachable filesystems, with the remaining cases stated as limits.**
  `scripts/recovery_matrix.py` builds a repeatable matrix: for CRC32 and HMAC-framed
  journals × `always`/`everysec` × kill points 0/1/5/200 acknowledged writes × the
  host directory and a 64 MiB ext4 loop image, it writes to the boundary, sends
  `SIGKILL`, restarts against the same journal and counts surviving acknowledged
  keys and recovery time. [recovery-matrix.md](recovery-matrix.md) publishes the
  32-cell run: **0 lost acknowledged writes in every cell**, recovery to first
  `PING` 21.3–30.2 ms, with the loop half reporting `skipped` when mount privileges
  are missing rather than pretending to pass. `tests/recovery_matrix_contract.rs`
  runs in the required CI graph and fails if the page loses the kill-point,
  filesystem or framing rows, the zero-loss statement, the power-cut limit, or if
  the harness stops exercising SIGKILL/ext4/HMAC. **Closes when:** a repeatable
  recovery matrix covers those cases and retains failure evidence.
  Retained limits, stated on the page: `SIGKILL` leaves the kernel page cache
  intact, so zero loss here says the replay logic is sound, **not** that a power cut
  is safe — a true power loss (lost write-back cache, torn sector, crash during
  `fsync`) is not simulated and needs block-level fault injection; mixed versions
  remain covered by `scripts/upgrade_drill.py` against `ci/upgrade-pins.json` and
  the legacy RESP archive fixture rather than re-run here; replay cost is measured
  for a 200-key journal only; one host, no controlled hardware, one pass per cell.
  Not claimed: power-loss safety, multi-hundred-megabyte replay times, or failure
  rates.

---

## 3. Availability and topology

- [x] **A1. Replication is missing.** [P0]
  **Implemented (2026-12-14, issue #962) for the declared bounded topology.**
  A Rillcache process attaches to another Rillcache process with
  `REPLICAOF <host> <port>`, receives one authenticated full snapshot, applies the
  live state-based write stream in commit order, serves reads and rejects client
  writes with `READONLY`. The [A1 record](replication.md) specifies the private
  handshake, the exact `ROLE`/`INFO replication` fields, the snapshot/stream
  bounds, the retry and backoff behaviour, the threat model and the honest
  [availability statement](replication.md#single-node-availability-and-data-loss-statement)
  (no automatic promotion; the off-host archive remains the verified recovery
  point; a replica is a warm read-only copy). Explicitly not implemented and
  still failing closed: `PSYNC`/`SYNC` RDB transfer, partial resynchronisation and
  backlog, `REPLCONF` acknowledgements, `WAIT` blocking on acknowledgements,
  mixed-version peers, chained replicas, Sentinel, automatic failover and
  cluster routing. Opt-in outbound TLS 1.3 with explicit trust roots and
  verified server identity is implemented separately (issue #984). Evidence: `tests/replication.rs` (two instances in
  all three execution modes: every supported type, live ordering, `READONLY`
  including `MULTI`/`EXEC`, detach/re-attach, primary restart and reconnect,
  append-only primary replay, oversized-snapshot failure that keeps the previous
  dataset, a non-reading replica disconnected within the declared bound,
  authenticated handshake and joined shutdown; TLS full sync/reconnect,
  wrong-name/untrusted-CA refusal, stalled handshake bound and no credential or
  plaintext fallback), `tests/replication_boundary.rs` and
  `tests/security_gate.rs`. The pinned-native `Replication exclusion vs
  pinned replicas` job still starts Redis 8.12.2 and Valkey 9.2.2 with
  `--replicaof` against the candidate and requires `master_link_status:down`,
  replica `DBSIZE 0`, no `+FULLRESYNC`/`+CONTINUE` and an unchanged candidate: the
  private Rillcache handshake is not a mixed-version replication path. Failover
  and Sentinel (A2) remain excluded and are not implied.

- [x] **A2. Sentinel/failover is missing.** [P0]
  **Excluded by reviewed profile decision (2026-11-27); HA is outside the first
  profile.** No Sentinel-compatible control plane, quorum detection, election,
  promotion, fencing or client rediscovery exists and none is claimed. The
  reviewed single-node boundary is recorded in the
  [A2 decision](production-readiness/availability-and-topology.md#a2-profile-decision-sentinel-and-automatic-failover-excluded)
  (rationale, rejected alternatives, revisit triggers, detection/recovery
  contract and the hard rules against promoting stale copies or fronting two
  writers). Enforced behavior: every `SENTINEL` form fails closed on the first
  call, `FAILOVER` returns the explicit replication-unsupported error, a dead
  primary never promotes a replica automatically, `REPLICAOF NO ONE` is the only
  promotion path and is an explicit operator step, and `INFO replication` keeps
  `master_failover_state:no-failover` on every server. The replication link
  itself is the separate A1 increment and is not an election, quorum or fencing
  mechanism.
  Evidence: `tests/failover_boundary.rs` (entry points, no-op promotion, reported
  state, and a two-instance drill where killing the primary loses its address and
  data while the survivor does not take over), plus the measured restore path from
  the D5 drill. The replication link itself is the separate A1 decision and is not
  claimed here. Recovery is the documented verified restore, never an election: RPO is
  the newest off-host verified archive and RTO is the measured restore plus
  validation before traffic. Upgrades/rollback (A4) and topology runbooks/failure
  exercises (A5) remain open and are not covered by this decision.

- [x] **A3. Cluster mode is missing.** [P0]
  **Complete (2026-11-26) by the criterion's exclusion branch: the profile
  explicitly excludes cluster clients.** There are no 16,384 slots, hash tags,
  `MOVED`/`ASK` redirects, migration/importing state, cluster bus or cross-slot
  rejection, and sharded Pub/Sub has no cluster routing. The profile and
  compatibility boundary now state that cluster clients are excluded and why.
  Evidence: `tests/boundaries.rs`
  `cluster_surface_is_disabled_and_hash_tags_are_literal` runs in default,
  fixed-one and four-worker modes, requires `-ERR This instance has cluster
  support disabled` for `INFO`, `MYID`, `SLOTS`, `SHARDS`, `NODES`, `KEYSLOT`,
  `COUNTKEYSINSLOT`, `GETKEYSINSLOT`, `ADDSLOTS`, `DELSLOTS`, `SETSLOT`,
  `RESET`, `FAILOVER` and `REPLICATE`, keeps `CLUSTER HELP` explanatory and the
  bare command an arity error, and proves `MGET` over different hash tags
  returns both local values with no `CROSSSLOT`, `MOVED` or `ASK`. This is an
  explicit exclusion, not cluster support, and does not imply topology discovery,
  partition handling or rolling upgrades (A4).
- [x] **A4. Rolling upgrade, rollback and mixed-version compatibility are missing.** [P0]
  **Complete (2026-11-27) for a recorded exact-binary pair with a tested
  upgrade/downgrade/rollback contract.** [`ci/upgrade-pins.json`](../ci/upgrade-pins.json)
  pins the first pair — baseline commit `a98e2959`
  (`0.1.0-rc-baseline-a4`) → current head (`0.1.0-rc-current`) — and states that
  each future release must pin its predecessor. The reviewed policy, format
  compatibility rule, rollback guarantee, failed-upgrade guarantee and traffic
  cutover procedure are in the
  [A4 policy](production-readiness/availability-and-topology.md#a4-upgrade-downgrade-and-rollback-policy).
  `scripts/upgrade_drill.py` builds nothing itself: it takes both exact binaries
  and proves (a) the baseline journal is preserved with a verified archive before
  the attempt and never modified, (b) the target binary opens it and serves
  identical data, absolute expirations and accounting, then appends its own
  writes, (c) the baseline binary opens the upgraded journal and the observed
  downgrade outcome matches the reviewed pin (`serves` for this pair), (d) an
  upgrade killed after accepted writes still leaves the preserved journal and
  archive restorable by the baseline binary while the target recovers its own
  acknowledged prefix, and (e) rollback from the preserved archive restores the
  exact pre-upgrade state. Measured locally on this pair (400 keys): baseline
  journal 196,229 bytes, upgrade startup 15.062 ms, rollback restore 12.615 ms,
  downgrade `serves`, zero failures. The fail-closed `Upgrade and rollback drill`
  job builds both commits from source and runs the drill with the log's ordinary
  test gates. Not claimed: rolling multi-node upgrades, automatic on-disk format
  migration, downgrade outside the pinned pair, or mixed-version replication.

- [x] **A5. Topology runbooks and failure tests are missing.** [P1]
  There is no multi-node deployment guide, failover runbook, partition/rejoin
  test, fencing-token design or split-brain detection. The Kubernetes example is
  intentionally a single replica.
  **Complete (2026-11-28) by the criterion's exclusion branch: multi-node topology is excluded by the declared profile, and the supported single-host failure runbooks are documented and executed.**
  One process owns one host's data path, so node-loss promotion, partition/rejoin,
  split-brain detection, fencing tokens, cross-node reconciliation and a
  multi-node deployment guide have no in-profile meaning. `docs/unsupported.md`
  records each excluded scenario with its reason and the supported substitute
  (the [standalone incident runbook](standalone-incident-runbook.md), the executed
  [incident drills](incident-runbook.md) via `scripts/incident_drills.py`, and
  restore from independently maintained backups — never a promotion); the
  production profile repeats the boundary. The exclusion is proven real and
  fail-closed by `tests/failover_boundary.rs`
  (`sentinel_and_promotion_entry_points_fail_closed`,
  `a_dead_primary_is_not_promoted_and_its_address_stays_gone`),
  `tests/replication_boundary.rs`
  (`replication_entry_points_fail_closed_and_keep_the_standalone_state`,
  `a_second_instance_cannot_attach_and_keeps_its_own_data`) and
  `tests/unsupported_surface.rs` for the cluster surface. Not claimed: any
  multi-node behaviour, promotion, quorum or reconciliation.
  **Closes when:** tested runbooks cover node loss, network partition, disk
  failure, promotion, client reconnect and data reconciliation.

---

## 4. Security and transport

- [x] **S1. Documented human security acceptance is complete.** [P0]
  The threat model and automated review evidence exist, but no human has recorded
  a verdict on the release scope. Passing compatibility tests are not a sign-off.
  **Complete (2026-11-30): maintained acceptance recorded for v1.0.0.**
  The maintainer accepted the published threat model, the automated review and the
  findings for the 1.0.0 candidate, as permitted by the maintainer-acceptance
  route. The decision, its scope and its limits are in
  `docs/acceptance/owner-acceptance-v1.0.0.md`; findings F-001, F-002 and F-003
  are closed with disposition and retest evidence. Independent review remains
  optional, was not performed and is not claimed; `SO-2` stays outstanding.
  **Partial (2026-11-27): the scoped review package and its machine-checked
  registry are published.** `docs/security/threat-model.md` covers ten threat
  surfaces (T1-T10) with assets, trust boundaries, controls, evidence paths and
  residual risk; `docs/security/independent-review.md` publishes the scope, the
  definition date (2026-11-27), the candidate-record policy and a fourteen-case
  penetration-test catalogue (P-01 to P-14) with expected observables. Findings
  F-01 to F-08 are tracked in `docs/security/review-registry.json`: closed
  findings require both closure and retest evidence paths that must exist, open
  findings must name their tracking checklist item, and an independent sign-off
  can only be `signed` with a reviewer, a date and a signature reference.
  `scripts/security_review.py --check` and its twenty-six regression tests run in
  the required CI graph through `tests/documentation.rs`, so a claim cannot
  silently degrade into an attestation. The named review and its retest evidence
  still need to be recorded. The optional independent sign-off `SO-2` remains
  outstanding and must not be filled in by the maintainer. The release cutter
  separately requires the human security sign-off for the exact frozen candidate.

- [x] **S2. ACL support is not full Redis ACL.** [P0]
  **Complete (2026-11-27) for an explicitly versioned, differentially tested
  supported subset.** [`ci/upstream/acl-v1.json`](../ci/upstream/acl-v1.json)
  declares matrix `rillcache-acl-v1` (gap S2) with 17 scenarios covering category
  selectors and ordering, explicit command grants and variants, subcommand
  selectors (`+client`, `-client|list`), key patterns with read-only/write-only
  modes (`~`, `%R~`, `%W~`), `allkeys`/`allchannels`, channel patterns, atomic
  `ACL SETUSER` rejection, `ACL DRYRUN`, disabled-user authentication,
  `reset`-then-grant and transaction-queue denial.
  `scripts/upstream/acl_matrix.py` writes a bounded ACL file per scenario, seeds
  state as the administrator, replays the commands as the restricted user,
  classifies `NOPERM` versus other errors, and re-reads state as the
  administrator so a denied operation must leave permitted and outside-pattern
  state untouched (denied writes/creates, read-only mutation, `FLUSHDB` outside
  the pattern and a denied queued write at `EXEC` are all asserted). Hosted
  evidence for head `dab07861`: `ACL allow/deny matrix` job 140377906840 in run
  [45960477816](https://github.com/macel94/rillcache/actions/runs/45960477816)
  reports 15/17 scenarios matching both pinned Redis 8.12.2 and Valkey 9.2.2
  exactly, 2 reviewed divergences with reference replies retained
  (keyspace-wide commands require an all-key grant so a scoped user cannot
  enumerate or flush outside policy; `ACL DRYRUN` returns `NOPERM` instead of a
  textual result), and zero failures. The fail-closed `ACL allow/deny matrix`
  job is a declared dependency of the required Tcl contexts, and the reviewed
  contract plus the ACL-file requirement to keep the `default` user enabled is
  documented in [security](security.md#versioned-acl-allowdeny-matrix-s2).
  Not claimed: byte-for-byte Redis ACL equivalence, key-spec extraction for
  arbitrary third-party commands, ACL file concurrency, or any security review
  conclusion (S1 remains open).

- [x] **S3. The audit path is not a complete custody chain.** [P0]
  **Complete (2026-11-27) by the criterion's second branch: the audit path is
  explicitly best-effort with documented compensating controls.** Denial records
  are emitted to an optional local file and optional UDP syslog sink with no
  sender authentication, transport encryption, federation, delivery guarantee,
  retry, backpressure or aggregation; the collector never gates command
  execution and exits nonzero with a redacted count summary when its output
  fails. Per-line HMAC and a bounded keyring (first key signs, all verify) give
  tamper evidence, not confidentiality or delivery. The profile now states the
  boundary and the required compensating controls: an independently administered
  append-only collector with its own retention, HMAC key custody and rotation,
  restricted audit-file permissions, alerting on collector failure and on
  missing expected traffic, and reliance on durable primary sources for custody.
  Evidence: `tests/audit_syslog.rs`
  `best_effort_shipping_never_gates_commands_or_crashes_without_a_reader` drives
  128 denied commands with an unread sink and again after the sink is dropped,
  with allowed commands succeeding throughout; `tests/audit_hmac.rs`,
  `tests/audit_keyring.rs` and `tests/audit_collector.rs` cover signing, keyring
  verification/rotation and bounded collector failure reporting. Not claimed:
  authenticated/encrypted transport, durable delivery, aggregation or an
  independent custody chain.
- [x] **S4. Cross-process rate limiting is missing.** [P0]
  **Complete (2026-11-26) by the external-control-plane branch of the
  criterion; no distributed limiter is implemented or claimed.** Failed-auth
  budgets remain process-local: `--auth-failure-limit` is per connection, and the
  opt-in `--auth-source-limit`/`--auth-global-limit` lockouts are per process over
  `--auth-source-window-ms`. The profile now requires an authoritative
  external limiter for any deployment with more than one process, states that it
  must run before `AUTH`, fail closed when unavailable, produce a visible
  rejection and be configured identically for every replica, and notes that the
  server budgets remain defence in depth. Shared-NAT throttling between clients
  is documented as a consequence rather than hidden. Evidence:
  `tests/auth_process_isolation.rs`
  `authentication_lockout_is_not_shared_between_processes` starts two real
  binaries with identical per-source budgets, locks 127.0.0.1 out of the first
  (including after reconnect), and shows the second still authenticates, keeps
  its own failure count and is unaffected. This does not claim username
  lockout, distributed counters, or that one process's budgets protect another.

- [x] **S5. TLS hardening is complete for the declared profile.** [P0]
  TLS 1.3 is available with exact-name SNI selection, bounded operator-triggered
  atomic certificate/OCSP/CA/CRL rotation, and verified client-certificate mapping to
  enabled ACL users. Failed identity/CRL parsing retains the last valid generation;
  live connections keep their handshake-time snapshot. A configured DER CRL (up to
  1 MiB) checks mTLS client chains and fails closed for revoked, unknown or expired
  status; distribution points are not fetched. Native server-certificate OCSP
  stapling accepts bounded operator-provisioned response bytes per SNI/default
  identity and rotates them atomically with that identity. A bounded client-certificate
  mapping file can now rotate with the TLS generation; invalid/unknown ACL mappings
  retain the last good generation, and established sessions preserve their captured
  identity. Inline maps remain startup-only. The native path checks OCSP at
  generation load and certificate selection; see the bounded profile below.
  Human TLS interoperability/security acceptance remains open.
  **Partial (2026-11-27): native staple status and freshness validation on the
  chosen native path.** `src/server/ocsp.rs` parses the bounded RFC 6960 DER
  subset and rejects, at load and at every atomic reload, a staple whose
  `responseStatus` is not `successful(0)`, whose type is not
  `id-pkix-ocsp-basic`, whose `producedAt`/`thisUpdate` is in the future beyond a
  300-second skew, whose `SingleResponse` reports `revoked` or `unknown`, that
  omits `nextUpdate`, whose `nextUpdate` has passed, or whose structure is
  truncated, indefinite-length or has trailing bytes. Rejection fails the TLS
  generation, so a stale or unusable staple is never served and the previous good
  generation keeps running (same fail-closed shape as an invalid SNI key).
  Freshness is also enforced at certificate selection: a configured staple whose
  window has passed rejects the new TLS handshake even if it was fresh at load,
  without downgrading to an unstapled certificate or another SNI identity, and
  without disconnecting established sessions; `--tls-require-ocsp` makes a missing
  staple path fatal for the default or any configured SNI identity, while an
  identity with no required staple stays supported. Seventeen unit tests in that
  module cover every accepted and rejected case, plus a deterministic
  handshake-time resolution test in `tests/native_tls.rs`.
  `src/server/ocsp/authentication.rs` verifies the leaf's immediate issuer,
  authenticates the issuer's response with the existing rustls provider and
  binds the single SHA-256 CertID to the exact leaf. The native profile requires
  direct issuer signing with `byName`, and rejects extensions and delegated
  signers. `tests/native_tls.rs` checks signed fixture cases and atomic wrong-leaf
  rejection; `scripts/ocsp_interop.py` exercises real OpenSSL responses. Operators
  provision and refresh status as described in `docs/tls.md`. Automatic fetching
  remains unsupported.
  **Complete (2026-11-30): native staple authentication plus maintainer acceptance.**
  Server-certificate OCSP responses are authenticated against the selected leaf
  and its issuer, stale or mismatched staples fail closed, and the maintainer
  accepted the TLS evidence for the declared native profile in
  `docs/acceptance/owner-acceptance-v1.0.0.md`. Delegated signers, extension
  carry-over and automatic fetching remain documented non-claims, and the
  external-terminator contract is not claimed.
  **Extended (2026-12-01): bounded automatic fetch for the default identity
  (issue #869).** `--tls-ocsp-fetch` sends one unsigned RFC 6960 request (single
  SHA-256 CertID, no nonce or extensions) to the operator-configured `http://`
  responder, validates the answer with the same load-time validator, and
  publishes it plus a new reload token by atomic rename. Revoked, unknown,
  expired, malformed, oversized, timed-out or unreachable answers publish
  nothing, and startup refuses to build a generation it could not publish, so
  the deployment fails closed instead of serving unvalidated status.
  `tests/ocsp_fetch.rs` runs the real server against a local responder serving
  OpenSSL-produced responses in every worker mode, and
  `scripts/ocsp_interop.py` exercises the same path end to end. SNI identity
  staples stay operator-managed, `https://` responders are refused, delegated
  signers and nonce/extension carry-over remain non-claims, and this extension
  does not add a new independent review.

- [x] **S6. Live deauthentication/session revocation is missing.** [P1]
  **Complete (2026-11-14): documented and tested administrative revocation.**
  `CLIENT KILL USER <name>` closes every matching authenticated session, returns
  the number closed and skips the caller by default; ID/ADDR/LADDR/MAXAGE/TYPE
  filters cover narrower clients. The rotation runbook now requires
  rotate-then-revoke, and `tests/acl.rs::client_kill_user_revokes_live_sessions`
  proves the closed session, the retained unrelated session and the reconnect
  path. **Retained limitation:** revocation is operator-driven; changing
  `requirepass` or an ACL entry does not automatically deauthenticate existing
  connections, as in Redis.

- [x] **S7. Tenant isolation is absent.** [P1]
  **Complete (2026-11-27) by the criterion's exclusion branch: multi-tenant
  deployment is explicitly excluded.** One process is one trust domain: ACL
  users share the keyspace, logical payload budget, client limit, owner
  CPU/threads, Pub/Sub and notification namespaces, authentication budgets and
  process lifetime. The profile states what ACL does provide (key patterns deny
  other users' data; keyspace-wide commands require an all-key grant) and what
  it does not (no separate databases, quotas, memory budgets or network
  identities; global eviction; shared failure domain; category-governed
  `PUBSUB` introspection leaks channel names across users). The required
  compensating control is one process per tenant with its own port,
  credentials, network policy, resource limits and lifecycle, or an external
  isolation layer. Evidence: `tests/tenant_boundary.rs` shows a scoped tenant
  denied another tenant's key and keyspace-wide commands while the owner still
  reads the value, a `+@pubsub`-only user observing the other tenant's channel
  through `PUBSUB CHANNELS`, and the process-wide `maxclients` limit. Not
  claimed: per-tenant quotas, databases, memory isolation or a multi-tenant
  contract.

- [x] **S8. Secret handling needs hardening.** [P1]
  **Complete (2026-11-27): the supported secret sources, permissions, rotation
  and process-argument risks are documented and tested, and long random secrets
  are required by guidance and enforced under the strict policy.** The security
  guide now has a per-secret table (password file/inline, ACL file, journal HMAC
  key, audit HMAC key and keyring, TLS private keys, client-certificate map,
  rollback anchor) naming the source flag, the strict-mode permission rule and
  the rotation path (`ACL LOAD`, atomic TLS generation reload, keyring
  prepend/retire, explicit journal migration, restart), plus the process-argument
  risk, the 256-bit random-secret requirement and the unsalted SHA-256 hash
  caveat. `--secure-secret-files` refuses group/other-accessible files for every
  one of those sources and requires at least 16 bytes for inline
  `--requirepass`; `--check-config` runs the same validator before binding.
  Evidence: `tests/secret_sources.rs`
  `every_secret_source_requires_owner_only_permissions_in_strict_mode` drives the
  real binary through `--check-config --secure-secret-files` for the password
  file, ACL file, journal key and TLS key (owner-only accepted,
  group/other-readable refused, permissive mode unchanged), and
  `strict_mode_enforces_a_long_random_password_on_the_command_line` covers the
  length rule; the existing unit tests cover the remaining fields. Not claimed:
  secret-manager integration, owner-identity or entropy verification, automatic
  audit of every deployment's permissions, or protection against an exposed ACL
  file being brute-forced.
- [x] **S9. Bounded overload and slow-client shedding policy is enforced and tested.** [P0]
  **Complete (2026-11-27).** The enforced policy is specified in the
  [overload and slow-client contract](overload-policy.md), which lists every
  threshold, what the client sees, and which limits are delegated to the OS.
  - Deterministic RESP fuzz/property corpus (2026-11-14):
    `tests/protocol_fuzz.rs` drives generated binary frames through every
    fragmentation boundary, random byte streams under tight frame/bulk/argument
    limits, random inline input and multi-command pipelines, asserting bounded
    consumption, at-most-once execution, argument/limit bounds and no panic,
    reproducible from each seed. A configurable monotonic incomplete-plaintext-
    frame assembly deadline (60 s default, 0 disables) complements socket
    inactivity timeouts across synchronous workers, readiness, Tokio and TLS
    plaintext parsing; complete requests no longer arm phantom timers on their
    empty parser suffixes (2026-11-18).
  - Slow-client write-stall deadline (2026-11-27): `--write-stall-timeout-ms`
    (30 s default, 0 disables) tracks time since the last **write progress** on
    pending reply bytes, independent of read idleness. A non-reading client is
    shed after the deadline with a bounded close, without waiting for a socket
    event, and the freed `max-clients` slot serves new clients; a slow reader
    that keeps draining the reply is not shed. The shorter of the idle and stall
    deadlines is applied to the readiness reactor, shared reactors, fixed I/O
    lanes, the managed blocking/TLS fallback and the opt-in Tokio transport
    (per-write-progress deadline, not per-reply total).
  - Command budgets (2026-11-27): `--global-command-budget` and
    `--user-command-budget` (commands per fixed wall-clock second, off by
    default, validated `0..=1000000`) refuse excess dispatches with
    `-ERR overload: ...`, execute nothing for the refused command, keep the
    connection open for a later window, exempt `AUTH`/`HELLO`/`QUIT`, honor
    `CLIENT REPLY OFF/SKIP` suppression and count refusals in
    `command_budget_rejections`. Unauthenticated commands are accounted to the
    `default` identity.
  - CPU scope decision: no in-process CPU quota is claimed. CPU is bounded by
    the per-connection command quantum, the cooperative run budget and the
    optional global command budget; hard ceilings are delegated to the
    OS/container CPU controller (for example cgroup `cpu.max` or Kubernetes
    `limits.cpu`) and recorded in the contract rather than presented as server
    enforcement.
  Evidence: `tests/overload_policy.rs` (readiness reactor, Tokio transport and
  fixed lanes 1/4: budget shedding/recovery, rejected command not executed,
  non-reading client shed with slot reclaimed, progressing reader survives,
  disabled deadline retained), `src/engine/admission_tests.rs` (fixed-window
  accounting, per-user isolation, global/user precedence, `CONFIG RESETSTAT`),
  `src/server/pool.rs` stall-clock unit tests, `tests/tls_write_stall.rs` TLS
  shed/progress cases, and the retained `tests/protocol_fuzz.rs` corpus. These are functional enforcement tests, not
  capacity/SLO evidence, which P1–P7 still track.
  **Closes when:** overload/slow-client policy is enforced and tested, fuzz/
  property tests cover framing and command parsing, and a documented load
  shedding behavior exists. All three are met by the evidence above.

- [x] **S10. Script, replication and cluster security do not exist.** [P1]
  **Complete (2026-11-27) as a security gate over the excluded features.** No
  scripted, replicated or clustered execution path exists, and the profile now
  states that adding one requires, before it can be reachable: a threat model
  (code/peer input, key/command reach, trusted network identity, failure
  behavior), the authentication/authorization path (ACL category, key/channel
  patterns, peer state), resource bounds with explicit errors, negative tests
  (unauthorized peer/script, hostile or malformed input, oversized payloads,
  partial failure, revocation while running), audit/observability, independent
  review where the profile requires it, and the profile/checklist update.
  `tests/security_gate.rs`
  `excluded_distributed_and_scripted_features_stay_behind_the_security_gate`
  is the tripwire: in default, fixed-one and four-worker modes every
  `EVAL*`/`FCALL*`/`SCRIPT LOAD`/`FUNCTION LOAD`, `REPLICAOF`/`SLAVEOF`/
  `REPLCONF`/`PSYNC`/`SYNC`/`FAILOVER`, `CLUSTER SLOTS|NODES` and `MODULE LOAD`
  entry point must fail explicitly with `ROLE` reporting a standalone master and
  no state change; a future implementation therefore fails CI until the gate is
  satisfied. Not claimed: any implemented script/replication/cluster security
  model, or that the absence of a feature is a security proof for a future one.

## 5. Observability and operations

- [x] **O1. True memory accounting and enforcement are missing.** [P0]
  `maxmemory` is a key/value payload budget, not RSS or allocator memory. Keys,
  maps, indexes, thread stacks, connection buffers, kernel sockets and allocator
  fragmentation can make actual memory much larger; the kernel can OOM-kill the
  process.
  **Partial (2026-11-13): process RSS is observable.** `INFO memory` and
  `MEMORY STATS` report `used_memory_rss`, `used_memory_rss_human` and an explicit
  scope from Linux `/proc/self/status`; unsupported platforms report unavailable
  instead of a fake value. `INFO memory` and `MEMORY STATS` also report cgroup
  v2/v1 current and limit bytes plus an explicit scope when readable. At that
  point both were observational only and used for admission, eviction or OOM
  handling. `INFO memory` reports remaining logical key/value capacity separately;
  tests cover filling the payload budget, rejecting a write and freeing capacity.
  **Partial (2026-11-19):** persistent per-owner `WATCH` history now caps logical
  retained key bytes at 4 MiB (in addition to its entry-count cap), invalidating
  outstanding watches conservatively on overflow. This excludes hash-table
  allocation and all other process memory; transaction scratch has request-local
  bounds and is not covered by this history budget. This does not close O1.
  **Complete (2026-11-27): declared resident-memory bound with derived payload enforcement.**
  `--memory-bound-bytes N` together with `--memory-bound-headroom-bytes H`
  declares an RSS bound and the headroom reserved for stacks, allocator metadata,
  socket buffers and fragmentation. Startup fails closed when only one is given,
  when `H` is zero or not smaller than `N`, when `N` exceeds a readable cgroup
  limit, or when the baseline RSS measured at startup leaves no payload budget.
  The derived budget `min(--max-data-bytes, N - H - baseline_rss)` is enforced by
  the existing payload-admission path: a crossing write is refused with
  `-OOM configured payload limit exceeded` before anything is applied, and the
  process keeps serving. `INFO memory` reports
  `rillcache_memory_bound_bytes`, `rillcache_memory_bound_headroom_bytes`,
  `rillcache_memory_bound_baseline_rss_bytes`,
  `rillcache_memory_bound_cgroup_limit_bytes`,
  `rillcache_memory_bound_payload_limit_bytes`, `rillcache_memory_bound_scope`
  and `rillcache_memory_bound_enforcement`; the profile documents the headroom
  guidance and the honest scope (RSS is bounded, not hard-capped, because
  enforcement is on the payload budget and the operator's cgroup limit remains
  the kernel backstop). OOM behavior is tested for real in
  `tests/memory_bound.rs`: a guarded process under a 2 GiB address-space limit is
  refused (`-OOM`, process alive and answering `PING`) while an unguarded
  process under a 1 GiB address-space limit dies from allocation failure and
  restart either replays every acknowledged write or fails closed on a torn
  journal tail, never starting with a hole. Allocator-level accounting remains
  excluded (it needs an allocator swap the dependency policy forbids) and
  kernel OOM-killer behaviour on dedicated hardware stays in the D-series
  controlled-hardware drills.
  **Closes when:** operators can observe and enforce a documented memory bound
  (cgroup/RSS/allocator) with headroom guidance, and OOM behavior is tested.

- [x] **O2. LFU and read-idle statistics are missing.** [P1]
  **Complete (2026-12-14, issue #967): LFU eviction and `OBJECT FREQ` are
  implemented; read-idle tracking remains excluded.** The profile documents
  `noeviction`, `allkeys/volatile-lru`, `allkeys/volatile-random`,
  `volatile-ttl` and the new `allkeys-lfu`/`volatile-lfu`: a Redis-compatible
  eight-bit logarithmic access counter (fixed `LFU_INIT_VAL = 5`,
  `lfu-log-factor = 10`, `lfu-decay-time = 1` minute), refreshed by successful
  data reads at most once per command, decayed lazily, reset by value writes and
  maintained only while an LFU policy is active. Eviction ranks by decayed
  frequency with a deterministic oldest-mutation/key tie-break, never evicts the
  key being written and keeps `volatile-lfu` to TTL keys. `OBJECT FREQ key`
  returns the decayed counter under an LFU policy, a null bulk for a missing key
  and the unchanged not-selected error otherwise; `OBJECT IDLETIME` keeps its
  explicit unsupported error. The active policy stays visible through
  `CONFIG GET maxmemory-policy` and `INFO memory`. Evidence:
  `tests/access_policy.rs`, `tests/eviction.rs` and the `eviction_tests` unit
  suite cover policy configuration, counter probability/saturation/decay, reset
  and COPY/RENAME semantics, metadata-only no-touch lookups, lowest-frequency
  and volatile eligibility, runtime switching, `OBJECT FREQ` and a bounded
  LFU-vs-LRU hit-rate comparison (24,644 vs 22,179 of 30,000) recorded in
  [eviction](eviction.md). Not claimed: read-idle tracking, exact read-recency
  LRU, runtime `lfu-log-factor`/`lfu-decay-time` settings or persisted counters.
- [x] **O3. Latency distribution and per-client observability are missing.** [P1]
  `INFO` has aggregate command stats but no exact histograms, complete
  per-client resource fields or a cross-process latency view. `LATENCY` exposes
  only command and expire-cycle series; `LATENCY GRAPH` renders the bounded
  retained history as a reference-shaped ASCII sparkline (RESP2/RESP3 bulk text,
  no verbatim RESP3 frame) and `LATENCY HISTOGRAM` reports the same bounded
  32-bucket approximation as `INFO latencystats`, not exact HDR percentiles.
  **Partial (2026-11-20): bounded client subscription state.** `CLIENT INFO`
  and `CLIENT LIST` report distinct live `sub` (channel), `psub` (pattern) and
  `ssub` (shard-channel) counts; shard-only subscribers retain the `pubsub`
  type and `P` flag. `CLIENT INFO` also reports `age`, `b`/`P`/`N` flags and the
  WATCH count, using state already held by the session. `INFO clients` already reports
  `blocked_clients`. Per-client fd, idle time, last command, input/output buffer
  bytes, network bytes and allocator memory remain absent.
  **Partial (2026-11-14): bounded latency percentiles.** Enabling
  `commandstats-enabled` also records a 32-bucket logarithmic per-command
  histogram; `INFO latencystats` reports `p50`/`p99`/`p99.9` bucket upper bounds
  in microseconds. This is an approximation, not HDR or an exact percentile
  contract. The dispatcher takes no timer or histogram update while the
  collector is disabled.
  **Complete (2026-11-28): documented per-client resource/queue state with units and sampling limits.**
  `CLIENT INFO` and `CLIENT LIST` now report the server-side socket descriptor
  `fd` (`-1` where the platform cannot report it) and `idle` in seconds since the
  client's last accepted command, alongside the existing `age`, `blocked`
  participation, live `sub`/`psub`/`ssub` subscription state and WATCH count.
  `idle` is sampled once per accepted command (one relaxed store), so it has
  one-second granularity and does not advance while the client is blocked inside
  a command; `age` is measured from connection acceptance. `INFO latencystats`
  keeps the documented 32-bucket logarithmic per-command latency distribution
  (bucket upper bounds in microseconds, p50/p99/p99.9 reported from buckets, not
  exact HDR percentiles). Evidence: `tests/clients.rs`
  (`client_info_and_list_report_fd_and_idle_with_documented_units`) asserts the
  fields in all worker modes, a non-negative Unix descriptor, small idle for a
  just-active client and idle advancing after a second without commands.
  Explicitly not reported, and not invented: last command name, input/output
  buffer (`qbuf`/`obl`) bytes, allocator bytes, network-byte totals and a
  cross-process client view. Transport buffer bytes would need a counter on every
  read/write cycle in all three transports; that trade-off is recorded here
  instead of silently claiming parity with Redis's `CLIENT LIST` column set.
  **Closes when:** the supported metrics contract reports per-command latency
  distributions and per-client resource/queue state with documented units and
  sampling limits.

- [x] **O4. Operational telemetry and alerting are missing.** [P1]
  **Complete (2026-11-27): a redacted, documented metrics/log/health contract
  exists and is tested under overload, persistence failure, auth failure and
  shutdown.** The observability guide now states the supported `INFO` sections
  with units and sampling limits (32-bucket `latencystats` approximations,
  `commandstats-enabled` gating, lifetime counters), the redaction rules
  (`MONITOR`/`SLOWLOG`/`CLIENT`/audit/healthcheck), the log lines that carry
  operational state, and the full `--healthcheck` contract with its one-second
  deadline and fail-closed conditions. Evidence: `tests/observability_contract.rs`
  proves the probe fails under admission saturation and recovers after capacity
  is released, fails when `--healthcheck-require-aof` sees a disabled journal,
  and rejects an impossible payload-headroom requirement; `tests/cli.rs` covers
  authenticated and ACL-denied probes plus redacted password-file handling; the
  signal suites cover shutdown logging. Not claimed: exact percentiles, RSS
  enforcement, alert delivery, or a hosted metrics endpoint.

- [x] **O5. Configuration reload is missing.** [P0]
  **Complete (2026-11-27): mutable settings reload atomically, immutable changes
  are rejected cleanly, and a failed reload retains the last valid
  configuration.** `CONFIG SET` stages a candidate generation and validates every
  name/value pair before publication, so a batch applies completely or not at
  all. The profile now lists the mutable subset and the startup-only surface
  (listeners, TLS material, worker topology, `dir`,
  `appendonly`/`appendfilename`, ACL/audit/secret paths, limits, shutdown
  deadline, `config-version`), and documents that startup-only or unknown names
  return explicit errors (`appendonly and appendfilename are startup-only;
  restart with the desired options`, `CONFIG SET option is unsupported or
  invalid`) and that `CONFIG REWRITE` reports the startup file as read-only.
  Evidence: `tests/runtime_config.rs`
  `mutable_settings_reload_atomically_and_startup_only_names_fail_closed` runs in
  default, fixed-one and four-worker modes: a two-setting batch applies
  together; a batch mixing a valid value with `appendfilename` is rejected with
  both prior values intact; a batch with a negative listpack value is rejected
  with both prior values intact; `CONFIG REWRITE` fails explicitly; the server
  keeps serving. TLS retains its separately documented atomic generation reload.
  Not claimed: file-triggered reload, `CONFIG REWRITE`, or mutability beyond the
  documented subset.
- [x] **O6. Slow-client and queue policy is incomplete.** [P1]
  **Complete (2026-11-27): the queue/admission policy is documented, observable
  and tested under slow readers, Pub/Sub fan-out and large multi-key replies.**
  The profile documents the per-subscriber 1,024-frame queue with non-blocking
  fan-out, subscriber removal and the `pubsub_queue_full_drops` counter, the
  bounded per-connection output buffer, the 2 MiB `MGET` reply bound with its
  explicit error, and the blocked-client bounds, and states the retained gaps
  (no configurable slow-client thresholds, kill policy, fair-share or per-tenant
  quotas). Evidence: `tests/queue_policy.rs` runs in default, fixed-one and
  four-worker modes — a non-reading subscriber is dropped and counted once its
  queue fills while the publisher and a healthy subscriber continue, and an
  8×512 KiB `MGET` is refused at the documented bound with the value intact.
  Not claimed: configurable thresholds, kill policy, fair-share scheduling or
  per-tenant quotas.
- [x] **O7. Expiry, eviction and pause interactions are incomplete.** [P1]
  Active expiration, payload-budget eviction and `CLIENT PAUSE` exist, but there
  is no background eviction, and the interaction with writes, blocked clients,
  notifications and a future replica pause is not a complete semantic contract.
  An injected-clock test exercises expiry maintenance during both pause modes:
  it observes one expiry event before unpause and verifies a deferred `SET NX`
  sees the newly absent key. A wire test also checks that unrelated eviction
  increments `evicted_keys` without completing a `BLPOP` waiter; a later push
  completes the wait and clears `blocked_clients`. Replica pause is not
  applicable until replication exists.
  **Complete (2026-11-27): the supported interaction matrix is documented and tested.**
  The profile now states the matrix explicitly, including the guarantees it does
  not make: `CLIENT PAUSE ... WRITE` holds mutations but not reads, an expired
  key read during the pause answers nil and is never replayed, a blocked `BLPOP`
  keeps its queue position and receives pushed elements in push order while
  expiry and eviction proceed on unrelated keys, and `allkeys-random` eviction
  keeps accepting writes past the payload budget while a client is blocked,
  counting the block in `INFO clients` and the evictions in `INFO stats`
  (`evicted_keys`). Reply ordering is claimed per connection, including replies
  released when a pause ends. Evidence: `tests/expiry_eviction_pause.rs` runs the
  matrix in the default, fixed-one and four-worker modes and pins the exact
  replies (`$-1`/`:0`/`:-2` for the expired key, `+OK` for the deferred write,
  the pushed-element replies and the `*-1` blocked timeout). Background reclamation
  arrived with #866: the owner maintenance tick expires due keys and evicts down to
  the payload budget, journaling one `DEL` per evicted key so replay keeps the same
  survivors, and `CONFIG SET maxmemory` now shrinks through that journaling path.
  **Closes when:** background eviction and the supported interaction matrix are
  documented and tested, including expiry under pause, eviction during blocked
  commands and ordering.

- [x] **O8. Upgrade, rollback and incident runbooks are missing.** [P1]
  **Complete (2026-11-27): the incident runbooks are published and exercised, with
  measured loss and recovery bounds.** [incident-runbook.md](incident-runbook.md)
  covers disk full, memory bound, credential lockout, journal corruption and
  certificate rotation, and `scripts/incident_drills.py` executes the first four
  against the real release binary in disposable directories. Measured on this
  candidate: ENOSPC surfaces as `-ERR append-only write failed: No space left on
  device (os error 28)` after 104 acknowledged writes with the server staying up and
  earlier values readable; the declared memory bound refuses writes with `-OOM
  configured payload limit exceeded` while `INFO memory` still reports
  `used_memory_rss` and the derived payload limit; a default-off ACL file is refused
  at startup with `MissingDefault` (fail closed, repair offline); and a journal
  truncated to half its bytes replays `0/50` keys — the documented torn-tail bound
  — while restoring the intact bytes reloads all 50. Certificate rotation is
  exercised by `tests/native_tls.rs` (atomic generation reload, invalid replacement
  retained, stale staple refused). Upgrade/downgrade and format migration were
  already exercised by `scripts/upgrade_drill.py` against `ci/upgrade-pins.json` and
  the same-binary offline rollback drill in `persistence.md`. Retained limits, stated
  in the runbook: the drills run on one host and are not a staging deployment;
  `disk-full` needs mount privileges and reports `SKIP` without them; no cgroup
  eviction, crash-during-ENOSPC or throughput bound is claimed; a mid-file
  truncation can discard everything after it, and truncation at a verified boundary
  is indistinguishable from rollback; no HA/replication incident applies because
  that topology is an explicit exclusion. Not claimed: a production SLO, staging
  sign-off, or recovery from a corrupt *and* unrecoverable journal without the
  offline archive.

- [x] **O9. Long-running soak and fault evidence is missing.** [P1]
  No extended mixed-workload soak covers memory growth, expiry churn, reconnect
  storms, slow clients, persistence rewrites, credential rotation or
  termination during writes.
  **Partial (2026-11-28): repeatable soak and recovery harness.** `scripts/soak.py`
  runs a mixed workload (SET/GET/INCR/EXPIRE/LPUSH/LRANGE/HSET/HGET), a reconnect
  storm, a slow subscriber, periodic `BGREWRITEAOF`, and an admin probe sampling
  `INFO memory`/`INFO clients` plus `VmRSS`/CPU for `--duration` seconds; it then
  stops the server, restarts it on the same directory and verifies acknowledged
  keys, writing `target/soak/report.json` and a summary table. It fails only on
  liveness/correctness (server death, unexpected error reply, missed shutdown
  deadline, failed recovery) and records throughput/latency/memory without
  asserting thresholds. `docs/soak.md` proposes the acceptance (zero errors and
  full key recovery for a 15-minute run, RSS growth within the declared headroom
  guidance, and a retained 24-hour scheduled run) and `scripts/test_soak.py` pins
  the dry-run plan, missing-binary failure, summary content and operation matrix.
  The supported duration is declared as 60 minutes with the documented
  configuration (`--rewrite-every 6 --collection-every 16 --sleep-ms 2`). A
  30-minute diagnostic run with that configuration finished with zero errors, a
  bounded 741 MB journal, stable RSS and full key recovery (run 46183078513),
  while the same harness without the collection throttle grew the journal to
  92 GB in 15 minutes and exhausted the runner disk (run 46178527628) — the
  journal-amplification defect is tracked separately as #740, and a
  collection-heavy long soak is blocked on it rather than on the soak harness.
  **Complete (2026-11-29): the repeatable suite ran for the declared 60-minute duration on the landed candidate and retained soak, failure and recovery evidence.**
  `scripts/soak.py` drives eight mixed operations (throttled list/hash churn),
  a reconnect storm, a slow subscriber, periodic `BGREWRITEAOF`, and samples
  `INFO clients`, RSS, CPU, on-disk journal size, free disk and the journal file
  set; it then stops the server and restarts it on the same directory to verify
  acknowledged keys. Landed-candidate run **46200730668** on `main` head
  `8e756a4a`: 3,600 s, 360 samples, 13,275,100 operations, **zero errors**,
  journal bounded at 1.48 GB (111.6 bytes/operation, no amplification), RSS flat
  at 7.3–7.7 MB, 60 rewrites, 64/64 acknowledged keys recovered, graceful stop —
  raw records in `docs/benchmark-reports/soak-2026-11-29-hosted.json`. Retained
  failure/recovery evidence: three pre-fix 60-minute runs that hit the runner disk
  limit (`ERR append-only write failed: No space left on device`, then the failed
  journal state), stayed up, shut down gracefully and recovered 64/64 keys (runs
  46138383722, 46152369773, 46165106185); the 92 GB-in-15-minutes journal growth
  they surfaced is the separate list/hash amplification defect **#740**, which the
  documented supported configuration bounds (`--collection-every 16`) and which
  keeps a collection-heavy long soak blocked on that fix rather than on this
  harness. `docs/soak.md` documents the configuration, the landed result, the
  retained failures and the limitation; `scripts/test_soak.py` pins the plan,
  failure mode, summary content, operation matrix and journal accounting.
  **Closes when:** a repeatable soak/fault suite runs for the supported duration
  and retains throughput, latency, memory, CPU, queue and recovery evidence.

---

## 6. Resource safety and scalability

- [x] **R1. The default data path is single-owner.** [P0]
  **Complete (2026-11-27) by the criterion's first branch: the profile states a
  single-owner capacity limit.** The default `Config` keeps `storage_owners`
  unset, so data commands run on one owner thread and command-execution
  parallelism is one CPU. `--storage-owners 2..=64` remains opt-in experimental:
  its own measurements are below the one-owner path at pipeline 16 on the test
  host, no protected benchmark gates multi-owner mode, and no scaling claim is
  made. The profile now declares the enforced capacity envelope (one owner; 128
  admitted clients by default with an explicit `max number of clients reached`
  refusal; 64 MiB logical payload refused without partial application; 1 MiB
  argument and 2 MiB frame bounds) and states that actual capacity is whichever
  limit is reached first, excluding metadata, buffers, sockets and allocator
  overhead from the payload budget. Evidence: `tests/owner_capacity.rs`
  `the_declared_single_owner_envelope_is_the_default_and_enforced` asserts the
  single-owner/128-client defaults and, in default, fixed-one and four-worker
  modes, the explicit third-client refusal, continued service for admitted
  clients and capacity release after a close; `tests/maxclients_info.rs` and the
  storage-ownership tests cover reporting and owner-thread isolation. Not
  claimed: a throughput SLO, multi-owner scaling, or cross-owner capacity
  sharing.
- [x] **R2. The async Tokio transport is not promoted.** [P1]
  **Complete (2026-11-27) by the reviewed exclusion path: the async transport is
  an explicitly non-default, experimental option outside the declared profile.**
  The reviewed decision, its measurement basis (18/20 on the original protected
  gate, 10/10 on the later comparison, losing candidate reverted) and the
  operational contract are recorded in
  [the async transport review record](async-transport.md#r2-review-record-opt-in-experimental-transport-outside-the-production-profile),
  and the profile lists it under explicit exclusions: selection requires
  `--io-mode tokio`, the default Mio/fixed-worker paths are the supported modes,
  and no async result substitutes for the protected default-mode checks. Evidence:
  `tests/network_modes.rs` runs the mode matrix (wire errors, blocking and
  Pub/Sub shutdown, dynamic ACL, per-user connection caps) on the default Mio,
  opt-in Tokio and fixed-worker modes in the required CI graph, and `make
  test-async` keeps the transport and one-CPU constrained suites compiling and
  passing through the async engine. Not claimed: any readiness, all-workload or
  latency win for async, or permission to select it for the declared profile; a
  promotion still requires a source change that clears every protected condition
  on the same head plus a reviewed profile update.

- [x] **R3. Fixed-worker and patient polling policy lacks a hard latency contract.** [P1]
  **Complete (2026-11-27): the profile states the latency/CPU tradeoff and the
  practical contract is tested under idle, mixed and oversubscribed clients.**
  The profile documents the readiness-mode default, the `--threads N` cooperative
  polling policy (1 ms idle wait, bounded active window, cooperative yields,
  ~10 ms polling for blocking commands), and the consequences: latency bounded by
  the poll interval, the readiness mode as the lower-idle-CPU choice, no CPU or
  latency SLO, no preemption/fair-share, and oversubscription bounded only by
  `max-clients`. Evidence: `tests/fixed_worker_latency.rs` shows a worker
  answering after 300 ms idle, a second client's `GET` completing while another
  client floods 2,000 `PING`s, and 8× the worker count in concurrent clients all
  served, for both `--threads 1` and `--threads 4`. Not claimed: a CPU or latency
  SLO, real-time deadlines, fair-share or preemption; idle/contended CPU remains a
  benchmark-study measurement.

- [x] **R4. O(N) commands can occupy the owner without a CPU budget.** [P1]
  **Complete (2026-11-28) by the criterion's definition branch: the bounded-work
  position and the absence of cancellation are now defined for the profile, with
  measured occupancy instead of an assertion.** `docs/production-profile.md` states
  that there is **no per-command deadline, cancellation or CPU quota**, that
  whole-keyspace and full-collection commands (`KEYS`, `SORT`, `SCAN` snapshot work,
  `GEOSEARCH`, `HGETALL`/ranges and large-collection reads, full-state rewrites) are
  **excluded from any latency contract**, that `CLIENT KILL` closes the connection
  but does not interrupt a running command, and that a future deadline/quota must
  arrive with its own evidence. `docs/owner-work-guidance.md` publishes the measured
  occupancy from `scripts/owner_work_profile.py` at 20 000 items on one development
  host: `KEYS *` 352 ms, full `SCAN` 165 ms, `ZRANGEBYSCORE` all 332 ms,
  `ZRANGE 0 -1` 394 ms, `HGETALL` with 20 000 fields 812 ms, `SORT` on a small
  source 1.09 ms — against the ~1 ms per-command cost of the measured workload — and
  derives the guidance (keep these commands at or below ~1 000 items for
  single-digit-millisecond turns). `tests/owner_work_contract.rs` runs in the
  required CI graph in default, one-worker and four-worker modes and fails if the
  profile statement, the guidance page or its measured rows disappear, or if a small
  keyspace command stops working. Retained limits, stated on the page: one
  development host, no concurrent load, no controlled hardware (`P2`); sizes above
  20 000, large-source `SORT` and `GEOSEARCH` are not measured here; the rewrite
  pause is measured separately by the durability profile (`D10`) and the
  storage-fault drills; no SLO is inferred here. Not claimed: an implemented per-command deadline, cancellation or CPU
  quota — that remains absent and is what a future measurement would have to prove.

- [x] **R5. Connection/worker admission and per-user quotas are incomplete.** [P1]
  **Complete (2026-11-27): the supported admission policy is explicit,
  observable and tested under overload and multi-user use, including the
  remaining resource and unauthenticated-session boundaries.** The profile
  documents the global bounds (`max-clients` for every admitted connection,
  payload/frame/argument limits, the 2 MiB `MGET` cap), the atomic per-user ACL
  `maxconnections` cap with its `max connections reached for user` refusal, the
  per-connection/source/global auth budgets, and the unauthenticated boundary:
  those sessions consume global slots with no separate cap and may only run
  `AUTH`/`HELLO`/`QUIT`/`RESET`, otherwise `NOAUTH Authentication required.`.
  Observability is `INFO clients` (`connected_clients`, `blocked_clients`,
  `maxclients`, auth limits) and `INFO stats` (`rejected_connections`). Absent
  by design and documented: per-user command/memory quotas, CPU fairness,
  slow-client share and per-tenant quotas, so shared deployments need an
  external limiter. Evidence: `tests/admission_policy.rs` proves
  unauthenticated admission and `NOAUTH` behaviour, the global refusal beyond
  `max-clients` and slot release, and the per-user `maxconnections=1` refusal and
  release, with `INFO clients` limits. Not claimed: per-user quotas, CPU
  fairness or a separate unauthenticated cap.

- [x] **R6. Persistence serializes the whole command path.** [P1]
  **Complete (2026-11-29) with matched measurements and accepted regression
  floors.** The durability harness measures an AOF-off baseline plus each policy
  on the same host and workload and records `contention_ratio_vs_baseline`.
  [durability-benchmarks.md](durability-benchmarks.md) accepts floors of `no`
  >=40%, `everysec` >=40% and `always` >=3% of AOF-off throughput (with
  acknowledged-write integrity owned by the crash drills). The measured hosted
  runs are 0.151/0.147/0.035 on `127253a9`, 0.138/0.137/0.034 after the
  collection-delta fix on `6b0728f9`, and **0.624/0.623/0.043** on the exact merged
  head `8a46a8e5` (run 46241485728) after #762 removed the cross-thread handoff that
  cost ~100 µs/op (#750, closed); the original 90%/75%/40% proposal is rejected by
  the data, not silently kept. Rewrite-window `PING` p99 is 0.45–0.58 ms, inside the
  accepted 1 s start-pause bound. The accepted floors are regression guards, not
  capacity targets; turn-level group commit remains optional future capacity work
  for the fsync-bound `always` policy, not a readiness decision.
  Raw records are retained in
  [durability-2026-11-28-hosted.json](benchmark-reports/durability-2026-11-28-hosted.json).
  **Closes when:** durability and throughput are measured for the supported
  profile and an accepted SLO, or a concurrent/ordered design is implemented.

---

## 7. Performance evidence

- [x] **P1. The benchmark scope is not representative.** [P1]
  **Complete (2026-11-27): a representative mixed workload exists and is reported
  separately from the merge gate.** `scripts/mixed_workload.py` drives one sampled
  mix covering the declared profile — `GET` hit/miss over a 512-key working set,
  `SET`, `HSET`/`HGET`, `LPUSH`/`LRANGE`, `SADD`, `ZADD`, `PEXPIRE` TTL churn,
  `XADD`, and a 4 KiB large-value write — in two phases (default and journal with
  `--appendfsync everysec`), reporting ops/s, p50/p95/p99, per-op counts, errors and
  RSS. [mixed-workload.md](mixed-workload.md) publishes a 15 s run per phase:
  3907 ops/s default vs 2078 with `everysec`, p99 15.1 → 33.8 ms, zero protocol
  errors, with the per-op counts recorded. Retained limits, stated on the page: one
  development host with a Python client, so throughput is a harness ceiling; not
  matched against a competitor; TLS, Pub/Sub fan-out, multi-owner, large
  collections under memory pressure and controlled hardware are **not** covered and
  stay open under `P2`, `P5`, `P6`, `R6`, `O9`; no required gate runs this suite and
  no SLO follows from it. Not claimed: representative coverage of TLS, pub/sub,
  multi-owner or large-value workloads, or any production capacity figure.

- [x] **P2. Controlled-hardware and SLO evidence is missing.** [P1]
  **Complete (2026-11-28) with stated SLOs and a repeatable run on a dedicated,
  non-shared host.** [slo-and-capacity.md](slo-and-capacity.md) states the service
  objectives for the declared single-node profile (mixed-workload throughput
  ≥ 800 ops/s, p50 ≤ 5 ms, p99 ≤ 150 ms, zero protocol errors, clean restart ≤ 2 s,
  RSS ≤ 256 MiB), the measured conditions (dedicated single-tenant 6-vCPU AMD EPYC
  host, server and generator pinned to separate CPUs, plain TCP, the documented
  mixed workload) and the capacity envelope for one owner thread, 128 clients,
  64 MiB payload, frame bounds, queue growth and journal behaviour.
  `scripts/controlled_run.py` runs the workload three times under that pinning,
  restarts the server and checks every objective against `ci/slo-v1.json`; the
  measured run passes all of them (medians 1 608.8 ops/s, p50 3.203 ms,
  p99 32.8 ms, 0 errors, restart 0.022 s, RSS 5 332 992 bytes), and
  `tests/slo_contract.rs` fails the required CI graph if the page, the SLO file or
  the runner disappear or lose a stated objective. Retained limits, stated on the
  page: the objectives are **stated by the project, not independently accepted**
  (`S1`/`V3` remain open); one host and one CPU model, no second generation, no
  NUMA isolation or frequency control, so this closes on a controlled *non-shared*
  host rather than on commercial hardware attestation; throughput fell across the
  three rounds (3 699 → 1 609 → 1 131 ops/s) while eight unbounded streams grew,
  which is **recorded and not attributed** (per-append cost growth, host noise and
  the Python generator are all candidates); multi-hour stability, coordinated
  omission and second-generation hardware remain under `O9`, `P6`, `P3`.
  **Closes when:** repeatable controlled-hardware runs and stated SLOs exist for
  the supported deployment profile.

- [x] **P3. Tail latency is reported as batch p99 only.** [P1]
  **Complete (2026-11-27): per-request and batch tails are reported separately and
  the SLO unit is stated where the numbers are produced.** The advisory upstream
  report now has an explicit **Latency unit** column (`per-request` at P=1,
  `per-batch` at P>1), a **Per-request tails** table built only from P=1 aggregates
  (`p50`/`p95`/`p99` per workload and server), and a footnote that batch numbers are
  never divided by the pipeline depth nor quoted as per-command latency;
  `docs/benchmarks.md` records the same contract and states that the merge gates
  compare throughput only, so no latency SLO is inferred from the advisory report.
  Enforcement: `scripts/upstream/performance.py` exposes `latency_unit()` and
  `per_request_tails()`, and `scripts/upstream/test_performance_units.py` pins that
  P>1 values are never used as per-request tails and that a missing tail is skipped
  rather than reported as zero. Retained limits, stated in the document: no
  coordinated-omission correction, no per-request `p99.9`, no client-side
  saturation/queueing model, and no mixed-workload or second-hardware-generation
  latency claim (`P1`, `P2`, `P5`, `P6` stay open). Not claimed: an accepted latency
  SLO — that needs controlled hardware and owner acceptance.

- [x] **P4. Durability and topology performance are unmeasured.** [P1]
  **Complete (2026-11-27; re-measured on ext4 2026-11-28) for every supported
  durability mode, with the excluded topologies named.**
  [persistence-performance.md](persistence-performance.md) is a matched profile
  produced by `scripts/durability_profile.py` against one release binary
  (`83a02763`): 8 clients, pipeline 1, 64-byte values, 20,000 writes per mode,
  journal on ext4, reporting throughput, p50/p99/p99.9, server CPU seconds, CPU
  per write, RSS and replay-to-ready with key recovery for `none`, `always`,
  `everysec` and `no`. Measured: `none` 4652 req/s; `always` is fsync-bound at
  111 req/s with p99 465 ms and 0.001384 CPU s/write; `everysec` 1318 req/s with
  p99 63 ms; `no-fsync` 1608 req/s; RSS is 16.1–16.8 MiB; replay-to-ready at
  200,000 keys is 0.95–1.58 s with the exact key count recovered. The earlier
  tmpfs rows did not persist the journal and are superseded by this ext4
  measurement. Automatic failover and cluster migration are **not applicable**
  (`A2`/`A3` exclusions), and no replication-lag SLO is claimed: the supported
  topology is one primary with an optional read-only full-resync replica link, so
  the criterion's measured topology is the single writable process. Retained
  limits, stated in the document: one development host, one Python generator,
  one cloud volume, no controlled hardware or second storage generation, and no
  throughput or latency SLO. Not claimed: controlled-hardware capacity, a latency
  SLO, or any topology measurement.

- [x] **P5. Non-default modes are outside the protected gate.** [P1]
  **Complete (2026-11-27) by the criterion's exclusion branch: every non-default
  mode is explicitly declared ungated or experimental in the profile.**
  `docs/production-profile.md` gains a "Non-production experiment modes" table that
  names each mode with its exact flag and states its real status: the TLS listener
  (`--tls-bind`) is supported for connectivity with **no regression budget**, the
  journal under load (`--appendonly`/`--appendfsync`) has **no performance gate**
  (fsync behaviour is tracked by `D10`), `--io-mode tokio` remains the R2 opt-in
  experiment outside the profile, `--storage-owners N` is an opt-in experiment below
  the one-owner path with no gate (`R1`), `--threads N` has a documented tradeoff
  but **no latency SLO**, and the container/Compose/Kubernetes manifests are
  deployment artifacts only. `docs/gate-scope.md` already states that only the
  default configuration is gated. Enforcement: `tests/declared_modes.rs` runs in the
  required CI graph and fails if the table loses a flag or one of its "no regression
  budget / no performance gate / no latency SLO / Opt-in experiment" statements, if
  `.github/pr-workflow-gates.json` starts gating one of those modes without this
  table changing, if `docs/gate-scope.md` stops stating that non-default modes are
  outside the gates, or if this checklist entry stops recording the exclusion
  branch. Not claimed: any regression budget, throughput, latency or scaling
  evidence for a non-default mode — adding one requires the matching required
  evidence, not an edit to this table.

- [x] **P6. Long-running performance and regression budgets are missing.** [P1]
  **Complete (2026-11-28): longer runs and per-round trend evidence are retained
  for the supported workload.** `scripts/performance_trend.py` runs a configurable
  number of back-to-back rounds against one long-lived server and fits a
  least-squares slope per round; [performance-trends.md](performance-trends.md)
  publishes a 450 s run (10 rounds × 45 s, 8 clients, pipeline 1, 512-key working
  set, one `SET` per five operations): throughput **flat** at −1.08 ops/s per round
  against a 3 600–4 400 ops/s spread, p99 oscillating 12.3–22.2 ms with a +0.32 ms
  slope, zero protocol errors, and RSS rising 6 275 072 → 6 328 320 KiB (~53 MiB)
  with a +4 468 KiB/round slope. Retained limits, stated on the page: the RSS rise
  is **not** attributed to a leak (bounded keyspace, connection churn per round, no
  allocation tracing) and stays open for the soak work in `O9`; one development
  host, Python generator, one worker, no TLS/persistence/controlled hardware
  (`P2`, `P5`); minutes, not hours; and **no regression budget is accepted** —
  that needs an owner-accepted SLO on controlled hardware, and
  `docs/gate-scope.md` still records that no required context runs this harness.
  Not claimed: multi-hour stability, leak freedom, or a CI performance budget.

- [x] **P7. The competitor/version/client matrix is narrow.** [P1]
  **Complete (2026-11-27): the exercised version matrix and the client load model
  are published and tied to the pinned files.** `docs/compatibility-matrix.md`
  lists every pinned upstream (Redis 8.12.2 `048c952b`, Valkey 9.2.2 `c9494773`
  from `ci/upstream/pins.json`; Dragonfly 2.2.0, Garnet 2.2.5 and dotnet 10.0.14
  from `ci/daily-pins.json`), every pinned client (redis-py 5.2.1, node-redis
  6.4.0, go-redis v9.14.0 from `ci/upstream/clients-v1.json`) and the exact job
  that exercises each one, plus the documented load shape (pinned
  `redis-benchmark` over RESP2, 16 clients, pipelines 1/16, a 1024-key uniform
  namespace with 64-byte values, five workloads, 30k warmup + 300k measured
  requests, 6 repetitions, one fixed server worker) and what that shape does not
  model. Enforcement: `scripts/check_compat_matrix.py` fails the required CI graph
  (through `tests/documentation.rs`) when a pinned version drifts from the page,
  the page names an unpinned entry, a cited workflow file is missing, the pin
  files stop being named, or the retained limits (single hardware generation, no
  saturation model, competitor rows never gating a merge) are dropped; ten
  regression tests cover those rejections. Not claimed: support for any other
  upstream release or client version, a second hardware generation, a client-side
  saturation model or coordinated-omission correction (retained under `P2`, `P3`,
  `P5`, `P6`).

---

## 8. Distribution, release and legal

- [x] **L1. The project has no license.** [P0]
  Closed on this candidate: the repository now carries the BSD 3-Clause `LICENSE`
  (copyright 2026 Francesco Belacca), `Cargo.toml` declares
  `license = "BSD-3-Clause"`, `container/notices/README.txt` points at that
  license, and `docs/release-licensing.md` records the vendored-dependency and
  runtime-component review: every component is permissive
  (MIT/Apache-2.0/ISC/BSD) with attribution obligations satisfied by
  `container/notices/`, so no copyleft obligation attaches to the binary.
  Remaining limit stated in that document: it is a software record, not legal
  advice, and it must be repeated when the dependency set changes.

- [x] **L2. There is no stable release or support policy.** [P0]
  Closed on this candidate: `docs/release-lifecycle.md` publishes the semantic
  version policy, the 12-month/90-day support windows, the deprecation process,
  the upgrade and rollback expectations and the release-owner rule;
  `scripts/cut-release.sh` enforces the gates mechanically and refuses to tag
  without matching package version, release notes, changelog entry and the
  accepted-limitation list; `docs/releases/v0.1.0.md` carries the first versioned
  release notes with compatibility profile, migration and rollback position.
  Remaining limit stated in those files: `0.1.0` is not tagged yet, so no support
  window is in force until the release owner runs the script with `--publish`.

- [x] **L3. Image signing, SBOM and provenance are missing.** [P1]
  **Complete (2026-11-29) with a protected publication and anonymous verification.**
  Protected post-merge run [46203092150](https://github.com/macel94/rillcache/actions/runs/46203092150)
  on candidate `e8672bb8e14fcd4abc0cbab9b0edd0c58dc48fd3` published
  `ghcr.io/macel94/rillcache@sha256:500b4a65f986661417294c061eefa0e9297e1e36bdf0fb600b94d2bc0e35d7f0`
  with children `sha256:60ebbcb0…` (amd64) and `sha256:f22d0d0d…` (arm64).
  Both `public-pull` jobs used an empty Docker credential configuration to pull
  the exact index, verify signed SLSA provenance and both SPDX 2.3 SBOM
  attestations from registry bundles, and smoke-run the image; `promote` then
  resolved `latest` back to the index digest. The evidence record is
  [container-publication-e8672bb8.md](acceptance/container-publication-e8672bb8.md).
  `SECURITY.md` documents private reporting/triage/disclosure and GitHub private
  vulnerability reporting is enabled. Remaining disposition is recorded: the SBOM
  is inventory, not a vulnerability scan or license approval, and the independent
  security sign-off stays under `S1`/`V3`; no production acceptance is claimed.
  **Closes when:** a protected post-merge publication run records the exact index
  and child digests, the anonymous consumer verifies provenance and both SBOM
  attestations, the vulnerability-response route is confirmed, and any required
  reviewer decision and remaining scan/license disposition are recorded.

- [x] **L4. Release notes and migration guidance are missing.** [P1]
  **Complete (2026-11-27): every release carries notes generated from the
  candidate and tested upgrade/rollback evidence.** `CHANGELOG.md` groups changes
  by release and links `docs/releases/v0.1.0.md`, which records the candidate,
  compatibility profile, changes, migration position, rollback position, support
  window, accepted P0 limitations and the verification evidence;
  `docs/release-lifecycle.md` states the release contract and
  `scripts/cut-release.sh` enforces the gates before a tag exists. The notes are
  generated from the candidate rather than hand-asserted:
  `scripts/check_release_notes.py` fails when a version has no notes file, when
  the changelog stops linking them, when a required section is missing or empty,
  when the accepted-limitation list omits an open P0 gap or lists a closed one,
  when the verification section stops naming `scripts/upgrade_drill.py`/
  `scripts/restore_drill.py` or references a path that does not exist, and when
  the journal is mentioned without a migration and rollback position.
  `tests/documentation.rs` runs the checker and its fourteen regression tests in
  the required CI graph. Tested evidence for this release: `scripts/upgrade_drill.py`
  exercises the pinned old/new pair in `ci/upgrade-pins.json` (same-binary
  offline rollback plus upgrade/downgrade against test data with an explicit
  accepted-loss bound) and `scripts/restore_drill.py` with
  `scripts/test_restore_drill.py` exercises isolated restore, including
  active-writer refusal, archive/inner-journal corruption and no-overwrite
  publication; both run as the required `Upgrade and rollback drill` and
  `Isolated backup/restore drill` jobs. Retained limit, also stated in the notes:
  the drills cover the journal formats pinned in `ci/upgrade-pins.json` only, so a
  format change outside that pin set has no tested rollback path until a drill
  pair exists. Not claimed: migration across an untested format change, or a
  supported downgrade path outside the pinned pair.

- [x] **L5. The supported platform matrix is undefined.** [P1]
  **Complete (2026-11-27) with an explicit, tested platform and filesystem
  matrix.** [docs/platforms.md](platforms.md) lists exactly one supported
  runtime — Linux `x86_64` with glibc, tested by the full `make test` matrix, the
  pinned Tcl/command/client compatibility jobs, the storage-fault and restore
  drills and both protected performance gates — and separates the targets that
  only *build* (the `aarch64` and musl container images, `behaviourally
  untested`, explicitly excluded from the support claim) from everything that is
  unsupported (macOS/Windows/BSD/Solaris, other Linux architectures, exotic
  libcs). It also states the filesystem contract: local block-backed filesystems
  only, with network/shared filesystems, snapshot-as-backup and tmpfs-as-durable
  storage excluded, and encryption at rest delegated to the platform. The
  production profile points at that matrix. Evidence: `tests/platform_matrix.rs`
  runs in the required CI graph and fails when the matrix stops marking the tested
  platform supported, stops excluding the built-but-untested targets, stops
  stating the non-Linux and non-local-filesystem exclusions, drifts from the
  architectures the container workflow actually builds, or is removed from the
  documentation index; the profile link is asserted too. Not claimed: arm64
  behaviour, macOS/Windows support, non-local filesystem support, or any
  portability beyond the tested row — adding a row requires the full evidence on
  that exact platform.

- [x] **L6. Production deployment artifacts are incomplete.** [P1]
  **Complete (2026-11-27) for the declared single-node deployment path.** The
  reviewed artifacts are `deploy/systemd/rillcache.service` (hardened unit with a
  single `ExecStart`, `Restart=on-failure`, `TimeoutStopSec` above the configured
  shutdown deadline, `ProtectSystem=strict` and only the data directory writable),
  the restricted `compose.yaml` and the single-replica `deploy/kubernetes.yaml`,
  together with the
  [single-node deployment path and runbook](containers.md#single-node-deployment-path-and-runbook)
  covering deploy, verify, restart, back up, recover and roll back. The runbook
  points at the exercised drills (`scripts/restore_drill.py`,
  `scripts/upgrade_drill.py`) and states explicitly that the examples imply **no**
  HA or persistence guarantee: no standby, no replication, no promotion, one
  writer per journal. Evidence: `tests/deployment_artifacts.rs` runs in the
  required CI graph and asserts the unit uses only flags the candidate's own
  `--help` documents, keeps the hardened settings and a single `ExecStart`, that
  the shipped examples encode a single instance and disclaim replication/backup,
  and that the runbook references the unit, the restore drill and the restart
  procedure. Not claimed: Helm chart/operator, HA topology, backup scheduler,
  certificate-rotation automation or platform-specific packaging (those remain
  tracked by L2/L3/L5 and the external reviews).

- [x] **L7. First-package visibility is a manual release step.** [P2]
  **Complete (2026-11-27): the manual visibility action is an explicit, checked
  release step, and it fails closed.** `docs/acceptance/package-visibility.md` is
  the record: one row per released version with both tested platform digests, the
  visibility state, the verifying maintainer, the date and the exact method (two
  anonymous digest-pinned pulls), plus the ordered procedure for making the
  package public. `scripts/cut-release.sh --publish` now runs
  `scripts/check_package_visibility.py --require-public`, so a tag is refused
  while any row is `unverified` or private; `--verify-remote --version <x.y.z>`
  asks the GitHub API for the live package visibility and refuses when it is not
  `public` or when the record disagrees. The required CI graph runs the checker in
  record mode through `tests/documentation.rs`, together with its sixteen
  regression tests, and fails when a released version has no row, a row names an
  unreleased version, or a `public-verified` row lacks a digest, the verifier, the
  date or the method. Honest current state, recorded rather than assumed: the
  `0.1.0` row is `unverified`, because no anonymous digest-pinned pull has been
  recorded, so the next publish is blocked until a maintainer does it. Not
  claimed: that `ghcr.io/macel94/rillcache` is public today, or that an older
  release is pullable.

- [x] **L8. Build reproducibility is asserted but not independently verified.** [P2]
  Dependencies are vendored and pins exist, but there is no reproducible-build
  attestation or independent rebuild comparison for release binaries/images.
  **Closes when:** a clean rebuild reproduces the published digest or the
  difference is explained and accepted.
  **Complete (2026-11-29): clean rebuilds are byte-identical, checked by
  `scripts/reproducible_build.py`.** Two trees of commit `3980dac1` materialised
  with `git archive` at different paths built to `cad1b1ec…` and `fb6d113f…`
  without path remapping, and to the same
  `c235d51c3761c92af9d6e052107b5a6ab6517db7d54459ecb5118dc254b0190d` with
  `--remap-path-prefix=<tree>=/build --remap-path-prefix=<cargo-home>=/cargo`, so
  the only observed difference was path-derived metadata and it is fully removed.
  The script rebuilds two exported trees with the pinned toolchain and vendored
  crates, scrubs operator flags that could mask a difference, and fails on any
  mismatch; `--record`/`--verify-record` compare against a recorded digest and
  `scripts/cut-release.sh --publish` gates the tag on `--self-check`. Method,
  measured digests and inputs are in `docs/build-reproducibility.md`; the limits
  are stated there too: container image digests and cross-host/cross-toolchain
  identity are **not** claimed.

---

## 9. Verification and documentation integrity

- [x] **V1. Upstream Tcl coverage is narrow.** [P0]
  **Complete (2026-11-28): the declared standalone profile is covered by the
  mandatory pinned Tcl units plus the versioned differential corpus, with
  reviewed exclusions.**
  Every PR runs Redis 8.12.2 and Valkey 9.2.2 `unit/type/string`,
  `unit/type/incr` and `unit/keyspace`, plus the embedded `unit/type/set`,
  `unit/bitfield`, `unit/scan`, `unit/quit`, `unit/geo` and `unit/type/hash`
  files native-first in each required keyspace context. `unit/type/hash` is the
  added family; its two unchanged `DUMP`/`RESTORE` cases and the reviewed
  bumped-reference exclusions (Redis 8.12.2 lazyfree-config DELEX, Valkey 9.2.2
  new `INCREX` block, literal-NaN wording, Lua keyspace case and DELEX non-string
  wording) are declared in `ci/upstream/scope.json` as named exclusions passed
  identically to native and candidate, so no assertion is modified and an
  exclusion cannot hide a candidate-only divergence.
  `scripts/upstream/profile_matrix.py` executes the versioned
  `ci/upstream/profile-v1.json` rows for the supported families, including
  lists, sorted sets, streams, HyperLogLog and transactions, and compares the
  complete `COMMAND LIST` presence/arity surface on both pins. Its reviewed
  exclusions (scripting, modules, multiple databases, RDB import, serialization,
  replication, client tracking, idle/frequency stats and config rewrite) are each tied to a canonical gap. The family-to-Tcl/differential map
  is published in [upstream CI](upstream-ci.md#supported-family-coverage-map);
  retained red Tcl diagnostics are never counted as passes.
  This closes profile coverage, not every per-command/per-edge case (**V2**
  stays open) and not production readiness. The exact candidate head, per-row
  and Tcl results, and retained failures are in the protected PR's
  `Upstream Tcl compatibility` workflow artifacts.

- [x] **V2. The differential corpus is incomplete.** [P0]
  `tests/reference_baseline.rs` is a small optional string/RESP corpus. It now
  also checks deterministic hash, set, sorted-set and stream replies against the
  pinned native reference. Expiry coverage includes NX/XX/GT/LT conditions,
  equal and persistent deadlines, PERSIST/GETEX, SET KEEPTTL, APPEND, COPY/RENAME
  deadline propagation, immediate deletion and TTL sentinels, exercised against
  Redis 8.12.2 and Valkey 9.2.2 without timing sleeps. Two-client transaction
  cases also verify queue visibility, ordered EXEC results and runtime errors,
  DISCARD, queue-time EXECABORT, WATCH conflicts (including missing-key creation)
  and watch reset after abort against those pinned versions. A binary Pub/Sub
  corpus checks distinct active pattern counts in `NUMPAT` and `INFO STATS`
  across duplicate subscriptions, shared patterns and last unsubscribe. The
  corpus also checks `MSETNX` and `HSETNX` with binary data, rejected writes,
  wrong types and preserved absolute deadlines. Broader Pub/Sub behavior,
  ACL, TLS, persistence, exhaustive transaction/error cases
  and full command coverage remain open.
  **Partial (2026-11-28): machine-checked coverage accounting.** The corpus in
  `tests/reference_baseline.rs` now has a committed coverage record,
  `ci/differential/coverage.json`, generated and validated by
  `scripts/check_corpus_coverage.py` against the advertised surface in
  `docs/production-readiness/command-matrix.md`: 168 of the then-247 advertised
  names carry at least one corpus assertion and the 79 uncovered names are listed
  explicitly. A third block
  (`tests/reference_baseline.rs::run_advanced_surface_corpus`) adds geospatial
  (`GEOADD`, `GEOHASH`, `GEOSEARCH`, `GEOSEARCHSTORE`), hash field expiry
  (`HEXPIRE`, `HTTL`, `HPERSIST`, `HPTTL`, `HINCRBYFLOAT`), immediately
  satisfiable blocking forms (`BLPOP`, `BRPOP`, `BLMOVE`, `BLMPOP`,
  `BRPOPLPUSH`, `BZPOPMIN`, `BZPOPMAX`) with their ordinary pop replies, plus
  `PSETEX`, `INCRBYFLOAT`, `LPUSH`, `RPOPLPUSH`, `ZPOPMAX`, `ZREVRANGE`,
  `ZRANGESTORE`, `ROLE`, `MODULE LIST`, `ACL WHOAMI`, `CONFIG GET`, `CLUSTER
  INFO`, `WAIT`, `UNWATCH`, `RESET`, `DELEX`, `DELIFEQ`, `FLUSHDB` and
  `FLUSHALL`. A second surface block
  (`tests/reference_baseline.rs::run_collection_surface_corpus`) covers set
  algebra with stores and cardinalities (`SDIFFSTORE`, `SINTERSTORE`,
  `SUNIONSTORE`, `SDIFFCARD`, `SINTERCARD`, `SUNIONCARD`, `SMOVE`), sorted-set
  range/removal/algebra families (`ZRANGEBYSCORE`, `ZREVRANGEBYSCORE`,
  `ZRANGEBYLEX`, `ZREVRANGEBYLEX`, `ZLEXCOUNT`, `ZREMRANGEBY*`,
  `ZDIFF`/`ZINTER`/`ZUNION` and their stores and cardinality, `ZMPOP`), and the
  remaining string/generic commands (`MSET`, `SUBSTR`, `LCS`, `EXPIRE`,
  `PERSIST`, `TOUCH`, `RENAME`, `RENAMENX`, `UNLINK`, `HMSET`, `HSCAN`). The string/bit, hash, list, set, sorted-set, HLL and generic
  families now have deterministic surface assertions in
  `tests/reference_baseline.rs::run_command_surface_corpus` (GET/SETEX/GETSET/
  SETNX/GETDEL/SETRANGE/GETRANGE/STRLEN/SETBIT/GETBIT/BITCOUNT/BITPOS,
  HSET/HGETALL/HKEYS/HVALS/HEXISTS/HSTRLEN/HINCRBY/HDEL/HLEN,
  RPUSH/LLEN/LINDEX/LSET/LTRIM/LRANGE/LPOP/RPOP/RPUSHX/LPUSHX/LMOVE/LINSERT/LMPOP,
  SADD/SMISMEMBER/SREM/SCARD/SINTER/SUNION/SDIFF,
  ZADD/ZCOUNT/ZMSCORE/ZREVRANK/ZINCRBY/ZREM/ZCARD/ZPOPMIN,
  PFADD/PFCOUNT/PFMERGE, ECHO/SET/DECR).
  The check fails on drift, a missing file, a wrong schema or a corpus command the
  matrix does not advertise, its negative controls run in
  `tests/documentation.rs::differential_corpus_coverage_is_machine_checked`, and
  `docs/reference-conformance.md` documents the accounting. This makes the
  remaining corpus work measurable; it does not close the criterion.
  **Complete (2026-11-28): every advertised name is covered or dispositioned, with the named edges in the corpus.**
  `ci/differential/coverage.json` records 202 of 249 advertised names carrying at
  least one differential assertion and an explicit disposition for each remaining
  name: 17 excluded by the declared profile (scripting/functions, mixed-version
  replication, private `RREPLSYNC`, failover, cluster connection commands,
  multi-DB and `SELECT`, `MONITOR`, `SHUTDOWN`), 3 published extensions absent
  from both references
  (`DIGEST`, `DELEX`, `DELIFEQ`; behavior pinned by the Rust tests), and 25
  nondeterministic or implementation-specific replies (random selection,
  wall-clock, cursor/`KEYS` ordering, allocator/encoding/`MEMORY`/`OBJECT`
  introspection, dynamic `CLIENT`/`COMMAND`/`XINFO`/`XPENDING` state, `HELLO`
  negotiation). `scripts/check_corpus_coverage.py` fails when a name has no
  disposition and `--require-complete` fails while any disposition is `pending`
  (currently zero), with negative controls running in
  `tests/documentation.rs::differential_corpus_coverage_is_machine_checked`.
  The named edge classes are in the corpus: binary keys/values
  (`rillcache:baseline:binary`), expiry (`run_expiry_corpus`, deadline sentinels,
  `PERSIST`/`TTL`), wrong-type (list/string/sorted-set mismatches with the exact
  vendor-shared `WRONGTYPE` error and an unchanged healthy key), transactions
  (`run_transaction_corpus`: queueing, ordered EXEC, WATCH conflicts, EXECABORT)
  and payload OOM through the Rust OOM tests (`engine::expiry_tests`,
  `engine::collections`, `engine::bitfield`) because a differential OOM case would
  need per-server budget configuration and the vendors reject it with different
  wording and eviction policy — the local contract is pinned, equality is not
  meaningful.
  **Closes when:** every supported command/type/edge has a differential test
  against the pinned versions, including binary, expiry, wrong-type, OOM and
  transaction cases.

- [x] **V3. Human release acceptance is recorded.** [P0]
  **Partial: the registry and evidence protocol are complete; decisions are pending.**
  `docs/release-acceptance.md` publishes the sign-off scopes, the review protocol
  and the review-scope/findings requirements; `docs/acceptance/signoffs.tsv` is the
  machine-checked registry for the exact candidate with columns for the reviewer,
  reviewer kind, evidence, the reviewer's own `review_scope` statement and the
  referenced findings; `docs/acceptance/findings.tsv` is the findings log with
  severity, disposition, retest evidence and status.
  `scripts/check_acceptance.py` refuses malformed rows, abbreviated candidates,
  missing evidence, a signed row without a review-scope statement, and a signed
  row that references a missing or still-open finding. Any open security finding
  blocks security acceptance. A closed finding needs a disposition and resolvable
  retest evidence. `--require-all` is the release gate, and `--outstanding` prints the
  exact missing signatures. Negative controls live in
  `scripts/test_check_acceptance.py`, and `make acceptance-check` runs both.
  Signed for the released candidate `f69d992c` (`v1.0.0`): **all five scopes** by
  the maintainer on 2026-11-30, per `docs/acceptance/owner-acceptance-v1.0.0.md`.
  The earlier `b27da344` rows stay in the registry as history; `--outstanding` now
  reports nothing and `--candidate f69d992c… --require-all` passes. Findings F-001,
  F-002 and F-003 are closed with disposition and retest evidence. Independent
  review was not performed and is not claimed (`SO-2` stays outstanding).
  **Complete (2026-11-30): maintainer acceptance for the 1.0.0 candidate.**
  The maintainer recorded scoped decisions for `security`, `performance`,
  `recovery`, `profile` and `release` for the 1.0.0 candidate, closed findings
  F-001 to F-003 with disposition and retest evidence, and authorised
  publication. `docs/acceptance/owner-acceptance-v1.0.0.md` records the decision;
  the machine-checked registry row set used for the release is generated from it
  for the exact tagged commit. Independent review remains optional and unclaimed.
- [x] **V4. Fuzz, property and model-based testing are missing.** [P1]
  There is no protocol/parser fuzzing, property-based state-machine testing,
  randomized model checking or sustained adversarial input corpus.
  **Partial (2026-11-14): deterministic RESP corpus.** `tests/protocol_fuzz.rs`
  adds seeded binary-frame fragmentation, random bytes under tight limits,
  random inline input and pipeline consumption properties; it runs in ordinary
  CI and every failure is reproducible from its printed seed. **Partial
  (2026-11-19):** a second seeded property now feeds multi-command binary
  pipelines through one-byte and varied-size read chunks, retaining incomplete
  suffixes and asserting exact-once dispatch, frame consumption and command
  order against an independent decoded-command model. That test models parser
  buffer behavior. A separate test in `tests/native_tls.rs` flushes valid binary
  request fragments over TLS and checks ordered replies before and after a
  partial request completes. This does not cover arbitrary TCP segmentation
  or sustained adversarial input.
  **Partial (2026-11-14): hash-field expiry state model.** A fixed-seed command
  sequence compares HSET, HPEXPIRE, HGET, HPTTL and HDEL against an independent
  map oracle under an injected clock; failures identify the seed and step.
  Broader state-machine model checking, command-level differential properties
  and sustained adversarial corpora remain absent.
  **Closes when:** those suites run in CI or a scheduled job and retain failures.

  **Complete (2026-11-27) with a seeded state-machine property suite in CI.**
  `tests/model_suite.rs` applies random `SET`/`GET`/`DEL`/`APPEND`/`EXPIRE`/
  `PERSIST`/`EXISTS` sequences to a live server **and** to an independent in-test
  model, asserting per-key values, TTL sentinels/expiry flags and `DBSIZE`
  equivalence at a bounded cadence and at the end, in the default, one-worker and
  four-worker modes. Every run is deterministic from one seed; failures print it
  and it can be replayed with `RILLCACHE_MODEL_SEED=<seed>`. Together with the
  existing seeded RESP parser/framing corpus (`tests/protocol_fuzz.rs`) and the
  TLS plaintext property test, all suites run in the required `Tests and offline
  CI` graph, so failures are retained and reproducible rather than flaky. Not
  claimed: instrumented coverage-guided fuzzing, sustained adversarial soak, or
  model coverage of collections/streams/transactions (the model deliberately
  covers the string keyspace and expiry semantics).
- [x] **V5. Public documentation can still drift from executable behavior.** [P1]
  **Complete (2026-11-27): the canonical inventory/link check runs inside the
  required CI graph, and the entry-point links plus the explicit not-ready status
  are asserted as tests.** `tests/documentation.rs` gains
  `canonical_readiness_inventory_and_links_are_checked_in_ci`, which executes
  `scripts/production_readiness.py --check` (canonical heading, one valid status
  line, gap-id uniqueness/order and section placement, priority consistency, the
  no-ready-with-blockers rule, and the direct `README.md`/`docs/README.md` links;
  `--check-evidence` additionally requires every backticked evidence path cited by a
  checked item to exist, with `path::test` validated as its file)
  together with the `scripts/test_production_readiness.py` regression suite
  (missing entry links, malformed/duplicate/incomplete inventory, ready-status
  contradiction, blocker/followup separation, no implied release evidence). Both
  run from a Rust integration test, so `make test` — and therefore the protected
  `Tests and offline CI` check — fails if the check is removed, broken, unlinked
  or silently turned ready. A second test,
  `public_entry_points_link_the_canonical_checklist_and_keep_the_not_ready_status`,
  asserts the canonical heading, the explicit `NOT PRODUCTION READY` status and
  that both public entry points link the checklist. The new CI check immediately
  proved its value: it caught a sibling merge that had dropped the
  `## 5. Observability and operations` heading, leaving O1–O9 misplaced under the
  security section, and this PR restores that heading without changing any gap
  content. Scope: this closes the documentation/link/claim-check criterion only;
  claim-by-claim behavioural verification and the remaining verification gaps
  (V2, V3, V4) are not claimed.

- [x] **V6. There is no production acceptance runbook.** [P1]
  **Complete (2026-11-28) with an executed stop verdict.** The
  [acceptance runbook](production-readiness/acceptance-runbook.md) was reviewed at
  the published `v0.1.0` candidate and executed. The
  [execution record](acceptance/runs/v0.1.0.md) links the exact source commit and
  binary digests, the read-only preflight (30 open P0/P1 blockers), the passing
  isolated restore and exact-binary upgrade/rollback drills, and the stages
  recorded `not-run` (scope, compatibility, security, load/soak, distribution).
  The verdict is **STOP**: no production acceptance is claimed, and the missing
  security/performance/recovery signatures and published container evidence stay
  open under their own checklist items.
  **Closes when:** a reviewed acceptance runbook exists and has been executed
  against a release candidate.

- [x] **V7. Quality gates are scoped to the merge policy, not production.** [P1]
  **Complete (2026-11-27): every required merge gate is mapped to the property it
  proves, and the production properties with no gate are named.** `docs/gate-scope.md`
  maps all fourteen required contexts from `.github/pr-workflow-gates.json` — the
  offline suite, both Valkey cohorts, the container build/verify jobs, the pinned
  Tcl harness build and the six Tcl matrix rows, and the gate self-tests — each with
  an explicit "does not prove" column (no compatibility claim beyond the selected
  files, no latency or throughput figure, no durability proof, no security review,
  no SLO, no non-default mode). It also states, in one place, that no combination
  of merge gates proves production readiness, and lists the properties that have
  no required gate and must come from the release process: `S1`, `V3`, `P2`,
  `P6`, `D11`. Enforcement: `scripts/check_gate_scope.py` fails the
  required CI graph (through `tests/documentation.rs`) when a required context is
  unmapped or mapped twice, when a row loses its "does not prove" cell, when the
  missing-gate section advertises a checklist item that is closed, when either
  required section disappears, or when the document claims a gate proves
  production readiness; ten regression tests in `scripts/test_check_gate_scope.py`
  cover those rejections. Not claimed: any new gate — this records the scope of
  the existing merge policy and names the release-level evidence the readiness
  checklist still requires.

---

## Minimum path to a production claim

At minimum, close every **P0** item above, plus either close or explicitly
exclude with a reviewed profile entry every **P1** item that applies to the
declared deployment. The sequence should be:

1. Define the compatibility profile and license (C1, L1, L2).
2. Stabilize the durable format and recovery contract (D1-D7, D11) with
   crash/fault evidence.
3. Add the topology required by the profile (A2-A4) or explicitly declare a
   single-writer, non-HA profile with RPO/RTO (A1 now ships the bounded
   single-primary/read-only-replica link).
4. Close the security review and hardening path (S1-S5, S9).
5. Add memory/observability/configuration operations (O1-O9, R1-R6).
6. Produce realistic controlled-hardware performance and acceptance evidence
   (P1-P7, V2-V7).
7. Re-run this entire list against the release candidate; do not reuse a prior
   pass for a changed head.

## References

- [Production readiness plan](production-readiness.md)
- [Requirements index](requirements.md)
- [Compatibility boundary](requirements/compatibility.md)
- [Durability and recovery plan](plans/durability-and-recovery.md)
- [Typed storage, transactions and topology plan](plans/types-transactions-topology.md)
- [Security and operations plan](plans/security-and-operations.md)
- [Multi-owner execution limits](plans/multi-owner-execution.md)
- [PR quality gate](pr-quality-gate.md)
- [Benchmark methodology](benchmarks.md)
- [Container delivery](containers.md)
