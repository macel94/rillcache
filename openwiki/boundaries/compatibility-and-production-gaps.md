---
type: boundary
title: Compatibility and production boundaries
description: Evidence-backed limits of Rillcache's tested Redis protocol and command surface, including explicit exclusions, recovery behaviour, and the production-readiness evidence that remains bounded.
tags: [compatibility, unsupported, production-readiness, redis, boundaries]
sources:
  - id: openwiki-source-1e8733fb319d9fc0ba9c1e2f
    resource: repo://docs/ci-benchmark-review.md
  - id: openwiki-source-13b88bc68a8f7d3107a6a226
    resource: repo://docs/compatibility-matrix.md
  - id: openwiki-source-491734283c0612f21b1858f0
    resource: repo://docs/compatibility.md
  - id: openwiki-source-0117ac68a72ed7ce495ae997
    resource: repo://docs/persistence.md
  - id: openwiki-source-c23acd0ff2503357d054416d
    resource: repo://docs/production-readiness-gaps.md
  - id: openwiki-source-c6698ebe740262f12ab4ce11
    resource: repo://docs/reference-conformance.md
  - id: openwiki-source-eb9d302b52d2c490966a1913
    resource: repo://docs/requirements/compatibility.md
  - id: openwiki-source-86a0414cf00af5910d8bf8e2
    resource: repo://docs/unsupported.md
  - id: openwiki-source-3989644b876c3ddd6e4b127e
    resource: repo://docs/upstream-ci.md
  - id: openwiki-source-48c84a451bc541a1bb256a33
    resource: repo://src/engine/discovery/mod.rs
  - id: openwiki-source-f9ac37fcb58515328264e06d
    resource: repo://src/engine/unsupported.rs
  - id: openwiki-source-bf6cda76234f60dd7eecaa7f
    resource: repo://src/session/mod.rs
  - id: openwiki-source-e7728f321a4d96d57770bdef
    resource: repo://tests/command_matrix.rs
  - id: openwiki-source-c70ddd1cc4a17418b8fc2bf1
    resource: repo://tests/discovery.rs
  - id: openwiki-source-e7df2c90b7ec740840811e6f
    resource: repo://tests/resp3_client_subset.rs
  - id: openwiki-source-fdf89b772c3fe634921300db
    resource: repo://tests/sessions.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T10:44:47.088Z" }
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T10:44:47.088Z
---

# Compatibility and production boundaries

Rillcache implements a tested, growing Redis-wire-protocol subset. It is not a
drop-in Redis replacement and this page does not make a production-readiness
claim. A green command or benchmark test is evidence for its stated scope, not
for untested commands, client versions, topology, durability or service SLOs.

## Implemented surface

The discovery registry currently advertises **247 commands**. `COMMAND COUNT`,
unfiltered `COMMAND LIST`, `COMMAND INFO` and case-insensitive targeted metadata
are checked for consistency; discovery remains an inventory, not proof that every
option or subcommand has Redis-equivalent behaviour.

The documented and tested surface covers binary-safe RESP2 arrays and inline
requests, ordered pipelines and fragmentation; strings, counters, expiry,
bitmaps, `BITFIELD`, LCS, HyperLogLog, lists, sets, hashes, sorted sets,
geospatial commands, bounded scans and `SORT`; streams with consumer groups,
pending-entry inspection, claims and persisted consumer/PEL state; transactions
(`MULTI`/`EXEC`/`WATCH`); pub/sub and keyspace notifications; ACL/password
authentication and native TLS 1.3; payload-budget eviction; and an opt-in
append-only journal with replay and cooperative `BGREWRITEAOF`. The exact options,
limits and deliberate divergences remain in the area guides and the
[compatibility guide](../../docs/compatibility.md).

The journal is a private RESP command stream, not Redis multipart AOF. It supports
`always`, `everysec` and `no` fsync policies, replay, partial-tail handling,
CRC32 and optional HMAC-SHA256 integrity, a rollback anchor, cooperative rewrite,
and an offline verified backup/restore path. Stream consumer and pending state is
restored, subject to the documented clock and deleted/renamed-consumer limits.

## Explicit exclusions

Unsupported capability branches return bounded errors or empty/standalone replies
rather than fabricating state:

- cluster routing is disabled; there are no topology redirects, hash-slot routing
  or distributed cluster state;
- `MODULE LIST` is empty and `MODULE LOAD`, `LOADEX` and `UNLOAD` are rejected;
- `SAVE` and `BGSAVE` report that RDB persistence is unsupported, while
  `DUMP`/`RESTORE`/`MIGRATE` are rejected; `LASTSAVE` remains zero;
- replication and failover are absent: the server is standalone, has no replicas,
  and `WAIT` cannot acknowledge replicas;
- only database 0 exists; nonzero `SELECT`, `MOVE`, `SWAPDB` and nonzero `COPY`
  database targets are rejected without changing the shared keyspace;
- Lua scripts and Redis Functions are absent, and the named script/function
  entrypoints are explicit exclusions rather than dormant execution support;
- RESP3 is bounded to the types emitted by the current command set, with no full
  RESP3 map/set/boolean/double/attribute/streamed-string or tracking surface;
- Redis RDB and multipart-AOF interchange is not supported.

The behaviour is implemented in the unsupported-command path and exercised across
default, fixed-one and four-worker modes. A client requiring cluster routing,
replication, modules, scripting, multiple logical databases or native Redis
serialization cannot use Rillcache as a substitute for that capability.

## What the evidence actually covers

```mermaid
flowchart TD
    A["Advertised command and profile"] --> B["Offline Rust and wire tests"]
    A --> C["Pinned Redis and Valkey matrix"]
    A --> D["Reference corpus"]
    B --> E["Implemented behaviour evidence"]
    C --> E
    D --> F["Focused differential evidence"]
    E --> G["Do not infer untested compatibility or production readiness"]
    F --> G
```
This flow separates command-surface evidence from the stronger claims it cannot establish.

- The offline Rust suite covers protocol framing, command semantics, expiry,
  accounting, transactions, persistence, TLS and worker modes. The command matrix
  test runs the generated inventory check in all three worker modes.
- The required original upstream Tcl contexts run unchanged against both pinned
  Redis 8.10.2 and Valkey 9.1.2. They include `unit/type/string`,
  `unit/type/incr`, `unit/keyspace`, `unit/type/set`, `unit/bitfield`,
  `unit/scan`, `unit/quit`, `unit/geo` and `unit/type/hash` as the six required
  contexts and child runs. Hash cases requiring `DUMP`/`RESTORE` are symmetrically
  excluded for both native and candidate runs. The profile matrix additionally
  checks declared rows and exclusions against both references.
- A pinned language-client job exercises redis-py 5.2.1, node-redis 6.4.0 and
  go-redis v9.14.0 over a declared fourteen-case set including AUTH/ACL, RESP2
  and RESP3, pipelines, transactions, pub/sub, reconnect and TLS identity
  rejection. This is evidence only for those versions and cases, not a support
  promise for other libraries, versions, pools or workloads.
- The dependency-free `tests/reference_baseline.rs` corpus runs locally without
  Redis and can optionally replay against a disposable pinned Redis or Valkey.
  It checks binary values, null versus empty replies, duplicate keys, atomic
  failure, overflow, expiry, transactions, fragmentation, pipelining and selected
  pub/sub behaviour. It is explicitly not a full compatibility, client-library,
  cluster/isolation or performance suite. Current accounting is 201 of 247
  advertised names with assertions; the remaining 46 have explicit exclusions or
  nondeterministic/implementation-specific dispositions, so complete coverage is
  not claimed.

Performance gates use a narrow pinned `redis-benchmark` shape: RESP2 loopback,
16 clients at pipeline 1 and 16, small `PING`/`SET`/`GET`/`INCR` workloads and a
single worker on shared GitHub runners. They do not establish tail latency,
mixed-workload behaviour, client saturation, TLS/persistence performance, memory
capacity or production stability.

## Durability and recovery boundary

The current journal evidence is stronger than a purely unverified best-effort
implementation, but it is not a durable system-of-record guarantee. Real tests
cover crash boundaries, `SIGKILL`, ENOSPC and short writes; acknowledged prefixes
are recovered and a failed append latches the journal into a safe failed state.
The standalone supervisor handles SIGINT/SIGTERM and Windows Ctrl-C with bounded
drain and journal flush, subject to forced termination and fsync policy. The
recovery matrix also records filesystem-specific limits rather than treating one
host run as universal evidence.

The remaining boundary is material:

- no RDB import/export or interoperable multipart AOF;
- no fork or copy-on-write rewrite, and no fixed completion bound for a sustained
  write storm;
- no application-level encryption at rest, KMS integration or attacker-proof key
  custody; platform disk encryption is the stated control;
- backup creation is quiescent and online backup and point-in-time recovery are
  explicitly excluded; retention is implemented by the offline drill, not a
  scheduler;
- local journal ownership prevents same-directory writer collisions, but there is
  no distributed lease or shared-volume guarantee;
- device-level EIO, power loss, block rotation, filesystem corruption and
  separate fsync-failure injection remain untested;
- persisted stream activity has the documented wall-clock shortcut and does not
  retain history for deleted or renamed consumers.

Read [persistence and recovery](../storage/persistence-and-recovery.md) for the
acknowledgement, fault and restore contracts. In particular, `always` is the
strongest current acknowledgement mode; `everysec` can lose recent writes on a
crash and `no` delegates durability to the operating system or orderly shutdown.

## Remaining production gaps

Authentication, ACLs, TLS, audit output, admission, payload budgets and worker
modes are implemented boundaries, not a production certification. The repository
still does not provide replication, failover, Sentinel or cluster availability;
a deployment-wide rate limiter; an independent security review and full TLS
hardening; process-wide RSS/allocator and network-memory accounting; realistic
mixed-workload and tail-latency SLOs; complete runtime/configuration-file
compatibility; image signing and SBOM; or a stable support and migration policy.
Multi-owner execution is opt-in and must not be read as proof that the default
single-owner path scales linearly.

## How to verify a change

1. Define the command, option, protocol and invalid-input behaviour, including
   binary, empty, concurrent and failure cases.
2. Add deterministic focused tests and update the command/profile or exclusion
   matrix; for persistence, include replay and fault evidence where relevant.
3. Run the focused offline tests and `cargo test --offline --locked`; use the
   pinned native/client jobs only for their declared scope.
4. Check the relevant area guide and production-readiness gap entry before
   changing a boundary statement.
5. Do not turn a stub, plan, local benchmark or green subset into a production
   claim.

For contributor checks see [testing and delivery](../development/testing-and-delivery.md);
for implemented command families see [data types and commands](../features/data-types-and-commands.md);
for security and audit boundaries see [security and audit](../operations/security-and-audit.md).
