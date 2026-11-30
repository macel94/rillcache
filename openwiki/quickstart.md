---
type: contributor quickstart
title: Rillcache wiki quickstart
description: A compact route map for coding agents and maintainers working on Rillcache’s runtime, request path, storage, operations, security, compatibility and delivery evidence. Use it to find the owning page and tested proof without treating repository checks as production approval.
tags: [quickstart, navigation, architecture, operations, security, delivery, compatibility]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-30T21:50:54.501Z
sources:
  - id: openwiki-source-d9332865c23c8b4a4c8af05d
    resource: repo://.github/pr-workflow-gates.json
  - id: openwiki-source-ceeb2198548d67ca9caf06a8
    resource: repo://.github/workflows/advisory-comparisons.yml
  - id: openwiki-source-8037e2358a2c4f9b2c722a11
    resource: repo://AGENTS.md
  - id: openwiki-source-62efa77c0072f1d3ed3db38f
    resource: repo://docs/advisory-comparisons.md
  - id: openwiki-source-b043a13fb5b305282e0ccf86
    resource: repo://docs/client-sessions.md
  - id: openwiki-source-1453aa758a930efe85c45f2d
    resource: repo://docs/getting-started.md
  - id: openwiki-source-0117ac68a72ed7ce495ae997
    resource: repo://docs/persistence.md
  - id: openwiki-source-e600869a83d04cf90374b713
    resource: repo://docs/pr-quality-gate.md
  - id: openwiki-source-c23acd0ff2503357d054416d
    resource: repo://docs/production-readiness-gaps.md
  - id: openwiki-source-47a81750a327c234b48484fd
    resource: repo://docs/production-readiness/acceptance-runbook.md
  - id: openwiki-source-5f1fe7e7f1592897b27425c0
    resource: repo://docs/release-acceptance.md
  - id: openwiki-source-ac7cbaacb6b4f9b0c71806fd
    resource: repo://docs/tls.md
  - id: openwiki-source-012f2c78e3b1446dfc35803f
    resource: repo://Makefile
  - id: openwiki-source-23775c3de52f3ab95a13cb8b
    resource: repo://README.md
  - id: openwiki-source-410d3fefc7798566d20de855
    resource: repo://scripts/advisory_comparison.py
  - id: openwiki-source-3f918b9adab04b6e5aaff62e
    resource: repo://scripts/test_advisory_comparison.py
  - id: openwiki-source-ccfe8cc4504f25c304787a46
    resource: repo://src/engine.rs
  - id: openwiki-source-b55a21a31ede1b56cd31a6a6
    resource: repo://src/main.rs
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-cee75ed2a6d71c1c027b379c
    resource: repo://src/server/ocsp.rs
  - id: openwiki-source-bf6cda76234f60dd7eecaa7f
    resource: repo://src/session/mod.rs
  - id: openwiki-source-decd3d2436e24c1119cf9879
    resource: repo://tests/native_tls.rs
  - id: openwiki-source-46f55b5544267461612a33c1
    resource: repo://tests/report_workflow.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-30T21:50:54.501Z" }
---

# Rillcache wiki quickstart

Rillcache is early-stage software for development and evaluation. It is **not
production ready** and is not a drop-in Redis replacement. Use this page as a
coding-agent and maintainer route map, not as an end-user product guide. Begin
with [compatibility and production gaps](boundaries/compatibility-and-production-gaps.md)
for the tested profile, exclusions and readiness limits; the authoritative
checklist is [`docs/production-readiness-gaps.md`](../docs/production-readiness-gaps.md).

## First orientation

Read the repository [README](../README.md), [contribution rules](../CONTRIBUTING.md)
and [agent instructions](../AGENTS.md). The native binary defaults to
`127.0.0.1:6379`; authentication and append-only persistence are off by default.
The documented starting limits are 128 clients, a 64 MiB key/value payload budget,
1 MiB bulk arguments, 2 MiB frames, a 30-second idle timeout, a 60-second
incomplete-frame deadline, a 30-second write-stall deadline and a 25-second
shutdown deadline. The payload budget is not an RSS or process-memory limit.
See [configuration and startup](operations/configuration-and-startup.md) for
precedence, validation, secrets, TLS, health checks and memory-bound options.

A safe local run uses the pinned offline toolchain:

```sh
cargo run --locked --offline --release --bin rillcache
redis-cli -2 PING
```

`--check-config` is validation-only and must be the first argument: it returns
without binding, starting workers or opening journal/audit resources. A normal run
installs signal supervision, serves until cancellation, then joins workers; enabled
journal flushing contributes to the shutdown result. Native TLS 1.3 is an optional,
distinct listener, so enabling it does not remove plaintext. See [runtime overview](architecture/runtime-overview.md)
before changing listeners, worker topology, I/O mode or shutdown.

## Route a change

| If you are changing… | Read this first | Then check |
| --- | --- | --- |
| Startup, workers, runtime modes or shutdown | [Runtime overview](architecture/runtime-overview.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| Socket acceptance, framing, TLS, OCSP or bounded I/O | [Network frontends](architecture/network-frontends.md) | [Request lifecycle](architecture/request-lifecycle.md) |
| RESP parsing, sessions, authentication, dispatch or replies | [Client sessions and discovery](protocol/client-sessions-and-discovery.md) | [Request lifecycle](architecture/request-lifecycle.md) |
| Owners, shards, mailboxes, reservations or concurrency | [Ownership and sharding](architecture/ownership-and-sharding.md) | [Transactions, blocking and Pub/Sub](features/transactions-blocking-and-pubsub.md) |
| Commands, collections, atomicity or unsupported operations | [Data types and commands](features/data-types-and-commands.md) | [Data model and expiry](storage/data-model-and-expiry.md) |
| Expiry, accounting, eviction or memory bounds | [Data model and expiry](storage/data-model-and-expiry.md) | [Observability and health](operations/observability-and-health.md) |
| Transactions, blocking, pause, notifications or Pub/Sub | [Transactions, blocking and Pub/Sub](features/transactions-blocking-and-pubsub.md) | [Ownership and sharding](architecture/ownership-and-sharding.md) |
| Append-only journal, fsync, replay, rewrite or backup | [Persistence and recovery](storage/persistence-and-recovery.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| Authentication, ACLs, certificates, CRLs, OCSP or audit | [Security and audit](operations/security-and-audit.md) | [Network frontends](architecture/network-frontends.md) |
| Metrics, command statistics, latency, health or readiness | [Observability and health](operations/observability-and-health.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| Redis/Valkey expectations or deployment claims | [Compatibility and production gaps](boundaries/compatibility-and-production-gaps.md) | [Client sessions and discovery](protocol/client-sessions-and-discovery.md) |
| Tests, protected CI, benchmarks, release or acceptance | [Testing and delivery](development/testing-and-delivery.md) | [Compatibility and production gaps](boundaries/compatibility-and-production-gaps.md) |

The ownership boundary is the key orientation: `Session` owns connection-local
protocol, authentication, transaction, subscription, blocking and pause state;
data work is local or deferred to its stable owner. Follow [request lifecycle](architecture/request-lifecycle.md)
and [ownership and sharding](architecture/ownership-and-sharding.md) for ordering,
mailbox admission and failure semantics.

```mermaid
sequenceDiagram
    participant Client
    participant Frontend
    participant Session
    participant Owner
    Client->>Frontend: RESP bytes
    Frontend->>Session: bounded frame and connection policy
    Session->>Session: auth and connection state
    alt connection-local command
        Session-->>Frontend: reply bytes
    else data command
        Session->>Owner: local or deferred execution
        Owner-->>Session: result and ordering signal
        Session-->>Frontend: encoded reply
    end
    Frontend-->>Client: RESP reply
```

This diagram shows the bounded request route; the linked architecture pages define
its exact command, ordering and failure rules.

## Safe change and validation loop

1. **Find the state owner.** Read callers, callees and focused tests around the
   process, transport, session, owner, journal or release gate being changed.
2. **Record the boundary.** Note wire formats, limits, ordering, concurrency,
   persistence and failure semantics before editing. A local test is not a broad
   compatibility claim.
3. **Test edges first.** Cover invalid arguments, fragmented input, limits, slow
   readers, persistence faults and shutdown paths as relevant. Use ephemeral ports
   and managed server handles; never use fixed sleeps for readiness.
4. **Widen validation deliberately.** During editing use a filtered locked,
   offline Cargo test or `make dev-check`. After a complete logical change, run
   `make test`, then `make ci` before review. The exact repository ladder is:
   `make test` runs the full Cargo suite under worker modes `0`, `1` and `4`;
   `make check` adds formatting, all-target Clippy, the readiness-loop test, the
   constrained one-CPU path and opt-in Tokio tests; `make ci` adds release smoke
   validation and the core benchmark. These are scoped evidence, not production
   approval.
5. **Use focused proof where relevant.** `make command-matrix` checks the
   advertised command surface; `make acceptance-check` checks the acceptance
   registry and negative controls; `make test-storage-faults` exercises bounded
   real storage faults; and `make restore-drill` measures backup/restore. Keep
   raw failures, benchmark cohorts, environment metadata and candidate identity.

Protected delivery requires live workflow contexts, policy checks and benchmark
thresholds. Do not bypass gates, reuse historical passes or convert a CI pass,
local image or benchmark into deployment readiness. See [testing and delivery](development/testing-and-delivery.md)
and [repository controls](../AGENTS.md).

## Separate evidence lanes

`make advisory-test` checks the offline advisory harness. `make advisory-compare`
then compares pinned Redis and Valkey builds for matched `collections`, `mixed` or
`deployment` cases. The harness records case setup, rotated-round medians, binary
identity, runner details and refusal reasons; unavailable capabilities are
`not-comparable`, while protocol/state errors or incomplete rounds invalidate the
run. The manual hosted workflow records the runner and provenance and uploads
`report.json`, `report.md` and `environment.txt` separately from required checks.
These comparisons are **advisory only**: they are not PR gates, release acceptance,
performance sign-offs or production evidence.

The ten-minute readiness timer is operational plumbing, not an acceptance signal:
its oneshot service invokes the versioned controller, and a timer firing or wake
never demonstrates readiness. Route changes to that controller through [testing
and delivery](development/testing-and-delivery.md) and the repository instructions;
keep the explicit pause/fail-closed behaviour intact.

## Compatibility, security and release boundaries

Append-only mode is private RESP journal storage under `--dir`, with `always`,
`everysec` and `no` fsync policies, checksums and optional HMAC-SHA256
authentication. Replay accepts only a torn final group and rejects committed
corruption; rewrite is cooperative or synchronous rather than background/forked.
There is no RDB format or Redis AOF interchange, replication/failover/cluster
topology, or restored stream-consumer pending state. Journal append or sync failure
must not present later writes as durable. Route format and recovery changes to
[persistence and recovery](storage/persistence-and-recovery.md).

Native TLS OCSP is operator-provisioned stapling, not automatic status fetching:
malformed, revoked, unknown, future or stale responses are rejected, and
`--tls-require-ocsp` fails closed when the required staple is missing. Human TLS
interoperability and security acceptance remain open. Route certificate, ACL and
<!-- openwiki: broken internal link [security-and-audit.md] file "security-and-audit.md" does not exist. Fix the href or restore the target, then delete this comment. -->
audit work to [security and audit](security-and-audit.md).

Compatibility is tested but bounded to the declared profile and measured cases.
The repository explicitly excludes or bounds scripting/functions, modules,
multiple databases, serialization interchange, replication and cluster behaviour.
The current checklist records remaining acceptance work (including human security
and release acceptance); it does not authorise deployment. Consult [compatibility
and production gaps](boundaries/compatibility-and-production-gaps.md) before
making any Redis/Valkey or production statement.

## Release and readiness rule

`docs/release-lifecycle.md` defines versioning, support, upgrade and rollback
expectations, but an experimental or pre-release build has no production approval.
Candidate release acceptance is separate from merge CI and requires the declared
profile, security, performance, recovery and release scopes for the exact candidate.
Maintainer or independent human review remains necessary; automated checks are
supporting evidence only. See [testing and delivery](development/testing-and-delivery.md)
and [compatibility and production gaps](boundaries/compatibility-and-production-gaps.md).
