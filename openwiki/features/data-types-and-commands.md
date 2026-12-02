---
type: feature
title: Data types and commands
description: Documents Rillcache’s binary-safe data representations, command-family dispatch, key discovery, arity and error dialects, mutation limits, and explicitly unsupported surfaces.
tags: [data-types, collections, streams, geo, hyperloglog, commands]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T21:01:29.744Z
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
  - id: openwiki-source-ca5bb0c9dc5f4757dd1eeca3
    resource: repo://scripts/command_matrix.py
  - id: openwiki-source-895aedb7cd9b8cc3b7338a69
    resource: repo://scripts/test_command_matrix.py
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
  - id: openwiki-source-54ae9490b4898b60f93b0192
    resource: repo://src/engine/dispatch/admin.rs
  - id: openwiki-source-3b74da112edce9834b3fe219
    resource: repo://src/engine/dispatch/collections.rs
  - id: openwiki-source-ad8899f1c7d3f26ff3767f9f
    resource: repo://src/engine/dispatch/mod.rs
  - id: openwiki-source-eb724f9da16d4ef0304d9fd9
    resource: repo://src/engine/dispatch/strings.rs
  - id: openwiki-source-a31a862f052d8cfcb4be2916
    resource: repo://src/engine/error_dialect.rs
  - id: openwiki-source-7efa051c00fbc41834bac5ae
    resource: repo://src/engine/geo.rs
  - id: openwiki-source-6246a3d3b9ed3dc52fcc5584
    resource: repo://src/engine/hll.rs
  - id: openwiki-source-bf29b82edaf42d2255c8c96c
    resource: repo://src/engine/keyspace.rs
  - id: openwiki-source-261649597bd07c1ba14caff6
    resource: repo://src/engine/multikey.rs
  - id: openwiki-source-74d568dc47e4ce6770c164e9
    resource: repo://src/engine/router.rs
  - id: openwiki-source-ff46390327e8b07fc9fcf698
    resource: repo://src/engine/scan.rs
  - id: openwiki-source-2d83b8f3eb99936a26e47924
    resource: repo://src/engine/streams.rs
  - id: openwiki-source-8202f4c5abca167cf478c403
    resource: repo://src/engine/string_algorithms.rs
  - id: openwiki-source-25333cc3d57e3513eb3cde72
    resource: repo://src/engine/transaction.rs
  - id: openwiki-source-f9ac37fcb58515328264e06d
    resource: repo://src/engine/unsupported.rs
  - id: openwiki-source-b138603b71267515f1605cc6
    resource: repo://src/protocol.rs
  - id: openwiki-source-24a66ac673c5f61cbcd03906
    resource: repo://src/session/dispatch.rs
  - id: openwiki-source-bf6cda76234f60dd7eecaa7f
    resource: repo://src/session/mod.rs
  - id: openwiki-source-8297867b23c0b9c87e0af3b6
    resource: repo://src/session/tests.rs
  - id: openwiki-source-7961d265231bc3dc15731437
    resource: repo://src/session/transaction.rs
  - id: openwiki-source-f85dfcfc55fcd0e8d664a633
    resource: repo://tests/collections.rs
  - id: openwiki-source-e7728f321a4d96d57770bdef
    resource: repo://tests/command_matrix.rs
  - id: openwiki-source-f683c7c5baa82aba0ace4509
    resource: repo://tests/geo.rs
  - id: openwiki-source-a1002570441352749aceeea9
    resource: repo://tests/hll_interchange.rs
  - id: openwiki-source-be9020a50103783bebfa89fb
    resource: repo://tests/hyperloglog.rs
  - id: openwiki-source-c9210d71e41208cc0892f414
    resource: repo://tests/model_suite.rs
  - id: openwiki-source-9e6cff8624459bc2edae8891
    resource: repo://tests/multikey.rs
  - id: openwiki-source-e6e2b0066bbd9f4b898df142
    resource: repo://tests/stream_pel_tombstones.rs
  - id: openwiki-source-3551cd20d92842177e81b286
    resource: repo://tests/streams.rs
  - id: openwiki-source-752ca826b2e5c2d392344065
    resource: repo://tests/unsupported_surface.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T21:01:29.744Z" }
---

# Data types and commands

Rillcache has one keyspace. An `Entry` contains either a binary string payload, a
`Collection`, or a `Stream`, with payload accounting, key expiry, field-level TTLs
and mutation/access metadata. Key lifecycle operations therefore work across all
implemented types: `TYPE`, expiry, rename/copy, deletion and accounting do not
use shadow namespaces. A key is a string only when both collection and stream are
absent; string commands return `WRONGTYPE` for the other forms.

## Protocol boundary

The command surface is reached through bounded RESP2 framing, while `HELLO 3`
negotiation is owned by the session layer and exposes only the tested RESP3
subset (not a general RESP3 reply mode). Requests are arrays of bulk strings;
advertised argument and bulk lengths are checked before payload allocation, and
incomplete frames are distinguished from malformed or oversized ones. The parser
also accepts Redis-style inline commands with quoted and escaped arguments, but
owns those decoded tokens only for the duration of dispatch. The normal limits
are a 2 MiB frame, 1 MiB bulk argument and a frame-derived argument cap (clamped
between 1,024 and 1,048,576); the exact canonical one-argument `PING` frame has
a fast path. `dispatch_request` invokes the command callback only for a complete
valid request, while pipelined input is reported through the consumed-byte count.
Payload bytes are not interpreted as UTF-8 by the protocol layer ([`src/protocol.rs`](../../src/protocol.rs#L1-L122)); the bounded RESP3/session behavior is covered by [`src/session/tests.rs`](../../src/session/tests.rs#L19-L81).

## Strings and string-shaped values

Plain strings are arbitrary `Vec<u8>` payloads: empty and missing values are
distinct, and commands remain binary-safe unless they explicitly parse a number.
Collection members, hash fields and values, sorted-set members and stream field
pairs use byte vectors as well, so they are not constrained to UTF-8 by the data
model. `Entry::is_string` is structural: only an entry with neither `collection`
nor `stream` is a string, which is why string commands reject every collection
and stream value with `WRONGTYPE`. Focused TCP coverage exercises collection type
errors and binary-safe values across the supported worker modes ([`src/engine/data.rs`](../../src/engine/data.rs#L347-L384), [`tests/collections.rs`](../../tests/collections.rs#L130-L180)).
Bitmaps use MSB-first bit offsets; `SETBIT` zero-fills gaps and checks the 512 MiB
string limit and 32-bit offset range before allocation.

HyperLogLogs are private string-shaped values. The versioned `HYLL` payload starts
as a sorted exact set of 64-bit hashes and promotes after 4,096 distinct hashes to
16,384 one-byte registers. `TYPE` consequently reports `string`, while malformed
or ordinary strings are rejected by HLL commands. This is not Redis's
sparse/dense encoding: payload interchange is unsupported. The implemented
private diagnostics are `PFDEBUG ENCODING`, `PFDEBUG GETREG` and `PFSELFTEST`;
`PFDEBUG DECODE` and other diagnostics return explicit errors. HLL promotion and
merge are staged before admission, so an admission failure cannot publish a
partial value.

`MGET` returns null for a non-string key, whereas `MSET` may replace existing
values. Multi-key writes deduplicate repeated keys before admission, with the
last value winning; `MSETNX` checks every distinct target and publishes either
all of them or none. `MSETEX` applies the same counted key/value validation and
supports the bounded expiry/condition options, while rejecting `GET` and
value-comparison conditions. These commands calculate the final payload before
publication, so an OOM or failed condition cannot leave a partial pair. `MGET`
also rejects a reply whose encoded size would exceed 2 MiB before emitting any
array elements. Numeric and floating-point operations reject invalid, overflowing
or non-finite results without writing. This is the tested multi-key contract, not
a general claim about every Redis multi-key option ([`src/engine/multikey.rs`](../../src/engine/multikey.rs#L14-L217), [`tests/multikey.rs`](../../tests/multikey.rs#L36-L156)).

## Collections

`Collection` has compact and general representations:

| Type | Representations |
| --- | --- |
| List | `ListPack` deque or chunked `ListQuick` deque |
| Set | ordered `Set`, packed `SetPack` or integer `SetInt` |
| Hash | map-backed `Hash` or ordered `HashPack` |
| Sorted set | map-backed `ZSet` or ordered `ZSetPack` |

`list-max-listpack-size`, `set-max-intset-entries`, `set-max-listpack-entries`,
`hash-max-listpack-entries` and `zset-max-listpack-entries`, plus value-size
thresholds, select the representation on a subsequent write. Changing a
threshold does not transcode an existing value until it is mutated. The
representation predicates and byte-oriented collection accessors are implemented
in [`src/engine/data.rs`](../../src/engine/data.rs#L11-L74), while mutation-time
selection and promotion live in [`src/engine/collections.rs`](../../src/engine/collections.rs#L162-L280).

Lists support ordered pushes/pops, range and index operations, insertion, removal,
trimming, position lookup, multi-pop, moves and blocking variants. Sets support
membership, cardinality, algebra and store variants, bounded random selection and
`SMOVE`. Hashes support field operations, field TTLs, `HSETEX`/`HGETEX`, `HGETDEL`
and random fields. Sorted sets support score and lexicographical ranges, rank,
algebra, range stores, random members and pops. Stable ordering is deliberate:
set and hash reads sort by raw bytes, while sorted sets sort by score then member;
this is not a claim that every aggregate iteration order matches Redis.

Collection mutations stage a replacement or mutation, enforce a one-million
element per-key bound and reserve payload budget before publication. A failed
admission preserves the old value and TTL. Large map-backed set additions have an
in-place fast path only after admission succeeds; empty collections are removed.
Accounting includes key and member/field/value bytes, not map capacity,
numeric-score overhead or allocator slack.

## Streams

A stream belongs to its `Entry` and contains a `BTreeMap<StreamId, StreamEntry>`,
the last generated ID, `entries_added`, a maximum-deleted marker and consumer
groups. Groups own a last-delivered cursor, optional entries-read count, consumers
and pending-entry lists. Consumers own pending records containing owner and
delivery metadata.

```mermaid
erDiagram
    ENTRY ||--o| STREAM : contains
    STREAM ||--o{ STREAM_ENTRY : stores
    STREAM ||--o{ GROUP : owns
    GROUP ||--o{ CONSUMER : tracks
    CONSUMER ||--o{ PENDING : owns
    PENDING }o--|| STREAM_ENTRY : references
```

This diagram shows in-memory ownership; a pending reference can remain after its
stream entry has been deleted or trimmed.

The implemented stream surface includes `XADD` (generated IDs, `NOMKSTREAM` and
`MAXLEN`/`MINID` retention), range reads, `XREAD`/`XREADGROUP`, groups, consumers,
claims, acknowledgements, pending summaries and extended listings, trimming,
`XSETID` and `XINFO`. IDs are unsigned 64-bit millisecond/sequence pairs.
`XDEL` removes a message but does not acknowledge it, so its pending reference is
retained deliberately.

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
`COPY`, `RENAME` and payload accounting apply directly. Coordinates are bounded to
longitude `-180..180` and latitude `-85.05112878..85.05112878`; `GEOADD` validates
every triple before writing. `GEOPOS`, `GEODIST`, `GEOHASH`, `GEOSEARCH`,
`GEORADIUS*` and `GEOSEARCHSTORE` share the coordinate checks and haversine
calculations.

Searches order sorted-set references by score/member, derive a bounded centre cell
and neighbouring geohash cells, then verify candidate coordinates with haversine
(radius), box or polygon geometry. This is a geohash-cell candidate search over the
ordinary sorted-set payload, not a native tree index; candidate ordering and the
final distance sort are explicit. `COUNT ... ANY` can stop after enough matching
candidates. `GEOSEARCHSTORE` replaces its destination atomically and clears its
TTL; an empty result deletes the destination. The implementation is bounded by the
candidate cell scan rather than promising Redis's native spatial-index complexity
([`src/engine/geo.rs`](../../src/engine/geo.rs#L401-L660)).

## Scans and administration

`SCAN` uses a decimal cursor over stable item hashes rather than retaining cursor
state. `HSCAN`, `SSCAN` and `ZSCAN` use the same bounded approach for fields,
set members and sorted-set members. `MATCH` filters results, `COUNT` defaults to
10 and is capped at 10,000; `SCAN TYPE`, `HSCAN NOVALUES` and `ZSCAN NOSCORES`
are implemented options. Mutations cannot shift an unvisited item behind the
continuation point, although normal scan semantics still do not provide a
snapshot.

Administrative and discovery commands are separate from data types. `COMMAND`
metadata supplies arity, flags and static key specs, with special extraction for
dynamic `XREAD`/`XREADGROUP` stream blocks and counted multi-key forms. The
server also exposes configuration, `INFO`, statistics, client/session controls,
ACL and server administration through the admin/session handlers. `CONFIG` and
collection configuration are validated before publication; unsupported startup
or persistence changes are rejected rather than silently applied.

## Command registry, discovery and accounting

The published registry is assembled from feature-owned groups for bitmaps,
connections, geo, hashes, HyperLogLogs, keyspace, lists, pubsub, server, sets,
streams, strings, transactions and sorted sets. It is flattened once, sorted
strictly by command name and used for `COMMAND` enumeration, case-insensitive
lookup, declared arity, write classification, key-spec extraction and
command-statistics indices ([`src/engine/discovery/mod.rs`](../../src/engine/discovery/mod.rs#L21-L120)). The
registry is executable metadata, not a promise that every option or subcommand
has Redis-compatible semantics: dispatch owns the actual reply, and the admin
family owns explicit bounded capability replies.

Discovery also has command-specific key extraction for ACL and routing metadata.
It counts keys in `MSETEX`, separates the destination from source keys in
`BITOP`, honours counted set-cardinality, `LMPOP` and `BLMPOP` forms, extracts
only the key half of dynamic `XREAD`/`XREADGROUP` `STREAMS` blocks, and finds
`STORE` destinations for legacy geo and `SORT` forms. Malformed or incomplete
forms produce no inferred key list rather than guessing; this is important because
the router uses the same extraction to decide which owners to fence
([`src/engine/discovery/mod.rs`](../../src/engine/discovery/mod.rs#L154-L300), [`src/engine/router.rs`](../../src/engine/router.rs#L856-L930)).
`COMMAND` exposes the table's arity, flags and key-spec fields, while command
execution performs its own arity and option validation and returns RESP2 status,
integer, bulk, array or error replies. The shared arity helper emits
`-ERR wrong number of arguments for '<command>' command`; handlers may instead
return command-specific syntax, integer-range, `WRONGTYPE`, `OOM` or unsupported
text. Selected wording can use the configured `redis` or `valkey` error dialect;
this is a narrow error-text switch, not a general compatibility mode. For
example, `MSETEX` pair errors and `HGETDEL` field/count errors vary by dialect,
as does the missing-shape error for `GEOSEARCH` ([`src/session/command.rs`](../../src/session/command.rs#L1-L20),
[`src/engine/error_dialect.rs`](../../src/engine/error_dialect.rs#L1-L78)).

Every accepted network command increments the sharded processed-command counter.
When commandstats is enabled, the session records calls, elapsed microseconds,
latency buckets and failed replies against the registry entry, and separately
counts `NOAUTH` and `NOPERM` as rejected calls. Queued commands are not counted
when they return `+QUEUED`; `EXEC` rechecks ACLs and replays each queued command
through the transaction executor and normal engine dispatcher. Overload-budget
rejections are recorded as budget rejections before execution and are not store
command statistics ([`src/session/mod.rs`](../../src/session/mod.rs#L241-L320),
[`src/engine.rs`](../../src/engine.rs#L841-L879),
[`src/engine/transaction.rs`](../../src/engine/transaction.rs#L113-L151)).

## Routing and command surface

`Session::execute_inner` performs connection checks, authentication and ACL
checks, subscriber restrictions, transaction handling, and the `PING`/`GET`/`SET`/
`ECHO` hot path before handing ordinary store commands to `execute_store`.
`execute_store` may defer eligible commands to an owner worker; otherwise it calls
the engine dispatcher and converts the RESP2 reply for RESP3. The engine dispatcher
then tries disjoint family handlers in this order: strings, keyspace, collections,
streams, pubsub, and admin. The collections family delegates extended list/hash/
set/sorted-set operations before its compact collection commands; admin handles
configuration, discovery, `QUIT`, and explicit unsupported replies. Each family
owns its command-name matching, so adding a command normally changes one family
rather than a central match ([`src/session/dispatch.rs`](../../src/session/dispatch.rs#L145-L249),
[`src/session/dispatch.rs`](../../src/session/dispatch.rs#L391-L428),
[`src/engine/dispatch/mod.rs`](../../src/engine/dispatch/mod.rs#L1-L67),
[`src/engine/dispatch/collections.rs`](../../src/engine/dispatch/collections.rs#L1-L34),
[`src/engine/dispatch/admin.rs`](../../src/engine/dispatch/admin.rs#L1-L34)).

```mermaid
flowchart TD
    PING["PING"] --> DIRECT["direct reply"]
    STORE["store command"] --> HOT["GET SET ECHO hot path"]
    STORE --> FAMILIES["family router"]
    FAMILIES --> STR["strings"]
    FAMILIES --> KEY["keyspace"]
    FAMILIES --> COL["collections and scans"]
    FAMILIES --> STM["streams"]
    FAMILIES --> PUB["pubsub"]
    FAMILIES --> ADM["admin and unsupported"]
    SESSION["session command"] --> STATE["connection state"]
    EXEC["EXEC transaction batch"] --> FAMILIES
```

The diagram separates store routing from session state. `MULTI`, `EXEC`,
`DISCARD`, `WATCH`, `UNWATCH`, blocking waits, subscriptions and client metadata
need per-connection state and are handled by the session layer. `EXEC` rechecks
permissions, then the transaction executor calls the same engine command path for
each queued command; the transaction marker itself is not routed as a store
command.

For commands whose keys span owners, the router fences all participating owners in
increasing order, gathers only the addressed entries into a bounded scratch
executor, validates and executes once, then scatters only touched keys back. The
scratch copy is capped at 32 MiB; over-limit requests return an error without
publishing a partial mutation. A single-owner command takes the direct owner path,
while a shared command uses the shared owner; neither is silently treated as a
cross-owner transaction. This is the cross-owner atomicity boundary, distinct
from the single-owner request/reply hop ([`src/engine/router.rs`](../../src/engine/router.rs#L851-L965)).

## Proof-oriented command coverage

The command matrix is a coverage and boundary test, not a feature claim.
`scripts/command_matrix.py` loads the pinned Redis/Valkey command inventory,
checks advertised names against that inventory, probes the reference minimum
arity for every absent name, and records reply classes rather than volatile
payloads. An absent command must return an error; a named unsupported command
must be documented, while a subcommand can be represented as a `name|subcommand`
row. Its offline companion rejects unprobed absent names, undocumented named
exclusions, stale pins or row counts, unsorted or duplicate inventory rows and
advertised names outside the inventory. The Rust integration test runs the live
check in default, one-worker and four-worker modes ([`tests/command_matrix.rs`](../../tests/command_matrix.rs#L7-L61),
[`scripts/command_matrix.py`](../../scripts/command_matrix.py#L1-L18),
[`scripts/test_command_matrix.py`](../../scripts/test_command_matrix.py#L1-L18)).
This proves command-surface accounting and explicit exclusions, not complete
option, subcommand or data-semantic compatibility.

Focused tests are the behavioural evidence beneath that name-level proof:
collection tests exercise type errors, bounds and representation-sensitive
operations; multikey tests exercise binary keys, duplicate ordering, reply bounds,
all-or-nothing `MSETNX` admission and concurrent pair consistency; stream tests
cover delivery and pending-entry lifecycle; the HLL suites cover the private
payload rather than Redis interchange; and `unsupported_surface.rs` checks exact
wire responses for deliberately excluded serialisation, cluster, module and
administration surfaces. The seeded `model_suite.rs` additionally drives a live
TCP server and a small reference model through reproducible random `SET`, `GET`,
`DEL`, `APPEND` and `EXPIRE` sequences, checking every observable reply after each
step. For example, `DUMP`/`RESTORE`/`MIGRATE` return a bounded capability error
while `PFSELFTEST` and `PFDEBUG GETREG` are implemented diagnostics. A command
name in `COMMAND` or a passing matrix row must therefore be read alongside the
focused tests and explicit exclusions, not as broad Redis compatibility
([`tests/collections.rs`](../../tests/collections.rs#L208-L338), [`tests/multikey.rs`](../../tests/multikey.rs#L36-L156), [`tests/streams.rs`](../../tests/streams.rs#L100-L180), [`tests/unsupported_surface.rs`](../../tests/unsupported_surface.rs#L81-L151)).

## Atomicity, limits and unsupported surfaces

- A failed target mutation does not publish a partial replacement: the target's existing value and TTL remain unchanged when admission fails; multi-key operations validate all sources and the final payload before changing keys.
- Collection writes are bounded to one million elements per key; frame, bulk and payload limits are separate from RSS limits.
- Canonical signed integer parsing is used for indexes and counts; supported negative indexes count from the end.
- Key lifecycle commands apply uniformly to strings, collections, streams and geo sorted sets because all are `Entry` values.
- No module, Lua script, function or command extension can add a new type.

Cluster routing, module loading, RDB persistence, replication, multiple databases
and serialisation commands do not pretend to work: `unsupported.rs` returns
bounded capability errors or documented fallbacks. `CLUSTER HELP` and `MODULE
HELP` return explanatory one-item replies; `MODULE LIST` is empty, while module
load/unload is rejected. `WAIT` returns zero because there are no replicas,
`SAVE`/`BGSAVE` return the RDB-disabled error, `LASTSAVE` is zero, and
`DUMP`/`RESTORE`/`MIGRATE` return the explicit serialization error after their
own minimum-arity checks. `REPLICAOF NO ONE` is a no-op success, but other
replication controls are rejected; `MOVE` and `SWAPDB` report the database-0-only
boundary. The command matrix checks advertised names and exact wire replies in
default, one-worker and four-worker modes (`tests/command_matrix.rs`). Focused
tests cover collection behaviour (`tests/collections.rs`), streams
(`tests/streams.rs` and the stream lifecycle suites), geospatial commands,
private HLL semantics and explicit unsupported replies
(`tests/unsupported_surface.rs`). This page documents implemented, bounded and
deliberately unsupported behaviour rather than broad Redis compatibility.

See [compatibility and production gaps](../boundaries/compatibility-and-production-gaps.md)
for the wider boundary, [transactions, blocking and pubsub](./transactions-blocking-and-pubsub.md)
for session-owned behaviour, and [data model and expiry](../storage/data-model-and-expiry.md)
for key lifecycle details.
