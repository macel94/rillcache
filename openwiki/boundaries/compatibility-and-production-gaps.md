---
type: boundary
title: Compatibility and production gaps
description: Evidence-backed limits of Rillcache’s tested Redis and Valkey command surface, draft standalone deployment profile and single-node availability contract. Separates tested behaviour from declared exclusions, evidence gaps and future work.
tags: [compatibility, unsupported, production-readiness, redis, boundaries]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T08:38:52.484Z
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
  - id: openwiki-source-4a20a701ca5a8f135e07d2be
    resource: repo://tests/migration.rs
  - id: openwiki-source-26f7552c4be3cb3adc2d2112
    resource: repo://tests/redis_cli_interop.rs
  - id: openwiki-source-a353bdd30a04fa6967165033
    resource: repo://tests/reference_baseline.rs
  - id: openwiki-source-fbeacbafb7704906bae36231
    resource: repo://tests/reference.rs
  - id: openwiki-source-e7df2c90b7ec740840811e6f
    resource: repo://tests/resp3_client_subset.rs
  - id: openwiki-source-fdf89b772c3fe634921300db
    resource: repo://tests/sessions.rs
  - id: openwiki-source-b6ada455759c2274aaf2834c
    resource: repo://tests/slo_contract.rs
  - id: openwiki-source-6382683ea9937da2dee9b48d
    resource: repo://tests/stream_consumer_activity.rs
  - id: openwiki-source-752ca826b2e5c2d392344065
    resource: repo://tests/unsupported_surface.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T08:38:52.484Z" }
---

# Compatibility and production gaps

Rillcache implements a tested, growing Redis-wire-protocol subset. It is **not a
drop-in Redis or Valkey replacement**: compatibility is bounded by the published
profile, executable tests and explicit exclusions. The compatibility guide still
describes the project as early-stage and not production-ready; a maintainer
acceptance record cannot widen that tested boundary or provide independent
assurance (`docs/compatibility.md#L1-L6`, `docs/production-readiness-gaps.md#L1-L16`,
`docs/acceptance/owner-acceptance-v1.0.0.md#L1-L8`).

## Tested compatibility envelope

The only versioned profile is `rillcache-standalone-0.1`, revision `1`, in `draft`
status. It covers the exact tested head against Redis `8.10.2` and Valkey `9.1.2`,
with one standalone process, one owner-local data path, database 0 only, optional
private append-only persistence, and plain TCP or native TLS 1.3. It is an input
to compatibility gate C1, not a production or support commitment
(`docs/production-profile.md#L1-L20`, `ci/upstream/profile-v1.json#L3-L31`).

The advertised registry contains 247 command names. Discovery checks that
`COMMAND COUNT`, unfiltered `COMMAND LIST` and targeted `COMMAND INFO` metadata
agree; this proves registry consistency, not every option, subcommand or Redis
behaviour. The command matrix compares advertised presence and arity with pinned
upstream inventories, records absent-command replies and reviewed divergences, and
runs in default, one-worker and four-worker modes
(`docs/compatibility.md#L44-L58`, `tests/command_matrix.rs#L8-L59`).

The documented families include strings, bitmaps and string algorithms, lists,
sets, hashes, sorted sets, geospatial commands, private HyperLogLog, streams and
consumer groups, transactions, Pub/Sub and notifications, ACLs, TLS, eviction,
introspection and the optional append-only journal. A family name does not imply
every command, option or Redis behaviour; executed rows and area references are
authoritative (`docs/compatibility.md#L9-L28`, `docs/production-profile.md#L31-L76`).

The pinned client cases are redis-py `5.2.1`, node-redis `6.4.0` and go-redis
`v9.14.0`. Dragonfly `2.0.2`, Garnet `2.2.5` and dotnet `10.0.14` are daily
comparisons only, not compatibility gates; dotnet SDK `10.0.404` is a disposable
pilot-host dependency and never a gate or runtime dependency. The protected load
shape is RESP2 loopback traffic from 16 clients at pipeline 1 and 16 using `ping`,
`set`, `get-hit`, `get-miss` and `incr`, with 64-byte values and a 1,024-key
namespace, 30,000 warm-up requests, 300,000 measured requests, six repetitions
and one fixed server worker. It excludes coordinated-omission-corrected tails,
client saturation and queueing, mixed read/write or TTL-churn workloads, large
values, TLS, persistence and a second hardware generation
(`docs/compatibility-matrix.md#L14-L63`, `ci/daily-pins.json#L1-L32`).

Optional `redis-cli` interop skips when the CLI is unavailable unless
`RILLCACHE_REQUIRE_REDIS_CLI=1` is set; reference comparisons require a disposable
reference server (`tests/redis_cli_interop.rs#L5-L20`, `tests/reference.rs#L34-L58`).
The local differential corpus is deliberately bounded: its accounting records
assertions for 201 of 247 advertised names with explicit dispositions for the
remainder. This is coverage accounting, not full equivalence
(`docs/reference-conformance.md#L70-L82`, `docs/reference-conformance.md#L124-L150`).

The local baseline corpus is executable in the default, one-worker and four-worker
modes; it covers binary and empty values, pipelines, fragmented requests, expiry,
transactions, collections, streams, pub/sub and the supported command families.
Its optional native-reference comparison is ignored unless a disposable reference
address is supplied, so a green local baseline is not a full differential or
support result (`tests/reference_baseline.rs#L180-L231`,
`tests/reference_baseline.rs#L2059-L2088`, `tests/reference.rs#L34-L58`).

## How to read the boundary

| Classification | What the evidence supports |
| --- | --- |
| Implemented and tested | The draft profile’s declared command rows, discovery metadata, protocol limits, selected RESP3/session cases, pinned client cases and focused Rust suites. These are exact-head observations, not a general support promise. |
| Declared exclusion | Standalone topology, database 0 only, no cluster or replication, no modules or scripts/functions, no RDB interchange, and process-local at-most-once Pub/Sub. The server and boundary tests fail closed where the exclusion is exercised. |
| Evidence gap | Full Redis/Valkey equivalence, arbitrary client versions, full RESP3, TLS and persistence performance, cross-host failure modes, independent security review and a general production SLO are not established by the current cases. |
| Future work | Any broader claim requires a reviewed profile change, new focused tests and corresponding operational evidence. The readiness checklist still carries the C11 geospatial complexity/benchmark item; the unvalidated SLO cohort also requires an isolated rerun before it can be treated as evidence of the declared objectives. |

A green subset, a declared exclusion and an evidence gap are therefore different
states: none should be paraphrased as Redis/Valkey drop-in compatibility or
production readiness (`docs/production-readiness-gaps.md`,
`docs/compatibility.md`, `ci/upstream/profile-v1.json`).

## Wire, discovery and client boundaries

The request path is bounded before command execution. RESP arrays and bulk strings
are parsed without treating payloads as UTF-8; incomplete frames request more data,
whereas invalid terminators, oversized bulk strings, frames or argument lists fail
with protocol errors. Argument storage is capped, so an advertised argument count
cannot trigger an unbounded allocation (`src/protocol.rs#L1-L31`,
`src/protocol.rs#L73-L115`, `src/protocol.rs#L248-L338`).

Discovery is generated from the family-owned registry used for lookup and execution
metadata. The registry is flattened, strictly name-sorted and exposed through
`COMMAND`, `COMMAND COUNT`, `COMMAND LIST` and `COMMAND INFO`; these surfaces prove
internal metadata consistency, not Redis-wide behavioural equivalence or support
for unadvertised options (`src/engine/discovery/mod.rs#L28-L84`,
`src/engine/discovery/mod.rs#L1314-L1360`, `src/engine/discovery/mod.rs#L1560-L1608`).

RESP3 is a bounded subset: `HELLO 3` and documented Pub/Sub push frames work, but
full map, set, boolean, double, big-number, attribute, streaming-string and client
tracking surfaces are not claimed. Supported data commands retain their documented
RESP2-compatible forms (`docs/requirements/compatibility.md#L92-L100`,
`tests/resp3_client_subset.rs#L110-L145`). The pinned language-client matrix is
evidence only for its three versions and declared cases, not a support window,
cluster routing, caching or general client-library interoperability
(`docs/compatibility-matrix.md#L30-L43`, `docs/upstream-ci.md#L77-L104`).

## Explicit exclusions

The profile is standalone and single-database. There is no cluster routing,
replication, promotion or failover; cluster commands fail closed and `WAIT` returns
zero without replicas. Modules, Lua scripts and Redis Functions are not loadable or
executable. Non-zero `SELECT`, `MOVE`, `SWAPDB` and non-zero `COPY` database targets
are rejected. `SAVE` and `BGSAVE` reject RDB persistence, while `DUMP`, `RESTORE` and
`MIGRATE` reject Redis serialization interchange with one capability error. These
are explicit profile decisions, not dormant implementations. The boundary probes
exercise the persistence, replication and database restrictions, cluster/hash-tag
behaviour, module and `WAIT` surfaces, and serialization/admin exclusions in the
default, one-worker and four-worker modes; the unsupported dispatcher validates
arity before returning capability errors (`docs/unsupported.md#L1-L49`,
`docs/compatibility.md#L60-L104`, `src/engine/unsupported.rs#L1-L220`,
`tests/boundaries.rs#L88-L239`, `tests/unsupported_surface.rs#L91-L260`).

The supported migration route is offline `rillcache-migrate import` from a bounded
standard Redis/Valkey AOF command stream into the private journal. It accepts the
supported write surface and database 0, checkpoints and verifies the input prefix,
then requires backup verification and a controlled first start. It is not live
cutover, native RDB conversion, private-journal interchange or a transactional
import (`docs/migration.md#L1-L18`, `docs/migration.md#L76-L103`,
`tests/migration.rs#L102-L220`).

Pub/Sub is process-local and at-most-once: bounded queues can lose delivery on
disconnect, pressure, restart or crash, and it is not replicated. Stream consumer
groups provide acknowledged redelivery after client disconnect, with pending state
recorded in the journal; the documented contract explicitly does not promise that
consumer pending state survives server restart. Recovery beyond the process or host
needs an external durable transport (`docs/compatibility.md#L81-L88`,
`docs/streams.md#L108-L125`, `tests/stream_consumer_activity.rs#L330-L376`).

## Evidence boundary

```mermaid
flowchart TD
    Profile["Declared profile and command inventory"] --> Tests["Focused wire and Rust tests"]
    Profile --> Matrix["Pinned Redis Valkey and client matrix"]
    Tests --> Compatibility["Tested compatibility evidence"]
    Matrix --> Compatibility
    Compatibility --> Operations["Separate durability and SLO evidence"]
    Operations --> Acceptance["Candidate acceptance and maintainer review"]
    Acceptance --> Decision["Profile-scoped release decision"]
```
This flow shows why protocol evidence, operational measurements and human acceptance
cannot silently substitute for one another.

## Durability and recovery boundary

The private journal supports replay, CRC32 and optional HMAC-SHA256 framing,
rollback anchors, cooperative rewrite and a quiescent verified backup/restore
path. Crash and storage-fault drills establish bounded tested behaviour: `always`
recovers acknowledged writes after SIGKILL, `everysec` recovers a contiguous prefix,
and drills cover ENOSPC, short writes and rewrite failure. This is not a system of
record or a generic power-loss guarantee; RDB/interoperable AOF, online or
incremental backup, point-in-time recovery, distributed writer coordination,
device EIO, power loss and filesystem corruption remain outside the profile
(`docs/persistence.md#L371-L415`, `tests/durability_crash.rs#L7-L20`,
`tests/durability_faults.rs#L5-L29`, `tests/recovery_matrix_contract.rs#L7-L42`).

The single-node contract requires one process, one owner-local data path, storage
that honours `fsync`, a supervisor restart policy, health routing and independently
verified off-host archives. A second writer must not be promoted over a failed
instance. Host loss is recovered by restoring a verified archive, never by an
election or promotion (`docs/availability.md#L1-L42`,
`docs/standalone-incident-runbook.md#L1-L18`).

At restart, a complete checksum-verified journal prefix is replayed and an
incomplete final transaction is discarded; a corrupt middle section fails startup.
The measured RPO/RTO rows are candidate-, host- and dataset-specific, not promises
for every storage or failure mode (`docs/availability.md#L43-L101`). A declared
standalone SLO v1 exists, but it is not a general service guarantee or an
independently validated production SLO. The availability contract still explicitly
excludes automatic failover, cross-host RPO/RTO, online backup, archive-retention
automation and device or filesystem guarantees (`ci/slo-v1.json#L1-L23`,
`docs/slo-and-capacity.md#L1-L59`, `docs/availability.md#L102-L124`).

## Resource, performance and release boundaries

The default data path has one owner. The declared capacity envelope is admission,
not throughput: 128 clients, 64 MiB logical payload and 1 MiB/2 MiB request bounds;
`--storage-owners` is experimental and no cross-owner capacity claim is made
(`docs/production-profile.md#L498-L537`). Payload accounting is not RSS accounting,
and fixed workers provide no CPU fairness or latency deadline
(`docs/production-profile.md#L181-L280`).

The stated SLO v1 is a declared standalone envelope, not a general capacity promise:
800 mixed-workload operations/second median, p50 at most 5 ms, p99 at most 150 ms,
zero protocol errors, clean restart within 2 seconds and RSS at most 268,435,456 B.
The current 2026-12-01 cohort ran on a shared k3s node with a 24.3 one-minute load
average and a 2.5× spread between minimum and maximum throughput, so it is explicitly
**not an SLO validation**. Its measured throughput and p99 missed their targets;
the other recorded values are observations, not passes, because the host was
contended. The objectives remain unvalidated until the procedure is rerun on
isolated hardware; the checker and contract test require the unvalidated status,
controlled-run procedure and durability floors to remain documented
(`ci/slo-v1.json#L1-L23`, `docs/slo-and-capacity.md#L1-L59`,
`scripts/check_slo_baseline.py#L1-L114`, `tests/slo_contract.rs#L7-L60`).

This evidence does not establish TLS or persistence performance, multi-host capacity,
general production tails or production readiness. The canonical readiness checklist
contains contradictory generations: its opening header says `PRODUCTION READY`,
while the executable documentation checks require an explicit not-ready status and
its V5 record says the acceptance verdict is **STOP** with no production acceptance
claimed. C11 geospatial complexity remains an open checklist item. Treat the
not-ready early-stage boundary, the open C11 item and the STOP verdict as the
limitation; a maintainer acceptance row or a checklist gate summary cannot widen
it (`docs/production-readiness-gaps.md#L1-L16`,
`docs/production-readiness-gaps.md#L374-L378`,
`docs/production-readiness-gaps.md#L1981-L2047`,
`scripts/production_readiness.py#L20-L31`,
`scripts/test_check_acceptance.py#L104-L123`).

Release acceptance has five scopes: `profile`, `security`, `performance`, `recovery`
and `release`. A valid decision is tied to the exact candidate, names the reviewer
and scope, cites evidence and records findings and retest evidence. Maintainer
acceptance is permitted but is not independent review
(`docs/release-acceptance.md#L8-L25`, `docs/release-acceptance.md#L37-L91`).

The current signoff registry is candidate-specific rather than a blanket release
certificate. It records signed maintainer profile and release rows for
`b27da3441219514a2e9badb777be3dfbcd0904dd`, but leaves that candidate's security,
performance and recovery rows `unassigned`; a later `f69d992c1584889aaf2fd2a4895ae89c7951a009`
candidate has maintainer signatures for all five scopes, while the independent
security row remains unfilled. The acceptance checker permits maintainer or
independent human reviewers, validates full candidate SHAs, evidence, review scope,
findings and dates, and `--require-all` is the mode that requires every scope
(`docs/acceptance/signoffs.tsv#L1-L11`, `scripts/check_acceptance.py#L2-L16`).
These records are review evidence, not independent assurance or a production
certification.

## How to verify a boundary change

1. Define command, option, protocol and invalid-input behaviour, including binary,
   empty, concurrent and failure cases.
2. Add deterministic focused tests and update the command/profile or exclusion
   matrix; for persistence, include replay and fault evidence where relevant.
3. Run focused offline tests and `cargo test --offline --locked`; use pinned
   native/client jobs only for their declared scope.
4. Check the relevant area guide, acceptance registry and canonical readiness
   checklist before changing a boundary statement.
5. Do not turn a stub, plan, local benchmark, project probe or green subset into a
   production, drop-in or independent-review claim.

For contributor checks see [testing and delivery](../development/testing-and-delivery.md);
for security and audit boundaries see [security and audit](../operations/security-and-audit.md);
for client lifecycle and discovery see [client sessions and discovery](../protocol/client-sessions-and-discovery.md).
