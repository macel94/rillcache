---
type: architecture
title: Runtime overview
description: Explains how the single-process server starts, selects an I/O and ownership topology, schedules bounded work, performs maintenance, and joins a signal- or deadline-driven shutdown. Clarifies that workers, owners, bridges, and mailboxes are in-process mechanisms rather than replicas.
tags: [architecture, runtime, startup, scheduling, ownership, shutdown]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T21:01:29.744Z
sources:
  - id: openwiki-source-ae8a355d88f50b3f18239449
    resource: repo://src/config_file.rs
  - id: openwiki-source-39b0609b5d3153459fb6d632
    resource: repo://src/engine/bridge.rs
  - id: openwiki-source-350cb0ce838ab0c30fe785a9
    resource: repo://src/engine/journal.rs
  - id: openwiki-source-1873045dd0db32850e322c32
    resource: repo://src/engine/owner_actor.rs
  - id: openwiki-source-74d568dc47e4ce6770c164e9
    resource: repo://src/engine/router.rs
  - id: openwiki-source-a49be758573b96f47b54fa8f
    resource: repo://src/healthcheck.rs
  - id: openwiki-source-ed8bf05e307c6278442542c2
    resource: repo://src/lib.rs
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
generated: { by: "openwiki/0.9.0", at: "2026-12-02T21:01:29.744Z" }
---

# Runtime overview

Rillcache is one server process. `Server::bind` validates configuration, restores
persistent state when enabled, binds listeners, and captures an immutable
`SchedulingPolicy`; `run_until` then selects the serving topology from that
policy. Socket workers, data owners, bridges, and mailboxes are in-process
execution mechanisms—not replicas, failover peers, or separate storage
processes. A data directory consequently still has a single-process writer
expectation.

## Startup and readiness

```mermaid
sequenceDiagram
    participant CLI as rillcache binary
    participant Srv as Server bind
    participant Store as store and journal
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

_The sequence shows the binary's startup ordering from option validation through a bound, signal-supervised server._

This sequence shows binary startup; library callers can use `Server::bind` and
`run`/`run_until` without the binary's signal-supervisor thread.

The binary parses and validates the final command-line/configuration combination,
binds the server, starts a named signal-supervisor thread, waits for that
supervisor to install its signal stream, and only then prints listener
addresses. `--check-config` ends after parsing and validation: it neither
replays a journal nor binds sockets. Validation covers worker, owner, frame,
timeout, authentication, journal-integrity, and TLS settings
([`src/main.rs`](../../src/main.rs#L754-L885),
[`src/server.rs`](../../src/server.rs#L496-L645)).

`Server::bind` loads authentication and audit material, constructs shared
services, opens the append-only journal when configured, and replays it before
returning. Corrupt, unauthenticated, or rolled-back recovery data therefore
fails startup. Replayed data is kept for the executor that later serves
requests; it is not copied into a second process
([`src/server.rs`](../../src/server.rs#L867-L965),
[`src/engine/bridge.rs`](../../src/engine/bridge.rs#L241-L303)). Plain, metrics,
and optional TLS listeners are nonblocking sockets, and any bind failure aborts
startup.

A startup address proves binding and signal-supervisor setup, not protocol
health. `--healthcheck` is a separate PING/status probe
([`src/healthcheck.rs`](../../src/healthcheck.rs#L200-L232)); it is not implied by
an address in the log.

## Process topology and ownership

```mermaid
flowchart LR
    Process["one server process"] --> Plain["plain listener"]
    Process --> TLS["TLS listener"]
    Process --> Metrics["metrics listener"]
    Plain --> Ready["Mio readiness reactor"]
    Plain --> Pool["fixed worker pool"]
    Plain --> Tokio["Tokio current-thread runtimes"]
    TLS --> TLSAccept["TLS accept and client workers"]
    Ready --> Session["connection-local Session"]
    Pool --> Session
    Tokio --> Session
    TLSAccept --> Session
    Session --> Local["local owner executor"]
    Session --> Bridge["bridge and mailbox"]
    Session --> Router["MultiOwner router"]
    Router --> Owners["owner threads"]
    Local --> Services["shared ServerServices"]
    Bridge --> Services
    Owners --> Services
    Services --> Journal["optional append-only journal"]
```

_The diagram maps the in-process listener, connection, ownership, and shared-service boundaries._

The topology is entirely inside the process: frontends own connections, an
owner executor confines mutable data execution, and `ServerServices` carries
process-wide coordination. A connection-local `Session` retains protocol state
such as authentication, transactions, watches, subscriptions, and blocking
operations. It parses bounded frames and preserves reply order. Shared services
carry authentication, client registration, notifications, metrics, and journal
coordination; mutable data remains with its executor.

On the default Unix plain path, the accepting readiness reactor can install a
local owner. ACL and audit paths cannot use that local owner and use the bridge;
TLS and multi-runtime Tokio paths explicitly create an external compatibility
owner. The bridge is a thread-safe execution boundary, not a second data copy or
a failover mechanism. `Data` is not moved between threads
([`src/engine/bridge.rs`](../../src/engine/bridge.rs#L302-L340),
[`src/server.rs`](../../src/server.rs#L1138-L1158),
[`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L270-L330)).

When `storage_owners > 1` on Unix, the multi-owner path is selected before the
Tokio and readiness branches. `MultiOwner` starts the requested owner threads,
seeds them with replayed entries, and routes commands through bounded mailboxes.
A connection may batch commands by owner, but reply slots are emitted in the
original request order. An owner failure marks the service failed and causes
serving to stop; owners are not replicas or automatic failover
([`src/server.rs`](../../src/server.rs#L1232-L1259),
[`src/server/multi.rs`](../../src/server/multi.rs#L1-L110),
[`src/engine/router.rs`](../../src/engine/router.rs#L196-L344)).

Each owner turn borrows its `ShardExecutor` on that owner thread. Reservation
and fence states can stop data turns while control work completes. This
confinement—not replication—is what permits multiple owners
([`src/engine/owner_actor.rs`](../../src/engine/owner_actor.rs#L71-L145)).

## Scheduling modes and eligibility

`SchedulingPolicy` is computed at bind time and is exposed unchanged through the
server handle. Its capacity-derived values are scheduling hints, not CPU quotas,
core or affinity guarantees, or real-time deadlines. In particular, the Tokio
and readiness choices describe the selected implementation path; they do not
constitute a production-readiness claim or a promise of latency isolation
([`src/server.rs`](../../src/server.rs#L41-L110),
[`src/server.rs`](../../src/server.rs#L1490-L1505)).

- **Default Unix readiness/Mio.** With no fixed worker count, Unix plain traffic
  uses the Mio readiness path. `socket_workers` can create shared connection-
  owning reactors for eligible plain configurations. A connection starts on a
  socket worker; when the first data command requires another owner, the client
  state migrates without losing session state or reply order. These workers are
  not storage replicas ([`src/server.rs`](../../src/server.rs#L1001-L1040),
  [`src/server/reactor.rs`](../../src/server/reactor.rs#L1-L12),
  [`src/server/reactor.rs`](../../src/server/reactor.rs#L653-L790),
  [`tests/socket_workers.rs`](../../tests/socket_workers.rs#L20-L112)).
- **Explicit opt-in Tokio (not the default and not a production-readiness
  guarantee).** `--io-mode tokio` is selected on Unix only when
  `worker_threads` is unset, append-only mode is off, and ACL, audit-log, and
  audit-syslog paths are absent. Plain Tokio uses one current-thread network
  runtime. TLS uses a bounded number of current-thread network runtimes plus one
  separately accounted cold-I/O service thread and an external compatibility
  owner. Runtime zero accepts and serves clients; remote runtimes use
  `LocalSet`s. The source describes Tokio as an explicit opt-in with a
  documented P1 trade-off ([`src/server.rs`](../../src/server.rs#L41-L56),
  [`src/server.rs`](../../src/server.rs#L853-L886),
  [`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L261-L330)).
- **Fixed workers.** Setting `worker_threads` selects the bounded pool path.
  Bounded passes use a command quantum and cooperative run budget. These values
  yield between passes; they do not promise affinity, CPU allocation, or hard
  latency bounds ([`src/server/pool.rs`](../../src/server/pool.rs#L1-L46),
  [`src/server/pool.rs`](../../src/server/pool.rs#L260-L285)).
- **TLS and fallback.** TLS has a separate accept/client-worker path and shares
  services with plain traffic; it does not silently become plaintext. Unsupported
  or ineligible configurations retain the managed blocking-client
  implementation. A worker count never implies independent storage processes.

Tokio's cold executor has a bounded queue and one permit for filesystem,
paused, blocked, and maintenance work. Ordinary commands do not take that hop.
The service owns session/output state while the job runs, and the cold queue is
closed only after client tasks and network lanes have joined
([`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L142-L238),
[`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L390-L430)).

## Serving, maintenance, and failure boundaries

Admission is capped by `max_clients`; Tokio applies the live limit before
starting a client task. Frontends register clients and enforce read-idle,
incomplete-frame, and write-stall controls. Reactors, pools, and the multi-owner
frontend execute bounded passes; multi-owner batches are submitted and replies
polled without blocking other connections
([`src/server/multi.rs`](../../src/server/multi.rs#L230-L344),
[`src/server/reactor.rs`](../../src/server/reactor.rs#L200-L280),
[`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L116-L181)).

**Runtime invariants:** admission never intentionally exceeds the configured
`max_clients`; fixed-worker, readiness, and multi-owner loops yield after bounded
quanta; Tokio compatibility work has one bounded queue and one cold-operation
permit. These are admission and scheduling bounds, not CPU reservations or hard
latency guarantees. A signal-driven drain is bounded separately: clients get at
most `CLIENT_DRAIN_TIMEOUT` (one second), while the binary gives the joined
server the configured `shutdown_deadline` (default 25 seconds, maximum 600
seconds) before forced non-zero termination
([`src/server.rs`](../../src/server.rs#L41-L58),
[`src/server.rs`](../../src/server.rs#L1271-L1332),
[`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L142-L238),
[`src/main.rs`](../../src/main.rs#L784-L843)).

The serving loop periodically syncs the journal, purges expired data, evicts
over-budget data, and performs due rewrites. In shared readiness mode only the
owner/first reactor performs that process-wide maintenance, avoiding duplicate
work. Eligible plain Tokio with a local owner purges expired data on that owner;
Tokio compatibility paths submit purge/eviction maintenance to the single-permit
cold service. Journal sync and rewrite configurations use the managed fallback
rather than this eligible Tokio path, so cold work cannot create an unbounded
blocking queue or run concurrently with another cold job ([`src/server.rs`](../../src/server.rs#L1271-L1332),
[`src/server/reactor.rs`](../../src/server.rs#L95-L110),
[`src/server/reactor.rs`](../../src/server/reactor.rs#L521-L555),
[`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L142-L238),
[`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L480-L503)). Serving stops
on the shared stop flag or the store's protocol shutdown request.

A failure in a bridge submission or owner marks `owner_failed`, requests shared
shutdown, and returns an owner-failed result to the caller. The outer serving
path checks owner status after transport workers join, so a failed owner stops
the process's serving run instead of being replaced by a replica. Startup
failures follow the same joined path: already-started Tokio lanes and the cold
service are joined even when accept-loop setup fails
([`src/engine/bridge.rs`](../../src/engine/bridge.rs#L321-L370),
[`src/server.rs`](../../src/server.rs#L1158-L1167),
[`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L418-L485)).

`run_until` and `ServerHandle::shutdown` join serving workers and flush an
enabled journal after serving returns. Serving, owner, or flush errors are
returned rather than converted to failover
([`src/server.rs`](../../src/server.rs#L1078-L1093),
[`src/server.rs`](../../src/server.rs#L1511-L1540)). The crate forbids unsafe code,
and these bounded mechanisms use safe ownership and synchronization
([`src/lib.rs`](../../src/lib.rs#L1-L5)).

## Joined shutdown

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

_The state machine separates transport draining, worker and owner joining, journal flushing, and forced termination._

This separates transport draining, worker/owner joining, journal flushing, and
the binary's outer deadline.

When stopping, frontends stop admission and shut down reads for admitted
connections. They allow up to `CLIENT_DRAIN_TIMEOUT` (one second) for replies,
force-close remaining sockets, and join client workers. Readiness reactors join
worker reactors; `MultiOwner` joins owner threads; Tokio joins client tasks,
network lanes, and its cold-I/O service. Forced closure does not claim that an
unacknowledged reply was persisted
([`src/server.rs`](../../src/server.rs#L1402-L1442),
[`src/server/multi.rs`](../../src/server/multi.rs#L700-L760),
[`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L390-L430)).

The binary supervisor uses a current-thread Tokio runtime. The first Unix
`SIGINT` or `SIGTERM` sets the shared stop flag and waits under
`shutdown_deadline` (default 25 seconds, validated maximum 600 seconds). A
second signal or an expired deadline forces non-zero termination. Successful
signal shutdown is reported only after workers join and the enabled journal
flushes ([`src/main.rs`](../../src/main.rs#L754-L865)).

Focused tests exercise readiness socket-worker migration while preserving
session state and ordered replies, all fixed-worker modes, protocol shutdown,
journal flush, and deadline behavior
([`tests/socket_workers.rs`](../../tests/socket_workers.rs#L78-L232),
[`tests/server.rs`](../../tests/server.rs#L1-L180),
[`tests/shutdown.rs`](../../tests/shutdown.rs#L120-L223),
[`tests/server_signal_shutdown.rs`](../../tests/server_signal_shutdown.rs#L190-L310),
[`tests/shutdown_deadline.rs`](../../tests/shutdown_deadline.rs#L220-L307)).

## Related pages

- [Network frontends](network-frontends.md) — listener-specific behavior.
- [Ownership and sharding](ownership-and-sharding.md) — in-process owner routing.
- [Request lifecycle](request-lifecycle.md) — protocol and command execution.
- [Configuration and startup](../operations/configuration-and-startup.md) — flags and probes.
- [Observability and health](../operations/observability-and-health.md) — health and metrics.
