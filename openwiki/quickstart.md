---
type: contributor quickstart
title: Rillcache wiki quickstart
description: A compact route from repository orientation to Rillcache's runtime, ownership, protocol, storage, operations, compatibility and proof. Use it to find the owning page and the evidence to check before making or refreshing a change.
tags: [quickstart, navigation, architecture, operations, delivery, compatibility]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T16:32:45.362Z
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
generated: { by: "openwiki/0.9.0", at: "2026-11-29T16:32:45.362Z" }
---

# Rillcache wiki quickstart

Rillcache is early-stage software for development and evaluation, not a production-
ready or drop-in Redis replacement. Treat this page as a map: identify the owning
boundary, read its focused page and tests, then verify the exact behaviour in the
repository. The [compatibility and production boundaries](boundaries/compatibility-and-production-gaps.md)
page is the authority for support and readiness claims.

## Orient yourself

Start with the repository's [README](../README.md), [contribution rules](../CONTRIBUTING.md)
and [project brief](INSTRUCTIONS.md). The native binary defaults to
`127.0.0.1:6379`; authentication and persistence are off by default. The documented
configuration defaults include 128 clients, a 64 MiB key/value payload budget, 1 MiB
bulk and 2 MiB frame limits, 30-second idle and write-stall timeouts, a 60-second
incomplete-plaintext-frame deadline and a 25-second shutdown deadline. The payload
budget is not an RSS or process-memory limit. Use [configuration and startup](operations/configuration-and-startup.md)
for validation order, bounded configuration files, secrets, TLS and healthchecks.

For a safe first run, use the pinned offline toolchain and a loopback listener:

```sh
cargo run --locked --offline --release --bin rillcache
redis-cli -2 PING
```

`--check-config` validates startup options without binding a socket. A normal run
starts signal supervision, runs until cancellation, then joins workers and reports
whether the enabled journal was flushed. Native TLS 1.3 is a separate optional
listener; enabling it does not remove the plaintext listener. See [runtime overview](architecture/runtime-overview.md)
and [network frontends](architecture/network-frontends.md) before changing listeners,
I/O modes or shutdown.

## Route a change

| If you are changing… | Read this first | Then check |
| --- | --- | --- |
| Process lifecycle, workers, shutdown or runtime modes | [Runtime overview](architecture/runtime-overview.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| Socket acceptance, framing hand-off, TLS or bounded I/O | [Network frontends](architecture/network-frontends.md) | [Request lifecycle](architecture/request-lifecycle.md) |
| Parsing, sessions, authentication, dispatch or reply encoding | [Request lifecycle](architecture/request-lifecycle.md) | [Client sessions and discovery](protocol/client-sessions-and-discovery.md) |
| Shards, owners, mailboxes, reservation and concurrency | [Ownership and sharding](architecture/ownership-and-sharding.md) | [Transactions, blocking and Pub/Sub](features/transactions-blocking-and-pubsub.md) |
| Commands, collections, atomicity or unsupported commands | [Data types and commands](features/data-types-and-commands.md) | [Data model and expiry](storage/data-model-and-expiry.md) |
| Expiry, accounting, eviction or memory limits | [Data model and expiry](storage/data-model-and-expiry.md) | [Observability and health](operations/observability-and-health.md) |
| Transactions, blocking, pause, notifications or Pub/Sub | [Transactions, blocking and Pub/Sub](features/transactions-blocking-and-pubsub.md) | [Ownership and sharding](architecture/ownership-and-sharding.md) |
| Append-only journal, fsync, replay, rewrite or backup | [Persistence and recovery](storage/persistence-and-recovery.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| Authentication, ACLs, certificates, CRL/OCSP or audit | [Security and audit](operations/security-and-audit.md) | [Network frontends](architecture/network-frontends.md) |
| Metrics, command statistics, latency, health or readiness | [Observability and health](operations/observability-and-health.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| Redis/Valkey behaviour, client expectations or deployment claims | [Compatibility and production boundaries](boundaries/compatibility-and-production-gaps.md) | [Client sessions and discovery](protocol/client-sessions-and-discovery.md) |
| Tests, benchmarks, release or acceptance | [Testing and delivery](development/testing-and-delivery.md) | [Compatibility and production boundaries](boundaries/compatibility-and-production-gaps.md) |

The normal request path separates connection-local policy from owner execution:
`Session` handles protocol and session state, then local or deferred work reaches a
data owner. Follow [request lifecycle](architecture/request-lifecycle.md) for the
end-to-end path and [ownership and sharding](architecture/ownership-and-sharding.md)
for the invariants; do not infer ownership from an option name.

## Keep the change safe

1. **Locate the state owner.** Read callers, callees and focused tests around the
   process, transport, session, owner, journal or release gate being changed.
2. **Write down the boundary.** Check binary formats, limits, ordering, concurrency,
   failure semantics and compatibility expectations before editing.
3. **Test the edges.** Add unit and wire-level coverage for invalid arguments,
   fragmented input, limits, slow clients and failure paths as appropriate. Use
   ephemeral ports and managed server handles, never fixed sleeps for readiness.
4. **Run evidence in widening circles.** During editing use a filtered locked,
   offline test or `make dev-check`; after a logical change run `make test`, then
   `make ci` before review. Focused tests are not delivery evidence.
5. **Refresh the proof.** For persistence changes use `make test-storage-faults` and
   `make restore-drill` where relevant; use `make command-matrix` and
   `make acceptance-check` for their documented boundaries. Preserve raw benchmark
   cohorts, losses, environment metadata and exact candidate-head identity.

The repository requires branch-only work and fast-forward-only updates to `main`.
The required PR checks, benchmark thresholds and policy contexts are live controls;
do not bypass them, reuse historical passes or turn a local image, CI pass or
benchmark into a production claim. See [testing and delivery](development/testing-and-delivery.md)
and the repository's [quality gate](../docs/pr-quality-gate.md).

## Persistence and compatibility boundaries

Append-only mode is private RESP journal storage under `--dir`, with `always`,
`everysec` and `no` fsync policies, checksums and optional HMAC-SHA256
authentication. Replay tolerates only a torn final group and fails on committed
corruption; append or sync failure must not present later writes as durable. Rewrite
is cooperative or synchronous, not background or forked, and the backup tool
supports offline verification, backup and restore. There is no RDB format or Redis
AOF interchange, replication/failover/cluster topology, or restored stream consumer
pending state. Route format and recovery changes to [persistence and recovery](storage/persistence-and-recovery.md).

The compatibility profile is tested and growing, but bounded. Check the commands and
client/protocol behaviour actually used by an application; do not generalise from a
single command test. The canonical checklist remains **NOT PRODUCTION READY** and
covers open gaps in compatibility breadth, recovery and durability evidence,
availability topology, independent security review, resource accounting,
realistic performance/SLO evidence and operational runbooks. Use [compatibility and
production boundaries](boundaries/compatibility-and-production-gaps.md), not this
quickstart, for the current exclusions and readiness decision.
