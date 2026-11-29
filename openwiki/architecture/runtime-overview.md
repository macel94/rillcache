---
type: architecture
title: Runtime overview
description: Explains how Rillcache materialises configuration, binds listeners, selects transport and ownership modes, supervises the process, and performs bounded shutdown.
tags: [architecture, runtime, threading, startup, shutdown, transport]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T20:24:47.149Z
sources:
  - id: openwiki-source-651d1fb6c9e49916a916ab51
    resource: repo://Cargo.toml
  - id: openwiki-source-c23acd0ff2503357d054416d
    resource: repo://docs/production-readiness-gaps.md
  - id: openwiki-source-ae8a355d88f50b3f18239449
    resource: repo://src/config_file.rs
  - id: openwiki-source-39b0609b5d3153459fb6d632
    resource: repo://src/engine/bridge.rs
  - id: openwiki-source-350cb0ce838ab0c30fe785a9
    resource: repo://src/engine/journal.rs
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
generated: { by: "openwiki/0.9.0", at: "2026-11-29T20:24:47.149Z" }
---

# Runtime overview

Rillcache is a single-process Redis-compatible server. `Server::bind` creates the
runtime; the `rillcache` binary adds configuration-file expansion, readiness
reporting and signal supervision. Storage owners and socket workers change the
in-process execution topology; they do not create a cluster, replication or
failover service.

> **Production boundary:** the canonical readiness checklist still says **NOT
> PRODUCTION READY**. Passing runtime tests or completing a local run must not be
> read as a production claim. See `docs/production-readiness-gaps.md` for the
> authoritative open-work boundary.

## Startup and configuration materialisation

```mermaid
flowchart TD
    A["CLI arguments"] --> B["Optional bounded config file"]
    B --> C["Later CLI options override"]
    C --> D["Config::validate"]
    D --> E["Resolve memory bound and load auth and TLS material"]
    E --> F["Open and replay journal when enabled"]
    F --> G["Bind plaintext and optional TLS listeners"]
    G --> H["Install binary signal supervisor"]
    H --> I["Announce readiness"]
```

This shows the binary startup path. A configuration file is UTF-8, accepts one
supported directive and value per line, is capped at 1 MiB per file and 4 MiB in
aggregate, and rejects unknown or multi-value directives rather than silently
ignoring them. `--check-config` performs parsing and `Config::validate` only: it
reports that options were validated and does not bind sockets or check whether
server resources can be opened. The standalone binary defaults to loopback on
port 6379; `--healthcheck` is a separate one-second, read-only PING/status probe.

`Config::default` sets `max_clients` to 128, `max_data_bytes` to 64 MiB,
`idle_timeout` to 30 seconds, `frame_assembly_timeout` to 60 seconds,
`write_stall_timeout` to 30 seconds, `shutdown_deadline` to 25 seconds and the
TLS handshake timeout to 5 seconds. Validation bounds the process shutdown
deadline, frame assembly deadline and write-stall deadline to at most 600 seconds
(and requires the shutdown deadline to be non-zero). A configured resident-memory
bound is materialised as a derived payload budget at bind time; the budget covers
key and value bytes, not allocator, thread, map or network overhead.

## Bind, owners and listeners

`Server::bind` validates the configuration, loads authentication and audit/AOF
HMAC material, constructs the store, optionally attaches audit sinks, and binds a
non-blocking plaintext listener. When append-only mode is enabled it opens and
replays the journal before serving. A configured native TLS 1.3 listener is a
second listener with its own acceptor and handshake deadline. Any validation,
materialisation, journal or listener failure is a startup error; there is no
degraded listener mode.

The default Unix path is one Mio readiness reactor and one local data owner.
`--socket-workers N` (1..=16) selects additional connection-owning reactors; on
first data use a connection may migrate to the owner reactor, while session state
and reply order remain with the connection. Maintenance (journal sync, bounded
expiry purging and rewrite attempts) runs in the owner reactor rather than once
per socket worker. `--storage-owners N` (1..=64) is independent: for N greater
than one, the server seeds a Unix `MultiOwner` router from the initial store and
submits same-owner batches. A connection has at most one active run and replies
are restored to request order; a router failure becomes an internal store error.

```mermaid
sequenceDiagram
    participant Acceptor
    participant Reactor
    participant Owner
    participant Session
    participant Journal
    Acceptor->>Reactor: Admit bounded connection
    Reactor->>Session: Parse bounded request turn
    Session->>Owner: Execute local or deferred command batch
    Owner-->>Session: Return ordered replies and side effects
    Session->>Journal: Append transaction when enabled
    Journal-->>Session: Acknowledge or report persistence error
    Session-->>Reactor: Queue response bytes
    Reactor-->>Acceptor: Flush until writable or drained
```

The diagram is an ownership boundary, not necessarily a network hop. `max_clients`
bounds admission. Readiness paths retain runnable connections until `WouldBlock`,
and fixed-worker paths use bounded polling and run quanta. Incomplete request
assembly and pending reply writes have separate controls, so a slow reader can be
shed even if its read-side idle timeout has not expired.

## Runtime modes exposed by the binary

| Selection | Effective path and important consequence |
| --- | --- |
| No `--threads`, Unix, default `--io-mode mio` | Mio readiness transport; one owner-local reactor unless socket workers or storage owners are explicitly selected |
| No `--threads`, Unix, `--io-mode tokio` | Current-thread Tokio plain transport, but only for a warm plain configuration: append-only, ACL-file, audit-sink and mixed-TLS configurations use the compatibility path instead |
| `--threads 1..=64` | Fixed standard-library worker lanes with bounded active polling; more than one worker also has a bounded run quantum |
| Non-Unix or unsupported/cold fallback | Managed blocking clients with bounded admission and joined worker shutdown |
| `--tls-bind ADDRESS` | Separate TLS accept/worker path in addition to plaintext; mixed transport keeps the external owner alive until both paths join |

Tokio is therefore an explicit opt-in, not the default. `Server::run` serves until
protocol shutdown or an unrecoverable error. `Server::run_until` additionally
accepts a caller stop flag and flushes an enabled journal after serving returns.
`Server::spawn` runs the server on a managed thread and returns a
`ServerHandle`; handle shutdown sets the shared stop flag, joins that thread and
flushes the journal. These library APIs do not install the binary's process-level
signal deadline.

## Signal cancellation and bounded shutdown

```mermaid
stateDiagram-v2
    [*] --> Serving
    Serving --> Stopping: SIGINT or SIGTERM
    Serving --> Stopping: stop handle or protocol SHUTDOWN
    Stopping --> Draining: stop admission and half-close reads
    Draining --> Joining: drain admitted replies
    Joining --> Flush: join frontends and owners
    Flush --> Complete: journal flush succeeds
    Flush --> Failed: serving or flush error
    Joining --> Forced: transport drain exceeds 1 second
    Stopping --> Forced: another signal
    Joining --> Forced: shutdown deadline exceeded
    Complete --> [*]
    Failed --> [*]
    Forced --> [*]
```

The binary starts the signal supervisor before announcing listener addresses.
On the first signal it sets the shared stop flag; frontends stop accepting,
half-close reads for admitted clients, drain replies, and join workers. The
transport drain window is one second, after which remaining sockets are force
closed. The server then reports completion to the supervisor, and the enabled
journal is flushed on the serving path. The supervisor waits up to the configured
`shutdown_deadline` (25 seconds by default and no more than 600 seconds); a
second signal or expiry logs `forced termination: ...` and exits non-zero.

Protocol `SHUTDOWN` and `ServerHandle::shutdown` exercise the in-process stop and
join path, but neither supplies the binary's signal supervisor. Tests cover
signal cancellation, protocol shutdown, journal flush, all worker modes and the
short-deadline forced-termination path; the deadline integration test uses
300 ms and verifies bounded non-zero exit when an unread reply prevents joining.

## Operational boundary

There is no replication, failover, Sentinel, cluster bus, RDB format, HTTP
protocol or multiple logical databases. The runtime is one process, even when it
has multiple owners or frontends. For listener and handoff detail see [network
frontends](network-frontends.md); for owner routing see [ownership and
sharding](ownership-and-sharding.md). Operational flags and probes are described
in [configuration and startup](../operations/configuration-and-startup.md).
