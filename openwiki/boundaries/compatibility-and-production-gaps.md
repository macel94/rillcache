---
type: boundary
title: Compatibility and production gaps
description: Evidence-backed limits of Rillcache’s tested Redis and Valkey protocol surface, declared deployment profile, release acceptance and remaining production boundaries. It separates implemented behaviour, explicit exclusions, measured evidence and maintainer decisions.
tags: [compatibility, unsupported, production-readiness, redis, boundaries]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-01T18:38:11.769Z
sources:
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
  - id: openwiki-source-1e8733fb319d9fc0ba9c1e2f
    resource: repo://docs/ci-benchmark-review.md
  - id: openwiki-source-13b88bc68a8f7d3107a6a226
    resource: repo://docs/compatibility-matrix.md
  - id: openwiki-source-491734283c0612f21b1858f0
    resource: repo://docs/compatibility.md
  - id: openwiki-source-22a3c0b93000f81a593a9bcb
    resource: repo://docs/durability-benchmarks.md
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
  - id: openwiki-source-b138603b71267515f1605cc6
    resource: repo://src/protocol.rs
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
  - id: openwiki-source-4a20a701ca5a8f135e07d2be
    resource: repo://tests/migration.rs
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
generated: { by: "openwiki/0.9.0", at: "2026-12-01T18:38:11.769Z" }
---

# Compatibility and production gaps

Rillcache implements a tested, growing Redis-wire-protocol subset. It is **not a
drop-in Redis or Valkey replacement**: compatibility is bounded by the published
profile, tests and exclusions. The repository's compatibility guide describes the
software as early-stage and not a production-ready drop-in replacement; a
maintainer acceptance record cannot widen that tested boundary or establish
independent operational assurance (`docs/compatibility.md#L1-L6`,
`docs/production-readiness-gaps.md#L1-L16`,
`docs/acceptance/owner-acceptance-v1.0.0.md#L1-L8`).

## Tested compatibility envelope

The only versioned profile is `rillcache-standalone-0.1`, revision `1`, in `draft`
status. It covers the exact tested head against Redis `8.10.2` and Valkey `9.1.2`,
with one standalone process, one owner-local data path, database 0 only, optional
private append-only persistence, and plain TCP or native TLS 1.3. It is an input to
compatibility gate C1, not a claim that every Redis feature is supported
(`docs/production-profile.md#L1-L20`, `ci/upstream/profile-v1.json#L3-L31`).

The current command registry advertises 247 names. Discovery checks that
`COMMAND COUNT`, the unfiltered `COMMAND LIST` and targeted `COMMAND INFO`
metadata agree; this is a registry-consistency check, not proof of every option or
subcommand. The command matrix compares advertised presence and arity with pinned
upstream inventories, records absent-command replies and reviewed divergences, and
runs in default, one-worker and four-worker modes (`docs/compatibility.md#L44-L58`,
`tests/command_matrix.rs#L8-L59`).

The declared families include strings, bitmaps and string algorithms, lists, sets,
hashes, sorted sets, geospatial commands, private HyperLogLog, streams and
consumer groups, transactions, Pub/Sub and notifications, ACLs, TLS, eviction,
introspection and the optional append-only journal. A family name does not imply
every command, option or Redis behaviour; executed rows and area references remain
authoritative (`docs/compatibility.md#L9-L28`,
`docs/production-profile.md#L31-L76`).

The pinned client cases are redis-py `5.2.1`, node-redis `6.4.0` and go-redis
`v9.14.0`. Dragonfly `2.0.2`, Garnet `2.2.5` and dotnet `10.0.14` are daily
comparisons only, never compatibility gates. No other release or client version
is evidence (`docs/compatibility-matrix.md#L14-L43`). The protected load shape is
RESP2 loopback traffic from 16 clients at pipeline 1 and 16 using `ping`, `set`,
`get-hit`, `get-miss` and `incr`, with 64-byte values and a 1,024-key namespace.
It excludes TLS, persistence, mixed workloads, large values, client saturation,
coordinated-omission-corrected tails and another hardware generation
(`docs/compatibility-matrix.md#L47-L63`).

Optional `redis-cli` interop skips when the CLI is unavailable unless
`RILLCACHE_REQUIRE_REDIS_CLI=1` is set; reference comparisons require a disposable
reference server (`tests/redis_cli_interop.rs#L5-L20`, `tests/reference.rs#L34-L58`).
The local differential corpus is deliberately bounded: current accounting records
201 of 247 advertised names with explicit dispositions for the remainder. This is
coverage accounting, not full equivalence (`docs/reference-conformance.md#L70-L82`).

## Wire and discovery boundaries

The request path is deliberately bounded before command execution. RESP arrays and
bulk strings are parsed without interpreting payloads as UTF-8; incomplete frames
return a need-more-data result, while invalid terminators, oversized bulk strings,
frames, or argument lists fail with protocol errors. Small commands use stack-held
argument references and larger commands use a capped vector, so an advertised
argument count is not allowed to trigger an unbounded allocation
(`src/protocol.rs#L1-L31`, `src/protocol.rs#L73-L115`, `src/protocol.rs#L248-L338`).

Discovery is generated from the same family-owned registry used for lookup and
execution metadata. The registry is flattened, strictly name-sorted and exposed
through `COMMAND`, `COMMAND COUNT`, `COMMAND LIST` and `COMMAND INFO`; these
surfaces therefore prove internal registry consistency and key metadata, not
Redis-wide behavioural equivalence or support for unadvertised options
(`src/engine/discovery/mod.rs#L28-L84`, `src/engine/discovery/mod.rs#L1314-L1360`,
`src/engine/discovery/mod.rs#L1560-L1608`). The executable matrix reruns the
advertised/absent-command comparison in default, one-worker and four-worker modes,
so a registry drift or newly successful excluded command is visible in the gate
rather than silently becoming a compatibility claim (`tests/command_matrix.rs#L8-L59`).

## Explicit exclusions and delivery boundaries

The profile is standalone and single-database. There is no cluster routing,
replication, promotion or failover; cluster commands fail closed and `WAIT`
returns zero without replicas. Modules, Lua scripts and Redis Functions are not
loadable or executable. Non-zero `SELECT`, `MOVE`, `SWAPDB` and non-zero `COPY`
database targets are rejected. `SAVE` and `BGSAVE` reject RDB persistence, while
`DUMP`, `RESTORE` and `MIGRATE` reject Redis serialization interchange with one
capability error. These are explicit profile decisions, not dormant
implementations (`docs/unsupported.md#L1-L49`, `docs/compatibility.md#L60-L104`,
`tests/unsupported_surface.rs#L91-L220`).

The supported migration route is offline `rillcache-migrate import` from a bounded
standard Redis/Valkey AOF command stream into the private journal. It accepts the
supported write surface and database 0, checkpoints and verifies the input prefix,
then the operator must verify a backup and perform a controlled first start. It is
not live cutover, native RDB conversion, private-journal interchange or a claim of
transactional import (`docs/migration.md#L1-L18`, `docs/migration.md#L42-L60`,
`docs/migration.md#L76-L103`, `tests/migration.rs#L102-L220`).

RESP3 is a bounded subset: `HELLO 3` and documented Pub/Sub push frames work, but
full map, set, boolean, double, big-number, attribute, streaming-string and client
tracking surfaces are not claimed. Supported data commands retain their documented
RESP2-compatible forms (`docs/requirements/compatibility.md#L92-L100`,
`tests/resp3_client_subset.rs#L110-L145`).

Pub/Sub is process-local and at-most-once: bounded queues can lose delivery on
disconnect, pressure, restart or crash, and it is not replicated. Stream consumer
groups provide acknowledged redelivery after client disconnect, with pending state
recorded in the journal; pending state across server restart is not validated, and
recovery beyond the process or host needs an external durable transport
(`docs/compatibility.md#L81-L88`, `docs/streams.md#L108-L125`,
`tests/stream_claim.rs#L373-L425`).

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

## Checklist status and open limits

`docs/production-readiness-gaps.md` is the authoritative remaining-work checklist,
but this page does not turn its maintainer-controlled status into a production
claim. The current gate table leaves compatibility partial because C11 retains a
geospatial-complexity benchmark limitation; the other gates record no open item
for the declared profile while retaining their exclusions and evidence limits
(`docs/production-readiness-gaps.md#L1-L16`).

The checklist is not evidence of full Redis equivalence or independent assurance.
It still records geospatial scaling as limited, container rebuilds as not claimed
reproducible, and no independent third-party security review (`SO-2`). These are
boundaries to operate within, alongside the tested profile and its exclusions
(`docs/gate-scope.md#L1-L15`, `docs/gate-scope.md#L45-L67`,
`docs/releases/v1.0.0.md#L20-L28`, `docs/acceptance/owner-acceptance-v1.0.0.md#L15-L24`).

## Durability, resources and operations

The private journal supports replay, CRC32 and optional HMAC-SHA256 framing,
rollback anchors, cooperative rewrite and a quiescent verified backup/restore
path. Crash and storage-fault drills establish bounded behaviour in tested paths:
`always` recovers acknowledged writes after SIGKILL, `everysec` recovers a
contiguous prefix, and drills cover ENOSPC, short writes and rewrite failure.
This is not a system-of-record or generic power-loss guarantee; RDB/interoperable
AOF, online or incremental backup, point-in-time recovery, distributed writer
coordination, device EIO, power loss and filesystem corruption remain outside the
profile. The supported migration boundary is an offline standard-AOF command
import, not native RDB or private-journal interchange (`docs/persistence.md#L371-L415`,
`docs/migration.md#L1-L18`, `tests/durability_crash.rs#L7-L20`,
`tests/durability_faults.rs#L5-L29`, `docs/production-readiness-gaps.md#L470-L648`).

The deployment boundary remains one process, one owner-local data path and Linux
`x86_64` glibc as the tested platform. Admission, authentication budgets and
resource accounting are process-local; payload budgets are not RSS limits, and
fixed workers provide no CPU fairness or latency deadline. Multi-process or
replicated deployments need external controls and are outside the profile
(`docs/production-profile.md#L17-L30`, `docs/production-profile.md#L181-L280`).

The stated SLO v1 is a declared standalone envelope, not a general capacity
promise: 800 mixed-workload operations/second median, p50 at most 5 ms, p99 at
most 150 ms, zero protocol errors, clean restart within 2 seconds and RSS at most
256 MiB. Its controlled run passes those checks, but it does not establish TLS or
persistence performance, multi-host capacity or general production tails
(`docs/slo-and-capacity.md#L1-L59`, `tests/slo_contract.rs#L7-L49`).

## Security and transport: implementation versus acceptance

The security and transport implementation is not absent. The declared profile
includes native TLS 1.3, exact-name SNI selection, OCSP/CRL checks and bounded
certificate rotation; invalid generations fail closed and established sessions
retain their captured identity (`docs/production-readiness-gaps.md#L932-L955`).
The canonical gate summary records security and transport as maintainer-accepted,
while the detailed S5 text retains human TLS interoperability/security acceptance
as a scoped residual. No independent review, penetration test or external audit
is claimed; `SO-2` remains outstanding (`docs/production-readiness-gaps.md#L49-L74`,
`docs/acceptance/owner-acceptance-v1.0.0.md#L15-L24`).

## Candidate acceptance and release scope

A release candidate’s acceptance protocol has five scopes: `profile`, `security`,
`performance`, `recovery` and `release`. A valid decision is tied to the exact
candidate, names the reviewer and scope, cites existing evidence and records
findings and retest evidence. Maintainer acceptance is permitted for the relevant
scopes but is not independent review (`docs/release-acceptance.md#L8-L25`,
`docs/release-acceptance.md#L37-L91`).

For `v1.0.0`, the maintainer acceptance record says that `security`, `performance`,
`recovery`, `profile` and `release` were accepted, F-001, F-002 and F-003 were
closed with the recorded dispositions, and publication was authorised. It also
explicitly says that this is not an independent third-party review and does not
extend the profile’s excluded surfaces (`docs/acceptance/owner-acceptance-v1.0.0.md#L1-L37`,
`docs/acceptance/findings.tsv#L1-L4`).

The checked `docs/acceptance/signoffs.tsv` still displays `unassigned` rows for
`security`, `performance` and `recovery`, while the owner decision and canonical
checklist record the later maintainer acceptance. Therefore distinguish the
human release decision from the registry projection when auditing the repository;
do not describe the old TSV rows as independent signatures or use partial registry
state to overturn the recorded maintainer decision (`docs/acceptance/signoffs.tsv#L1-L6`,
`docs/production-readiness-gaps.md#L1910-L1930`).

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
