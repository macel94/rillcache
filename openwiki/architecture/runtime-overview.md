---
type: architecture
title: Runtime overview
description: Explains Rillcache process startup, listener binding, scheduling-policy selection, ownership modes, service lifecycle and bounded shutdown. Covers the default Unix Mio path and the explicit Tokio path.
tags: [architecture, runtime, startup, shutdown, transport, scheduling]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-01T16:55:32.373Z
sources:
  - id: openwiki-source-ae8a355d88f50b3f18239449
    resource: repo://src/config_file.rs
  - id: openwiki-source-ccfe8cc4504f25c304787a46
    resource: repo://src/engine.rs
  - id: openwiki-source-39b0609b5d3153459fb6d632
    resource: repo://src/engine/bridge.rs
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
generated: { by: "openwiki/0.9.0", at: "2026-12-01T16:55:32.373Z" }
---

# Runtime overview

Rillcache is a single-process Redis-compatible server. The library exposes
`Server`; the `rillcache` binary adds argument/configuration parsing, readiness
reporting and process-level signal supervision. Extra storage owners, socket
workers or listeners change the in-process topology only: they do not provide
replication, clustering or failover.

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

This flow shows the normal binary path; readiness is reported only after the
listeners and signal supervisor have been established.

The startup file is deliberately not a complete `redis.conf`. It accepts one
directive and one value per line, comments and quoted values, aliases such as
`maxmemory`, and a first `config-version` directive. Files must be valid UTF-8,
contain supported directives, and stay within 1 MiB each and 4 MiB in aggregate.
Unsupported, malformed or multi-value input fails closed. File arguments are
inserted at their position in the argument stream, so later command-line
options override them. `--check-config` validates options without binding
sockets or testing resource availability; `--healthcheck` is a separate probe
mode.

`Config::default` binds plaintext to `127.0.0.1:6379`, permits 128 clients and
starts with a 64 MiB key/value payload budget. Its default idle, frame assembly,
write-stall, shutdown and TLS-handshake deadlines are 30, 60, 30, 25 and 5
seconds respectively. Validation requires positive core limits, bounds
`--threads` to 1..=64, `--socket-workers` to 1..=16 and `--storage-owners` to
1..=64, rejects simultaneous `requirepass` and `aclfile`, and requires AOF HMAC
options to be used with append-only mode. Shutdown, frame-assembly and
write-stall deadlines cannot exceed 600 seconds. A configured resident-memory
bound is converted into a payload budget; allocator, thread, map and network
overhead remains outside that payload budget.

`Server::bind` validates before opening listeners. It loads authentication,
TLS certificate-user mappings, audit HMAC material and AOF HMAC/anchor material;
constructs either an in-memory store or an append-only journal-backed store;
replays the journal before serving; attaches audit, metrics and other services;
and binds a non-blocking plaintext listener plus an optional separately
configured TLS listener. TLS setup includes certificate/SNI and optional client
certificate mappings. Errors in validation, material loading, replay, service
attachment or any listener bind are returned, so startup does not continue with
a partial listener set.

## Scheduling policy and topology

```mermaid
flowchart LR
    Process["rillcache process"] --> Supervisor["signal supervisor"]
    Process --> Server["Server"]
    Server --> Plain["plain listener"]
    Server --> Metrics["optional metrics listener"]
    Server --> TLS["optional TLS listener"]
    Plain --> Mio["Mio readiness reactor"]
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
server with no fixed worker count selects the Mio readiness path by default.
`--io-mode tokio` is an explicit opt-in, not the fallback. Tokio is enabled
only when the platform is Unix, `worker_threads` is unset, append-only mode is
off, ACL-file loading is off, and audit file/syslog sinks are off. A plain Tokio
server uses one Tokio worker; when TLS is mixed in, the policy uses a bounded
Tokio worker count and an external compatibility owner. A TLS listener always
has its own accept/client-worker path and does not silently merge with the
plaintext transport.

`--threads` selects bounded fixed I/O/execution lanes and disables the readiness
policy. The managed non-readiness path is also the compatibility fallback for
unsupported or cold configurations. These policies bound active polling or
work per pass; they are scheduling choices, not kernel ordering guarantees.

Socket-worker and storage-owner scaling are independent. `--socket-workers`
selects 1..=16 plain readiness reactors. A worker reactor can do
connection-local work, then migrate a data connection to the owner reactor
while retaining the `Session` and reply order. Maintenance remains on the owner
reactor. `--storage-owners` selects 1..=64 owners; values above one start a
bounded Unix `MultiOwner`, seed it from the initial store, submit same-owner
batches and restore replies to request order. Router failure becomes an internal
store failure and stops the serving path. Owners are threads in one process, not
replicas.

## Connection, service and journal lifecycle

A `Session` owns per-connection protocol state, including authentication,
transactions, watches, subscriptions, blocking/paused state and reply
behaviour. It moves with a migrated connection and is not shared between
clients. The store owns shared services such as authentication, limits,
observations, client tracking, pub/sub, journal and shutdown state; mutable data
execution remains owner-local.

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

Admission is bounded by `max_clients`. Readiness accepts in bounded quanta and
retains edge-triggered runnable connections until `WouldBlock`; fixed workers
use bounded polling/run quanta. Incomplete request frames have their own
assembly deadline, while pending reply bytes can arm an independent write-stall
deadline. The readiness reactor also performs periodic journal sync, expiry
purging and rewrite work; these maintenance operations stay on the owner path.
Tokio uses a bounded cold executor for maintenance and cold operations. A Tokio
task panic activates fail-stop by setting the stop flag and closing connection
controls rather than continuing against possibly partial owner state.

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
