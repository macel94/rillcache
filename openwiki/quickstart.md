---
type: contributor quickstart
title: Quickstart
description: A concise route map for coding agents and maintainers changing Rillcache’s frontend, runtime, configuration, security, observability, protocol, persistence, compatibility and delivery boundaries. It records the safe-change workflow without implying replication, failover, broad Redis interchange or production readiness.
tags: [quickstart, navigation, architecture, operations, storage, protocol, compatibility, delivery]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-01T20:41:26.228Z
sources:
  - id: openwiki-source-8037e2358a2c4f9b2c722a11
    resource: repo://AGENTS.md
  - id: openwiki-source-f317ee207e1653d2033c81a4
    resource: repo://CONTRIBUTING.md
  - id: openwiki-source-b5cb75f58b84021d06bb81f9
    resource: repo://docs/acceptance/owner-acceptance-v1.0.0.md
  - id: openwiki-source-305ffd806180900c66f1a2a1
    resource: repo://docs/availability.md
  - id: openwiki-source-0a0581e2de722f4939b087f2
    resource: repo://docs/development-cycle.md
  - id: openwiki-source-c23acd0ff2503357d054416d
    resource: repo://docs/production-readiness-gaps.md
  - id: openwiki-source-d14d7037d52021570d76e5ef
    resource: repo://docs/releases/v1.0.0.md
  - id: openwiki-source-fa043690383fe9ca182e8cdf
    resource: repo://docs/runbooks/single-node-recovery.md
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
  - id: openwiki-source-6379d286f608c9f7e3ff7e87
    resource: repo://tests/documentation.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-01T20:41:26.228Z" }
---

# Quickstart

Rillcache is early-stage software for development and evaluation. This page is a
route map for coding agents and maintainers, not an end-user guide. Source and
executable tests are authoritative. A familiar RESP interface or a passing test
does not establish production readiness, replication, failover or broad Redis
compatibility; begin with [compatibility and production gaps](boundaries/compatibility-and-production-gaps.md)
and the repository’s [`docs/production-readiness-gaps.md`](../docs/production-readiness-gaps.md).

## Orient yourself

Read the [repository README](../README.md), [documentation index](../docs/README.md),
[contribution rules](../CONTRIBUTING.md) and [agent instructions](../AGENTS.md).
For a first local run, use the [getting-started guide](../docs/getting-started.md).
The standalone binary defaults to `127.0.0.1:6379`, 128 clients, a 64 MiB payload
budget, no authentication, no append-only journal and RESP2. `--check-config` must
be the first argument and validates options without binding sockets or opening
runtime resources. Read [configuration and startup](operations/configuration-and-startup.md)
before changing startup behavior.

## Route a change

| If you are changing… | Read the owning page | Then use |
| --- | --- | --- |
| Plaintext, Tokio, TLS or metrics listeners; framing and I/O bounds | [Network frontends](architecture/network-frontends.md) | [Runtime overview](architecture/runtime-overview.md) |
| Process topology, startup, workers, owner execution or shutdown | [Runtime overview](architecture/runtime-overview.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| Request ordering, hand-off, dispatch and failure semantics | [Request lifecycle](architecture/request-lifecycle.md) | [Network frontends](architecture/network-frontends.md) |
| Owners, mailboxes, reservations or sharding | [Ownership and sharding](architecture/ownership-and-sharding.md) | [Runtime overview](architecture/runtime-overview.md) |
| RESP parsing, negotiation, sessions, authentication, discovery or replies | [Client sessions and discovery](protocol/client-sessions-and-discovery.md) | [Request lifecycle](architecture/request-lifecycle.md) |
| Strings, collections, streams, geospatial or HyperLogLog commands | [Data types and commands](features/data-types-and-commands.md) | [Compatibility and production gaps](boundaries/compatibility-and-production-gaps.md) |
| MULTI/EXEC/WATCH, blocking, notifications or pub/sub | [Transactions, blocking and pub/sub](features/transactions-blocking-and-pubsub.md) | [Request lifecycle](architecture/request-lifecycle.md) |
| Keys, payload accounting, expiry, eviction or mutation admission | [Data model and expiry](storage/data-model-and-expiry.md) | [Data types and commands](features/data-types-and-commands.md) |
| Journal, fsync, replay, rewrite, backup or restore | [Persistence and recovery](storage/persistence-and-recovery.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| CLI/config files, defaults, bind validation or healthcheck mode | [Configuration and startup](operations/configuration-and-startup.md) | [Security and audit](operations/security-and-audit.md) |
| Authentication, ACLs, TLS/mTLS, secrets, journal authentication or audit | [Security and audit](operations/security-and-audit.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| Metrics, logs, latency, memory, readiness or health signals | [Observability and health](operations/observability-and-health.md) | [Network frontends](architecture/network-frontends.md) |
| Command surface, client expectations or unsupported features | [Compatibility and production gaps](boundaries/compatibility-and-production-gaps.md) | [Client sessions and discovery](protocol/client-sessions-and-discovery.md) |
| Tests, delivery gates, acceptance or evidence | [Testing and delivery](development/testing-and-delivery.md) | [Compatibility and production gaps](boundaries/compatibility-and-production-gaps.md) |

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

This is the high-level route: the frontend bounds input and writes, the
connection-local session owns authentication and state, and eligible data work
runs in the local owner or is deferred to an owner before the reply is encoded.
See [request lifecycle](architecture/request-lifecycle.md), [client sessions and
discovery](protocol/client-sessions-and-discovery.md) and [ownership and
sharding](architecture/ownership-and-sharding.md) for ordering and failure rules.

## Single-node boundary

The supported persistence and availability story is one process with an owner-local
data path, one writer per data directory, a local filesystem that honours `fsync`,
supervised restart and verified off-host archives. Recovery is a same-host restart
or archive restore, never an election or promotion. Read [persistence and recovery](storage/persistence-and-recovery.md),
[single-node availability](../docs/availability.md) and the [recovery runbook](../docs/runbooks/single-node-recovery.md)
for the operator contract. These documents do not provide replication, failover,
fencing, point-in-time recovery, online backup or an SLO.

## Safe change and proof

1. Find the state owner, then follow callers, callees, integration boundaries and
   focused tests before editing. Treat source and tests as the authority when
   prose disagrees.
2. Record protocol, limits, ordering, concurrency, persistence, security and
   failure boundaries. A local test is not a compatibility or deployment claim.
3. Exercise relevant edges first: fragmented input, invalid arguments, slow
   readers, storage faults, recovery and shutdown.
4. During editing, run the narrowest useful filtered offline test or `make dev-check`.
   After a complete logical change run `make test`; before review run `make ci`.
   Follow [testing and delivery](development/testing-and-delivery.md), preserve
   failed evidence and do not replace required gates with a focused pass.
5. Update the owning page and the compatibility boundary when behavior changes.
   For availability changes, rerun the documented drills against the exact
   binary or image; never reuse an old pass.

The [configuration and startup](operations/configuration-and-startup.md),
[persistence and recovery](storage/persistence-and-recovery.md) and
[observability and health](operations/observability-and-health.md) pages connect
implementation changes to operations. The [compatibility and production gaps](boundaries/compatibility-and-production-gaps.md)
page records the tested surface and its exclusions, including replication,
failover, broad Redis interchange and production service guarantees.
