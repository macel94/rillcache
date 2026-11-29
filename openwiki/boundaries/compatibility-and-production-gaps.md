---
type: boundary
title: Compatibility and production gaps
description: Evidence-backed limits of Rillcache's tested Redis protocol and command surface, including explicit exclusions, recovery behaviour, release acceptance and the production-readiness evidence that remains bounded.
tags: [compatibility, unsupported, production-readiness, redis, boundaries]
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
  - id: openwiki-source-86a0414cf00af5910d8bf8e2
    resource: repo://docs/unsupported.md
  - id: openwiki-source-3989644b876c3ddd6e4b127e
    resource: repo://docs/upstream-ci.md
  - id: openwiki-source-fe3b2704e0fc84c0566a1b10
    resource: repo://scripts/check_acceptance.py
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
  - id: openwiki-source-dd0f2e18f85f0b69b20826c3
    resource: repo://tests/security_gate.rs
  - id: openwiki-source-fdf89b772c3fe634921300db
    resource: repo://tests/sessions.rs
  - id: openwiki-source-b6ada455759c2274aaf2834c
    resource: repo://tests/slo_contract.rs
  - id: openwiki-source-dac36547cdfa4d8292e15c6a
    resource: repo://tests/stream_claim.rs
  - id: openwiki-source-e6e2b0066bbd9f4b898df142
    resource: repo://tests/stream_pel_tombstones.rs
  - id: openwiki-source-752ca826b2e5c2d392344065
    resource: repo://tests/unsupported_surface.rs
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T17:13:29.106Z
generated: { by: "openwiki/0.9.0", at: "2026-11-29T17:13:29.106Z" }
---

# Compatibility and production gaps

Rillcache implements a tested, growing Redis-wire-protocol subset. It is **not
production ready**, is not a drop-in Redis replacement, and this page makes no
support promise beyond the documented profile and tests. A green command or
benchmark test is evidence for its stated scope, not for untested commands,
client versions, topology, durability or service SLOs.

## Implemented behaviour

The discovery registry advertises **247 commands**. `COMMAND COUNT`, unfiltered
`COMMAND LIST`, `COMMAND INFO` and case-insensitive targeted metadata are checked
for consistency. Discovery is an inventory, not proof that every option or
subcommand has Redis-equivalent behaviour.

The documented and tested surface includes binary-safe RESP2 arrays and inline
requests, ordered pipelines and fragmentation; strings, counters, expiry,
bitmaps, `BITFIELD`, LCS, HyperLogLog, lists, sets, hashes, sorted sets,
geospatial commands, bounded scans and `SORT`; streams with consumer groups,
pending-entry inspection and claims; transactions (`MULTI`/`EXEC`/`WATCH`);
pub/sub and keyspace notifications; ACL/password authentication; native TLS 1.3;
payload-budget eviction; and an opt-in append-only journal with replay and
cooperative `BGREWRITEAOF`. Exact options, limits and divergences remain in the
area guides and the [compatibility guide](../../docs/compatibility.md).

The journal is a private RESP command stream, not Redis multipart AOF. It supports
`always`, `everysec` and `no` fsync policies, replay, partial-tail handling,
CRC32 and optional HMAC-SHA256 integrity, a rollback anchor, cooperative rewrite,
and an offline verified backup/restore path. Stream pending state is available for redelivery while a client remains in the
running process and is rebuilt by the journal replay, including consumer ownership,
delivery counts and timestamps; deleted or trimmed entries retain bounded PEL
tombstones. This is not Redis persistence interchange or a system-of-record
guarantee.

## Explicit exclusions

Unsupported capability branches return bounded errors or empty/standalone replies
rather than fabricating state:

- cluster routing is disabled: there are no topology redirects, hash-slot routing
  or distributed cluster state;
- `MODULE LIST` is empty and `MODULE LOAD`, `LOADEX` and `UNLOAD` are rejected;
- `SAVE` and `BGSAVE` report that RDB persistence is unsupported, while
  `DUMP`/`RESTORE`/`MIGRATE` are rejected; `LASTSAVE` remains zero;
- replication and failover are absent: the server is standalone, has no replicas,
  and `WAIT` cannot acknowledge replicas;
- only database 0 exists; nonzero `SELECT`, `MOVE`, `SWAPDB` and nonzero `COPY`
  database targets are rejected without changing the shared keyspace;
- Lua scripts and Redis Functions are absent, and their named entrypoints are
  explicit exclusions rather than dormant execution support;
- RESP3 is bounded to the types emitted by the current command set, with no full
  RESP3 map/set/boolean/double/big-number/attribute/streamed-string or tracking
  surface;
- Redis RDB and multipart-AOF interchange is not supported.

The unsupported-command path is exercised in default, fixed-one and four-worker
modes. A client requiring cluster routing, replication, modules, scripting,
multiple logical databases or native Redis serialization cannot use Rillcache as
a substitute for that capability. Redis compatibility beyond the guide and tests
is deliberately not claimed.

## Evidence boundary

```mermaid
flowchart TD
    A["Declared profile and command inventory"] --> B["Offline Rust and wire tests"]
    A --> C["Pinned Redis and Valkey matrix"]
    A --> D["Pinned language-client cases"]
    B --> E["Implemented behaviour evidence"]
    C --> E
    D --> E
    E --> F["Separate durability, benchmark and SLO evidence"]
    F --> G["Release acceptance and independent review"]
    G --> H["No production or drop-in claim until required gaps are closed"]
```
This shows why compatibility evidence, operational measurements and release
acceptance must not be collapsed into one support claim.

- The command matrix checks the generated inventory and explicit absent-command
  replies in all three worker modes. The current profile records 247 advertised
  names and excludes the remainder rather than treating discovery as proof of
  parity (`tests/command_matrix.rs`).
- The compatibility evidence is pinned: the profile matrix compares declared rows
  and exclusions with Redis 8.10.2 and Valkey 9.1.2, while the language-client
  matrix covers redis-py 5.2.1, node-redis 6.4.0 and go-redis v9.14.0 only. The
  optional `redis-cli` interop test negotiates RESP2 and RESP3 and exercises
  authentication, ACL selection and a small string/client-metadata path; it skips
  when the CLI is unavailable unless `RILLCACHE_REQUIRE_REDIS_CLI=1` is set. These
  versions, cases and optional tooling are evidence, not a promise for other
  clients, versions, pools or workloads.
- The reference corpus and focused tests cover binary values, null versus empty
  replies, duplicate keys, atomic failure, overflow, expiry, transactions,
  fragmentation, pipelining and selected pub/sub behaviour. The corpus includes
  a current reference comparison path, but optional/ignored reference tests do not
  become CI acceptance without a disposable reference server. These tests are not
  a full compatibility, isolation, cluster or performance suite.
- The protected upstream load model is also narrow: RESP2 loopback traffic from
  16 clients at pipeline 1 and 16, using `ping`, `set`, `get-hit`, `get-miss` and
  `incr` over a 1,024-key namespace with 64-byte values. Dragonfly 2.0.2, Garnet
  2.2.5 and dotnet 10.0.14 are daily comparisons only, never compatibility gates;
  the matrix does not model TLS, persistence, large values, mixed workloads,
  client saturation or another hardware generation.
- Native TLS tests cover TLS 1.3, certificate verification, mTLS and configured
  timeout/reload behaviour; TLS remains a server feature that requires operational
  certificate, key, identity and client-policy management, not a hardening
  certification (`docs/tls.md`, `tests/native_tls.rs`).

## Benchmarks, durability and SLOs

The durability harness measures matched `set` workloads for `no`, `everysec` and
`always`, including throughput, batch p99, rewrite-window `PING` and contention
against an AOF-off baseline. The accepted D10 budgets pass for that workload:
`always` batch p99 is within 6× `no`, `everysec` retains at least 90% of `no`,
rewrite `PING` p99 is under 250 ms, and the current machine-checked contention
floors are 40% for `no` and `everysec`, and 3% for `always`. These are regression
floors and workload-specific evidence, not absolute throughput, latency or
capacity SLOs. Stream-heavy journal cost is separately retained because an
`XADD` can serialise a full stream snapshot per entry.

The stated SLO v1 is for a declared standalone profile on a dedicated single-tenant
host: at least 800 mixed-workload operations/second median, p50 at most 5 ms,
p99 at most 150 ms, zero protocol errors, clean restart within 2 seconds and RSS
at most 256 MiB after a bounded run. The controlled run passes those stated
checks, but the document marks them **stated, not independently accepted**. It is
plain TCP, RESP2 and one owner path; it does not establish TLS or persistence
performance, tail behaviour under production workloads, multi-host capacity or
stability.

## Recovery boundary

Crash tests show the intended acknowledgement contract: with `appendfsync
always`, acknowledged writes are recovered after `SIGKILL`; with `everysec`, the
recovered writes form a contiguous acknowledged prefix; and `WAITAOF` provides a
stronger checkpoint on the tested host. Real tmpfs drills cover `ENOSPC`, short
writes, rewrite failure and unwritable startup directories, with failed appends
latching the journal into a safe state. Clean shutdown handles SIGINT/SIGTERM and
Windows Ctrl-C with bounded drain and journal flush, subject to forced termination
and fsync policy.

The remaining boundary is material:

- no RDB import/export or interoperable multipart AOF;
- no fork or copy-on-write rewrite, and no fixed completion bound for a sustained
  write storm;
- no application-level encryption at rest, KMS integration or attacker-proof key
  custody; platform disk encryption is the stated control;
- backup creation is quiescent and online backup and point-in-time recovery are
  excluded; retention is implemented by the offline drill, not a scheduler;
- local journal ownership prevents same-directory writer collisions, but there is
  no distributed lease or shared-volume guarantee;
- device-level EIO, power loss, block rotation and filesystem corruption remain
  untested; `durability_faults` explicitly does not claim them;
- stream consumer pending state is restored through journal replay, including
  bounded tombstones for deleted or trimmed entries; consumer activity is limited
  when the keyspace has no tracked wall-clock activity, and deleted or renamed
  consumer history is not retained.

See [persistence and recovery](../storage/persistence-and-recovery.md) for the
acknowledgement, fault and restore contracts. `always` is the strongest current
acknowledgement mode; `everysec` can lose recent writes on a crash and `no`
delegates durability to the operating system or orderly shutdown.

## Release acceptance and remaining gaps

The release contract requires one acceptance row for each of `profile`,
`security`, `performance`, `recovery` and `release` before a stable tag. A row is
for an exact full 40-character candidate SHA and names its scope, reviewer and
reviewer kind, evidence path, review scope, findings, date and state. `security`
may be signed only by an independent reviewer; a signed row must point to existing
evidence, use an ISO date, state what was reviewed and reference only closed
findings. The checker permits `unassigned` and `withheld` in ordinary validation,
but `--require-all` and exact-candidate release validation reject either state.
Its `--outstanding` and `--request` reports are read-only descriptions of the
remaining signatures, not acceptance (`docs/release-acceptance.md#L8-L25`,
`docs/release-acceptance.md#L37-L91`, `scripts/check_acceptance.py#L21-L42`,
`scripts/check_acceptance.py#L132-L184`). Detailed contributor and CI mechanics
belong on [testing and delivery](../development/testing-and-delivery.md).

For the current candidate `b27da3441219514a2e9badb777be3dfbcd0904dd`, the registry
has signed `profile` and `release` rows, while `security`, `performance` and
`recovery` are `unassigned`; findings `F-001`, `F-002` and `F-003` are still open.
The signed profile evidence is `docs/compatibility.md`, the signed release
evidence is `docs/production-readiness-gaps.md`, and the three outstanding rows
point to `docs/security-review-v0.1.0.md`, `docs/benchmark-reports.md` and
`docs/persistence.md` respectively (`docs/acceptance/signoffs.tsv#L1-L7`,
`docs/acceptance/findings.tsv#L1-L4`). Thus passing tests, benchmarks or a
partially signed registry do not constitute release acceptance.

The canonical readiness checklist still marks the broad gates as partial: no
replication, failover or cluster availability; no deployment-wide rate limiter;
no independent security review; incomplete TLS hardening and audit federation;
no process-wide RSS/allocator and network-memory accounting; narrow workload and
tail-latency evidence; incomplete runtime/configuration-file compatibility; and
no stable support or migration policy. Multi-owner execution is opt-in and must
not be read as proof that the default single-owner path scales linearly. The
explicit status remains **NOT PRODUCTION READY** (`docs/production-readiness-gaps.md#L1-L16`,
`docs/production-readiness-gaps.md#L61-L80`).

## How to verify a change

1. Define command, option, protocol and invalid-input behaviour, including binary,
   empty, concurrent and failure cases.
2. Add deterministic focused tests and update the command/profile or exclusion
   matrix; for persistence, include replay and fault evidence where relevant.
3. Run the focused offline tests and `cargo test --offline --locked`; use the
   pinned native/client jobs only for their declared scope.
4. Check the relevant area guide, release-acceptance registry and canonical
   production-readiness checklist before changing a boundary statement.
5. Do not turn a stub, plan, local benchmark or green subset into a production
   claim.

For contributor checks see [testing and delivery](../development/testing-and-delivery.md);
for security and audit boundaries see [security and audit](../operations/security-and-audit.md);
for client lifecycle and discovery see [client sessions and discovery](../protocol/client-sessions-and-discovery.md).
