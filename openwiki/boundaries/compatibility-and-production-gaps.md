---
type: boundary
title: Compatibility boundaries and production gaps
description: Evidence-backed limits of Rillcache’s tested Redis and Valkey command surface, standalone topology, migration path, resource and security controls, durability evidence, and production-readiness checklist. Distinguishes implemented behaviour, explicit exclusions, measured evidence, and unresolved assurance.
tags: [compatibility, unsupported, production-readiness, redis, boundaries]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T21:01:29.744Z
sources:
  - id: openwiki-source-14cac9eba6718a2e04e05589
    resource: repo://ci/daily-pins.json
  - id: openwiki-source-4fa3524567a5716d4731b072
    resource: repo://ci/slo-v1.json
  - id: openwiki-source-4eea667aeacec0bf591770a7
    resource: repo://ci/upstream/profile-v1.json
  - id: openwiki-source-f0f3eb987050f57075387e68
    resource: repo://docs/acceptance/findings.tsv
  - id: openwiki-source-b5cb75f58b84021d06bb81f9
    resource: repo://docs/acceptance/owner-acceptance-v1.0.0.md
  - id: openwiki-source-2ebd60ec7fcf22573068e5c5
    resource: repo://docs/acceptance/signoffs.tsv
  - id: openwiki-source-4f3b6ca710ccb3d07084499d
    resource: repo://docs/benchmark-reports/slo-baseline-2026-12-01.md
  - id: openwiki-source-13b88bc68a8f7d3107a6a226
    resource: repo://docs/compatibility-matrix.md
  - id: openwiki-source-491734283c0612f21b1858f0
    resource: repo://docs/compatibility.md
  - id: openwiki-source-333ab6197d938918b7da1534
    resource: repo://docs/migration.md
  - id: openwiki-source-0117ac68a72ed7ce495ae997
    resource: repo://docs/persistence.md
  - id: openwiki-source-e4e448fbf8cfe93883826d18
    resource: repo://docs/production-profile.md
  - id: openwiki-source-c23acd0ff2503357d054416d
    resource: repo://docs/production-readiness-gaps.md
  - id: openwiki-source-1f6f7a7ec2db791c07d6d0cd
    resource: repo://docs/recovery-matrix.md
  - id: openwiki-source-c6698ebe740262f12ab4ce11
    resource: repo://docs/reference-conformance.md
  - id: openwiki-source-5f1fe7e7f1592897b27425c0
    resource: repo://docs/release-acceptance.md
  - id: openwiki-source-eb9d302b52d2c490966a1913
    resource: repo://docs/requirements/compatibility.md
  - id: openwiki-source-87b43b9ea0e6d6fda3d9563a
    resource: repo://docs/slo-and-capacity.md
  - id: openwiki-source-9f5af03ed107c6f63fe7cc85
    resource: repo://docs/streams.md
  - id: openwiki-source-86a0414cf00af5910d8bf8e2
    resource: repo://docs/unsupported.md
  - id: openwiki-source-3989644b876c3ddd6e4b127e
    resource: repo://docs/upstream-ci.md
  - id: openwiki-source-fe3b2704e0fc84c0566a1b10
    resource: repo://scripts/check_acceptance.py
  - id: openwiki-source-6a04ba8233a9f7d53ce168fa
    resource: repo://scripts/production_readiness.py
  - id: openwiki-source-48c84a451bc541a1bb256a33
    resource: repo://src/engine/discovery/mod.rs
  - id: openwiki-source-f9ac37fcb58515328264e06d
    resource: repo://src/engine/unsupported.rs
  - id: openwiki-source-b138603b71267515f1605cc6
    resource: repo://src/protocol.rs
  - id: openwiki-source-bf6cda76234f60dd7eecaa7f
    resource: repo://src/session/mod.rs
  - id: openwiki-source-13c0fcc1ba0ccf9f452f13db
    resource: repo://tests/boundaries.rs
  - id: openwiki-source-e7728f321a4d96d57770bdef
    resource: repo://tests/command_matrix.rs
  - id: openwiki-source-c70ddd1cc4a17418b8fc2bf1
    resource: repo://tests/discovery.rs
  - id: openwiki-source-2f9c767bcfca953553c05d19
    resource: repo://tests/durability_crash.rs
  - id: openwiki-source-e1b9a63022b9e84ddc8bdf84
    resource: repo://tests/durability_faults.rs
  - id: openwiki-source-7fbc1725d7f20c7358d305dd
    resource: repo://tests/failover_boundary.rs
  - id: openwiki-source-c07987ec4dd40cd8b2d8f7f9
    resource: repo://tests/migration_path.rs
  - id: openwiki-source-4a20a701ca5a8f135e07d2be
    resource: repo://tests/migration.rs
  - id: openwiki-source-26f7552c4be3cb3adc2d2112
    resource: repo://tests/redis_cli_interop.rs
  - id: openwiki-source-a353bdd30a04fa6967165033
    resource: repo://tests/reference_baseline.rs
  - id: openwiki-source-fbeacbafb7704906bae36231
    resource: repo://tests/reference.rs
  - id: openwiki-source-9b357e5a5300bea68ee949a2
    resource: repo://tests/replication_boundary.rs
  - id: openwiki-source-e7df2c90b7ec740840811e6f
    resource: repo://tests/resp3_client_subset.rs
  - id: openwiki-source-dd0f2e18f85f0b69b20826c3
    resource: repo://tests/security_gate.rs
  - id: openwiki-source-fdf89b772c3fe634921300db
    resource: repo://tests/sessions.rs
  - id: openwiki-source-b6ada455759c2274aaf2834c
    resource: repo://tests/slo_contract.rs
  - id: openwiki-source-6382683ea9937da2dee9b48d
    resource: repo://tests/stream_consumer_activity.rs
  - id: openwiki-source-752ca826b2e5c2d392344065
    resource: repo://tests/unsupported_surface.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T21:01:29.744Z" }
---

# Compatibility boundaries and production gaps

Rillcache implements a tested, growing Redis-wire-protocol subset. It is **not a
drop-in Redis or Valkey replacement** and is not described here as production ready.
The compatibility guide is the authority for supported command behaviour; executable
tests are the authority when prose and behaviour disagree
([compatibility guide](../../docs/compatibility.md),
[requirements](../../docs/requirements.md)).

## The boundary in one view

| Classification | Evidence-backed interpretation |
| --- | --- |
| Implemented and tested | Declared command families, RESP2 parsing and limits, selected RESP3/session behaviour, discovery metadata, focused wire suites, migration tooling, and journal/recovery paths. These are exact tested cases, not general Redis compatibility. |
| Explicit exclusion | Multiple databases, cluster routing, replication and failover, modules, scripts/functions, RDB and Redis serialization interchange. The server returns bounded errors or no-op responses rather than pretending these capabilities exist. |
| Measured evidence | Focused tests and local drills establish particular behaviours under their stated conditions. A green local corpus, crash drill, benchmark, or client case does not establish equivalence, a support window, or a service-wide SLO. |
| Open gap or limitation | C11 geospatial complexity/benchmark work remains open in the canonical checklist. The checklist also records limits around power loss, independent security review, external collector operation, container reproducibility, and broader operational evidence; profile exclusions are not silently converted into implementations. |

The checklist contains an internally contradictory `Status: PRODUCTION READY.`
heading, but also says that P0 closure or a reviewed profile exclusion is required
before a production or drop-in claim. The gate table still marks compatibility as
partial because C11 is open. This page follows the substantive boundary: do not
use that heading, a maintainer sign-off, or a passing subset as a production claim
([production-readiness-gaps.md](../../docs/production-readiness-gaps.md#L1-L18),
[production-readiness-gaps.md](../../docs/production-readiness-gaps.md#L52-L76),
[production-readiness-gaps.md](../../docs/production-readiness-gaps.md#L374-L390)).

## Tested compatibility envelope

The documented compatibility guide describes an early-stage, tested command
surface organised by strings, bitmaps and string algorithms, lists, sets, hashes,
sorted sets, geospatial commands, HyperLogLog, streams and consumer groups,
transactions, Pub/Sub, notifications, ACLs, TLS, eviction, introspection and
optional append-only persistence. A family name does not imply every command,
option, subcommand, or Redis behaviour in that family
([compatibility.md](../../docs/compatibility.md#L1-L28)).

Discovery is useful for inventory, not equivalence. `COMMAND COUNT`, unfiltered
`COMMAND LIST`, and targeted `COMMAND INFO` are checked against the same registry
used for lookup and execution metadata. Agreement proves internal registry
consistency; it does not prove that every advertised option or unadvertised Redis
command is implemented. The command matrix and area references remain the
name-level and option-level authorities
([compatibility.md](../../docs/compatibility.md#L57-L65)).

The compatibility evidence is deliberately bounded to RESP2 and the documented
RESP3/session subset. Binary-safe payloads, pipelined and fragmented requests,
authentication, common client metadata, and selected `HELLO 3`/Pub/Sub push cases
are tested. The pinned client matrix exercises redis-py 5.2.1, node-redis 6.4.0,
and go-redis v9.14.0; those versions and declared cases are evidence, not a support
window. Arbitrary client-library interoperability, full RESP3 type parity, cluster
routing, caching/tracking, and all client versions are not established
([compatibility.md](../../docs/compatibility.md#L29-L39),
[compatibility-matrix.md](../../docs/compatibility-matrix.md#L30-L44),
[requirements/compatibility.md](../../docs/requirements/compatibility.md#L92-L100)).

The reference comparison suite is complementary rather than a default gate:
`tests/reference.rs` is ignored unless a disposable RESP2 reference address and
reference kind are supplied, and its cases cover a focused wire corpus (including
binary values, expiry, counters, and error replies). Running or passing that
optional comparison cannot widen the published profile or establish a support
window ([reference.rs](../../tests/reference.rs#L1-L20),
[reference.rs](../../tests/reference.rs#L53-L83)).

The pinned load model is equally narrow: RESP2 loopback, 16 clients at pipeline 1
and 16, five simple workloads, 30,000 warm-up requests, 300,000 measured requests
per condition, six repetitions, and one fixed server worker. It omits coordinated-
omission-corrected tails, client saturation, mixed or large-value workloads, TLS,
persistence, and a second hardware generation ([compatibility-matrix.md](../../docs/compatibility-matrix.md#L47-L64)).

## Request, discovery, and resource boundaries

The RESP parser is byte-oriented: payloads are not required to be UTF-8. Incomplete
frames wait for more input, while malformed terminators and oversized frames,
bulk strings, or argument storage fail with protocol errors. These limits prevent
advertised argument counts or payload lengths from becoming unbounded allocations
([protocol.rs](../../src/protocol.rs#L1-L31),
[protocol.rs](../../src/protocol.rs#L73-L115),
[protocol.rs](../../src/protocol.rs#L248-L338)).

The default data path has one owner. The declared admission envelope is 128
connections, 64 MiB logical payload, and 1 MiB/2 MiB request bounds; payload
accounting is not RSS accounting, and `--storage-owners` is experimental rather
than a scaling promise. Fixed workers use cooperative polling, with no CPU
fair-share, preemption, or latency deadline. `MGET` replies and Pub/Sub subscriber
queues are bounded, but these controls do not establish overload fairness or a
multi-tenant quota ([production-profile.md](../../docs/production-profile.md#L181-L280),
[production-profile.md](../../docs/production-profile.md#L488-L505)).

Admission and authentication budgets are process-local. `--max-clients` bounds
all connections, ACL `maxconnections=N` limits a user’s concurrent sessions, and
optional source/global authentication limits do not coordinate across processes.
A multi-process deployment therefore needs an authoritative external limiter
before `AUTH`; the built-in budgets are defence in depth, not a deployment-wide
security boundary ([production-profile.md](../../docs/production-profile.md#L190-L220),
[production-profile.md](../../docs/production-profile.md#L570-L590)).

## Explicit unsupported capabilities

Rillcache is standalone and has only database 0. Non-zero database operations,
`MOVE`, and `SWAPDB` fail without changing the shared keyspace. `ROLE` and
`INFO replication` report a master with zero replicas; `WAIT` cannot acknowledge a
replica. `CLUSTER` subcommands fail closed except for bounded `HELP`, and hash tags
are ordinary key bytes: multi-key operations over different tags execute locally,
without `MOVED`, `ASK`, or `CROSSSLOT` routing
([boundaries.rs](../../tests/boundaries.rs#L88-L239),
[replication_boundary.rs](../../tests/replication_boundary.rs#L137-L231),
[unsupported.rs](../../src/engine/unsupported.rs#L1-L220)).

Replication, Sentinel, promotion, and automatic failover are not latent modes.
Replication entry points (`REPLICAOF`, `SLAVEOF`, `PSYNC`, `SYNC`, `REPLCONF`, and
`FAILOVER`) fail with the explicit standalone error; `REPLICAOF NO ONE` and
`SLAVEOF NO ONE` are acknowledged no-ops. A second instance remains an independent
master, and killing one instance does not promote the other or preserve the dead
instance’s address/data. Recovery is a verified restore, not an election
([replication_boundary.rs](../../tests/replication_boundary.rs#L1-L22),
[failover_boundary.rs](../../tests/failover_boundary.rs#L1-L22),
[failover_boundary.rs](../../tests/failover_boundary.rs#L185-L250)).

Modules, Lua scripts, and Redis Functions are not executable. `MODULE LIST` is
empty; load/unload operations return the module-loading capability error. The
unsupported dispatcher validates arity before returning capability errors. The
same fail-closed principle covers `SAVE`/`BGSAVE` (no RDB), and
`DUMP`/`RESTORE`/`MIGRATE` (no Redis serialization interchange). `LASTSAVE` remains
zero. Focused tests exercise these cases in default, one-worker, and four-worker
modes ([unsupported.rs](../../src/engine/unsupported.rs#L31-L220),
[unsupported_surface.rs](../../tests/unsupported_surface.rs#L82-L260)).

The private HyperLogLog representation and journal are therefore not portable
Redis/Valkey formats. `PFDEBUG` and `PFSELFTEST` are private diagnostics, not
interchange evidence. Clients depending on scripts, modules, cluster topology,
replication, multiple logical databases, RDB, or `DUMP`/`RESTORE`/`MIGRATE` must
change their design or use another server.

These exclusions are also security gates, not merely missing compatibility rows.
The security acceptance test probes scripting, replication, failover, cluster
routing, and module loading in the default, one-worker, and four-worker modes;
each entry point must fail explicitly and leave a sentinel key and key count
unchanged. A future implementation would therefore need an explicit threat
model, authentication/authorisation path, resource bounds, and negative tests
before exposure; a successful probe is treated as a gate failure rather than as
new compatibility evidence ([security_gate.rs](../../tests/security_gate.rs#L1-L14),
[security_gate.rs](../../tests/security_gate.rs#L75-L149)).

## Migration and messaging boundaries

The supported migration route is offline and bounded: `rillcache-migrate import`
reads a standard RESP command stream containing supported writes for DB 0, publishes
the private journal, and is followed by backup verification and a controlled first
start. The importer rejects unsupported records, refuses to overwrite an existing
journal, and can resume only from a verified input prefix; `MULTI`/`EXEC` wrappers
are flattened rather than replayed atomically. This is not live cutover, a
transactional import, RDB conversion, private-journal interchange, or a general
snapshot converter ([migration.md](../../docs/migration.md#L1-L18),
[migration.md](../../docs/migration.md#L24-L58),
[migration.md](../../docs/migration.md#L76-L103),
[migration_path.rs](../../tests/migration_path.rs#L86-L203)).

Pub/Sub is process-local and at-most-once: bounded queues can lose delivery on
client disconnect, pressure, restart, or crash, and there is no replication or
replay. Stream consumer groups provide acknowledged redelivery after client
disconnect, with pending state journaled during the process lifetime; the
published contract does not promise pending-state survival across restart. Use an
external durable transport when recovery beyond the process or host is required
([compatibility.md](../../docs/compatibility.md#L78-L89)).

## Durability and recovery evidence

The private append-only journal supports replay, checksums, optional HMAC framing,
rollback anchors, cooperative rewrite, and verified backup/restore. The recovery
matrix exercises `SIGKILL` after 0, 1, 5, and 20 acknowledged writes across a
host directory and an ext4 loop image, CRC32 and HMAC framing, and `always` and
`everysec` policies. Its recorded result is zero lost acknowledged writes in 32
cells, with recovery to first `PING` between 21.3 ms and 30.2 ms
([recovery-matrix.md](../../docs/recovery-matrix.md#L1-L64)).

That result establishes replay behaviour under process kill, not power-loss
safety: the kernel page cache remains involved. It does not cover torn sectors,
write-back loss, a crash during `fsync`, long journals, cross-platform recovery,
or a failure-rate study. ENOSPC, short writes, rewrite faults, and corrupt or
truncated journals are separate drills; none substitutes for a power-loss test
([recovery-matrix.md](../../docs/recovery-matrix.md#L65-L89)).

The operational availability boundary is one process and one owner-local data
path with storage that honours `fsync`, supervisor restart, health routing, and
independently verified off-host archives. There is no election or automatic
cross-host promotion. A host-loss procedure must restore a verified archive; it
must not promote a second writer.

```mermaid
flowchart TD
    Profile["Declared profile and exclusions"] --> Focused["Focused wire and boundary tests"]
    Profile --> Client["Pinned client and reference cases"]
    Focused --> Compatibility["Scoped compatibility evidence"]
    Client --> Compatibility
    Compatibility --> Operations["Separate durability and SLO evidence"]
    Operations --> Review["Candidate-specific review"]
    Review --> Decision["Profile-scoped release decision"]
```
This flow shows why protocol tests, operational measurements, and human review cannot substitute for one another.

## Security, performance, and release gaps

Authentication, ACLs, and native TLS are implemented boundaries, not a security
certification. Audit records are best effort: the optional file and UDP syslog
sinks do not provide sender authentication, encryption, delivery guarantees,
retry, or aggregation. Production operations need an independently administered,
durable collector, key custody/rotation, alerting, and a human security review.
The checklist records maintainer acceptance where present, but not independent
third-party assurance ([production-readiness-gaps.md](../../docs/production-readiness-gaps.md#L28-L49)).

The declared performance envelope is not a general capacity promise. Fixed-worker
microbenchmarks, local compatibility corpora, and one-host drills omit important
conditions such as TLS and persistence performance, mixed production workloads,
large values, client saturation, coordinated-omission-corrected tails, and a
second hardware generation. C11 specifically remains open for geospatial
complexity/benchmark work ([production-readiness-gaps.md](../../docs/production-readiness-gaps.md#L66-L76),
[production-readiness-gaps.md](../../docs/production-readiness-gaps.md#L374-L390)).

The canonical gap checklist is the place to change open-item status. Its evidence
rule rejects closing a gap from a plan, stub, no-op reply, or one local run. A
candidate-specific maintainer decision is review evidence, not independent review,
release certification, or a widened compatibility profile
([production-readiness-gaps.md](../../docs/production-readiness-gaps.md#L5-L18)).

## Verifying a boundary change

1. Specify valid, binary, empty, concurrent, and failure behaviour, including
   options and invalid-input replies.
2. Add deterministic focused wire tests and update the command/profile or explicit
   exclusion matrix; persistence changes also need replay and fault evidence.
3. Run focused offline tests and `cargo test --offline --locked`; use pinned native
   or client jobs only within their declared scope.
4. Check the owning area guide and the canonical production-readiness checklist.
5. Never turn a stub, plan, no-op, local benchmark, or green subset into a
   production, drop-in, or independent-review claim.

For contributor checks see [testing and delivery](../development/testing-and-delivery.md);
for command details see [data types and commands](../features/data-types-and-commands.md);
for client lifecycle and discovery see [client sessions and discovery](../protocol/client-sessions-and-discovery.md);
for persistence details see [persistence and recovery](../storage/persistence-and-recovery.md).
