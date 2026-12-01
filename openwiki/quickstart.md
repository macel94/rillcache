---
type: contributor quickstart
title: Quickstart
description: A compact route map for coding agents and maintainers working on Rillcache’s runtime, storage, protocol, operations, boundaries and proof. It also points to the measured single-node availability contract and recovery procedure without implying replication or production readiness.
tags: [quickstart, navigation, architecture, operations, storage, protocol, availability, delivery]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-01T19:24:51.024Z
sources:
  - id: openwiki-source-b5cb75f58b84021d06bb81f9
    resource: repo://docs/acceptance/owner-acceptance-v1.0.0.md
  - id: openwiki-source-305ffd806180900c66f1a2a1
    resource: repo://docs/availability.md
  - id: openwiki-source-b043a13fb5b305282e0ccf86
    resource: repo://docs/client-sessions.md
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
  - id: openwiki-source-bf6cda76234f60dd7eecaa7f
    resource: repo://src/session/mod.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-01T19:24:51.024Z" }
---

# Quickstart

Rillcache is early-stage software for development and evaluation. This is a route
map for coding agents and maintainers, not an end-user guide. Do not infer
production readiness, replication, failover or broad Redis compatibility from a
passing check, a maintainer acceptance record or the familiar RESP interface.
Start with [compatibility and production gaps](boundaries/compatibility-and-production-gaps.md)
for the declared profile and exclusions; use the repository’s
[`docs/production-readiness-gaps.md`](../docs/production-readiness-gaps.md) for the
canonical readiness checklist.

## Orient yourself

Read the [repository README](../README.md), [documentation index](../docs/README.md),
[contribution rules](../CONTRIBUTING.md) and [agent instructions](../AGENTS.md).
For the first local run, use the [getting-started guide](../docs/getting-started.md).
The native server defaults to `127.0.0.1:6379`; authentication and append-only
persistence are disabled by default. `--check-config` must be the first argument
when used and validates configuration without binding or opening runtime resources.

## Route a change

| If you are changing… | Read the owning page | Then use |
| --- | --- | --- |
| Process topology, startup, listeners, I/O modes or shutdown | [Runtime overview](architecture/runtime-overview.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| Socket acceptance, framing, bounded I/O or request ordering | [Request lifecycle](architecture/request-lifecycle.md) | [Runtime overview](architecture/runtime-overview.md) |
| RESP parsing, sessions, authentication, dispatch or replies | [Client sessions and discovery](protocol/client-sessions-and-discovery.md) | [Request lifecycle](architecture/request-lifecycle.md) |
| Owners, mailboxes, hand-offs, reservations or sharding | [Ownership and sharding](architecture/ownership-and-sharding.md) | [Runtime overview](architecture/runtime-overview.md) |
| Journal, fsync, replay, rewrite, backup or restore | [Persistence and recovery](storage/persistence-and-recovery.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| Metrics, logs, health or readiness | [Observability and health](operations/observability-and-health.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| Authentication, ACLs, TLS, secrets, journal authentication or audit | [Security and audit](operations/security-and-audit.md) | [Compatibility and production gaps](boundaries/compatibility-and-production-gaps.md) |
| Command surface, client expectations or unsupported features | [Compatibility and production gaps](boundaries/compatibility-and-production-gaps.md) | [Client sessions and discovery](protocol/client-sessions-and-discovery.md) |
| Tests, delivery gates, acceptance or evidence | [Testing and delivery](development/testing-and-delivery.md) | [Compatibility and production gaps](boundaries/compatibility-and-production-gaps.md) |

The linked pages own the technical explanations. Keep this page as navigation
rather than copying their limits, state machines or failure matrices.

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
        Session-->>Frontend: reply bytes
    else data command
        Session->>Owner: local or deferred execution
        Owner-->>Session: result and ordering signal
        Session-->>Frontend: encoded reply
    end
    Frontend-->>Client: RESP reply
```

This shows the high-level request route; [request lifecycle](architecture/request-lifecycle.md)
and [ownership and sharding](architecture/ownership-and-sharding.md) define its
ordering, ownership and failure semantics.

## Single-node availability and recovery

The supported availability story is one process with one owner-local data path, a
local filesystem that honours `fsync`, one writer per data directory, supervised
restart and verified off-host archives. The measured contract is explicitly a
draft profile, not an SLO: recovery is a same-host restart or archive restore, never
an election or promotion. Read [single-node availability](../docs/availability.md)
for the operator duties, per-`appendfsync` recovery point, measured candidate RTO,
startup guarantees and drill matrix.

Use the [single-node recovery runbook](../docs/runbooks/single-node-recovery.md)
for an executable procedure. Pin the exact image and matching backup tool; remove
traffic before restart; keep the single-writer boundary; restore only into an empty
directory; and re-add the endpoint only after its health probe passes. A torn final
journal transaction is discarded, but corruption in the middle fails startup and
must be preserved for investigation. The runbook does not provide replication,
fencing, point-in-time recovery, online backup, automatic retention or an SLO.

## Safe change and proof

1. Find the state owner and follow callers, callees and focused tests before editing.
2. Record protocol, limits, ordering, concurrency, persistence and failure
   boundaries; a local test is not a compatibility or deployment claim.
3. Exercise relevant edges first: fragmented input, invalid arguments, slow
   readers, storage faults, recovery and shutdown.
4. Widen validation through the staged [testing and delivery](development/testing-and-delivery.md)
   workflow. `make test`, `make check` and `make ci` cover progressively broader
   repository checks; focused command, storage-fault, acceptance and restore tools
   prove narrower properties only.
5. For availability changes, run the documented drills and retain candidate
   identity, checksums, RPO/RTO observations and any `SKIP` result. Never reuse an
   old pass for a changed binary or image.

The [configuration and startup](operations/configuration-and-startup.md),
[persistence and recovery](storage/persistence-and-recovery.md) and
[observability and health](operations/observability-and-health.md) pages connect
runtime behavior to operations. The [compatibility and production gaps](boundaries/compatibility-and-production-gaps.md)
page records what the tested surface does not establish, including replication,
failover, broad Redis interchange and production service guarantees.
