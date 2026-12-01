---
type: architecture
title: Runtime overview
description: Explains the single-process runtime’s startup, listener and owner topology, scheduling modes, readiness boundary, shared services, and bounded shutdown. Distinguishes socket workers, storage owners, bridges, and compatibility paths from replication or failover.
tags: [architecture, runtime, startup, scheduling, ownership, shutdown]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-01T20:41:26.228Z
sources:
  - id: openwiki-source-305ffd806180900c66f1a2a1
    resource: repo://docs/availability.md
  - id: openwiki-source-fa043690383fe9ca182e8cdf
    resource: repo://docs/runbooks/single-node-recovery.md
  - id: openwiki-source-ae8a355d88f50b3f18239449
    resource: repo://src/config_file.rs
  - id: openwiki-source-39b0609b5d3153459fb6d632
    resource: repo://src/engine/bridge.rs
  - id: openwiki-source-350cb0ce838ab0c30fe785a9
    resource: repo://src/engine/journal.rs
  - id: openwiki-source-74d568dc47e4ce6770c164e9
    resource: repo://src/engine/router.rs
  - id: openwiki-source-a49be758573b96f47b54fa8f
    resource: repo://src/healthcheck.rs
  - id: openwiki-source-b55a21a31ede1b56cd31a6a6
    resource: repo://src/main.rs
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-879290b4e204edae388f4406
    resource: repo://src/server/multi.rs
  - id: openwiki-source-826a4ccc1ae5223deb619db9
    resource: repo://src/server/pool.rs
  - id: openwiki-source-c2ebcdb8436eca5e8dd3652a
    resource: repo://src/server/reactor.rs
  - id: openwiki-source-a0714dfdfeb616719c1a0319
    resource: repo://src/server/tokio_io.rs
  - id: openwiki-source-bf6cda76234f60dd7eecaa7f
    resource: repo://src/session/mod.rs
  - id: openwiki-source-12d5c92ee034a09c91ccfbf2
    resource: repo://tests/server_signal_shutdown.rs
  - id: openwiki-source-1ff85721c34919e8862e24e9
    resource: repo://tests/server.rs
  - id: openwiki-source-67be2bd7d87f3d0c5f362413
    resource: repo://tests/shutdown_deadline.rs
  - id: openwiki-source-341fd2f595f4be1920e978e5
    resource: repo://tests/shutdown.rs
  - id: openwiki-source-c95390410c68bc05a64b4fb1
    resource: repo://tests/socket_workers.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-01T20:41:26.228Z" }
---

# Runtime overview

Rillcache is one server process. `Server::bind` validates configuration, recovers
storage, binds listeners, and captures an immutable `SchedulingPolicy`; the
binary adds signal supervision and the outer shutdown deadline. Socket workers,
storage owners, bridges, and compatibility owners are in-process execution
mechanisms—not replicas, failover peers, or a cluster. A data directory still
has a single-process writer expectation.

## Startup and readiness

```mermaid
sequenceDiagram
    participant CLI as rillcache binary
    participant Srv as Server bind
    participant Store as Store and journal
    participant Net as listeners
    participant Sup as signal supervisor
    CLI->>CLI: parse and validate options
    CLI->>Srv: Server::bind(config)
    Srv->>Store: load auth and journal material
    Store->>Store: replay journal before return
    Srv->>Net: bind plain metrics and optional TLS sockets
    Srv-->>CLI: return bound Server
    CLI->>Sup: install signal stream
    Sup-->>CLI: report supervisor ready
    CLI->>CLI: print listener addresses
    CLI->>Srv: run_until(stopping)
```

*Readiness logging follows storage recovery, listener binding, and signal-supervisor setup.*

The normal binary parses the final command-line/configuration combination,
validates it, binds the server, starts a named signal-supervisor thread, waits
for that supervisor to install its signal stream, and only then prints listener
addresses. `--check-config` stops after parsing and validation: it neither
replays a journal nor binds sockets. Validation bounds worker, socket-worker,
storage-owner, frame, timeout, authentication, journal-integrity, and TLS
settings ([`src/main.rs`](../../src/main.rs#L754-L885),
[`src/server.rs`](../../src/server.rs#L494-L643)).

`Server::bind` loads authentication, audit, append-only HMAC and anchor material,
constructs the store, and replays an append-only journal before returning.
Malformed or unauthenticated recovery data fails startup; successful recovery
leaves restored data for the serving owner. It then binds nonblocking plain,
metrics, and optional TLS listeners and records the policy used by later workers.
A bind failure aborts startup ([`src/server.rs`](../../src/server.rs#L851-L965),
[`src/engine/bridge.rs`](../../src/engine/bridge.rs#L241-L303)).

An address in the startup log proves binding and supervisor setup, not an
application health check. `--healthcheck` is a separate PING/status probe, and
library callers using `Server::bind` do not receive the binary’s signal
supervisor or outer deadline ([`src/main.rs`](../../src/main.rs#L824-L885),
[`src/healthcheck.rs`](../../src/healthcheck.rs#L1-L80)).

## Topology and ownership

```mermaid
flowchart LR
    Process["one server process"] --> Plain["plain listener"]
    Process --> TLS["TLS listener"]
    Process --> Metrics["metrics listener"]
    Plain --> Reactor["Mio reactor or fixed pool"]
    Plain --> Tokio["Tokio current-thread runtimes"]
    TLS --> TLSAccept["TLS accept and client workers"]
    Reactor --> Session["connection-local Session"]
    Tokio --> Session
    TLSAccept --> Session
    Session --> Local["local owner executor"]
    Session --> Bridge["bridge or compatibility owner"]
    Session --> Router["MultiOwner router"]
    Router --> Owners["owner threads and LocalSets"]
    Local --> Services["shared ServerServices"]
    Bridge --> Services
    Owners --> Services
    Services --> Journal["optional append-only journal"]
```

*Frontends own connections; an owner executor owns data-confined execution; shared services carry process-wide coordination.*

A connection-local `Session` holds protocol state such as authentication,
transactions, watches, subscriptions, and blocking operations. It parses bounded
frames and emits replies in request order. Shared `ServerServices` carries
authentication, client registry, notifications, metrics, and journal
coordination; data is kept in the executor that owns it.

The default Unix plain path installs a local owner on the reactor when the
configuration permits it. ACL and audit paths cannot install that local owner
and use the bridge instead. TLS and Tokio compatibility paths explicitly create
an external owner before serving, so `Data` is not copied between threads. The
bridge is a thread-safe execution boundary, not a second data copy or a failover
mechanism ([`src/engine/bridge.rs`](../../src/engine/bridge.rs#L302-L340),
[`src/server.rs`](../../src/server.rs#L1138-L1158),
[`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L270-L330)).

On Unix, `storage_owners > 1` is selected before the Tokio and readiness branches.
`MultiOwner` starts the requested owner threads, seeds replayed entries, and
routes commands through bounded mailboxes. A connection may batch commands by
owner, but its reply slots are emitted in original request order. Owner failure
is a serving error followed by joins; owners are not replicas or automatic
failover ([`src/server.rs`](../../src/server.rs#L1200-L1227),
[`src/server/multi.rs`](../../src/server/multi.rs#L1-L110),
[`src/engine/router.rs`](../../src/engine/router.rs#L196-L344)).

## Scheduling modes and eligibility

`SchedulingPolicy` is computed at bind time and exposed unchanged through the
server handle. Its fields describe transport, worker counts, migration, and
bounded polling; they are not CPU quotas or real-time guarantees
([`src/server.rs`](../../src/server.rs#L63-L171),
[`src/server.rs`](../../src/server.rs#L1490-L1505)).

- **Unix readiness/Mio:** the default plain engine uses one owner-local reactor.
  `socket_workers` can select shared connection-owning reactors for eligible
  plain configurations. Connection-local commands can remain on a socket worker;
  the first data command migrates the session to the owner reactor while
  preserving session state and reply order. Readiness workers are not storage
  replicas ([`tests/socket_workers.rs`](../../tests/socket_workers.rs#L20-L112)).
- **Explicit Tokio:** `--io-mode tokio` is enabled only on Unix when
  `worker_threads` is unset, append-only mode is off, and ACL, audit-log, and
  audit-syslog paths are absent. Plain Tokio uses one current-thread runtime;
  TLS uses a bounded number of network runtimes plus one separately accounted
  cold-I/O service thread and an external compatibility owner. Runtime zero
  accepts and serves clients; remote runtimes use current-thread `LocalSet`s
  ([`src/server.rs`](../../src/server.rs#L851-L854),
  [`src/server.rs`](../../src/server.rs#L1001-L1040),
  [`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L261-L330)).
- **Fixed lanes:** `worker_threads` selects the bounded pool path. Active polling
  and run quanta are cooperative hints between bounded passes, not affinity or
  hard deadlines ([`src/server.rs`](../../src/server.rs#L40-L57),
  [`src/server/pool.rs`](../../src/server/pool.rs#L515-L680)).
- **TLS:** TLS has a separate accept/client-worker path and shares services with
  plain traffic. It does not silently become plaintext; mixed transports ensure
  the external owner before accepting clients.
- **Fallback:** unsupported or non-Unix configurations retain the managed
  blocking-client implementation. A configured worker count does not imply
  independent storage processes.

## Serving, maintenance, and failure boundaries

Admission is capped by `max_clients`. Frontends register clients and process
bounded frames with read-idle, incomplete-frame, and write-stall controls. The
reactor and pool execute bounded passes; the multi-owner reactor submits bounded
same-owner batches and polls replies without blocking other connections. Tokio
limits client tasks and sends blocking filesystem/compatibility work through a
single cold-service queue ([`src/server/multi.rs`](../../src/server/multi.rs#L230-L344),
[`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L90-L145),
[`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L300-L330)).

Serving periodically syncs the journal, purges expired data, evicts over-budget
data, and performs due rewrites. The serving loop stops on the shared stop flag
or the store’s protocol shutdown request. `run_until` and `ServerHandle::shutdown`
flush an enabled journal after serving returns; serving, owner, or flush errors
are returned to the caller rather than converted to failover
([`src/server.rs`](../../src/server.rs#L1210-L1250),
[`src/server.rs`](../../src/server.rs#L1465-L1535)).

## Bounded shutdown

```mermaid
stateDiagram-v2
    [*] --> Serving
    Serving --> Draining: signal or SHUTDOWN
    Draining --> Joining: one second drain expires
    Joining --> Flushing: workers and owners joined
    Flushing --> Complete: journal flush succeeds
    Flushing --> Failed: serving or flush error
    Draining --> Forced: second signal or supervisor deadline
    Complete --> [*]
    Failed --> [*]
    Forced --> [*]
```

*Transport draining, worker/owner joining, journal flushing, and the binary deadline are distinct bounds.*

When stopping, frontends stop admission and shut down reads for admitted
connections. They allow up to `CLIENT_DRAIN_TIMEOUT` (one second) for replies,
force-close remaining sockets, and join client workers. Readiness reactors join
worker reactors; `MultiOwner` joins owner threads; Tokio joins client tasks and
its cold-I/O service. Forced closure does not claim that an unacknowledged reply
was persisted ([`src/server.rs`](../../src/server.rs#L1370-L1410),
[`src/server/multi.rs`](../../src/server/multi.rs#L700-L760),
[`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L390-L430)).

The binary supervisor uses a current-thread Tokio runtime. The first Unix
`SIGINT` or `SIGTERM` sets the shared stop flag and waits under
`shutdown_deadline`, whose default is 25 seconds and whose validated maximum is
600 seconds. A second signal or an expired deadline forces non-zero termination.
Successful signal shutdown is reported only after workers join and the enabled
journal flushes ([`src/main.rs`](../../src/main.rs#L701-L869),
[`src/server.rs`](../../src/server.rs#L520-L536)). Focused tests verify reply
draining and AOF flush for Mio and Tokio, deadline forcing across Mio, Tokio,
and TLS, and socket-worker migration preserving session state
([`tests/server_signal_shutdown.rs`](../../tests/server_signal_shutdown.rs#L190-L310),
[`tests/shutdown_deadline.rs`](../../tests/shutdown_deadline.rs#L220-L307),
[`tests/socket_workers.rs`](../../tests/socket_workers.rs#L145-L232)).

## Related pages

- [Ownership and sharding](ownership-and-sharding.md) — in-process owner routing.
- [Request lifecycle](request-lifecycle.md) — protocol and command execution.
- [Configuration and startup](../operations/configuration-and-startup.md) — flags and probes.
- [Observability and health](../operations/observability-and-health.md) — health and metrics.
- [Persistence and recovery](../storage/persistence-and-recovery.md) — journal replay and durability.
