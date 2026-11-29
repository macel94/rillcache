---
type: feature
title: Data types and commands
description: How Rillcache represents strings, collections, streams, geospatial values and HyperLogLogs, and how advertised command families map to implementations, tests and explicit unsupported behaviour.
tags: [data-types, collections, streams, geo, hyperloglog, commands]
sources:
  - id: openwiki-source-25016b93f9cf5f97ffcc38b0
    resource: repo://docs/collections.md
  - id: openwiki-source-f48ca031fec143837f7e36f9
    resource: repo://docs/geospatial.md
  - id: openwiki-source-0117ac68a72ed7ce495ae997
    resource: repo://docs/persistence.md
  - id: openwiki-source-d70de497cd9749a00ec3a51b
    resource: repo://docs/production-readiness/command-matrix.md
  - id: openwiki-source-4a2d40aaed8719ef5ea07197
    resource: repo://docs/string-algorithms.md
  - id: openwiki-source-ccfe8cc4504f25c304787a46
    resource: repo://src/engine.rs
  - id: openwiki-source-30674e3164247caba35d0590
    resource: repo://src/engine/collections.rs
  - id: openwiki-source-b156f0c5004fc1ca4c6d7464
    resource: repo://src/engine/data.rs
  - id: openwiki-source-ad8899f1c7d3f26ff3767f9f
    resource: repo://src/engine/dispatch/mod.rs
  - id: openwiki-source-7efa051c00fbc41834bac5ae
    resource: repo://src/engine/geo.rs
  - id: openwiki-source-6246a3d3b9ed3dc52fcc5584
    resource: repo://src/engine/hll.rs
  - id: openwiki-source-2d83b8f3eb99936a26e47924
    resource: repo://src/engine/streams.rs
  - id: openwiki-source-8202f4c5abca167cf478c403
    resource: repo://src/engine/string_algorithms.rs
  - id: openwiki-source-f9ac37fcb58515328264e06d
    resource: repo://src/engine/unsupported.rs
  - id: openwiki-source-e7728f321a4d96d57770bdef
    resource: repo://tests/command_matrix.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T10:44:47.088Z" }
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T10:44:47.088Z
---

# Data types and commands

Every key is held in one keyspace. An `Entry` has a raw string value, an optional
`Collection`, or an optional `Stream`, together with payload length, key expiry,
field TTLs and access/journal metadata. There is no shadow namespace for hashes,
streams or geo indexes, so key lifecycle commands operate on all three forms.

## Strings and string-shaped types

A plain string is the entry's `Vec<u8>` value. Empty strings and absent keys are
distinct. String comparisons, indexes and ranges are binary-safe except where a
command explicitly parses UTF-8 numeric input, such as `INCRBYFLOAT`.

Two features use a string payload without becoming separate key types:

- **Bitmaps** are ordinary strings addressed by MSB-first bit offsets. `SETBIT`
  zero-fills gaps, and `BITCOUNT`/`BITPOS` accept byte or bit ranges. The 512 MiB
  string semantic limit and 32-bit bit-offset range are checked before allocation.
- **HyperLogLog** is a private, versioned `HYLL` string. It starts as an exact
  sorted hash set, then promotes above 4,096 distinct hashes to a 2^14-register
  dense sketch. `TYPE` still reports `string`.

String commands reject collections and streams with `WRONGTYPE`. `MGET` returns
null for a non-string key, while `MSET` may replace any existing type. Multi-key
operations validate all inputs and the complete resulting payload before
publishing, so a wrong type or over-budget write leaves old state intact.

## Collections

`Collection` has packed and general representations for lists, sets, hashes and
sorted sets:

| Type | Representations |
| --- | --- |
| List | `ListPack` deque or chunked `ListQuick` deque |
| Set | ordered `Set`, packed `SetPack` or integer `SetInt` |
| Hash | map-backed `Hash` or ordered `HashPack` |
| Sorted set | map-backed `ZSet` or ordered `ZSetPack` |

The configured `list-max-listpack-size`, `set-max-intset-entries`,
`set-max-listpack-entries`, `hash-max-listpack-entries` and
`zset-max-listpack-entries` (plus value-size thresholds) select a representation
on the next write. Changing `CONFIG` does not rewrite an existing value until it
is mutated.

Lists preserve order and support pushes, pops, range/index operations, insertion,
removal, trimming, position lookup, multi-pop, moves and blocking pops. Sets
provide membership, cardinality, algebra, store variants, bounded random
selection and `SMOVE`. Hashes add field-level TTLs, atomic `HSETEX`/`HGETEX`,
`HGETDEL` and random fields. Sorted sets add score and lex ranges, rank, algebra,
range stores, random members and pops.

Collection writes calculate a replacement or mutation, enforce the one-million
element per-key bound, and reserve payload budget before publishing the result.
A failed admission therefore preserves the previous value and TTL. Some large
set updates use an in-place fast path, but only after admission succeeds. Empty
collections are removed; accounting counts key and member/field/value bytes, not
map capacity, numeric-score overhead or allocator slack.

Set and hash reads sort by raw bytes for stable output; sorted sets sort by score
then member, and random commands use bounded local randomness. These are deliberate
Rillcache ordering rules, not a claim of identical aggregate iteration to Redis.

## Streams

A `Stream` is a `BTreeMap<StreamId, StreamEntry>` plus the last generated ID,
entries-added and max-deleted counters, and consumer groups. A group contains its
last-delivered cursor, consumers and pending-entry lists.

```mermaid
erDiagram
    ENTRY ||--o| STREAM : contains
    STREAM ||--o{ STREAM_ENTRY : has
    STREAM ||--o{ GROUP : has
    GROUP ||--o{ CONSUMER : has
    CONSUMER ||--o{ PENDING : owns
    PENDING }o--|| STREAM_ENTRY : references
```

This shows the in-memory relationships; a pending reference may outlive its stream entry.

The implemented stream subset includes `XADD` with `NOMKSTREAM`, `MAXLEN`/`MINID`
retention and generated IDs; range reads; `XREAD`/`XREADGROUP`; consumer groups,
claims and acknowledgements; pending summaries and extended listings; trimming;
`XSETID`; and `XINFO`. Stream IDs are unsigned 64-bit millisecond/sequence pairs.
`XDEL` removes a message but deliberately leaves pending references, because
deleting a message is not acknowledgement.

Journal replay restores stream entries and IDs, group cursors, consumer objects,
pending owners, delivery counts and timestamps. Deleted or trimmed pending IDs
remain reportable through tombstone records; `XCLAIM` of a tombstone removes it
from the PEL as for a missing entry. Consumer last-activity is restored when the
keyspace tracks wall-clock time (an expiry or field TTL), so idle/inactive values
continue across downtime. Without tracked time the clock shortcut stores zero,
and history for deleted or renamed consumers is not retained. `entries-read` is
reported as null and `nacked-count` as zero. Repeated `XGROUP CREATECONSUMER` for
an existing name returns 0 without replacing its PEL or resetting activity or
mutation state; a new name returns 1.

## Geospatial values

Geo keys are ordinary sorted sets whose score is the 52-bit interleaved WGS-84
geohash (26 longitude bits and 26 latitude bits). `TYPE`, expiry, `ZADD`/`ZREM`,
`COPY`, `RENAME` and payload accounting therefore apply without a second index.

`GEOADD` validates every coordinate before writing. `GEOPOS`, `GEODIST`,
`GEOHASH`, `GEOSEARCH`, `GEORADIUS*` and `GEOSEARCHSTORE` share the implemented
haversine formulas and coordinate range. Searches scan the source sorted set
linearly, so there is no native neighbour index and complexity is O(N) in set
size. `GEOSEARCHSTORE` replaces its destination atomically and clears its TTL; an
empty result deletes it.

## HyperLogLog

`PFADD`, `PFCOUNT` and `PFMERGE` operate on the private HLL string. The exact
small-cardinality set is bounded by 4,096 hashes; the dense sketch has 16,384
one-byte registers. The estimator uses linear counting at low occupancy and the
standard estimator above it, with roughly 0.81% standard error at large
cardinalities.

The payload is **not** Redis's sparse/dense encoding. The implemented diagnostic
surface is limited to `PFDEBUG ENCODING` and `PFDEBUG GETREG`, plus `PFSELFTEST`;
other `PFDEBUG` subcommands return an explicit error. Malformed payloads and
ordinary strings without the HLL header are rejected, and promotion/merge is
staged before admission. The TCP tests exercise add, count, merge, expiry and
wrong-type behaviour; they do not establish wire compatibility with Redis HLL
payloads.

## Command surface and routing

`ShardExecutor::execute_command` handles `PING` first, then sends hot `GET`/`SET`/
`ECHO` operations through the string fast path. Other store commands are routed
in order through six disjoint family modules:

- `strings`: remaining string operations, bitmaps, HyperLogLog, LCS and floating-point strings;
- `keyspace`: key lifecycle, expiry, rename/copy, scans and database-wide commands;
- `collections`: lists, sets, hashes, sorted sets, geo and sort;
- `streams`: the implemented `X*` subset;
- `pubsub`: publish and sharded publish;
- `admin`: configuration, administration, discovery and unsupported replies.

`MULTI`, `EXEC`, `DISCARD`, `WATCH`, `UNWATCH`, blocking waits, subscriptions and
client metadata need per-connection state and remain in the session layer. `EXEC`
replays queued store commands through the same dispatcher; its transaction marker
itself does not.

```mermaid
flowchart TD
    PING["PING"] --> REPLY["direct reply"]
    OTHER["other command"] --> HOT["GET SET ECHO fast path"]
    OTHER --> ROUTE["family router"]
    ROUTE --> STR["strings"]
    ROUTE --> KEY["keyspace"]
    ROUTE --> COL["collections"]
    ROUTE --> STM["streams"]
    ROUTE --> PUB["pubsub"]
    ROUTE --> ADM["admin and unsupported"]
    SESSION["session-only command"] --> STATE["connection state"]
    EXEC["EXEC queued store command"] --> ROUTE
```

This is the command control flow; session-only commands bypass store-family routing.

`COMMAND` is the advertised surface, not proof that every option or edge case is
implemented. The committed command matrix tests that advertised names and wire
replies remain aligned in default, one-worker and four-worker modes. Area tests
then provide focused implementation evidence, including collections, streams and
HyperLogLog. Commands outside that surface are not silently treated as supported:
cluster, module loading, RDB persistence, replication and serialisation commands
return bounded capability errors or documented fallbacks in `unsupported.rs`.

## Limits and failure behaviour

- A failed mutation is atomic with respect to old value, TTL and accounting.
- Integer and float operations reject overflow, invalid numbers and non-finite results without writing.
- Multi-key commands validate every source and the final payload before changing any key.
- Index and count parsing uses canonical signed integers; negative indexes count from the end where supported.
- Replies and requests remain bounded by configured frame, bulk and payload limits; collection limits are not an RSS cap.
- No module, Lua script, function or command extension can add a new type.

The compatibility boundary and missing evidence are recorded in
[compatibility and production gaps](../boundaries/compatibility-and-production-gaps.md).
The key-level lifecycle is described in
[data model and expiry](../storage/data-model-and-expiry.md).
