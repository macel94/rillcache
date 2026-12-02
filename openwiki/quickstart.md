---
type: contributor quickstart
title: Rillcache coding-agent quickstart
description: A compact route map for coding agents moving from repository orientation through startup, runtime, protocol, storage, operations, boundaries and delivery evidence. It records Rillcache’s early-stage, standalone and single-node limits without implying broad compatibility or production readiness.
tags: [quickstart, navigation, architecture, operations, compatibility, delivery]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T21:01:29.744Z
sources:
  - id: openwiki-source-164e2da859b5277df81c7d94
    resource: repo://.github/workflows/ci.yml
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
  - id: openwiki-source-012f2c78e3b1446dfc35803f
    resource: repo://Makefile
  - id: openwiki-source-23775c3de52f3ab95a13cb8b
    resource: repo://README.md
  - id: openwiki-source-ccfe8cc4504f25c304787a46
    resource: repo://src/engine.rs
  - id: openwiki-source-63c16837913bba891ab8314d
    resource: repo://src/engine/journal_tests.rs
  - id: openwiki-source-fa069d37f9c48870a227fdeb
    resource: repo://src/engine/owner_actor/tests.rs
  - id: openwiki-source-b6774f648c248b3300aa18f1
    resource: repo://src/engine/router/tests.rs
  - id: openwiki-source-b55a21a31ede1b56cd31a6a6
    resource: repo://src/main.rs
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-bd088c1f1283657851f0b773
    resource: repo://src/server/handoff_ownership_tests.rs
  - id: openwiki-source-24a66ac673c5f61cbcd03906
    resource: repo://src/session/dispatch.rs
  - id: openwiki-source-bf6cda76234f60dd7eecaa7f
    resource: repo://src/session/mod.rs
  - id: openwiki-source-48b67f530493343084c06f5f
    resource: repo://tests/core_dispatch.rs
  - id: openwiki-source-6379d286f608c9f7e3ff7e87
    resource: repo://tests/documentation.rs
  - id: openwiki-source-2f9c767bcfca953553c05d19
    resource: repo://tests/durability_crash.rs
  - id: openwiki-source-b02c1992776a5de81c5a8eb9
    resource: repo://tests/frame_assembly_deadline.rs
  - id: openwiki-source-0bc71f0932833b3c08525798
    resource: repo://tests/protocol_fuzz.rs
  - id: openwiki-source-dd0f2e18f85f0b69b20826c3
    resource: repo://tests/security_gate.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T21:01:29.744Z" }
---

# Rillcache coding-agent quickstart

Rillcache is early-stage software for development and evaluation. This is a
maintainer-facing task-routing map, not an end-user guide or a production
approval. Start with [compatibility and production gaps](boundaries/compatibility-and-production-gaps.md)
and the repository’s [`docs/production-readiness-gaps.md`](../docs/production-readiness-gaps.md#L1-L27);
do not infer broad Redis/Valkey compatibility, cluster availability or production
readiness from a command name, benchmark or passing focused test.

## Orient yourself

Read the [repository README](../README.md#L41-L52), [wiki instructions](INSTRUCTIONS.md),
[contribution rules](../CONTRIBUTING.md#L1-L54) and [agent instructions](../AGENTS.md#L1-L22).
The README’s local smoke path uses `redis-cli -2` against loopback; the repository
is a Rust 2024 package with application `unsafe_code` forbidden and pinned,
offline-friendly dependencies in [`Cargo.toml`](../Cargo.toml#L1-L21). The documented
starting profile is loopback `127.0.0.1:6379`, 128 clients, a 64 MiB logical
payload budget, 1 MiB request arguments, 2 MiB request frames, RESP2, no
authentication and no append-only journal. These are bounded defaults, not
process-memory, capacity or deployment guarantees; the option help in
[`src/main.rs`](../src/main.rs#L28-L35) is the source of truth when defaults change.

## Trace the runtime before editing

The binary entrypoint parses bounded CLI/config-file options, handles `--healthcheck`
and the first-argument `--check-config` preflight, then binds a `Server` and installs
signal-supervised shutdown in [`src/main.rs`](../src/main.rs#L801-L936). The
healthcheck is a read-only PING probe with optional authentication, journal-health,
payload-headroom and TLS checks; `--check-config` validates startup options without
starting the server or binding sockets. `Server::bind` validates configuration,
loads authentication/journal/TLS resources, configures the store and binds plaintext,
optional TLS and optional metrics listeners; `Server::run_until` serves until stop
and flushes an enabled journal ([`src/server.rs`](../src/server.rs#L852-L1091)).

Each connection has a private `Session`, initially RESP2, containing identity and
reply metadata plus transaction/WATCH, authentication, pub/sub, blocking and pause
state ([`src/session/mod.rs`](../src/session/mod.rs#L40-L128)). The request route
keeps this connection policy with the session: parsing and admission happen at the
frontend/session boundary, connection-local commands can execute directly, and data
commands either use the current owner or cross a bounded hand-off. Replies return
in order through the negotiated RESP encoder. Follow the detailed [request
lifecycle](architecture/request-lifecycle.md), [runtime overview](architecture/runtime-overview.md),
and [network frontends](architecture/network-frontends.md) pages before changing
transport, ordering or ownership.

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

_Caption: routing overview only; the owning pages define framing, state, hand-off,
ordering and failure semantics._

### Use a safe change sequence

1. **Declare the boundary.** Check the compatibility and production-gaps page and
   the canonical readiness inventory before treating a requested behavior as
   supported. Record whether the change is protocol, runtime, storage, operations
   or proof work.
2. **Find the owner.** Trace the entrypoint and callers to the state owner: session
   state belongs to `Session`, data and accounting to the engine/store, listeners
   and lifecycle to `Server`, and acceptance evidence to the focused test lane.
3. **Change one invariant at a time.** Read the owning domain page, then its source
   and representative callers/callees. Preserve bounded reads and writes, ordered
   replies, owner isolation, expiry/accounting rules and joined shutdown rather
   than papering over a failing test.
4. **Prove the boundary.** Run the narrowest relevant unit or wire test first;
   retain failures, seeds, logs and exit status. Widen through `make test`,
   `make check` and `make ci` only after the logical change is coherent.

This sequence is an engineering workflow, not a claim that the resulting behavior
is production-ready or broadly compatible.

### Choose the execution path deliberately

`Server::bind` selects the transport topology from configuration. The normal Unix
readiness path uses one reactor by default; `--socket-workers` can share connection
work across reactors, while `--threads` selects the bounded worker-pool path. The
opt-in `--io-mode tokio` path is currently limited to eligible plain-TCP startup
(the server falls back to compatibility ownership when TLS or selected blocking
services require it). `--storage-owners` enables the separate Unix multi-owner
route, which seeds the owners from initial entries before serving. These are
implementation modes, not clustering or replication: the default store remains a
single local owner and every mode must preserve joined shutdown and bounded
admission. Start ownership and topology changes with [ownership and sharding](architecture/ownership-and-sharding.md),
then check [runtime overview](architecture/runtime-overview.md) and [network
frontends](architecture/network-frontends.md).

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

Keep this page as a routing map. The linked pages own detailed state machines,
limits, invariants, failure matrices and compatibility boundaries.

## Select proof before proposing a change

Locate the state owner, then follow callers, callees, integration boundaries and
the focused tests that exercise the changed invariant. Useful tests include:

- protocol and framing changes: `tests/protocol_fuzz.rs`,
  `tests/frame_assembly_deadline.rs` and `tests/core_dispatch.rs`;
- session, command and data-model changes: `src/session/tests.rs`,
  `src/engine/base_tests.rs`, `src/engine/conditional_tests.rs`,
  `src/engine/expiry_tests.rs` and `tests/model_suite.rs`;
- ownership, hand-off and concurrency changes:
  `src/engine/owner_actor/tests.rs`, `src/engine/router/tests.rs`,
  `src/server/handoff_ownership_tests.rs`, `src/server/storage_ownership_tests.rs`
  and `tests/socket_workers.rs`;
- persistence and security changes: `src/engine/journal_tests.rs`,
  `tests/durability_crash.rs`, `tests/durability_faults.rs` and
  `tests/security_gate.rs`;
- repository/docs and readiness changes: `tests/documentation.rs`,
  `scripts/production_readiness.py` and the linked acceptance/readiness inventories.

These suites prove selected invariants, not the whole compatibility or deployment
surface. Preserve failing seeds, logs and exit status. During editing run a focused
locked offline test or `make dev-check`; after a logical change run `make test`;
before review run `make ci`. `make test` covers worker modes 0, 1 and 4; `make check`
adds readiness, constrained single-CPU and opt-in Tokio paths; `make ci` is
`check` plus release smoke and the core benchmark. The opt-in async transport also
has the narrower `make test-async` lane, while storage-fault and restore drills are
separate evidence. Use [testing and delivery](development/testing-and-delivery.md)
for the complete lane and gate policy.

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
command path you intend to change. Treat the gap checklist and test matrix as scope
and evidence, never as a reason to invent a broader status claim.

## Delivery and operations boundary

The required PR path is not just a local test run: protected delivery expects an
up-to-date branch with **Tests and offline CI**, the Valkey performance gate and the
Valkey four-CPU performance gate. The CI workflow also runs upgrade/rollback,
backup/restore and real storage-fault drills before its `make ci` verification;
benchmark output is retained as evidence, not a universal SLO. Do not edit workflow
policy or benchmark scope casually; read [testing and delivery](development/testing-and-delivery.md)
and the repository’s [`CONTRIBUTING.md`](../CONTRIBUTING.md) before changing a gate.

Operational changes should route through [configuration and startup](operations/configuration-and-startup.md),
[observability and health](operations/observability-and-health.md), and [security
and audit](operations/security-and-audit.md). The binary’s default loopback start,
optional TLS/metrics listeners, healthcheck, journal and bounded resource controls
are configuration surfaces; they do not turn the standalone process into a
cluster, replicated service or production-ready deployment.
