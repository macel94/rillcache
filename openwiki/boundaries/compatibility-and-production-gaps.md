---
type: boundary
title: Compatibility and production boundaries
description: Evidence-backed limits of Rillcache’s tested Redis and Valkey protocol surface, deployment profile, operational boundaries and candidate-specific acceptance gaps. It separates compatibility tests, human acceptance and production readiness.
tags: [compatibility, unsupported, production-readiness, redis, boundaries]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-30T08:08:42.578Z
sources:
  - id: openwiki-source-4fa3524567a5716d4731b072
    resource: repo://ci/slo-v1.json
  - id: openwiki-source-4eea667aeacec0bf591770a7
    resource: repo://ci/upstream/profile-v1.json
  - id: openwiki-source-f0f3eb987050f57075387e68
    resource: repo://docs/acceptance/findings.tsv
  - id: openwiki-source-2ebd60ec7fcf22573068e5c5
    resource: repo://docs/acceptance/signoffs.tsv
  - id: openwiki-source-1e8733fb319d9fc0ba9c1e2f
    resource: repo://docs/ci-benchmark-review.md
  - id: openwiki-source-13b88bc68a8f7d3107a6a226
    resource: repo://docs/compatibility-matrix.md
  - id: openwiki-source-491734283c0612f21b1858f0
    resource: repo://docs/compatibility.md
  - id: openwiki-source-22a3c0b93000f81a593a9bcb
    resource: repo://docs/durability-benchmarks.md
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
  - id: openwiki-source-2e29c46aa9900102b40d2a9f
    resource: repo://docs/security/independent-review.md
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
  - id: openwiki-source-f26413961a085fc9c6a23b4e
    resource: repo://scripts/security_review_probe.py
  - id: openwiki-source-a940a1d796e3291af6f12314
    resource: repo://scripts/test_check_acceptance.py
  - id: openwiki-source-fbea6da3c7a1f443806e4955
    resource: repo://scripts/test_security_review_probe.py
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
  - id: openwiki-source-2f9c767bcfca953553c05d19
    resource: repo://tests/durability_crash.rs
  - id: openwiki-source-e1b9a63022b9e84ddc8bdf84
    resource: repo://tests/durability_faults.rs
  - id: openwiki-source-26f7552c4be3cb3adc2d2112
    resource: repo://tests/redis_cli_interop.rs
  - id: openwiki-source-fbeacbafb7704906bae36231
    resource: repo://tests/reference.rs
  - id: openwiki-source-e7df2c90b7ec740840811e6f
    resource: repo://tests/resp3_client_subset.rs
  - id: openwiki-source-fdf89b772c3fe634921300db
    resource: repo://tests/sessions.rs
  - id: openwiki-source-b6ada455759c2274aaf2834c
    resource: repo://tests/slo_contract.rs
  - id: openwiki-source-dac36547cdfa4d8292e15c6a
    resource: repo://tests/stream_claim.rs
  - id: openwiki-source-6382683ea9937da2dee9b48d
    resource: repo://tests/stream_consumer_activity.rs
  - id: openwiki-source-e6e2b0066bbd9f4b898df142
    resource: repo://tests/stream_pel_tombstones.rs
  - id: openwiki-source-752ca826b2e5c2d392344065
    resource: repo://tests/unsupported_surface.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-30T08:08:42.578Z" }
---

# Compatibility and production boundaries

Rillcache implements a tested, growing Redis-wire-protocol subset. It is **not
production ready**, is not a drop-in Redis or Valkey replacement, and this page
makes no support promise beyond the declared profile and tests. A passing command,
probe or benchmark proves only its stated scope; it does not prove other commands,
client versions, topologies, workloads, durability modes or SLOs.

## Tested compatibility envelope

The versioned profile is `rillcache-standalone-0.1`, version `1`, and remains in
`draft` status. It pins Redis `8.10.2` and Valkey `9.1.2`; its manifest requires
one standalone process, one owner-local data path, database 0 only, optional
private append-only persistence and plain TCP or native TLS 1.3. The manifest
explicitly limits each row to evidence for the exact tested head, not a
production, drop-in or general support claim (`ci/upstream/profile-v1.json#L3-L31`).

The tested head advertises 247 command names. The command matrix compares command
presence and arity with the pinned references and records every absent name and
its expected wire disposition. `COMMAND COUNT`, `COMMAND LIST` and targeted
metadata are consistency checks, not proof that every option or subcommand has
Redis-equivalent behaviour. The matrix runs in default, one-worker and
four-worker modes and fails when the tested head, absent-command replies or
exclusions drift (`docs/production-readiness/command-matrix.md#L48-L76`,
`tests/command_matrix.rs#L8-L59`).

The declared families cover strings, bitmaps and string algorithms, lists, sets,
hashes, sorted sets, private HyperLogLog, geospatial commands, streams and
consumer groups, transactions, Pub/Sub and keyspace notifications, ACL/password
authentication, native TLS 1.3, bounded memory and introspection commands, and an
optional append-only journal with `always`, `everysec` and `no` fsync policies.
Family names do not imply every command, option or Redis behaviour; the profile’s
executed rows and area guides remain authoritative (`docs/compatibility.md#L1-L27`,
`docs/production-profile.md#L31-L76`).

Redis `8.10.2` and Valkey `9.1.2` are the compatibility references. Dragonfly
`2.0.2`, Garnet `2.2.5` and dotnet `10.0.14` are daily comparisons only. The
pinned client cases are redis-py `5.2.1`, node-redis `6.4.0` and go-redis
`v9.14.0`; no other release or client version is evidence (`docs/compatibility-matrix.md#L14-L50`).

The protected load shape is RESP2 loopback traffic from 16 clients at pipeline 1
and 16 using `ping`, `set`, `get-hit`, `get-miss` and `incr`, with 64-byte values
and a 1,024-key namespace. It does not model TLS, persistence, large values,
mixed workloads, client saturation, coordinated-omission-corrected tails or a
second hardware generation (`docs/compatibility-matrix.md#L35-L63`). Optional
`redis-cli` interop skips when the CLI is unavailable unless
`RILLCACHE_REQUIRE_REDIS_CLI=1` is set; reference comparisons require a disposable
reference server (`tests/redis_cli_interop.rs#L5-L20`, `tests/reference.rs#L34-L58`).

## Explicit exclusions and failure boundaries

The profile declares a standalone, single-database deployment. There is no
cluster routing, topology redirect, hash-slot state, replication, promotion or
failover; `CLUSTER` subcommands fail closed except for explanatory `HELP`, and
`WAIT` does not wait for replicas. Non-zero `SELECT`, `MOVE`, `SWAPDB` and
non-zero `COPY` database targets are rejected. Modules, Lua scripts and Redis
Functions are not loadable or executable: empty-registry flush acknowledgements
do not imply execution support. `SAVE` and `BGSAVE` reject RDB persistence;
`DUMP`, `RESTORE` and `MIGRATE` reject interchange, and `LASTSAVE` remains zero.
RESP3 is a bounded subset: `HELLO 3` and documented push frames work, but the
full map/set/boolean/double/big-number/attribute/streaming and tracking surfaces
are not claimed (`docs/compatibility.md#L35-L101`,
`docs/production-profile.md#L31-L76`, `tests/unsupported_surface.rs#L91-L180`).

These are explicit profile decisions, not dormant implementations. The command
matrix accounts for every pinned upstream name, while focused unsupported-surface
tests exercise representative cluster, module, serialization and administrative
boundaries in all worker modes (`docs/production-readiness/command-matrix.md#L69-L76`,
`tests/unsupported_surface.rs#L91-L180`).

Pub/Sub is process-local and at-most-once: bounded queues can lose delivery on
disconnect, pressure, restart or crash, and it is not replicated. Stream consumer
groups provide acknowledged redelivery across client disconnects, with pending
state recorded in the journal, but recovery beyond the process or host needs an
external durable transport (`docs/compatibility.md#L60-L104`,
`docs/streams.md#L108-L125`).

## Evidence boundary

```mermaid
flowchart TD
    Profile["Declared profile and command inventory"] --> Tests["Focused wire and Rust tests"]
    Profile --> Matrix["Pinned Redis Valkey and client matrix"]
    Tests --> Compatibility["Tested compatibility evidence"]
    Matrix --> Compatibility
    Compatibility --> Operations["Separate durability and SLO evidence"]
    Operations --> Acceptance["Candidate acceptance registry and human review"]
    Acceptance --> Decision["Production claim only after required gaps close"]
```
This flow shows why protocol evidence, operational measurements, human acceptance
and production readiness cannot silently substitute for one another.

The canonical readiness checklist is authoritative for the current gate state,
not a roadmap promise. Its gate summary marks compatibility partial with C11 open,
security and transport partial with S1 and S5 open, and verification partial with
V3 open; other gates have no open item only with their exclusions and limits
recorded (`docs/production-readiness-gaps.md#L49-L74`).

## Durability and operational limits

The private journal supports replay, CRC32 and optional HMAC-SHA256 framing,
rollback anchors, cooperative `BGREWRITEAOF`, fsync policies and a quiescent
verified backup/restore path. Crash and storage-fault drills establish bounded
acknowledgement behaviour in the tested paths, not a system-of-record or generic
power-loss guarantee. RDB and interoperable AOF, online or incremental backup,
point-in-time recovery, distributed writer leases and cross-platform recovery are
excluded (`ci/upstream/profile-v1.json#L19-L31`,
`docs/production-readiness-gaps.md#L470-L648`).

Resource and deployment limits remain material: one standalone process, one
owner-local data path and Linux `x86_64` as the verified platform. Admission and
authentication budgets are process-local; ACLs do not create tenant isolation,
payload budgets are not RSS limits, and fixed workers provide no CPU fairness or
latency deadline. Multi-process or replicated deployments need external controls
and are outside the declared profile (`docs/production-profile.md#L17-L30`,
`docs/compatibility.md#L103-L145`).

The SLO evidence is a declared standalone workload envelope, not an accepted
production SLO. Its stated run covers 800 mixed-workload operations/second
median, p50 at most 5 ms, p99 at most 150 ms, zero protocol errors, clean restart
within 2 seconds and RSS at most 256 MiB. It does not establish TLS or
persistence performance, production tails, multi-host capacity or another
hardware generation (`docs/slo-and-capacity.md#L1-L59`,
`tests/slo_contract.rs#L7-L49`).

## Acceptance and independent review

A release candidate needs `profile`, `security`, `performance`, `recovery` and
`release` rows. Security may be accepted by a named maintainer or an independent
reviewer; maintainer acceptance is not independent review. Signed rows require a
full candidate SHA, named reviewer, existing evidence, ISO date, review scope and
closed findings. `unassigned` and `withheld` are visible non-accepted states:
ordinary validation permits them, but `--require-all` and exact-candidate release
validation reject them (`docs/release-acceptance.md#L8-L25`,
`docs/release-acceptance.md#L37-L91`, `scripts/check_acceptance.py#L21-L42`,
`scripts/check_acceptance.py#L132-L184`).

For candidate `b27da3441219514a2e9badb777be3dfbcd0904dd`, `profile` and `release`
are signed by the maintainer. `security`, `performance` and `recovery` are
`unassigned`; findings F-001, F-002 and F-003 remain open. Performance and
recovery evidence is described as complete in the findings log, but their
candidate-specific acceptance signatures are absent. Therefore project tests,
benchmarks and partial registry rows do not constitute release acceptance
(`docs/acceptance/signoffs.tsv#L1-L6`, `docs/acceptance/findings.tsv#L1-L4`).

The independent-review charter is published with ten threat surfaces and fourteen
penetration cases, but no independent reviewer is appointed and `SO-2` remains
outstanding. F-01 through F-04 remain open; the charter explicitly treats them as
known residual risks. The project-authored probe covers twelve cases and records
P-10 privileged OOM drills and P-13 offline rebuilds as skips with prerequisite
reasons. Its tests require every charter case to be runnable or skipped, pin skip
reasons, require missing-binary failure, and pin case-keyed table output. The
probe is repeatable project evidence for reviewer re-execution, never an
independent verdict, third-party review or sign-off; P-12 does not cover audit-key
rotation or the external collector named by the charter (`docs/security/independent-review.md#L1-L31`,
`docs/security/independent-review.md#L44-L80`,
`docs/security/independent-review.md#L102-L153`,
`scripts/security_review_probe.py#L1-L44`,
`scripts/security_review_probe.py#L581-L644`,
`scripts/test_security_review_probe.py#L15-L39`).

The resulting status is **NOT PRODUCTION READY**. The checklist’s open C11, S1,
S5 and V3 work, together with the unaccepted candidate scopes, prevents a
production claim even where individual gates have no open implementation item.
The acceptance registry records human decisions for an exact candidate; the
readiness checklist records the broader production boundary. Neither is replaced
by a green test subset (`docs/production-readiness-gaps.md#L1-L16`,
`docs/production-readiness-gaps.md#L833-L867`,
`docs/production-readiness-gaps.md#L1904-L1925`).

## How to verify a boundary change

1. Define command, option, protocol and invalid-input behaviour, including binary,
   empty, concurrent and failure cases.
2. Add deterministic focused tests and update the command/profile or exclusion
   matrix; for persistence, include replay and fault evidence where relevant.
3. Run the focused offline tests and `cargo test --offline --locked`; use pinned
   native/client jobs only for their declared scope.
4. Check the relevant area guide, acceptance registry and canonical readiness
   checklist before changing a boundary statement.
5. Do not turn a stub, plan, local benchmark, project probe or green subset into
   a production or independent-review claim.

For contributor checks see [testing and delivery](../development/testing-and-delivery.md);
for security and audit boundaries see [security and audit](../operations/security-and-audit.md);
for client lifecycle and discovery see [client sessions and discovery](../protocol/client-sessions-and-discovery.md).
