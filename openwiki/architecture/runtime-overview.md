---
type: architecture
title: Runtime overview
description: Explains how Rillcache validates configuration, constructs listeners and owner-confined storage, selects transport and worker modes, supervises requests, and shuts down with persistence and drain guarantees.
tags: [architecture, runtime, threading, startup, shutdown, transport]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T16:32:45.362Z
sources:
  - id: openwiki-source-651d1fb6c9e49916a916ab51
    resource: repo://Cargo.toml
  - id: openwiki-source-39b0609b5d3153459fb6d632
    resource: repo://src/engine/bridge.rs
  - id: openwiki-source-350cb0ce838ab0c30fe785a9
    resource: repo://src/engine/journal.rs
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
generated: { by: "openwiki/0.9.0", at: "2026-11-29T16:32:45.362Z" }
---

# Runtime overview

Rillcache is a single-process Redis-compatible server. The library exposes the
engine, protocol, session and server modules, together with `Config`, `Server`,
`ServerHandle` and `TlsSniCertificate`; the crate forbids `unsafe` code. The
`rillcache` binary adds bounded option parsing, readiness reporting and signal
supervision. It does not turn storage-owner or socket-worker settings into a
cluster.

## Process lifecycle

```mermaid
flowchart TD
    A["CLI or library Config"] --> B["Validate options and resolve memory budget"]
    B --> C["Server::bind"]
    C --> D["Load auth, TLS and journal state"]
    D --> E["Bind plaintext and optional TLS listeners"]
    E --> F["Start signal supervisor in binary path"]
    F --> G["Report readiness"]
    G --> H["Accept and serve connections"]
    S["SIGINT or SIGTERM or stop handle"] --> I["Set shared stop flag"]
    I --> J["Stop admission and drain admitted work"]
    J --> K["Join frontend and owner workers"]
    K --> L["Flush enabled journal"]
    L --> M["Exit or return result"]
```

This diagram is the normal binary and library lifecycle; `Server::spawn` uses the
same server loop behind a managed thread.

`--check-config` validates startup options and exits without binding. `--healthcheck`
is a separate read-only probe. In the normal run path, the binary installs its
signal supervisor before printing the plaintext address (and the TLS address, if
configured), so the log is a readiness announcement rather than only a successful
socket bind.

## Construction and ownership

`Server::bind` performs the complete validation pass. It resolves a declared memory
bound into the payload budget, loads authentication and TLS certificate-user
mappings, loads audit and journal HMAC material, constructs either an in-memory or
append-only store, attaches runtime limits and services, and binds the listeners.
Append-only construction opens and replays the journal before serving. A bind or
initialisation failure is a startup error; there is no degraded listener mode.

The library's `Server::run` and `Server::run_until` serve until protocol shutdown,
an unrecoverable error, or a caller-controlled stop flag. `run_until` flushes an
enabled journal after the serving loop returns. `Server::spawn` returns a
`ServerHandle`; shutting down the handle sets the same stop flag, joins the managed
server thread and flushes persistence. `SHUTDOWN` is an additional protocol-level
stop request, not a replacement for the process supervisor's deadline.

## Transport and worker modes

The bind-time `SchedulingPolicy` records the immutable transport decision:

| Configuration | Runtime path | Ownership consequence |
| --- | --- | --- |
| Unix, default (`worker_threads = None`) | Mio readiness reactor | One owner-local reactor by default; `socket_workers` can opt into shared-store reactors |
| Unix, `--io-mode tokio`, no fixed workers or cold compatibility features | Current-thread Tokio transport | Plain sockets use the local shard executor |
| `worker_threads = Some(1..=64)` | Fixed standard-library worker lanes | Bounded blocking clients with bounded active polling and run quanta |
| Non-Unix or compatibility fallback | Managed blocking clients | The portable fallback retains bounded admission and joined workers |

Tokio is opt-in, not the default. ACL-file authentication, audit sinks, append-only
operation and mixed TLS require compatibility or cold-service handling rather than
the plain local Tokio path. A TLS listener is separate from plaintext and is served
by a joined TLS accept/worker path; mixed TLS ensures the external owner remains
alive until both frontends finish.

```mermaid
sequenceDiagram
    participant Acceptor
    participant Reactor
    participant Owner
    participant Session
    participant Journal
    Acceptor->>Reactor: Admit bounded connection
    Reactor->>Session: Parse complete request turn
    Session->>Owner: Execute owner-local or deferred command batch
    Owner-->>Session: Ordered command replies and side effects
    Session->>Journal: Append transaction when enabled
    Journal-->>Session: Acknowledge or report persistence error
    Session-->>Reactor: Queue RESP reply
    Reactor-->>Acceptor: Flush reply and retain readiness until drained
```

The sequence describes the ownership boundary, not an extra network hop for the
default local path. A command turn keeps session state (transactions, blocking and
pub/sub) with the connection while data execution remains with its selected owner.

## Storage owners and socket workers

The default Unix reactor owns its connection and its local `Data`. With
`socket_workers = 2..=16`, additional reactors own connections and migrate a data
connection to the owner reactor on first data use; session state and pipelined reply
order survive that migration. The maintenance loop belongs to the owner reactor,
not every socket worker. `tests/socket_workers.rs` covers default colocation,
worker fan-out, migration, transactions, pub/sub and blocking clients.

`storage_owners = 2..=64` is a separate Unix opt-in. The server starts a bounded
`MultiOwner` router, seeds it from the initial store, and submits same-owner batches.
A connection has at most one active run and replies are emitted in original request
order even when commands are distributed across owners. Router failure is surfaced
as an internal store failure and poisons the serving path rather than allowing
partially trusted state to continue. This is still one process, not replication or
failover.

## Request execution and maintenance

Admission is bounded by `max_clients`; Tokio also limits task start and applies live
limit changes to new connections. Each frontend parses bounded RESP frames and
processes a finite quantum. It tracks idle activity, incomplete-frame assembly and
pending-reply write stalls. A slow reader is therefore shed independently of an
otherwise long idle timeout. Edge-triggered reactors retain runnable connections
until `WouldBlock`, so progress is not lost when a bounded pass ends mid-work.

Every serving path performs bounded maintenance. The reactor periodically syncs the
journal, purges a limited number of expired entries and attempts due cooperative
rewrite work. Maintenance and request execution are not a promise of an unlimited
background worker: they run in the owner/frontend loops and are stopped with them.

## Shutdown boundaries

A signal in the binary sets the shared stop flag. Frontends stop accepting new
connections, half-close reads for admitted workers, continue draining replies, and
join them; remaining sockets are force-closed after the transport drain timeout.
The enabled journal is flushed after the serving loop. The signal supervisor then
waits for completion up to `shutdown_deadline`; expiry logs `forced termination:
shutdown deadline exceeded` and exits non-zero. Repeated signals while waiting are
also treated as forced shutdown. `tests/server_signal_shutdown.rs` and
`tests/shutdown_deadline.rs` exercise graceful and deadline paths, while
`tests/shutdown.rs` covers protocol `SHUTDOWN`, all worker modes and journal flush.

The process deadline belongs to `src/main.rs`. `ServerHandle::shutdown` and
protocol `SHUTDOWN` join in-process workers but do not install that process-level
supervisor. An unrecoverable frontend, owner or worker panic is returned as a
server error (and Tokio task panic activates fail-stop) rather than silently
continuing with an unknown owner state.

## Boundaries and related architecture

There is no replication, failover, Sentinel, cluster bus, module system, Lua, RDB
format or multiple logical databases. See [network frontends](network-frontends.md)
for listener and handoff detail, [ownership and sharding](ownership-and-sharding.md)
for owner routing, and [request lifecycle](request-lifecycle.md) for session and
command sequencing. Operational flags and probes are described in
[configuration and startup](../operations/configuration-and-startup.md).
