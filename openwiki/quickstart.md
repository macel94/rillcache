---
type: contributor quickstart
title: Quickstart
description: A compact route map for coding agents moving from repository orientation through startup, runtime, protocol, storage, operations, boundaries and delivery evidence. It records Rillcache’s early-stage, standalone and single-node limits without implying broad compatibility or production readiness.
tags: [quickstart, navigation, architecture, operations, compatibility, delivery]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T08:38:52.484Z
sources:
  - id: openwiki-source-8037e2358a2c4f9b2c722a11
    resource: repo://AGENTS.md
  - id: openwiki-source-f317ee207e1653d2033c81a4
    resource: repo://CONTRIBUTING.md
  - id: openwiki-source-305ffd806180900c66f1a2a1
    resource: repo://docs/availability.md
  - id: openwiki-source-491734283c0612f21b1858f0
    resource: repo://docs/compatibility.md
  - id: openwiki-source-0a0581e2de722f4939b087f2
    resource: repo://docs/development-cycle.md
  - id: openwiki-source-c23acd0ff2503357d054416d
    resource: repo://docs/production-readiness-gaps.md
  - id: openwiki-source-23775c3de52f3ab95a13cb8b
    resource: repo://README.md
  - id: openwiki-source-ccfe8cc4504f25c304787a46
    resource: repo://src/engine.rs
  - id: openwiki-source-b55a21a31ede1b56cd31a6a6
    resource: repo://src/main.rs
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-24a66ac673c5f61cbcd03906
    resource: repo://src/session/dispatch.rs
  - id: openwiki-source-bf6cda76234f60dd7eecaa7f
    resource: repo://src/session/mod.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T08:38:52.484Z" }
---

# Quickstart

Rillcache is early-stage software for development and evaluation. This page is an
agent-facing task-routing map, not an end-user guide or a production approval. The
repository documents a bounded standalone profile: do **not** infer broad
Redis/Valkey compatibility, cluster availability or production readiness from a
command name, benchmark or passing focused test. Start with [compatibility and
production gaps](boundaries/compatibility-and-production-gaps.md) and the canonical
[`docs/production-readiness-gaps.md`](../docs/production-readiness-gaps.md).

## Orient yourself

Read the [repository README](../README.md), [documentation index](../docs/README.md),
[contribution rules](../CONTRIBUTING.md) and [agent instructions](../AGENTS.md).
For a local run, use [getting started](../docs/getting-started.md) and the
[compatibility guide](../docs/compatibility.md). The documented starting profile is
loopback `127.0.0.1:6379`, 128 clients, a 64 MiB logical payload budget, 1 MiB
request arguments, 2 MiB request frames, RESP2, no authentication and no
append-only journal. These are bounded defaults, not process-memory, capacity or
deployment guarantees.

The binary parses startup options, dispatches `--healthcheck`, accepts the
first-argument `--check-config` preflight, and supervises signal-driven shutdown:
[`src/main.rs#L823-L870`](../src/main.rs#L823-L870),
[`src/main.rs#L893-L936`](../src/main.rs#L893-L936). `Server::bind` validates
configuration, loads authentication, journal and TLS resources, and binds the
plaintext, optional TLS and optional metrics listeners; `Server::run_until`
serves until stop and flushes an enabled journal:
[`src/server.rs#L852-L1059`](../src/server.rs#L852-L1059),
[`src/server.rs#L1078-L1091`](../src/server.rs#L1078-L1091). `Session` begins in
RESP2 and owns connection-local identity, transaction/watch, pub/sub, blocking,
pause and reply state:
[`src/session/mod.rs#L40-L75`](../src/session/mod.rs#L40-L75),
[`src/session/mod.rs#L97-L128`](../src/session/mod.rs#L97-L128).

`--check-config` validates options without starting the server or binding sockets.
Read [configuration and startup](operations/configuration-and-startup.md) before
changing parsing, config-file precedence, validation or resource ownership.

## Route a change

| If you are changing… | Read the owning page | Then use |
| --- | --- | --- |
| Plaintext, Tokio, TLS or metrics listeners; framing and I/O bounds | [Network frontends](architecture/network-frontends.md) | [Runtime overview](architecture/runtime-overview.md) |
| Process topology, workers, owner execution or joined shutdown | [Runtime overview](architecture/runtime-overview.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| Request ordering, hand-off, dispatch and failure semantics | [Request lifecycle](architecture/request-lifecycle.md) | [Network frontends](architecture/network-frontends.md) |
| Owners, mailboxes, reservations or sharding | [Ownership and sharding](architecture/ownership-and-sharding.md) | [Runtime overview](architecture/runtime-overview.md) |
| RESP parsing, negotiation, sessions, authentication or replies | [Client sessions and discovery](protocol/client-sessions-and-discovery.md) | [Request lifecycle](architecture/request-lifecycle.md) |
| Data types, commands or unsupported features | [Data types and commands](features/data-types-and-commands.md) | [Compatibility and production gaps](boundaries/compatibility-and-production-gaps.md) |
| MULTI/EXEC/WATCH, blocking, notifications or pub/sub | [Transactions, blocking and Pub/Sub](features/transactions-blocking-and-pubsub.md) | [Request lifecycle](architecture/request-lifecycle.md) |
| Keys, payload accounting, expiry, eviction or mutation admission | [Data model and expiry](storage/data-model-and-expiry.md) | [Data types and commands](features/data-types-and-commands.md) |
| Journal, fsync, replay, rewrite, backup or restore | [Persistence and recovery](storage/persistence-and-recovery.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| CLI/config files, defaults, bind validation or healthcheck mode | [Configuration and startup](operations/configuration-and-startup.md) | [Security and audit](operations/security-and-audit.md) |
| Authentication, ACLs, TLS/mTLS, secrets, journal authentication or audit | [Security and audit](operations/security-and-audit.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| Metrics, logs, latency, memory, readiness or health signals | [Observability and health](operations/observability-and-health.md) | [Network frontends](architecture/network-frontends.md) |
| Tests, lane classification, delivery gates or acceptance evidence | [Testing and delivery](development/testing-and-delivery.md) | [Compatibility and production gaps](boundaries/compatibility-and-production-gaps.md) |

These linked pages own detailed state machines, limits and failure matrices. Keep
this page as navigation and evidence triage rather than a second technical
reference.

## Request route at a glance

```mermaid
sequenceDiagram
    participant Client
    participant Frontend
    participant Session
    participant Owner
    Client->>Frontend: RESP bytes
    Frontend->>Session: bounded frame and connection policy
    Session->>Session: authentication and session state
    alt connection-local route
        Session-->>Frontend: ordered local reply
    else eligible data route
        Session->>Owner: local execution or deferred hand-off
        Owner-->>Session: result and ordering signal
        Session-->>Frontend: negotiated RESP reply
    end
    Frontend-->>Client: bounded RESP reply
```

This is a routing overview, not a command matrix: [network frontends](architecture/network-frontends.md)
own transport admission, [client sessions and discovery](protocol/client-sessions-and-discovery.md)
own session policy and reply negotiation, [ownership and sharding](architecture/ownership-and-sharding.md)
own execution hand-off, and [request lifecycle](architecture/request-lifecycle.md)
own end-to-end ordering and failure handling.

## Safe change and delivery evidence

Before editing, locate the state owner and follow callers, callees, integration
boundaries and focused tests. Record protocol, limits, ordering, concurrency,
persistence, security and failure boundaries. Exercise relevant edges such as
fragmented input, invalid arguments, slow readers, storage faults, recovery and
shutdown.

Use [testing and delivery](development/testing-and-delivery.md) to classify a
change and select the narrowest useful proof. During editing, run a focused locked
offline test or `make dev-check`; after a complete logical change run `make test`;
before review run `make ci`. Protected delivery also requires the configured Tests
and offline CI, Valkey performance and Valkey four-CPU performance gates on an
up-to-date branch. Focused checks are not compatibility, deployment or production
proof; retain failed evidence and do not trade safety for a green result.

## Single-node and compatibility boundary

The default availability model is one process with an owner-local data path and a
local filesystem. Recovery is restart or controlled archive restore, not election,
promotion, replication or failover. Read [persistence and recovery](storage/persistence-and-recovery.md),
[compatibility and production gaps](boundaries/compatibility-and-production-gaps.md)
and the repository’s [production-readiness checklist](../docs/production-readiness-gaps.md)
for the evidenced operator boundaries.

Compatibility is bounded: a listed command family does not imply every command or
Redis behaviour, RESP3 is a tested subset, and a client matrix covers only its
pinned cases. Check the owning compatibility page and test the exact client and
command path you intend to change. Treat the gap checklist and test matrix as
scope and evidence, never as a reason to invent a broader status claim.
