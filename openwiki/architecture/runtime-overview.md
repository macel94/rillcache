---
type: architecture
title: Runtime overview
description: Describes Rillcache’s single-process topology, bind-time startup and journal recovery, readiness signalling, transport selection, and bounded worker shutdown. Clarifies which transports are default or opt-in and where the single-node ownership boundary ends.
tags: [architecture, runtime, startup, shutdown, transport, readiness]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-01T19:24:51.024Z
sources:
  - id: openwiki-source-305ffd806180900c66f1a2a1
    resource: repo://docs/availability.md
  - id: openwiki-source-fa043690383fe9ca182e8cdf
    resource: repo://docs/runbooks/single-node-recovery.md
  - id: openwiki-source-ae8a355d88f50b3f18239449
    resource: repo://src/config_file.rs
  - id: openwiki-source-ccfe8cc4504f25c304787a46
    resource: repo://src/engine.rs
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
generated: { by: "openwiki/0.9.0", at: "2026-12-01T19:24:51.024Z" }
---

# Runtime overview

Rillcache is a Redis-compatible server running as one process. `Server` owns the
listeners, configuration, store and scheduling decision; the `rillcache` binary
adds option parsing, signal supervision, readiness logging and the outer shutdown
deadline. Multiple storage owners or socket workers are still threads and
executors inside that process: they are not replicas, failover, clustering or a
production-readiness guarantee. The single-node recovery contract requires one
writer for a data directory and recovery by restart or verified archive restore,
not promotion or reconciliation ([`docs/availability.md`](../../docs/availability.md#L1-L18),
[`docs/runbooks/single-node-recovery.md`](../../docs/runbooks/single-node-recovery.md#L1-L9)).

## Process lifecycle and readiness

```mermaid
flowchart TD
    Args["CLI and optional config"] --> Validate["Parse and validate"]
    Validate --> Bind["Server::bind"]
    Bind --> Materialise["Load auth TLS audit and journal material"]
    Materialise --> Replay["Construct store and replay journal"]
    Replay --> Listeners["Bind plaintext metrics and optional TLS listeners"]
    Listeners --> Supervisor["Install signal supervisor"]
    Supervisor --> Ready["Print listener addresses"]
    Ready --> Serve["Serve requests"]
    Serve --> Stop["SIGINT SIGTERM or protocol shutdown"]
    Stop --> Drain["Stop admission and drain replies"]
    Drain --> Flush["Join workers and flush journal"]
    Flush --> Exit["Complete or forced process exit"]
```

*The binary’s startup, readiness and shutdown ordering; journal replay precedes
listener use and readiness is announced only after the signal supervisor is ready.*

The binary creates the `Server` with `Server::bind`. Binding validates the
configuration, loads authentication and optional TLS, audit and AOF integrity
material, constructs either an in-memory store or an append-only journal-backed
store, and binds the configured listeners. Journal construction replays the
journal before `bind` returns, so a slow or failed replay is a startup problem,
not a partially ready service. A malformed middle record or unsupported replay
command fails startup; an incomplete final transaction is the supported
truncation-to-the-last-valid-prefix case ([`src/server.rs`](../../src/server.rs#L823-L1025),
[`src/engine/journal.rs`](../../src/engine/journal.rs#L573-L640),
[`docs/availability.md`](../../docs/availability.md#L40-L58)).

After binding, the binary starts a dedicated `rillcache-signal-supervisor` and
waits for it to install its signal stream. Only then does it print the plaintext
and, when configured, TLS listening addresses. A printed address therefore means
initialisation and listener binding completed; it is not by itself a health
check. Use `--healthcheck` for an application-level PING/status probe, and keep
traffic out of the endpoint until that probe passes
([`src/main.rs`](../../src/main.rs#L754-L823),
[`src/healthcheck.rs`](../../src/healthcheck.rs#L1-L80)).

`--check-config` validates startup options without starting the server; it does
not replay a journal or bind sockets. A normal start does both. On an unexpected
process or host failure, restart the same process against the same local volume;
there is no automatic failover. The recovery runbook also requires exactly one
process to own the directory and says to stop when startup reports a corruption
offset rather than attempting an in-place repair
([`src/main.rs`](../../src/main.rs#L824-L842),
[`docs/runbooks/single-node-recovery.md`](../../docs/runbooks/single-node-recovery.md#L35-L68)).

## In-process topology and ownership

```mermaid
flowchart LR
    Process["One rillcache process"] --> Supervisor["Signal supervisor"]
    Process --> Store["Shared ServerServices"]
    Process --> Plain["Plain TCP listener"]
    Process --> Metrics["Optional metrics listener"]
    Process --> TLS["Optional TLS listener"]
    Plain --> Engine["Selected plain engine"]
    Engine --> Session["Per-connection Session"]
    Session --> Owner["Local owner or routed owner"]
    Owner --> Journal["Optional append-only journal"]
    TLS --> TLSWorkers["TLS accept and client workers"]
    TLSWorkers --> Session
```

*The ownership boundary is inside one process: sessions and owners share services,
but no owner is a replica of another.*

A `Session` contains connection-local protocol state such as authentication,
transactions, watches, subscriptions and blocking state. The selected owner
executes data work while shared services hold authentication, client tracking,
notifications, metrics and journal state. With `storage_owners > 1` on Unix,
`serve_plain` starts a `MultiOwner`, seeds it from the initial store and routes
batches to owner threads while restoring replies to request order. Router or
owner failure stops the serving path; it does not promote another owner as a
replica. This mode changes in-process execution only
([`src/server.rs`](../../src/server.rs#L321-L389),
[`src/server.rs`](../../src/server.rs#L1150-L1175),
[`src/engine.rs`](../../src/engine.rs#L321-L405)).

Plain socket workers are a separate scaling choice. On the Unix readiness path,
`socket_workers` can create additional connection-owning reactors; a connection
may migrate on first data use, while its `Session` and reply order move with it.
The store’s owner-local data execution and maintenance remain distinct from the
network admission work. Fixed `--threads` selects bounded worker lanes instead
of the Unix readiness reactor. Unsupported platforms or unsupported combinations
retain the managed blocking-client fallback
([`src/server.rs`](../../src/server.rs#L70-L171),
[`src/server.rs`](../../src/server.rs#L1150-L1245)).

## Default and opt-in transports

The transport policy is captured at bind time and is immutable for the server’s
lifetime:

- **Default on Unix:** plain TCP uses the Mio readiness reactor when
  `--threads` is absent. `socket_workers` remains one unless explicitly scaled;
  configurations that require a compatibility or cold-I/O path are kept on one
  reactor.
- **Opt-in Tokio:** `--io-mode tokio` selects the Tokio plain transport only on
  Unix, without fixed workers, append-only mode, an ACL file, an audit file or a
  syslog sink. The compatible plain configuration uses one Tokio network runtime;
  a mixed TLS configuration uses a bounded network-worker count and an external
  compatibility owner. Tokio is therefore not the default and is not silently
  selected merely because the host has multiple CPUs.
- **Fixed workers:** `--threads N` selects the bounded worker-pool path and
  overrides the readiness-policy choice. Its polling and run quanta are
  cooperative bounds, not CPU-affinity or real-time guarantees.
- **TLS:** `--tls-bind` adds a distinct TLS 1.3 listener with its own accept and
  client workers. TLS does not silently become plaintext; when mixed with a
  plain listener, both frontends use the shared store and the required external
  owner boundary.

These are scheduling and protocol-front-end choices, not durability or
availability modes. The source-level selector and the serving branches are in
[`src/server.rs`](../../src/server.rs#L805-L1025) and
[`src/server.rs`](../../src/server.rs#L1150-L1180); transport coverage, including
Mio, Tokio and native TLS, is exercised by
[`tests/shutdown_deadline.rs`](../../tests/shutdown_deadline.rs#L20-L115).

## Request and maintenance lifecycle

Listeners admit clients subject to `max_clients`. The frontend creates a
connection `Session`, parses bounded protocol frames, dispatches commands to the
selected owner, and queues ordered replies. In append-only mode, mutations are
written to the journal according to `appendfsync`; the journal is flushed again
when the serving boundary returns. Idle, incomplete-frame and write-stall
deadlines limit connections, while periodic owner maintenance performs journal
sync, expiry purging, eviction and due rewrite work. These controls bound work;
they do not make a journal a replica or a disk quota
([`src/server.rs`](../../src/server.rs#L1200-L1350),
[`src/engine.rs`](../../src/engine.rs#L321-L405)).

`Server::run` serves until protocol shutdown or an unrecoverable error.
`Server::run_until` additionally watches a caller-owned `AtomicBool`, and both
synchronous paths flush an enabled journal after serving returns. `Server::spawn`
provides a managed thread and `ServerHandle::shutdown` sets the stop flag, joins
that thread and flushes the journal. Library use does not install the binary’s
signal supervisor or outer deadline
([`src/server.rs`](../../src/server.rs#L1028-L1065),
[`src/server.rs`](../../src/server.rs#L1440-L1490)).

## Shutdown and recovery semantics

```mermaid
stateDiagram-v2
    [*] --> Serving
    Serving --> Stopping: signal or SHUTDOWN
    Stopping --> Draining: admission stopped
    Draining --> Joining: one second drain expires
    Joining --> Flushing: listeners and workers joined
    Flushing --> Complete: journal flush succeeds
    Flushing --> Failed: serving or flush error
    Draining --> Forced: outer deadline or second signal
    Complete --> [*]
    Failed --> [*]
    Forced --> [*]
```

*The library drain and binary supervisor deadline are separate shutdown bounds.*

Shutdown stops admission, half-closes reads for admitted connections, gives
replies a one-second transport drain, then force-closes remaining sockets and
joins workers. `SHUTDOWN` exercises this in-process path after command validation;
it does not install signal handling. The library then flushes the enabled
journal at the `run_until`/handle boundary
([`src/server.rs`](../../src/server.rs#L1370-L1410),
[`src/server.rs`](../../src/server.rs#L1460-L1490)).

For the binary, the first `SIGINT` or `SIGTERM` sets the shared stop flag and
waits for completion under `--shutdown-deadline-ms` (25 seconds by default,
maximum 600 seconds). A second signal or an expired deadline logs forced
termination and exits non-zero. A successful signal shutdown logs that workers
joined and the enabled journal was flushed. This outer deadline is distinct from
the one-second client drain, and forced termination does not claim that
unacknowledged client work was persisted
([`src/main.rs`](../../src/main.rs#L701-L823),
[`tests/server_signal_shutdown.rs`](../../tests/server_signal_shutdown.rs#L165-L310),
[`tests/shutdown_deadline.rs`](../../tests/shutdown_deadline.rs#L230-L307)).

The focused shutdown tests verify all three supported frontend cases: graceful
reply draining and AOF flush for default and Tokio plain transport, forced
termination on a blocked reply, and bounded-deadline behaviour for Mio, Tokio
and native TLS. After forced termination, acknowledged journal data is checked
by restarting from the unchanged directory; this validates recovery behaviour,
not failover ([`tests/server_signal_shutdown.rs`](../../tests/server_signal_shutdown.rs#L190-L310),
[`tests/shutdown_deadline.rs`](../../tests/shutdown_deadline.rs#L230-L307)).

## Related pages

- [Ownership and sharding](ownership-and-sharding.md) — owner routing and in-process sharding.
- [Request lifecycle](request-lifecycle.md) — protocol and command execution details.
- [Configuration and startup](../operations/configuration-and-startup.md) — operational flags and probes.
- [Observability and health](../operations/observability-and-health.md) — readiness and metrics.
- [Persistence and recovery](../storage/persistence-and-recovery.md) — journal replay and durability.
