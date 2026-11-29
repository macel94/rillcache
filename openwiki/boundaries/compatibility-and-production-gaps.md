---
type: boundary
title: Compatibility and production boundaries
description: Evidence-backed limits of Rillcache’s tested Redis and Valkey protocol surface, explicit exclusions, operational boundaries and acceptance evidence still required before production claims.
tags: [compatibility, unsupported, production-readiness, redis, boundaries]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T21:28:50.340Z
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
generated: { by: "openwiki/0.9.0", at: "2026-11-29T21:28:50.340Z" }
---

# Compatibility and production boundaries

Rillcache implements a tested, growing Redis-wire-protocol subset. It is **not
production ready**, is not a drop-in Redis replacement, and this page makes no
support promise beyond the documented profile and tests. A passing command,
probe or benchmark proves only its declared scope; it does not prove support for
other commands, client versions, topologies, workloads, durability modes or SLOs.

## Tested compatibility envelope

The versioned profile is `rillcache-standalone-0.1`, version `1`, and remains in
`draft` status. It pins Redis `8.10.2` and Valkey `9.1.2`; the profile manifest
requires one standalone process, one owner-local data path, database 0 only,
optional private append-only persistence and plain TCP or native TLS 1.3. It
explicitly says that a row is evidence for the exact tested head only, not a
production, drop-in or support claim (`ci/upstream/profile-v1.json#L3-L31`).

The discovery registry advertises at least 240 commands; the committed command
matrix currently records 247 advertised names and compares presence and arity
against the pinned references. `COMMAND COUNT`, `COMMAND LIST` and targeted
metadata are consistency checks, not proof that every option or subcommand has
Redis-equivalent behaviour. `tests/command_matrix.rs` runs the matrix in default,
one-worker and four-worker modes and fails if the tested head, absent-command
replies or documented exclusions drift (`ci/upstream/profile-v1.json#L36-L55`,
`tests/command_matrix.rs#L8-L59`).

The declared families cover strings, bitmaps and string algorithms, lists, sets,
hashes, sorted sets, HyperLogLog with a private representation, geospatial
commands, streams and consumer groups, transactions, Pub/Sub and keyspace
notifications, ACL/password authentication, native TLS 1.3, bounded memory and
introspection commands, and an optional append-only journal with `always`,
`everysec` and `no` fsync policies. Family names do not imply every command,
option or Redis behaviour; the profile's executed rows and area guides remain
authoritative (`docs/compatibility.md#L1-L27`,
`docs/production-profile.md#L31-L76`).

The tested upstream matrix is deliberately narrow. Redis `8.10.2` and Valkey
`9.1.2` are compatibility references; Dragonfly `2.0.2`, Garnet `2.2.5` and
dotnet `10.0.14` are daily comparisons only. The pinned client cases are
redis-py `5.2.1`, node-redis `6.4.0` and go-redis `v9.14.0`. The protected load
shape is RESP2 loopback traffic from 16 clients at pipeline 1 and 16 using
`ping`, `set`, `get-hit`, `get-miss` and `incr`, with 64-byte values and a
1,024-key namespace. It does not model TLS, persistence, large values, mixed
workloads, client saturation, coordinated-omission-corrected tails or another
hardware generation (`docs/compatibility-matrix.md#L14-L63`).

The client matrix exercises only its declared cases, including handshake,
authentication and ACL, RESP2/RESP3 round-trips, pipelines, transactions,
Pub/Sub, errors, reconnect and TLS identity rejection. Optional `redis-cli`
interop skips when the CLI is unavailable unless
`RILLCACHE_REQUIRE_REDIS_CLI=1` is set; reference comparisons are ignored unless
a disposable reference server is supplied. These are evidence boundaries, not
arbitrary-client support promises (`docs/compatibility-matrix.md#L35-L50`,
`tests/redis_cli_interop.rs#L5-L20`, `tests/reference.rs#L34-L58`).

## Explicit exclusions and fail-closed surfaces

Unsupported capability branches return bounded errors, empty registries or
standalone replies rather than fabricating state:

- Cluster routing is disabled: there are no topology redirects, hash-slot
  routing, slot tables or distributed cluster state. `CLUSTER` subcommands fail
  closed, while `CLUSTER HELP` is only explanatory.
- Replication, promotion and failover are absent. The server is standalone with
  no replicas; `WAIT` returns zero without waiting for replicas.
- Only database 0 exists. Nonzero `SELECT`, `MOVE`, `SWAPDB` and nonzero `COPY`
  database targets are rejected without changing the shared keyspace.
- Modules are not loadable: `MODULE LIST` is empty, help is bounded, and loading
  or unloading returns an explicit unsupported error.
- Lua scripts and Redis Functions are absent. `SCRIPT FLUSH` and `FUNCTION FLUSH`
  acknowledge empty registries; they do not imply execution support. Named
  execution and management entry points fail closed.
- `SAVE` and `BGSAVE` report that RDB persistence is unsupported. `DUMP`,
  `RESTORE` and `MIGRATE` return the named serialization capability error, and
  `LASTSAVE` remains zero. Redis RDB and multipart-AOF interchange are not
  supported.
- RESP3 is a bounded subset: `HELLO 3` and push frames are supported where
  documented, but full map/set/boolean/double/big-number/attribute/streamed
  string and tracking surfaces are not claimed.

These are explicit profile decisions, not dormant implementations. The command
matrix records every pinned upstream name that is absent and its exact wire
reply; `tests/unsupported_surface.rs` exercises representative cluster,
module, serialization and administrative boundaries in all worker modes
(`docs/unsupported.md#L1-L18`, `docs/unsupported.md#L51-L100`,
`tests/unsupported_surface.rs#L91-L180`).

A related operational boundary is that Pub/Sub is process-local and at-most-once:
queues are bounded and delivery is lost on disconnect, pressure, restart or
crash. Stream consumer groups provide acknowledged redelivery across client
disconnects, but neither messaging path is replicated. Consumer and pending state
is journaled and rebuilt on replay; the documented delivery contract still does
not extend to a general replicated or external-durable transport
(`docs/compatibility.md#L60-L104`, `docs/streams.md#L108-L125`,
`docs/unsupported.md#L36-L49`).

## Evidence boundary

```mermaid
flowchart TD
    A["Declared profile and command inventory"] --> B["Focused wire and Rust tests"]
    A --> C["Pinned Redis Valkey and client matrix"]
    B --> D["Compatibility evidence"]
    C --> D
    D --> E["Separate durability and SLO evidence"]
    E --> F["Acceptance registry and independent review"]
    F --> G["No production claim until required gaps are closed"]
```
This flow separates protocol evidence from operational measurements and human
acceptance; none of those layers can silently substitute for another.

The differential corpus now accounts for every advertised name either with an
assertion or an explicit disposition. That is coverage accounting, not proof of
every edge case, workload or isolation property. The documentation test runs
the readiness checker and regression suite in the required CI graph, but the
repository still distinguishes executable project evidence from independent
human validation (`docs/production-readiness-gaps.md#L1810-L1855`,
`tests/documentation.rs#L55-L115`).

## Durability and operational limits

The private journal supports replay, CRC32 and optional HMAC-SHA256 framing,
rollback anchors, cooperative `BGREWRITEAOF`, fsync policies and a quiescent
verified backup/restore path. Crash and storage-fault drills establish bounded
acknowledgement behaviour: `always` preserves acknowledged writes in the tested
crash path, `everysec` has a contiguous acknowledged-prefix boundary, and tmpfs
drills cover `ENOSPC`, short writes and rewrite failure. These are tested
contracts, not a system-of-record or power-loss guarantee
(`docs/production-readiness-gaps.md#L470-L648`).

The current profile explicitly excludes RDB and interoperable AOF, online or
incremental backup, point-in-time recovery, distributed writer leases and
cross-platform recovery. Device-level `EIO`, power loss, block rotation and
filesystem corruption are not claimed. Backup is a quiescent verified archive,
not an online snapshot or PITR mechanism (`ci/upstream/profile-v1.json#L19-L31`,
`docs/production-readiness-gaps.md#L570-L648`).

Resource and deployment limits remain material: one standalone process and one
owner-local data path, Linux `x86_64` as the verified platform, process-local
admission and authentication budgets, and no deployment-wide rate limiter. ACLs
do not create tenant isolation, payload budgets are not RSS limits, and the
fixed-worker scheduler supplies no CPU fairness or latency deadline. Multi-process
or replicated deployments therefore need external controls and are outside the
declared profile (`docs/production-profile.md#L17-L30`,
`docs/compatibility.md#L103-L145`).

The SLO v1 evidence is a declared standalone workload envelope, not an accepted
production SLO. The documented checks cover 800 mixed-workload operations/second
median, p50 at most 5 ms, p99 at most 150 ms, zero protocol errors, clean restart
within 2 seconds and RSS at most 256 MiB for the stated run. It does not establish
TLS or persistence performance, production tail behaviour, multi-host capacity
or another hardware generation (`docs/slo-and-capacity.md#L1-L59`,
`tests/slo_contract.rs#L7-L49`).

## Acceptance and independent review

A release candidate needs `profile`, `security`, `performance`, `recovery` and
`release` rows. `security` may be signed only by an independent reviewer; signed
rows require a full candidate SHA, named reviewer, evidence, ISO date, review
scope and closed findings. `unassigned` and `withheld` are visible non-accepted
states; ordinary validation permits them, but `--require-all` and exact-candidate
release validation reject them (`docs/release-acceptance.md#L8-L25`,
`docs/release-acceptance.md#L37-L91`, `scripts/check_acceptance.py#L1-L18`,
`scripts/check_acceptance.py#L132-L184`).

For candidate `b27da3441219514a2e9badb777be3dfbcd0904dd`, `profile` and `release`
are signed by the maintainer. `security`, `performance` and `recovery` are
`unassigned`; findings F-001, F-002 and F-003 remain open. Performance and
recovery evidence is described as complete in the findings log, but their
candidate-specific acceptance signatures are still absent
(`docs/acceptance/signoffs.tsv#L1-L6`, `docs/acceptance/findings.tsv#L1-L4`).

The independent-review charter is published, but no reviewer is appointed and
`SO-2` remains outstanding. It defines ten threat surfaces and fourteen cases;
its findings log keeps F-01 (the implicit no-password default and unbounded
unauthenticated sessions), F-02 (RSS and kernel-OOM behaviour), F-03 (slow-client
fairness and tenant reservation) and F-04 (the independent terminator
anti-bypass/certificate-status boundary) open. The project-authored
`scripts/security_review_probe.py` covers twelve cases (P-01 through P-09, P-11,
P-12 and P-14) and records P-10 privileged OOM drills and P-13 offline rebuilds
as explicit skips with prerequisite reasons; it emits case-keyed table or JSON
results and fails closed when the binary is missing. This is repeatable project
evidence for reviewer re-execution, not an independent review, third-party
verdict or sign-off; even P-12 does not cover audit-key rotation or the external
collector named by the charter (`docs/security/independent-review.md#L1-L31`,
`docs/security/independent-review.md#L44-L80`,
`docs/security/independent-review.md#L102-L153`,
`scripts/security_review_probe.py#L1-L44`,
`scripts/security_review_probe.py#L581-L644`,
`scripts/test_security_review_probe.py#L15-L39`).

The canonical checklist status is **NOT PRODUCTION READY**. Its current gate
summary records compatibility as partial with C11 open, security and transport
partial with S1 and S5 open, verification partial with V3 open, and no open items
for its declared durability, availability, observability, resource, performance
or binary-distribution gates—while retaining their explicit exclusions and
limits. This does not make the repository production ready: V3 and the open
security acceptance state alone prevent that claim, and the checklist remains
the authority for status (`docs/production-readiness-gaps.md#L1-L16`,
`docs/production-readiness-gaps.md#L35-L80`).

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
