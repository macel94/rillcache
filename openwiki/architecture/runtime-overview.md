---
type: architecture
title: Runtime overview
description: Explains Rillcache process startup, listener binding, scheduling-policy selection, ownership modes, service lifecycle and bounded shutdown. Covers the Unix Mio and explicit Tokio paths, fixed workers, socket workers and multi-owner execution.
tags: [architecture, runtime, startup, shutdown, transport, scheduling]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-01T18:38:11.769Z
sources:
  - id: openwiki-source-ae8a355d88f50b3f18239449
    resource: repo://src/config_file.rs
  - id: openwiki-source-350cb0ce838ab0c30fe785a9
    resource: repo://src/engine/journal.rs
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
  - id: openwiki-source-8b1cf066d6cb019122f073f8
    resource: repo://tests/network_modes.rs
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
generated: { by: "openwiki/0.9.0", at: "2026-12-01T18:38:11.769Z" }
---

# Runtime overview

Rillcache is a single-process Redis-compatible server. The library exposes
`Server`; the `rillcache` binary adds argument/configuration parsing, readiness
reporting, health checks and process-level signal supervision. Extra storage
owners or socket workers change the in-process topology only: they do not
provide replication, clustering or failover.

## Startup and configuration

```mermaid
flowchart TD
    Args["CLI arguments"] --> ConfigFile["Optional bounded config file"]
    ConfigFile --> Merge["Later CLI options override"]
    Merge --> Validate["Config::validate"]
    Validate --> Materialise["Load auth, TLS, audit and journal material"]
    Materialise --> Replay["Create and replay append-only store"]
    Replay --> Bind["Bind plaintext, metrics and optional TLS listeners"]
    Bind --> Supervisor["Install signal supervisor"]
    Supervisor --> Ready["Announce readiness"]
```

This is the normal binary path. Readiness addresses are printed only after the
signal supervisor has installed successfully.

The startup file is deliberately not a complete `redis.conf`. It accepts one
directive and one value per line, comments and quoted values, aliases such as
`maxmemory`, and a first `config-version` directive. Files must be valid UTF-8,
contain supported directives, and stay within 1 MiB each and 4 MiB in aggregate.
Unsupported, malformed or multi-value input fails closed. File arguments are
inserted at their position in the argument stream, so later command-line
options override them. `--check-config` parses and validates options without
binding sockets or checking whether server resources can be opened;
`--healthcheck` is a separate one-second PING/status probe.

`Config::default` binds plaintext to `127.0.0.1:6379`, permits 128 clients and
starts with a 64 MiB key/value payload budget. Its default idle, frame assembly,
write-stall, shutdown and TLS-handshake deadlines are 30, 60, 30, 25 and 5
seconds respectively. Validation bounds fixed workers to 1..=64, socket
workers to 1..=16 and storage owners to 1..=64; rejects simultaneous
`requirepass` and `aclfile`; requires AOF HMAC, migration and rollback-anchor
options to be consistent with append-only mode; and validates TLS, SNI,
client-certificate and audit prerequisites. Shutdown, frame-assembly and
write-stall deadlines cannot exceed 600 seconds. A configured resident-memory
bound is converted into a payload budget; allocator, thread, map and network
overhead remains outside that payload budget.

`Server::bind` validates before opening listeners. It loads authentication,
TLS certificate-user mappings, audit HMAC material and AOF HMAC/anchor material;
constructs either an in-memory store or an append-only journal-backed store,
which replays its journal before serving; attaches audit, metrics and other
services; and binds non-blocking plaintext, metrics and optional TLS listeners.
TLS setup includes certificate/SNI and optional client-certificate mappings.
Errors in validation, material loading, journal construction/replay, service
attachment or listener binding are returned, so startup does not continue with
a partial listener set. The resulting `SchedulingPolicy` is immutable for the
server lifetime.

## Scheduling policy and topology

```mermaid
flowchart LR
    Process["rillcache process"] --> Supervisor["signal supervisor"]
    Process --> Server["Server"]
    Server --> Plain["plain listener"]
    Server --> Metrics["optional metrics listener"]
    Server --> TLS["optional TLS listener"]
    Plain --> Mio["Unix Mio readiness reactor"]
    Plain --> Tokio["explicit Tokio transport"]
    Plain --> Fixed["fixed worker lanes"]
    TLS --> TLSWorkers["TLS accept and client workers"]
    Mio --> Session["connection Session"]
    Tokio --> Session
    Fixed --> Session
    TLSWorkers --> Session
    Session --> Owner["local or owner-local execution"]
    Owner --> Journal["optional journal"]
```

`SchedulingPolicy` is computed and captured at bind time. On Unix, a plain
server without `worker_threads` uses the Mio readiness path by default.
`IoMode::Tokio` is an explicit opt-in. Tokio is selected for a Unix, plain
configuration with no fixed workers, append-only journal, ACL file, audit file
or syslog sink; a mixed TLS configuration uses a bounded Tokio network-worker
count and a compatibility owner. A TLS listener otherwise has its own accept
and client-worker path and does not silently merge with plaintext transport.

`worker_threads` selects bounded fixed I/O/execution lanes and disables the
Unix readiness policy. Non-Unix and unsupported or cold configurations retain
the managed blocking-client fallback. These are scheduling choices, not kernel
ordering guarantees: fixed workers use bounded polling/run quanta, while
readiness uses bounded accept and service passes.

Socket-worker and storage-owner scaling are independent. `socket_workers`
selects 1..=16 plain readiness reactors. The owner reactor retains the local
data executor; an additional worker reactor performs connection-local work
and migrates a data connection on first data use, carrying its `Session` and
reply order to the owner. Journal, expiry, eviction and rewrite maintenance
stays on the owner reactor. `storage_owners` above one takes precedence in the
plain serving path: a Unix `MultiOwner` is seeded from the initial store,
submits same-owner batches and restores replies to their original request
positions. Router failure produces an internal store error and stops the
serving path. Owners are threads in one process, not replicas.

## Connection, service and journal lifecycle

A `Session` owns per-connection protocol state, including authentication,
transactions, watches, subscriptions, blocking/paused state and reply
behaviour. It moves with a migrated connection and is not shared between
clients. Store services own shared authentication, limits, observations, client
tracking, pub/sub, journal and shutdown state; mutable data execution remains
local to the selected owner.

```mermaid
sequenceDiagram
    participant Listener
    participant Reactor
    participant Session
    participant Owner
    participant Journal
    Listener->>Reactor: Admit bounded connection
    Reactor->>Session: Parse bounded request turn
    Session->>Owner: Execute local or deferred batch
    Owner-->>Session: Return ordered results
    Session->>Journal: Append mutation when enabled
    Journal-->>Session: Acknowledge or report failure
    Session-->>Reactor: Queue bounded replies
    Reactor-->>Listener: Flush until writable or drained
```

Admission is bounded by `max_clients`. Readiness accepts at most 64 sockets per
accept pass and services at most 256 queued turns per pass; it retains runnable
edge-triggered connections until `WouldBlock`. Fixed workers use bounded
polling/run quanta. Incomplete request frames have their own assembly deadline,
while pending reply bytes can arm an independent write-stall deadline. The
owner reactor periodically syncs the journal, purges up to 128 expired entries,
evicts over-budget data and attempts due cooperative rewrite, while also
expiring idle, incomplete-frame and write-stalled clients. Tokio uses a single
bounded cold executor for maintenance and cold operations. A Tokio task panic
activates fail-stop by setting the stop flag and closing connection controls,
rather than allowing other tasks to continue against partially executed owner
state.

## Library lifecycle and shutdown boundaries

`Server::run` serves until protocol shutdown or an unrecoverable error.
`Server::run_until` additionally watches a caller-owned stop flag. Both paths
flush an enabled journal after serving returns. `Server::spawn` runs the server
on a managed thread and returns `ServerHandle`; its `shutdown` sets the stop
flag, joins that thread and then flushes the journal. These library methods do
not install the binary's signal supervisor or its outer deadline.

When shutdown starts, frontends stop admission and half-close reads for admitted
connections. They allow a one-second transport drain for replies, then
force-close remaining sockets and join workers. Protocol `SHUTDOWN` exercises
this in-process path after validating its modifiers; it does not install the
binary supervisor. An accepted shutdown therefore stops the serving loop, and
journal flush happens at the library boundary described above.

```mermaid
stateDiagram-v2
    [*] --> Serving
    Serving --> Draining: signal, handle or SHUTDOWN
    Draining --> Joining: one-second reply drain
    Joining --> Flush: workers and listeners joined
    Flush --> Complete: journal flush returns
    Flush --> Failed: serving or flush error
    Joining --> Forced: drain deadline expires
    Complete --> [*]
    Failed --> [*]
    Forced --> [*]
```

The binary creates its signal supervisor before printing readiness addresses.
The first `SIGINT` or `SIGTERM` sets the shared stop flag and waits for server
completion under `shutdown_deadline` (25 seconds by default, capped at 600).
A second signal or deadline expiry logs forced termination and exits non-zero;
this is an outer process boundary, distinct from the one-second socket drain.
On successful completion the binary reports that workers joined and the enabled
journal was flushed.

For listener and handoff detail see [network frontends](network-frontends.md);
for owner routing see [ownership and sharding](ownership-and-sharding.md).
Operational flags and probes are described in [configuration and startup](../operations/configuration-and-startup.md),
and request execution in [request lifecycle](request-lifecycle.md).
