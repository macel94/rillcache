---
type: contributor quickstart
title: Quickstart
description: A route map for coding agents and maintainers changing Rillcache’s runtime, protocol, storage, operations, compatibility and delivery boundaries. It points to owning evidence pages and preserves the early-stage, single-node status caveats.
tags: [quickstart, navigation, architecture, operations, compatibility, delivery]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T05:27:02.334Z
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
generated: { by: "openwiki/0.9.0", at: "2026-12-02T05:27:02.334Z" }
---

# Quickstart

Rillcache is early-stage software for development and evaluation. This page is a
route map for coding agents and maintainers, not an end-user guide. The repository
evidences a bounded standalone profile; it does **not** establish broad Redis or
Valkey compatibility, replication, failover or production readiness. Begin with
[compatibility and production gaps](boundaries/compatibility-and-production-gaps.md)
and the canonical [`docs/production-readiness-gaps.md`](../docs/production-readiness-gaps.md).

## Orient yourself

Read the [repository README](../README.md), [documentation index](../docs/README.md),
[contribution rules](../CONTRIBUTING.md) and [agent instructions](../AGENTS.md).
For a first local run, use [getting started](../docs/getting-started.md). Defaults
are loopback `127.0.0.1:6379`, 128 clients, a 64 MiB payload budget, no
authentication, no append-only journal and RESP2. Read [configuration and
startup](operations/configuration-and-startup.md) before changing startup behaviour.

## Runtime starting points

`src/main.rs` parses CLI/configuration, handles health checks and supervises
signal-driven shutdown. `Server::bind` and `Server::run_until` in `src/server.rs`
own listener setup and serving lifetime. `src/session/mod.rs` owns per-connection
state and authentication; `src/session/dispatch.rs` separates connection-local
work from eligible data commands that may be deferred to the store owner. Follow
those ownership boundaries rather than treating the binary as one request handler.

`--check-config` is a validation mode, not a serving mode: it must be the first
argument and validates options without binding sockets or opening runtime
resources. See [configuration and startup](operations/configuration-and-startup.md).

## Route a change

| If you are changing… | Read the owning page | Then use |
| --- | --- | --- |
| Plaintext, Tokio, TLS or metrics listeners; framing and I/O bounds | [Network frontends](architecture/network-frontends.md) | [Runtime overview](architecture/runtime-overview.md) |
| Process topology, workers, owner execution or shutdown | [Runtime overview](architecture/runtime-overview.md) | [Configuration and startup](operations/configuration-and-startup.md) |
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

These pages own the technical explanations. Keep this page as navigation rather
than copying their limits, state machines or failure matrices.

## The request route at a glance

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
        Session-->>Frontend: ordered reply
    else data command
        Session->>Owner: local execution or deferred hand-off
        Owner-->>Session: result and ordering signal
        Session-->>Frontend: encoded reply
    end
    Frontend-->>Client: RESP reply
```

Caption: the high-level route from bounded frontend input through session policy and owner execution to an ordered reply.

The frontend bounds input and writes; the session owns connection-local policy; and
eligible data work runs in the current owner or is deferred before its reply is
converted to the negotiated RESP form. See [request lifecycle](architecture/request-lifecycle.md),
[client sessions and discovery](protocol/client-sessions-and-discovery.md) and
[ownership and sharding](architecture/ownership-and-sharding.md) for the ordering
and failure rules.

## Evidence and safe change

Use [testing and delivery](development/testing-and-delivery.md) to classify a
change, choose the narrowest useful checks and distinguish local evidence from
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

The availability and persistence story is one process with an owner-local data
path, a local filesystem that honours `fsync`, one writer per data directory,
supervised restart and verified off-host archives. Recovery is restart or archive
restore, never election or promotion. Read [persistence and recovery](storage/persistence-and-recovery.md),
[single-node availability](../docs/availability.md) and the [recovery runbook](../docs/runbooks/single-node-recovery.md)
for the operator contract. These documents do not provide replication, failover,
fencing, point-in-time recovery, online backup or an SLO.

Compatibility is likewise bounded: the compatibility guide says that a listed
command family does not imply every command or Redis behaviour, and that arbitrary
client-library interoperability is not established. Check the owning compatibility
page and test the exact client and command path you intend to change.
