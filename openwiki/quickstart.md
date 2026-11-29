---
type: contributor quickstart
title: Rillcache wiki quickstart
description: A compact route from repository orientation to Rillcache's runtime, ownership, protocol, storage, operations, compatibility and proof. Use it to find the owning page and the evidence to check before making or refreshing a change.
tags: [quickstart, navigation, architecture, operations, delivery, compatibility]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T20:24:47.149Z
sources:
  - id: openwiki-source-8037e2358a2c4f9b2c722a11
    resource: repo://AGENTS.md
  - id: openwiki-source-f317ee207e1653d2033c81a4
    resource: repo://CONTRIBUTING.md
  - id: openwiki-source-b043a13fb5b305282e0ccf86
    resource: repo://docs/client-sessions.md
  - id: openwiki-source-491734283c0612f21b1858f0
    resource: repo://docs/compatibility.md
  - id: openwiki-source-1453aa758a930efe85c45f2d
    resource: repo://docs/getting-started.md
  - id: openwiki-source-0117ac68a72ed7ce495ae997
    resource: repo://docs/persistence.md
  - id: openwiki-source-e600869a83d04cf90374b713
    resource: repo://docs/pr-quality-gate.md
  - id: openwiki-source-c23acd0ff2503357d054416d
    resource: repo://docs/production-readiness-gaps.md
  - id: openwiki-source-5f1fe7e7f1592897b27425c0
    resource: repo://docs/release-acceptance.md
  - id: openwiki-source-012f2c78e3b1446dfc35803f
    resource: repo://Makefile
  - id: openwiki-source-23775c3de52f3ab95a13cb8b
    resource: repo://README.md
  - id: openwiki-source-ccfe8cc4504f25c304787a46
    resource: repo://src/engine.rs
  - id: openwiki-source-b55a21a31ede1b56cd31a6a6
    resource: repo://src/main.rs
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-bf6cda76234f60dd7eecaa7f
    resource: repo://src/session/mod.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T20:24:47.149Z" }
---

# Rillcache wiki quickstart

Rillcache is early-stage software for development and evaluation: it is **NOT
PRODUCTION READY** and is not a drop-in Redis replacement. Use this page as a
task-routing map, not as a product guide. Establish the boundary, read the owning
page and its focused tests, then verify the exact behaviour in the repository. The
[compatibility and production boundaries](boundaries/compatibility-and-production-gaps.md)
page is authoritative for supported behaviour, exclusions and readiness.

## Orient yourself

Read the repository [README](../README.md), [contribution rules](../CONTRIBUTING.md)
and [agent instructions](INSTRUCTIONS.md). The native binary defaults to
`127.0.0.1:6379`; authentication and append-only persistence are off by default.
The main documented defaults are 128 clients, a 64 MiB key/value payload budget,
1 MiB bulk and 2 MiB frame limits, 30-second idle and write-stall timeouts,
a 60-second incomplete-frame deadline and a 25-second shutdown deadline. The
payload budget is not an RSS or process-memory limit. For precedence, validation,
secrets, TLS, journal setup and healthchecks, use [configuration and startup](operations/configuration-and-startup.md)
rather than copying defaults from this page. These defaults and their bounds are
implemented and tested in [`src/server.rs`](../src/server.rs#L208-L306) and
[`src/main.rs`](../src/main.rs#L31-L32).

A safe first run is loopback-only and uses the pinned offline toolchain:

```sh
cargo run --locked --offline --release --bin rillcache
redis-cli -2 PING
```

`--check-config` is the validation-only path: it must be the first argument and
returns without binding, starting workers or opening journal/audit resources. A
normal run starts the signal supervisor, serves until cancellation, then joins
workers; enabled journal flushing is part of the shutdown result. Native TLS 1.3
is an optional distinct listener, so enabling it does not remove plaintext. See
[runtime overview](architecture/runtime-overview.md) before changing listeners,
workers, I/O mode or shutdown. See [network frontends](architecture/network-frontends.md)
for accept, framing, TLS hand-off and bounded transport behaviour.

## Route a change

| If you are changing… | Read this first | Then check |
| --- | --- | --- |
| Process startup, workers, runtime modes or shutdown | [Runtime overview](architecture/runtime-overview.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| Socket acceptance, framing, TLS or bounded I/O | [Network frontends](architecture/network-frontends.md) | [Request lifecycle](architecture/request-lifecycle.md) |
| RESP parsing, sessions, authentication, dispatch or replies | [Request lifecycle](architecture/request-lifecycle.md) | [Client sessions and discovery](protocol/client-sessions-and-discovery.md) |
| Owners, shards, mailboxes, reservations or concurrency | [Ownership and sharding](architecture/ownership-and-sharding.md) | [Transactions, blocking and Pub/Sub](features/transactions-blocking-and-pubsub.md) |
| Commands, collections, atomicity or unsupported commands | [Data types and commands](features/data-types-and-commands.md) | [Data model and expiry](storage/data-model-and-expiry.md) |
| Expiry, payload accounting, eviction or memory bounds | [Data model and expiry](storage/data-model-and-expiry.md) | [Observability and health](operations/observability-and-health.md) |
| Transactions, blocking, pause, notifications or Pub/Sub | [Transactions, blocking and Pub/Sub](features/transactions-blocking-and-pubsub.md) | [Ownership and sharding](architecture/ownership-and-sharding.md) |
| Append-only journal, fsync, replay, rewrite or backup | [Persistence and recovery](storage/persistence-and-recovery.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| Authentication, ACLs, certificates or audit | [Security and audit](operations/security-and-audit.md) | [Network frontends](architecture/network-frontends.md) |
| Metrics, command statistics, latency, health or readiness | [Observability and health](operations/observability-and-health.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| Redis/Valkey expectations or deployment claims | [Compatibility and production boundaries](boundaries/compatibility-and-production-gaps.md) | [Client sessions and discovery](protocol/client-sessions-and-discovery.md) |
| Tests, benchmarks, release or acceptance | [Testing and delivery](development/testing-and-delivery.md) | [Compatibility and production boundaries](boundaries/compatibility-and-production-gaps.md) |

The normal request path separates connection-local policy from owner execution:
`Session` owns protocol and session state, while local or deferred work reaches a
data owner. The owner boundary is not inferred from a worker option; follow
[request lifecycle](architecture/request-lifecycle.md) and [ownership and sharding](architecture/ownership-and-sharding.md)
for ordering, barriers, mailbox admission and failure semantics. The session
state and execution split is visible in [`src/session/mod.rs`](../src/session/mod.rs#L43-L160)
and [`src/engine.rs`](../src/engine.rs#L400-L432).

## Safe change loop

1. **Find the state owner.** Read callers, callees and focused tests around the
   process, transport, session, owner, journal or release gate you will change.
2. **Record the boundary.** Before editing, note limits, binary or wire formats,
   ordering, concurrency, persistence and failure semantics. Do not turn a local
   test into a broader compatibility claim.
3. **Test edges first.** Cover invalid arguments, fragmented input, limits, slow
   readers, persistence failures and shutdown paths as relevant. Use ephemeral
   ports and managed server handles; never use fixed sleeps for readiness.
4. **Widen validation deliberately.** During editing run a filtered locked,
   offline Cargo test or `make dev-check`; after a logical change run `make test`,
   then `make ci`. `make test` exercises worker modes `0`, `1` and `4`; `make ci`
   also covers constrained and opt-in async paths, release smoke checks and the
   core benchmark. These are scoped evidence, not production approval. See
   [testing and delivery](development/testing-and-delivery.md) for the full ladder.
5. **Run specialist proof where relevant.** Use `make command-matrix` for the
   advertised command surface, `make acceptance-check` for release sign-offs,
   `make test-storage-faults` for real storage faults and `make restore-drill` for
   the measured backup/restore drill. Preserve raw failures, benchmark cohorts,
   environment metadata and exact candidate identity.

The repository requires branch-only work and fast-forward-only updates to `main`.
Protected delivery requires the live workflow contexts, benchmark thresholds and
policy checks; do not bypass gates, reuse historical passes or convert a CI pass,
local image or benchmark into a production claim. [AGENTS.md](../AGENTS.md),
[CONTRIBUTING.md](../CONTRIBUTING.md) and [testing and delivery](development/testing-and-delivery.md)
are the working controls.

## Compatibility, storage and readiness boundaries

Append-only mode is private RESP journal storage under `--dir`, with `always`,
`everysec` and `no` fsync policies, checksums and optional HMAC-SHA256
authentication. Replay accepts only a torn final group and rejects committed
corruption. Rewrite is cooperative or synchronous, not background or forked; the
backup tool supports offline verification, backup and restore. There is no RDB
format or Redis AOF interchange, replication/failover/cluster topology, or restored
stream consumer pending state. Journal append or sync failure must not present later
writes as durable. Route format and recovery changes to [persistence and recovery](storage/persistence-and-recovery.md).

Compatibility is tested but bounded: check the commands, protocol dialect and
client behaviour an application actually uses, and do not generalise from a
single command test. The profile explicitly excludes or bounds areas such as
scripting/functions, modules, multiple databases, serialization interchange,
replication and cluster behaviour. The canonical checklist also retains the
**NOT PRODUCTION READY** decision: readiness depends on the declared profile,
recovery and durability evidence, availability boundaries, independent security
review, resource accounting, realistic performance/SLO evidence and operational
runbooks. Use [compatibility and production boundaries](boundaries/compatibility-and-production-gaps.md)
for the current exclusion and evidence map; use [release acceptance](../docs/release-acceptance.md)
for candidate-specific sign-off, where the security scope is independent-reviewer
only and unsigned or withheld scopes remain visible.
