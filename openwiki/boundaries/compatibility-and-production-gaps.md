---
type: boundary
title: Compatibility and production boundaries
description: Evidence-backed limits of Rillcache’s tested Redis protocol and command surface, explicit exclusions, recovery behaviour and the acceptance evidence still required before production claims.
tags: [compatibility, unsupported, production-readiness, redis, boundaries]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T19:36:40.256Z
sources:
  - id: openwiki-source-4fa3524567a5716d4731b072
    resource: repo://ci/slo-v1.json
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
generated: { by: "openwiki/0.9.0", at: "2026-11-29T19:36:40.256Z" }
---

# Compatibility and production boundaries

Rillcache implements a tested, growing Redis-wire-protocol subset. It is **not
production ready**, is not a drop-in Redis replacement, and this page makes no
support promise beyond the documented profile and tests. A passing command,
probe or benchmark proves only its declared scope; it does not prove support for
other commands, client versions, topologies, workloads, durability modes or SLOs.

## Tested compatibility envelope

The discovery registry advertises **247 commands**. `COMMAND COUNT`, unfiltered
`COMMAND LIST`, `COMMAND INFO` and case-insensitive targeted metadata are checked
for consistency. Discovery is an inventory, not proof that every option or
subcommand has Redis-equivalent behaviour (`src/engine/discovery/mod.rs`,
`tests/discovery.rs`).

The documented and tested surface includes binary-safe RESP2 and inline requests,
ordered pipelines and fragmentation; strings, counters, expiry, bitmaps,
`BITFIELD`, LCS, HyperLogLog, lists, sets, hashes, sorted sets, geospatial
commands, bounded scans and `SORT`; streams with consumer groups, pending-entry
inspection and claims; transactions (`MULTI`/`EXEC`/`WATCH`); pub/sub and
keyspace notifications; ACL/password authentication; native TLS 1.3;
payload-budget eviction; and an opt-in append-only journal with replay and
cooperative `BGREWRITEAOF`. Exact options, limits and divergences remain in the
area guides and [the compatibility guide](../../docs/compatibility.md).

The tested upstream envelope is deliberately narrow: Redis 8.10.2 and Valkey
9.1.2 are the pinned reference servers; redis-py 5.2.1, node-redis 6.4.0 and
go-redis v9.14.0 are the pinned language clients. Dragonfly 2.0.2, Garnet 2.2.5
and dotnet 10.0.14 are daily comparisons, not compatibility gates. The protected
load shape is RESP2 loopback traffic from 16 clients at pipeline 1 and 16 using
`ping`, `set`, `get-hit`, `get-miss` and `incr`, with 64-byte values and a
1,024-key namespace. It does not model TLS, persistence, large values, mixed
workloads, client saturation, coordinated-omission-corrected tails or another
hardware generation (`docs/compatibility-matrix.md#L14-L63`).

A pinned language-client matrix covers fourteen declared cases including
handshake, authentication and ACL, RESP2/RESP3 round-trips, pipelines,
transactions, pub/sub, errors, reconnect and TLS identity rejection. That is
evidence for those versions and cases, not a general client support promise.
The optional `redis-cli` interop test skips when the CLI is unavailable unless
`RILLCACHE_REQUIRE_REDIS_CLI=1` is set; reference comparisons are ignored unless
a disposable reference server is supplied (`tests/redis_cli_interop.rs#L5-L20`,
`tests/reference.rs#L34-L58`).

## Explicit exclusions

Unsupported capability branches return bounded errors or empty/standalone
replies rather than fabricating state:

- cluster routing is disabled: there are no topology redirects, hash-slot routing
  or distributed cluster state;
- `MODULE LIST` is empty and module loading is rejected;
- `SAVE` and `BGSAVE` report that RDB persistence is unsupported, while
  `DUMP`/`RESTORE`/`MIGRATE` are rejected and `LASTSAVE` remains zero;
- replication and failover are absent: the server is standalone with no replicas;
- only database 0 exists; nonzero `SELECT`, `MOVE`, `SWAPDB` and nonzero `COPY`
  database targets are rejected without changing the shared keyspace;
- Lua scripts and Redis Functions are absent, and their named entry points are
  explicit exclusions rather than dormant execution support;
- RESP3 is bounded to the types emitted by the current command set, with no full
  RESP3 map/set/boolean/double/big-number/attribute/streamed-string or tracking
  surface; and
- Redis RDB and multipart-AOF interchange is not supported.

The unsupported-command path is exercised in default, fixed-one and four-worker
modes. A client requiring cluster routing, replication, modules, scripting,
multiple logical databases or native Redis serialization cannot use Rillcache as
a substitute for that capability (`docs/compatibility.md#L60-L104`,
`tests/unsupported_surface.rs#L91-L220`).

## Evidence boundary

```mermaid
flowchart TD
    A["Declared profile and command inventory"] --> B["Focused wire and Rust tests"]
    A --> C["Pinned Redis Valkey and client matrix"]
    B --> D["Compatibility evidence"]
    C --> D
    D --> E["Separate durability benchmark and SLO evidence"]
    E --> F["Acceptance registry and independent review"]
    F --> G["No production claim until required gaps are closed"]
```
This flow separates protocol evidence from operational measurements and human
acceptance; none of those layers can be silently substituted for another.

The reference corpus checks binary values, null versus empty replies, duplicate
keys, atomic failure, overflow, expiry, transactions, fragmentation, pipelining
and selected pub/sub behaviour. It is a focused RESP2 corpus, not a full
compatibility, isolation, cluster or performance suite (`docs/reference-conformance.md#L1-L10`,
`docs/reference-conformance.md#L124-L150`).

## Durability, recovery and operational gaps

The journal supports `always`, `everysec` and `no` fsync policies, replay, partial-
tail handling, CRC32 and optional HMAC-SHA256 integrity, a rollback anchor,
cooperative rewrite and a quiescent verified backup/restore path. Crash tests
establish the tested acknowledgement boundary: `always` recovers acknowledged
writes after `SIGKILL`, while `everysec` recovers a contiguous acknowledged
prefix; tmpfs drills cover `ENOSPC`, short writes and rewrite failure. These are
bounded tests, not a system-of-record guarantee (`tests/durability_crash.rs#L7-L20`,
`tests/durability_faults.rs#L5-L29`).

Stream consumer pending state is retained across client disconnects and the
journal implementation rebuilds consumer objects, PEL ownership, delivery counts
and timestamps on replay, including bounded tombstones for deleted or trimmed
entries. The documented contract still does **not** claim validated recovery of
consumer pending state across a server restart; this is a narrow implementation
path with explicit limits, not a general durable-delivery guarantee
(`docs/streams.md#L108-L125`, `docs/persistence.md#L697-L727`,
`tests/stream_consumer_activity.rs#L330-L376`).

Remaining persistence boundaries include no RDB import/export or interoperable
multipart AOF, no fork/copy-on-write rewrite or fixed completion bound during a
write storm, no application-level encryption at rest or KMS key custody, no
online backup or point-in-time recovery, no distributed writer lease, and no
device-level EIO, power-loss or filesystem-corruption evidence
(`docs/persistence.md#L731-L772`, `docs/production-readiness-gaps.md#L470-L648`).

The stated SLO v1 is a declared standalone dedicated-host envelope, not an
independently accepted production SLO: 800 mixed-workload operations/second
median, p50 at most 5 ms, p99 at most 150 ms, zero protocol errors, clean restart
within 2 seconds and RSS at most 256 MiB. The controlled run passes its checks,
but does not establish TLS or persistence performance, production tail behaviour,
multi-host capacity or stability (`docs/slo-and-capacity.md#L1-L15`,
`docs/slo-and-capacity.md#L27-L59`, `tests/slo_contract.rs#L7-L49`).

The canonical checklist remains **NOT PRODUCTION READY**. Its outstanding gaps
include independent security review, cross-process rate limiting, TLS and audit
hardening, RSS/allocator accounting, realistic workload and tail evidence, and
operational support and migration policy (`docs/production-readiness-gaps.md#L1-L16`,
`docs/production-readiness-gaps.md#L61-L80`).

## Acceptance and security-review boundary

A release requires rows for `profile`, `security`, `performance`, `recovery` and
`release` for the exact candidate. `security` may be signed only by an
independent reviewer. `signed` rows need a full candidate SHA, named reviewer,
existing evidence, ISO date, review scope and only closed findings. `unassigned`
and `withheld` are visible non-accepted states: ordinary validation permits them,
whereas `--require-all` and exact-candidate release validation reject them
(`docs/release-acceptance.md#L8-L25`, `docs/release-acceptance.md#L37-L91`,
`scripts/check_acceptance.py#L21-L42`, `scripts/check_acceptance.py#L132-L184`).

For candidate `b27da3441219514a2e9badb777be3dfbcd0904dd`, the registry has signed
`profile` and `release` rows. `security`, `performance` and `recovery` are
`unassigned`, and findings F-001, F-002 and F-003 remain open
(`docs/acceptance/signoffs.tsv#L1-L6`, `docs/acceptance/findings.tsv#L1-L4`).
Passing tests, benchmarks or these partial rows therefore do not constitute
release acceptance.

The independent-review charter publishes a threat model, ten in-scope threat
surfaces, fourteen penetration cases, findings and the required candidate-bound
sign-off, but the reviewer is still not appointed and `SO-2` remains outstanding.
The current project-authored `scripts/security_review_probe.py` declares twelve
runnable cases and two explicit skips (P-10 and P-13); `main()` executes every
case in `RUNNABLE`, appends the skipped cases with their prerequisite reasons,
and emits a case-keyed table (or JSON report). Its offline tests pin that every
charter case is either runnable or skipped, the two skip reasons, fail-closed
missing-binary behaviour and the summary format. This is repeatable project
_evidence for the reviewer_, not an independent review, third-party verdict or
sign-off (`docs/security/independent-review.md#L1-L31`,
`docs/security/independent-review.md#L102-L144`,
`scripts/security_review_probe.py#L1-L44`,
`scripts/security_review_probe.py#L530-L560`,
`scripts/security_review_probe.py#L581-L644`,
`scripts/test_security_review_probe.py#L15-L39`).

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
