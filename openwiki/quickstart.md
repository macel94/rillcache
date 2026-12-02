---
type: contributor quickstart
title: Quickstart
description: A navigation map for coding agents moving from repository orientation to Rillcache’s runtime, protocol, storage, operations, boundaries and delivery evidence. It records the early-stage and single-node limits without making a production-readiness or broad compatibility claim.
tags: [quickstart, navigation, architecture, operations, compatibility, delivery]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T06:28:50.086Z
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
generated: { by: "openwiki/0.9.0", at: "2026-12-02T06:28:50.086Z" }
---

# Quickstart

Rillcache is early-stage software for development and evaluation. This page is a
route map for coding agents and maintainers, not an end-user guide. Start with the
[compatibility and production gaps](boundaries/compatibility-and-production-gaps.md)
page and the canonical
[`docs/production-readiness-gaps.md`](../docs/production-readiness-gaps.md). The
repository documents a bounded standalone profile; it does not establish broad
Redis or Valkey compatibility, replication or failover.

## Orient yourself

Read the [repository README](../README.md), [documentation index](../docs/README.md),
[contribution rules](../CONTRIBUTING.md) and [agent instructions](../AGENTS.md).
For a local run, use [getting started](../docs/getting-started.md): native startup
uses loopback `127.0.0.1:6379`, 128 clients, a 64 MiB logical payload budget,
1 MiB request arguments, 2 MiB request frames, RESP2 and no authentication or
append-only journal by default. These are starting defaults, not process-memory,
capacity or deployment guarantees.

The executable entrypoints are deliberately separated. `src/main.rs` parses
options, provides `--healthcheck` and the first-argument `--check-config` mode,
and supervises signal shutdown. `Server::bind` and `Server::run_until` in
`src/server.rs` validate and own listeners, the store and serving lifetime;
an enabled journal is flushed on exit. `src/session/mod.rs` owns per-connection
protocol, authentication and session state. Session dispatch keeps connection-
local commands on the session path and can defer eligible ordinary data commands
to the store owner without changing reply order.

`--check-config` validates startup options without binding sockets or opening
runtime resources. Read [configuration and startup](operations/configuration-and-startup.md)
before changing parsing, precedence, validation or resource ownership.

## Route a change

| If you are changing… | Read the owning page | Then use |
| --- | --- | --- |
| Plaintext, Tokio, TLS or metrics listeners; framing and I/O bounds | [Network frontends](architecture/network-frontends.md) | [Runtime overview](architecture/runtime-overview.md) |
| Process topology, workers, owner execution or joined shutdown | [Runtime overview](architecture/runtime-overview.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| Request ordering, hand-off, dispatch and failure semantics | [Request lifecycle](architecture/request-lifecycle.md) | [Network frontends](architecture/network-frontends.md) |
| Owners, mailboxes, reservations or sharding | [Ownership and sharding](architecture/ownership-and-sharding.md) | [Runtime overview](architecture/runtime-overview.md) |
| RESP parsing, negotiation, sessions, authentication or replies | [Client sessions and discovery](protocol/client-sessions-and-discovery.md) | [Request lifecycle](architecture/request-lifecycle.md) |
| Data types, commands or unsupported features | [Data types and commands](features/data-types-and-commands.md) | [Compatibility and production gaps](boundaries/compatibility-and-production-gaps.md) |
| MULTI/EXEC/WATCH, blocking, notifications or pub/sub | [Transactions, blocking and pub/sub](features/transactions-blocking-and-pubsub.md) | [Request lifecycle](architecture/request-lifecycle.md) |
| Keys, payload accounting, expiry, eviction or mutation admission | [Data model and expiry](storage/data-model-and-expiry.md) | [Data types and commands](features/data-types-and-commands.md) |
| Journal, fsync, replay, rewrite, backup or restore | [Persistence and recovery](storage/persistence-and-recovery.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| CLI/config files, defaults, bind validation or healthcheck mode | [Configuration and startup](operations/configuration-and-startup.md) | [Security and audit](operations/security-and-audit.md) |
| Authentication, ACLs, TLS/mTLS, secrets, journal authentication or audit | [Security and audit](operations/security-and-audit.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| Metrics, logs, latency, memory, readiness or health signals | [Observability and health](operations/observability-and-health.md) | [Network frontends](architecture/network-frontends.md) |
| Tests, lane classification, delivery gates or acceptance evidence | [Testing and delivery](development/testing-and-delivery.md) | [Compatibility and production gaps](boundaries/compatibility-and-production-gaps.md) |

The linked pages own the technical explanations. Keep this page as a navigation
map rather than duplicating their state machines, limits or failure matrices.

## Request route at a glance

```mermaid
sequenceDiagram
    participant Client
    participant Frontend
    participant Session
    participant Owner
    Client->>Frontend: RESP bytes
    Frontend->>Session: bounded frame and connection policy
    Session->>Session: authentication and connection state
    alt connection-local route
        Session-->>Frontend: ordered local reply
    else eligible data route
        Session->>Owner: local execution or deferred hand-off
        Owner-->>Session: result and ordering signal
        Session-->>Frontend: negotiated RESP reply
    end
    Frontend-->>Client: bounded RESP reply
```

This diagram shows the high-level route, not every command branch. The frontend
route is owned by [network frontends](architecture/network-frontends.md); session
policy and reply negotiation by [client sessions and discovery](protocol/client-sessions-and-discovery.md);
owner execution and hand-off by [ownership and sharding](architecture/ownership-and-sharding.md);
and end-to-end ordering by [request lifecycle](architecture/request-lifecycle.md).

## Evidence and safe change

Use [testing and delivery](development/testing-and-delivery.md) to classify a
change, select the narrowest useful checks and distinguish local evidence from
protected delivery gates. During editing, run a focused offline test or
`make dev-check`; after a complete logical change run `make test`; before review
run `make ci`. A focused pass is not compatibility, deployment or production
proof, and failed evidence must be retained.

Before editing, find the state owner and follow callers, callees, integration
boundaries and focused tests. Record protocol, limits, ordering, concurrency,
persistence, security and failure boundaries. Exercise relevant edges such as
fragmented input, invalid arguments, slow readers, storage faults, recovery and
shutdown.

## Single-node boundary

The availability and persistence contract is one process with an owner-local data
path and a local filesystem that honours `fsync`; recovery is restart or archive
restore, never election or promotion. Read [persistence and recovery](storage/persistence-and-recovery.md),
[compatibility and production gaps](boundaries/compatibility-and-production-gaps.md)
and the repository’s [getting-started guidance](../docs/getting-started.md) for
the documented operator boundaries. Replication, failover and Redis Cluster
routing are not supported by the compatibility profile.

Compatibility is bounded too: a listed command family does not imply every
command or Redis behaviour, and arbitrary client-library interoperability is not
established by the general documentation. Check the owning compatibility page and
test the exact client and command path you intend to change. Treat the gap
checklist as evidence and scope, not as a contradictory status label.
