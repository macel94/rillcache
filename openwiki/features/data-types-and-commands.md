---
type: feature
title: Data types and commands
description: How Rillcache models strings, collections, streams, geospatial values and HyperLogLogs; maps commands to family dispatch; and defines mutation, accounting and deliberate unsupported boundaries.
tags: [data-types, collections, streams, geo, hyperloglog, commands]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T20:24:47.149Z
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
  - id: openwiki-source-f324750a2c32a18d17cf0054
    resource: repo://src/engine/commands.rs
  - id: openwiki-source-b156f0c5004fc1ca4c6d7464
    resource: repo://src/engine/data.rs
  - id: openwiki-source-48c84a451bc541a1bb256a33
    resource: repo://src/engine/discovery/mod.rs
  - id: openwiki-source-3b74da112edce9834b3fe219
    resource: repo://src/engine/dispatch/collections.rs
  - id: openwiki-source-ad8899f1c7d3f26ff3767f9f
    resource: repo://src/engine/dispatch/mod.rs
  - id: openwiki-source-eb724f9da16d4ef0304d9fd9
    resource: repo://src/engine/dispatch/strings.rs
  - id: openwiki-source-7efa051c00fbc41834bac5ae
    resource: repo://src/engine/geo.rs
  - id: openwiki-source-6246a3d3b9ed3dc52fcc5584
    resource: repo://src/engine/hll.rs
  - id: openwiki-source-bf29b82edaf42d2255c8c96c
    resource: repo://src/engine/keyspace.rs
  - id: openwiki-source-2d83b8f3eb99936a26e47924
    resource: repo://src/engine/streams.rs
  - id: openwiki-source-8202f4c5abca167cf478c403
    resource: repo://src/engine/string_algorithms.rs
  - id: openwiki-source-f9ac37fcb58515328264e06d
    resource: repo://src/engine/unsupported.rs
  - id: openwiki-source-bf6cda76234f60dd7eecaa7f
    resource: repo://src/session/mod.rs
  - id: openwiki-source-f85dfcfc55fcd0e8d664a633
    resource: repo://tests/collections.rs
  - id: openwiki-source-e7728f321a4d96d57770bdef
    resource: repo://tests/command_matrix.rs
  - id: openwiki-source-a1002570441352749aceeea9
    resource: repo://tests/hll_interchange.rs
  - id: openwiki-source-be9020a50103783bebfa89fb
    resource: repo://tests/hyperloglog.rs
  - id: openwiki-source-e6e2b0066bbd9f4b898df142
    resource: repo://tests/stream_pel_tombstones.rs
  - id: openwiki-source-3551cd20d92842177e81b286
    resource: repo://tests/streams.rs
  - id: openwiki-source-752ca826b2e5c2d392344065
    resource: repo://tests/unsupported_surface.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T20:24:47.149Z" }
---

# Data types and commands

Rillcache uses one keyspace. Each `Entry` contains either a string payload, one
`Collection`, or one `Stream`, alongside payload accounting, key expiry,
field-level TTLs and mutation/access metadata. Consequently `TYPE`, expiry,
rename/copy, deletion and accounting operate on the same key lifecycle rather
than on shadow namespaces. An entry is a string only when both collection and
stream are absent; string commands return `WRONGTYPE` for the other forms.

## Strings and string-shaped values

A plain string is an arbitrary `Vec<u8>` payload: empty and missing values are
distinct, and operations remain binary-safe unless a command explicitly parses
text as a number. Bitmaps are string payloads addressed by MSB-first bit offsets;
`SETBIT` zero-fills gaps and the bitmap implementation checks the 512 MiB string
limit and 32-bit offset range before allocating.

HyperLogLogs are also string-shaped. The private, versioned `HYLL` payload starts
as a sorted exact set of 64-bit hashes and promotes after 4,096 distinct hashes
to 16,384 one-byte registers. `TYPE` therefore reports `string`, while malformed
or ordinary non-HLL strings are rejected by HLL commands. This is intentionally
not Redis's sparse/dense encoding: wire-level HLL payload interchange is not
supported. The implemented diagnostic surface is `PFDEBUG ENCODING`,
`PFDEBUG GETREG` and `PFSELFTEST`; other diagnostics are explicit errors.

`MGET` returns null for a non-string key, whereas `MSET` can replace existing
values. Numeric and floating-point operations reject invalid, overflowing or
non-finite results without writing. HLL promotion and merge are staged before
admission, so an admission failure does not publish a partial value.

## Collections

`Collection` has compact and general representations:

| Type | Representations |
| --- | --- |
| List | `ListPack` deque or chunked `ListQuick` deque |
| Set | ordered `Set`, packed `SetPack` or integer `SetInt` |
| Hash | map-backed `Hash` or ordered `HashPack` |
| Sorted set | map-backed `ZSet` or ordered `ZSetPack` |

`list-max-listpack-size`, `set-max-intset-entries`, `set-max-listpack-entries`,
`hash-max-listpack-entries` and `zset-max-listpack-entries`, together with value
size thresholds, govern representation selection on a subsequent write. A
configuration change does not transcode an existing value until that value is
mutated.

Lists preserve order and implement pushes, pops, range/index operations,
insertion, removal, trimming, position lookup, multi-pop, moves and blocking
variants. Sets provide membership, cardinality, algebra and store variants,
bounded random selection and `SMOVE`. Hashes provide field operations, field
TTLs, `HSETEX`/`HGETEX`, `HGETDEL` and random fields. Sorted sets provide score
and lexicographical ranges, rank, algebra, range stores, random members and pops.
The implementation's stable ordering rules are deliberate: set and hash reads
sort by raw bytes, while sorted sets sort by score then member. This is not a
claim that every aggregate iteration order matches Redis.

Collection mutations stage a replacement or mutation, enforce a one-million
element per-key bound and reserve payload budget before publication. A failed
admission preserves the old value and TTL. Large map-backed set additions have
an in-place fast path, but only after admission succeeds; empty collections are
removed. Accounting covers key and member/field/value bytes, not map capacity,
numeric-score overhead or allocator slack.

## Streams

A stream belongs to its `Entry` and contains a `BTreeMap<StreamId, StreamEntry>`,
the last generated ID, `entries_added`, a maximum-deleted marker and consumer
groups. Groups own a last-delivered cursor, optional entries-read count,
consumers and pending-entry lists. Consumers own pending records containing
owner and delivery metadata.

```mermaid
erDiagram
    ENTRY ||--o| STREAM : contains
    STREAM ||--o{ STREAM_ENTRY : stores
    STREAM ||--o{ GROUP : owns
    GROUP ||--o{ CONSUMER : tracks
    CONSUMER ||--o{ PENDING : owns
    PENDING }o--|| STREAM_ENTRY : references
```

This diagram shows the in-memory ownership model; a pending reference can remain
after its stream entry has been deleted or trimmed.

The implemented subset includes `XADD` (including `NOMKSTREAM`, generated IDs and
`MAXLEN`/`MINID` retention), range reads, `XREAD`/`XREADGROUP`, groups, consumers,
claims, acknowledgements, pending summaries and extended listings, trimming,
`XSETID` and `XINFO`. IDs are unsigned 64-bit millisecond/sequence pairs.
`XDEL` removes the message but does not acknowledge it, so its pending reference
is deliberately retained.

Journal replay restores entries and IDs, group cursors, consumers, pending owners,
delivery counts and timestamps. Deleted or trimmed pending IDs remain reportable
through tombstone records; claiming a tombstone removes it from the PEL as for a
missing entry. Consumer activity is restored across downtime when the keyspace
has wall-clock tracking through expiry or field TTLs. Without tracked time the
clock shortcut is zero, and deleted or renamed consumer history is not retained.
`entries-read` is null when its source counter is unknown and `nacked-count` is
zero. Repeating `XGROUP CREATECONSUMER` for an existing name returns 0 without
resetting its PEL or activity; a new name returns 1.

## Geospatial values

Geo data is an ordinary sorted set. Its score is a 52-bit interleaved WGS-84
geohash (26 longitude and 26 latitude bits), so `TYPE`, expiry, `ZADD`/`ZREM`,
`COPY`, `RENAME` and payload accounting apply directly. `GEOADD` validates every
coordinate before writing. `GEOPOS`, `GEODIST`, `GEOHASH`, `GEOSEARCH`,
`GEORADIUS*` and `GEOSEARCHSTORE` share the implemented coordinate checks and
haversine calculations.

Searches scan the source sorted set linearly, with O(N) complexity in set size;
there is no native neighbour index. `GEOSEARCHSTORE` replaces its destination
atomically and clears its TTL; an empty result deletes the destination.

## Command registry, discovery and accounting

The published command registry is assembled from feature-owned groups for
bitmaps, connections, geo, hashes, HyperLogLogs, keyspace, lists, pubsub, server,
sets, streams, strings, transactions and sorted sets. It is flattened once,
sorted strictly by command name and used for `COMMAND` enumeration, case-insensitive
lookup, arity, write classification, key-spec extraction and command-statistics
indices ([`src/engine/commands.rs`](../../src/engine/commands.rs#L21-L112)). The
registry is therefore an executable contract: an advertised command is not
proof that an arbitrary option or subcommand is supported.

Command-level accounting has two distinct layers. Every accepted network
command increments the sharded processed-command counter; when commandstats is
enabled, the session records calls, elapsed microseconds, latency buckets and
failed replies against the registry entry, and separately counts `NOAUTH` and
`NOPERM` as rejected calls. Queued commands are not counted when they return
`+QUEUED`; the eventual `EXEC` dispatch is accounted in the session layer
([`src/session/mod.rs`](../../src/session/mod.rs#L191-L320),
[`src/engine.rs`](../../src/engine.rs#L841-L879)). Overload-budget rejections
are recorded as budget rejections before execution and are not store-command
statistics ([`src/session/mod.rs`](../../src/session/mod.rs#L231-L270)).

## Routing and command surface

`ShardExecutor::execute_command` handles `PING` directly. `GET`, `SET` and `ECHO`
use the hot string path; other store commands pass through disjoint family
handlers in this order: strings, keyspace, collections, streams, pubsub, then
admin. The collections handler deliberately puts the extended collection
handler before the compact handler for shared `ZADD`/`ZRANGE` arms. Each family
owns its command-name matching, so adding a command normally changes one family
rather than a central match ([`src/engine/dispatch/mod.rs`](../../src/engine/dispatch/mod.rs#L1-L67), [`src/engine/dispatch/collections.rs`](../../src/engine/dispatch/collections.rs#L1-L24)).

```mermaid
flowchart TD
    PING["PING"] --> DIRECT["direct reply"]
    STORE["store command"] --> HOT["GET SET ECHO fast path"]
    STORE --> FAMILIES["family router"]
    FAMILIES --> STR["strings"]
    FAMILIES --> KEY["keyspace"]
    FAMILIES --> COL["collections"]
    FAMILIES --> STM["streams"]
    FAMILIES --> PUB["pubsub"]
    FAMILIES --> ADM["admin"]
    SESSION["session command"] --> STATE["connection state"]
    EXEC["EXEC queued store command"] --> FAMILIES
```

The diagram distinguishes store routing from session state. `MULTI`, `EXEC`,
`DISCARD`, `WATCH`, `UNWATCH`, blocking waits, subscriptions and client metadata
need per-connection state and are handled by the session layer; `EXEC` replays
queued store commands through the normal dispatcher, but its transaction marker
does not.

`COMMAND` is an advertised surface, not evidence that every option or edge case
is implemented. `tests/command_matrix.rs` runs the committed matrix in default,
one-worker and four-worker modes and checks both advertised names and wire
replies. Focused tests cover collection behaviour (`tests/collections.rs`),
streams (`tests/streams.rs` and the stream lifecycle suites), geospatial commands
(`tests/geo.rs`, `tests/georadius.rs`), private HLL semantics
(`tests/hyperloglog.rs`, `tests/hll_interchange.rs`) and explicit unsupported
replies (`tests/unsupported_surface.rs`).

## Atomicity, limits and unsupported surfaces

- A failed mutation preserves the old value, TTL and accounting; multi-key operations validate all sources and the final payload before changing keys.
- Collection writes are bounded to one million elements per key; frame, bulk and payload limits are separate from RSS limits.
- Canonical signed integer parsing is used for indexes and counts; supported negative indexes count from the end.
- Key lifecycle commands apply uniformly to strings, collections, streams and geo sorted sets because all are `Entry` values.
- No module, Lua script, function or command extension can add a new type.

Cluster routing, module loading, RDB persistence, replication and serialisation
commands do not pretend to work: `unsupported.rs` returns bounded capability
errors or documented fallbacks. `WAIT` reports no replicas, RDB save commands
return the RDB-disabled error, and `DUMP`, `RESTORE` and `MIGRATE` are rejected.
This page documents implemented behaviour rather than broad Redis compatibility.
See [compatibility and production gaps](../boundaries/compatibility-and-production-gaps.md)
for the wider boundary, [transactions, blocking and pubsub](./transactions-blocking-and-pubsub.md)
for session-owned behaviour, and [data model and expiry](../storage/data-model-and-expiry.md)
for key lifecycle details.
