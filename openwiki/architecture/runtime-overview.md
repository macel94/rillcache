---
type: architecture
title: Runtime overview
description: Explains how Rillcache validates configuration, constructs listeners and owner-confined storage, supervises requests and signals, and shuts down with persistence guarantees. Also distinguishes the server readiness path from offline utilities and probes.
tags: [architecture, runtime, threading, startup, shutdown, persistence]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T13:56:47.521Z
sources:
  - id: openwiki-source-651d1fb6c9e49916a916ab51
    resource: repo://Cargo.toml
  - id: openwiki-source-0117ac68a72ed7ce495ae997
    resource: repo://docs/persistence.md
  - id: openwiki-source-72728abb32f3fcdc6deb8320
    resource: repo://src/bin/rillcache-audit-collector.rs
  - id: openwiki-source-06147ad000681154d8484755
    resource: repo://src/bin/rillcache-backup.rs
  - id: openwiki-source-ccfe8cc4504f25c304787a46
    resource: repo://src/engine.rs
  - id: openwiki-source-39b0609b5d3153459fb6d632
    resource: repo://src/engine/bridge.rs
  - id: openwiki-source-b156f0c5004fc1ca4c6d7464
    resource: repo://src/engine/data.rs
  - id: openwiki-source-ad8899f1c7d3f26ff3767f9f
    resource: repo://src/engine/dispatch/mod.rs
  - id: openwiki-source-350cb0ce838ab0c30fe785a9
    resource: repo://src/engine/journal.rs
  - id: openwiki-source-ed8bf05e307c6278442542c2
    resource: repo://src/lib.rs
  - id: openwiki-source-b55a21a31ede1b56cd31a6a6
    resource: repo://src/main.rs
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-c2ebcdb8436eca5e8dd3652a
    resource: repo://src/server/reactor.rs
  - id: openwiki-source-a0714dfdfeb616719c1a0319
    resource: repo://src/server/tokio_io.rs
  - id: openwiki-source-12d5c92ee034a09c91ccfbf2
    resource: repo://tests/server_signal_shutdown.rs
  - id: openwiki-source-67be2bd7d87f3d0c5f362413
    resource: repo://tests/shutdown_deadline.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T13:56:47.521Z" }
---

# Runtime overview

Rillcache is a single-process Redis-compatible server. The library exposes protocol,
session, engine and server construction without starting the process; the `rillcache`
binary adds bounded option parsing, readiness reporting and signal supervision.

## Lifecycle

```mermaid
flowchart TD
    A["CLI options"] --> V["Parse and validate"]
    V --> B["Server::bind"]
    B --> L["Bind plaintext and optional TLS listeners"]
    L --> S["Install signal supervisor"]
    S --> R["Report readiness"]
    R --> E["Serve admitted connections"]
    G["SIGINT or SIGTERM"] --> H["Set shared stop flag"]
    H --> D["Stop admission and drain workers"]
    D --> J["Flush enabled journal"]
    J --> Q["Join supervisor and exit"]
```

This is the server process path. `--check-config` stops after validation, and
`--healthcheck` is a separate read-only probe; neither reports a serving listener.
The backup and audit-collector binaries are independent processes.

## Responsibilities and ownership

| Layer | Responsibility |
| --- | --- |
| `src/main.rs` | Parse bounded options, start the server, establish signal supervision and report bound addresses |
| `src/server.rs` and `src/server/*` | Validate and bind listeners, choose transport policy, accept connections, drain workers and surface owner failure |
| Protocol/session | Bound RESP framing plus authentication, transactions, blocking and pub/sub state |
| Engine and `Data` | Execute command turns and retain owner-local keys, expiry, versions and accounting |
| `ServerServices` | Shared control-plane state: authentication, registries, counters, audit and observation sinks, journal settings and limits |

`Data` is not shared between worker threads. `ServerServices` is shared control-plane
state, using atomics for hot counters and separate locks for maps and colder services;
it is not a claim that the complete control plane is lock-free.

## Startup and construction

The CLI rejects invalid values before binding: worker threads are `1..=64`, storage
owners are `1..=64`, socket workers are `1..=16`, frame and bulk limits are bounded,
and the shutdown deadline is `1..=600,000` ms. TLS requires a separate listener,
certificate and key (and validates mTLS, SNI and OCSP relationships). Password and
ACL-file authentication are mutually exclusive. Journal HMAC keys, migration and
rollback anchors require append-only mode; migration additionally requires a key.

`Server::bind` performs the second, complete validation pass and resolves a memory
bound into the payload budget. It loads authentication, TLS certificate-user mappings,
audit HMAC material and journal HMAC material. Append-only construction opens the
journal, claims its local ownership lock and replays it before serving; without it,
the store is in memory. It then attaches audit and runtime settings, binds the
plaintext listener and optional TLS listener, and computes the immutable
`SchedulingPolicy` from configuration and available CPU capacity. Bind failures are
startup failures, not a degraded serving mode.

The normal run path starts the signal supervisor before printing the plaintext
address (and, when configured, the TLS 1.3 address). This ordering makes the log a
readiness announcement rather than merely a successful socket bind. `Server::run`
and
`Server::run_until` serve until protocol shutdown, an unrecoverable error or a
caller-set stop flag; an enabled journal is flushed on return. `Server::spawn` is a
managed in-process alternative whose `ServerHandle` stops and joins the accept
thread and flushes persistence.

## Frontends, workers and storage owners

The policy selects among the readiness-based reactor, fixed worker pool, Tokio
transport and Unix multi-owner routing. A configured `storage_owners` value greater
than one starts the bounded multi-owner router and seeds it from the initial store;
this remains one process, not a cluster.

For a plain connection with no cold services, the socket worker installs a local
`ShardExecutor`; command execution and its `Data` stay on that worker. ACL-file
authentication, audit sinks and other compatibility modes cannot use that local
installation and instead use a bounded bridge to one external store owner. The
journal path itself is deliberately replayed into a local executor and does not
force bridge submission. Tokio compatibility modes and mixed TLS explicitly start
the external owner before frontend work; mixed TLS keeps that owner alive until
both frontends have stopped. If the owner fails, the store marks failure and asks
the server to stop rather than continuing with unsafe state.

```mermaid
sequenceDiagram
    participant F as Frontend worker
    participant X as Shard executor
    participant D as Owner local Data
    participant C as ServerServices
    participant J as Journal
    F->>X: Admit complete command turn
    X->>D: Execute owner-confined state change
    X->>C: Publish counters and notifications
    X->>J: Append transaction when enabled
    J-->>X: Append or error
    X-->>F: Complete reply or failure
```

The sequence shows the owner boundary; an external compatibility owner replaces the
in-process executor handoff without moving `Data` between threads.

## Request execution and maintenance

The engine keeps `PING` at the top level, has small inlined paths for `GET`, `SET`
and `ECHO`, and dispatches other commands through command families. Transactions,
blocking operations and pub/sub state remain session concerns, while `EXEC` reuses
the store dispatcher.

A command turn can produce a reply and journal, keyspace-event, expiry/eviction,
slowlog, latency and statistics side effects. With persistence enabled, journal
append failure makes an otherwise successful command fail. Reactors perform bounded
maintenance: journal sync, limited expiry purging and due cooperative rewrite. They
also enforce idle, incomplete-frame and write-stall deadlines. Shutdown deregisters
admission, lets admitted replies drain, and then closes remaining sockets at the
drain deadline.

## Signals and shutdown

On Unix, the main binary installs a Tokio-backed supervisor for `SIGTERM` and
`SIGINT` (Windows uses `CTRL_C`). A signal sets the shared stop flag; reactors,
Tokio workers and TLS workers stop accepting, drain admitted work and join. Successful
completion flushes an enabled journal and logs that workers joined. If the configured
shutdown deadline expires, the supervisor logs `forced termination: shutdown deadline
exceeded` and exits non-zero rather than waiting indefinitely. The integration tests
exercise graceful signal draining plus journal recovery, and forced termination for
Mio, Tokio and TLS transports in `tests/server_signal_shutdown.rs` and
`tests/shutdown_deadline.rs`.

Protocol `SHUTDOWN` and `ServerHandle` are additional in-process stop paths. They do
not provide the process-level signal supervisor's deadline semantics.

## Persistence and auxiliary processes

The optional private RESP journal uses CRC32 transaction checksums and optional
HMAC-SHA256 authentication. Its local advisory ownership lock prevents a second
writer. `always` fsyncs before acknowledgement, `everysec` syncs during maintenance,
and `no` leaves durability to the OS and orderly shutdown. Rewrites are cooperative
bounded slices: there is no RDB writer, forked rewrite or background rewrite.

`rillcache-backup` provides offline `create`, `verify`, `restore` and `anchor` actions.
It operates on a quiescent journal under the ownership lock, writes versioned archives
with journal length and CRC32, verifies by replay in a temporary path, refuses existing
output and does not overwrite an existing restore destination. It is not online
backup or point-in-time recovery.

`rillcache-audit-collector` is an independent bounded UDP sink for `--audit-syslog`.
It can verify an HMAC key or keyring and append to a bounded rotating file, but UDP
remains best-effort: delivery may be lost, duplicated or reordered, and sender
identity and transport encryption are not authenticated.

## Boundaries

There is no replication, failover, Sentinel, cluster bus, module system, Lua, RDB
format or multiple logical databases. For socket handoff and frontend details see
[network frontends](network-frontends.md); for owner routing see
[ownership and sharding](ownership-and-sharding.md). Deployment knobs and probes are
covered by [configuration and startup](../operations/configuration-and-startup.md)
and [observability and health](../operations/observability-and-health.md). Persistence
internals are covered by [persistence and recovery](../storage/persistence-and-recovery.md).
