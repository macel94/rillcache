# Bounded stream compatibility

Rillcache stores stream values inside the same key record as strings, so TYPE,
EXISTS, DEL, TTL, expiry, RENAME and COPY apply to a single key identity.
XADD field/value bytes are charged to the configured key/value payload budget;
XDEL reclaims those bytes, and rejected appends leave the previous stream intact.
As in pinned Redis, XDEL retains group/consumer pending references to deleted IDs;
message removal is not acknowledgment. Stream groups, consumers and pending-delivery
references are deep-cloned by COPY after admission. RENAME instead transfers the
owned value/tree after checking NX rejection and final payload admission.

## Supported commands

- `XADD key [NOMKSTREAM] [MAXLEN|MINID [~|=] threshold [LIMIT count]] id|*
  field value [field value ...]`: explicit ordered `ms-seq` IDs and generated
  IDs. IDs must be strictly greater than the stream's last ID. `NOMKSTREAM`
  returns null instead of creating a missing key. `MAXLEN`/`MINID` trim after the
  append using the same exact/approximate and LIMIT rules as XTRIM. The append's
  ID is returned even when the new entry is immediately trimmed; an admission
  failure leaves the previous stream intact. XADD trim publishes the `xadd`
  event only; use XTRIM when an `xtrim` event is required.
- `XDEL key id [id ...]`, `XLEN key`.
- `XDELEX key [KEEPREF|DELREF|ACKED] IDS count id [id ...]` returns one
  integer per ID in request order. `1` means deleted and `-1` means absent
  (including a repeated successful deletion). The default `KEEPREF` leaves
  pending references as `XDEL` does. `DELREF` also removes each ID from every
  group and consumer pending list, even if its payload was already deleted.
  `ACKED` returns `2` instead of deleting when any group cursor is behind the
  ID or any group still has it pending. This check precedes the payload lookup;
  without groups there is no restriction. A missing key returns all `-1`.
  Only one `IDS` block is accepted. Its positive count must match the supplied
  IDs; a policy may also follow that block. Existing streams validate every ID
  before deletion. Replies are bounded by the request argument limit. `ACKED`
  and `DELREF` inspect up to all groups per ID. Pending-only cleanup is
  journaled via the existing stream snapshot path but emits no `xdel` event;
  removing one or more live messages emits one `xdel` event. This does not
  add `XACKDEL` or change the journal or trimming formats.
- `XGROUP CREATE key group id|$ [MKSTREAM]`, `SETID`, `DESTROY`, `CREATECONSUMER`
  and `DELCONSUMER`. `CREATECONSUMER` returns 1 for a new consumer, or 0 without
  changing an existing consumer's activity timestamp, pending deliveries,
  WATCH version or journal. `DELCONSUMER` removes that consumer's PEL references.
- `XREADGROUP GROUP group consumer [COUNT n] [BLOCK ms] [NOACK] STREAMS key
  [key ...] id [id ...]` for one or more streams. Each ID is independently `>` for
  new entries or a history ID for that consumer's pending entries. COUNT is per
  stream. BLOCK waits for new entries with the same timeout rules as XREAD only
  when every ID is `>`; `0` waits indefinitely, finite timeouts return a null
  array, and mixed/history commands return immediately. BLOCK runs once
  non-blocking inside `MULTI`. Every key/group/type is validated before any stream
  is mutated. A normal delivery updates
  the consumer and group pending-entry state; NOACK advances the group without
  adding pending entries. A non-`>` ID selects that consumer's pending history
  with IDs greater than the supplied ID in ascending order: present entries carry
  their fields, deleted pending IDs return a null fields array, and an empty range
  returns the stream key with no entries. History creates a missing consumer and
  increments delivery counts/times for returned pending records without advancing
  the group cursor; `NOACK` does not suppress those updates. `$` is rejected.
- `XACK key group id [id ...]` removes owned pending entries from the group and
  consumer and returns the acknowledged count.
- `XCLAIM key group consumer min-idle-time id [id ...] [IDLE ms] [TIME ms]
  [RETRYCOUNT count] [FORCE] [JUSTID] [LASTID id]` transfers existing pending
  entries to a consumer after the minimum idle time, optionally creating pending
  entries for existing stream messages with `FORCE`. `JUSTID` returns only IDs,
  `RETRYCOUNT` sets the delivery count, `IDLE`/`TIME` set the recorded delivery
  time (bogus values are clamped to now) and `LASTID` advances the group cursor.
  Pending entries whose message was deleted are pruned instead of returned.
- `XAUTOCLAIM key group consumer min-idle-time start [COUNT count] [JUSTID]`
  scans pending entries from `start` (default count 100, bounded attempts),
  claims up to the count and returns `[next-start-id, claimed, deleted]`.
  `COUNT` must be positive; deleted-message pending IDs are pruned and reported in
  the third array so a caller can advance or restart a recovery loop.
- `XSETID key last-id [ENTRIESADDED count] [MAXDELETEDID id]` aligns the stream
  cursor and retention counters, for example after restore. The key must exist
  and the last ID cannot be below the greatest retained entry or the effective
  max-deleted ID. `ENTRIESADDED` cannot be below the retained length. `XADD`
  increments entries-added even when the new entry is trimmed; `XDEL`, `XDELEX`, `XTRIM`
  and XADD trimming advance max-deleted-entry-id.
- `XINFO GROUPS key` and `XINFO CONSUMERS key group` expose group name, consumer
  count, pending count, last-delivered ID, `entries-read` when known and
  `entries_added`-based `lag` when the read counter is known, plus consumer name,
pending count, `idle` and `inactive`.
  A group created at `$` starts at the stream's entries-added count and one
  created at `0` starts at zero; new `XREADGROUP ... >` deliveries increment the
  count. An explicit create/SETID start counts retained entries at or before
  that ID; `XGROUP CREATE|SETID ... ENTRIESREAD n` sets the counter directly
  (`-1` means unknown/reconstruct), and journal rewrite/replay carries the value
  so it survives restart. Without `ENTRIESREAD`, deleted/trimmed history can make
  the reconstruction an undercount of Redis's historical counter.
- `XTRIM key MAXLEN|MINID [~|=] threshold [LIMIT count]` removes oldest entries
  until the retained length/ID threshold is met and returns the removed count.
  Exact mode ignores no entries; approximate (`~`) mode caps work at `LIMIT`
  (default 10,000; `LIMIT 0` means unbounded). Payload accounting examines only
  removed entries, without rescanning survivors. This does not bound journal
  serialization or the cost of an exact trim. Pending IDs whose messages are
  trimmed remain in the PEL, as with XDEL, until XACK/XCLAIM/XAUTOCLAIM prunes
  them.
- `XPENDING key group` summary and
  `XPENDING key group [IDLE ms] start end count [consumer]` extended forms with
  inclusive `-`/`+` bounds, consumer filtering and idle filtering.
- `XRANGE key start end [COUNT n]` / `XREVRANGE key end start [COUNT n]` with
  inclusive IDs, `-`/`+`, incomplete-ID expansion and bounded results.
- `XREAD [COUNT n] [BLOCK ms] STREAMS key [key ...] id [id ...]` reads over one
  or more streams. `$` resolves to the last generated ID at command time; with
  `BLOCK`, that resolution is captured once when blocking starts. A positive BLOCK
  timeout returns a null array on expiry, `0` waits indefinitely, and appends to
  any listed stream wake the read using the normal XREAD reply shape. The blocked
  connection uses the same bounded 10 ms polling model as list/zset blocking.
  Inside `MULTI`, BLOCK runs one non-blocking read at `EXEC`.
- `XINFO STREAM key` and `XINFO STREAM key FULL` return actual stream entries,
  group cursors, consumers and pending records in bounded RESP2 arrays, including
  `last-generated-id`, `entries-added` and `max-deleted-entry-id`.
- `COPY source destination [DB 0] [REPLACE]` creates an independent copy of
  string or stream state. Other database numbers/options are rejected.

## Reliable delivery across client disconnects

Pub/Sub itself stays at-most-once; see [pub/sub](pubsub.md). When a workload
needs an unacknowledged message to survive a client disconnect, the supported
alternative is a stream consumer group rather than a subscriber socket:

1. Append with `XADD`, create the group once with `XGROUP CREATE key group 0`.
2. Read with `XREADGROUP GROUP group consumer COUNT n STREAMS key >`; each
   returned entry becomes pending for that group/consumer.
3. If the consumer disconnects, pending state remains server-side. A new
   connection inspects it with `XPENDING`, then takes ownership with `XCLAIM` or
   `XAUTOCLAIM`; the entry payload is returned byte-for-byte.
4. `XACK` after successful processing removes the pending reference.

`tests/stream_claim.rs`
`stream_group_redelivers_pending_entries_after_consumer_disconnect` exercises
that sequence over TCP after closing the original consumer connection, in
default, fixed-one and four-worker modes.

Limits: this is at-least-once redelivery with application-visible duplicates, not
exactly-once processing. Pending/group state is held by the server process and
recorded in the journal, but recovery of consumer pending state across a server
restart is **not** validated; [compatibility](compatibility.md#important-boundaries)
states that it does not survive restart. There is no replication or failover.
Workloads that must survive loss of the whole process or host need the external
transport option in [the production profile](production-profile.md).

## Metadata and trim matrix (C9)

The metadata contract is pinned field by field against the declared references
(Redis 8.10.2 / Valkey 9.1.2) and states what is approximate:

| Reply | Fields emitted | Declared differences |
| --- | --- | --- |
| `XINFO STREAM` | `length`, `last-generated-id`, `max-deleted-entry-id`, `entries-added`, `groups` (count), `first-entry`, `last-entry` | No radix-tree node/key internals and no `recorded-first-entry-id` are fabricated. |
| `XINFO STREAM FULL` | the same plus `groups` (array of full group bodies), `max-deleted-entry-id`, `entries-added` | `nacked-count` is fixed at `0` because this subset has no XNACK/unowned pending entries; `pending`/`consumers` bodies are bounded by the request `COUNT`. |
| `XINFO GROUPS` | `name`, `last-delivered-id`, `entries-read` (integer or nil), `lag` (integer or nil), `pel-count`, `nacked-count`, `pending`, `consumers` | `entries-read` is an undercount when history was deleted/trimmed and no explicit counter was set; `lag` is null for `entries-read` `-1` or an unknown counter. |
| `XINFO CONSUMERS` | `name`, `seen-time`, `active-time`, `pel-count`, `pending` | `idle`/`inactive` derive from `seen-time`/`active-time` (last attempted interaction and last successful delivery/claim), matching the reference split; no `nacked-count`. |

Trim and read semantics:

- `XTRIM ... MAXLEN = n` and `XTRIM ... MINID = id` remove exactly the entries
  that fall outside the bound and return the number removed; the remaining
  `XRANGE` range is contiguous and ordered.
- `XTRIM ... MAXLEN ~ n [LIMIT k]` is a bounded batch removal (at most `LIMIT`,
  default 10000, entries per call) rather than a reference-identical
  radix-tree-node approximation; the retained length can therefore stay above
  `n` until further trims. This is the declared granularity difference.
- `XREAD`/`XREADGROUP` reply ordering follows entry ids; a requested id already
  seen yields a null array; `XACK` returns the number of pending entries actually
  removed and a repeated `XACK` returns `0`.

`tests/reference_baseline.rs::run_stream_trim_read_corpus` asserts the exact
trim/read/group replies above in the differential corpus, and the engine unit
tests assert the `entries-read`/`lag`/consumer-time fields across journal
rewrite and replay.

## Limits

This is not Redis Streams feature completeness. Multi-stream history reads and
replication are unsupported. `XSETID` metadata, consumer objects, PEL
owners/delivery counts/timestamps and consumer last-activity are journaled.
Activity is tracked only when the keyspace has an expiry or field TTL; otherwise
the clock shortcut records zero for both the live and replayed value, and deleted
or renamed consumer history is not retained. XTRIM's
`~` mode removes an exact number of entries up to the LIMIT/default bound rather
than Redis's listpack-node granularity, so it never leaves more entries than the
bound but may remove fewer than a native approximate trim. `XREAD` declares no static key positions, so ACL key
patterns do not constrain its dynamic stream list; restrict the command itself.
Unsupported stream options return errors; no blocking behavior is faked. Stream IDs are unsigned
64-bit pairs. Generated IDs use the local Unix-millisecond clock and increment
sequence when the clock does not advance. Consumer delivery time uses the
store's configured clock. XINFO's FULL response is sufficient for state
inspection and independent COPY checks but does not include Redis internal radix
node statistics or every newer Redis-specific extended field. `entries-read` is
reported when the group started at `$` or `0` and is incremented by new
deliveries; explicit starts and replay without an `ENTRIESREAD` record count
retained entries at or before the cursor, while `ENTRIESREAD` preserves the exact
value through rewrite/replay. Deleted/trimmed history can undercount Redis's
historical counter only when no explicit counter was recorded. `XGROUP CREATE
... ENTRIESREAD -1` and `XGROUP SETID ... ENTRIESREAD -1` mark the counter
unknown. `lag` is `entries_added - entries_read` when the counter is known, so
`XDEL`/`XTRIM` do not shrink it, and is null when the counter is unknown. `nacked-count` is zero because no unowned NACK operation
is supported; owned pending records are counted by `pel-count`. `XINFO CONSUMERS`
reports `idle` from `seen_at` (last attempted interaction) and `inactive` from
`active_at` (last successful delivery or claim), matching Redis's split; both
survive journal rewrite/replay. TCP regression coverage asserts explicit cursor,
pending IDs/owners/counts, ACK, claim/autoclaim, range/read and NOACK behavior,
not just equality between source and copy.

The payload budget counts key bytes and retained stream field/value bytes.
It intentionally does not claim an RSS bound and does not count Rust container
capacity or group/consumer bookkeeping. Requests and replies retain the server's
standard frame and bulk limits. All mutations are serialized by the store lock;
no stream state is accessed during socket I/O.
