---
type: architecture
title: Runtime overview
description: Explains how Rillcache starts, assigns work to reactors and storage owners, performs maintenance, and shuts down. Also covers the standalone audit collector and offline backup utility.
tags: [architecture, runtime, threading, startup, shutdown, persistence]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T10:44:47.088Z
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
  - id: openwiki-source-12d5c92ee034a09c91ccfbf2
    resource: repo://tests/server_signal_shutdown.rs
  - id: openwiki-source-67be2bd7d87f3d0c5f362413
    resource: repo://tests/shutdown_deadline.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T10:44:47.088Z" }
---

# Runtime overview

Rillcache is a single-process Redis-compatible server. The library keeps protocol,
session, engine and server construction testable without starting the main binary;
the `rillcache` binary adds bounded option parsing, signal supervision and process
lifecycle management.

## Runtime at a glance

```mermaid
flowchart TD
    CLI["rillcache CLI"] --> BIND["Server::bind"]
    BIND --> LISTEN["Plain and optional TLS listeners"]
    LISTEN --> REACTOR["Reactor or fixed worker pool"]
    REACTOR --> OWNER["Local ShardExecutor or storage owner"]
    OWNER --> DATA["Thread-confined Data"]
    OWNER --> SERVICES["Shared ServerServices"]
    SERVICES --> EFFECTS["Journal, notifications and observations"]
    SIGNAL["SIGTERM or SIGINT"] --> SUPERVISOR["Signal supervisor"]
    SUPERVISOR --> DRAIN["Stop admission and drain"]
    DRAIN --> FLUSH["Flush journal and join workers"]
```

This diagram shows the normal process lifecycle; `rillcache-backup` and
`rillcache-audit-collector` are separate processes described below.

## Components and ownership

| Layer | Main files | Responsibility |
| --- | --- | --- |
| Main binary | `src/main.rs` | Parse and validate options, start the server, supervise signals and report readiness |
| Transport | `src/server.rs`, `src/server/*` | Accept sockets, select a scheduling policy, run reactors or workers, drain connections |
| Protocol and session | `src/protocol.rs`, `src/session/*` | Bounded RESP framing and per-connection authentication, transactions, blocking and pub/sub state |
| Engine | `src/engine.rs`, `src/engine/dispatch/*` | Execute an admitted command turn and publish its effects |
| Data | `src/engine/data.rs`, `keyspace.rs`, `collections.rs`, `streams.rs` | Owner-local entries, expiry, versions, accounting and eviction |
| Concurrency | `src/engine/shard.rs`, `partition.rs`, `mailbox.rs`, `owner_actor.rs`, `router.rs` | Local execution, bounded handoff, reservations and optional multi-owner routing |
| Persistence and observation | `src/engine/journal.rs`, `sha256.rs`, `notify.rs`, `slowlog.rs`, `latency.rs` | Journal capture, integrity/authentication, keyspace events and collectors |
| Security | `src/engine/auth.rs`, `audit*.rs`, `src/server/tls.rs` | Password/ACL authentication, denial audit and TLS 1.3 |

The crate exposes `engine`, `protocol`, `server` and `session`, and re-exports
`Config`, `Server`, `ServerHandle` and `TlsSniCertificate`. Application code is
unsafe-free: `Cargo.toml` forbids unsafe code and pins the explicitly reviewed
`rustls`, Mio, Tokio and `core_affinity` dependencies (with their required
transitives).

## Startup and server construction

`main` accepts a deliberately bounded option set, including plaintext and TLS
addresses, client and frame limits, `--threads` in `1..=64`, `--storage-owners` in
`1..=64`, and `--socket-workers` in `1..=16`. It validates those values before
binding. TLS needs a distinct listener plus certificate and key; password and ACL
file authentication are alternatives. Journal HMAC configuration is only accepted
with append-only mode, and `--aof-hmac-migrate` also needs a key. A password file is
bounded and has at most one trailing line ending removed.

`Server::bind` validates the complete configuration, resolves an optional memory
bound, loads authentication, TLS client-certificate mappings, audit HMAC material
and journal HMAC material, then constructs the store. Append-only mode opens and
replays the journal under its ownership lock; otherwise the store is in memory. Bind
then attaches audit sinks and runtime limits, binds the plaintext listener and
optional TLS listener, and computes the immutable `SchedulingPolicy` from the
configuration and available CPU capacity.

The process prints the bound addresses to stderr after a signal supervisor is ready.
`--check-config` validates without binding and `--healthcheck` is a separate
read-only probe path. `Server::run_until` serves until protocol shutdown, an
unrecoverable error or a caller-provided stop flag; an enabled journal is flushed
on exit. `Server::spawn` is a managed, test-friendly alternative whose
`ServerHandle` can stop and join the accept thread.

## Reactors, owners and shared services

`Data` is never shared across threads. Each `Entry` can contain a string,
collection or stream, with payload length, access counter, absolute key expiry and
field TTLs. `Data` also owns the sorted expiry index, bounded `WATCH` versions and
bounded mutation/rewrite history. The entry is alive while `now <= expires`.

`ServerServices` is the shared control plane, not a shared data store. It contains
authentication and ACL state, client and pub/sub registries, monitors, counters,
audit and observation collectors, journal configuration, memory credits and
configuration/notification epochs. Hot checks use atomics; colder maps use separate
`RwLock`/`Mutex` values, so the design is not claiming that the entire control plane
is lock-free.

The ordinary single-owner path installs a `ShardExecutor` on the socket reactor or
fixed worker, so commands execute locally without a channel. ACL-file, audit,
journal and other cold-service requirements use the bounded compatibility bridge:
one external owner constructs and retains `Data`, runs complete owner turns and
returns complete replies. Mixed TLS also ensures that this external owner outlives
frontends. In opt-in multi-owner mode, a router assigns owner-local executors and
uses bounded mailboxes and reservation fences for cross-owner operations; it does
not turn the process into a cluster.

```mermaid
sequenceDiagram
    participant R as Reactor or worker
    participant X as Owner executor
    participant D as Data
    participant S as ServerServices
    participant J as Journal
    R->>X: admit complete command turn
    X->>D: execute while owner-confined
    X->>S: publish counters, notifications and observations
    X->>J: append before successful reply when enabled
    J-->>X: append result
    X-->>R: complete reply or error
```

The sequence shows the owner boundary and the persistence ordering for one command.

## Maintenance and command flow

The engine keeps `PING` at the top level, gives `GET`, `SET` and `ECHO` a small
inlined path, and dispatches the remaining commands through strings, keyspace,
collections, streams, pub/sub and administration families. `MULTI`/`EXEC`, blocking
commands and pub/sub remain session concerns, while `EXEC` reuses the store
 dispatcher.

A turn can produce a reply and side effects: journal records, keyspace events,
expiry/eviction events, slowlog entries, latency samples and command/error
statistics. When persistence is enabled, the journal append is part of the turn;
append failure changes an otherwise successful command into an error.

Reactors perform bounded maintenance on their tick. When enabled this includes
journal sync, purging a bounded number of expired keys and attempting a due
cooperative rewrite. They also enforce idle, incomplete-frame and write-stall
deadlines. Shutdown first deregisters listeners and stops admission, then lets
admitted replies drain; a drain deadline forces sockets closed. Owner failure is
reported back through `ServerServices` and makes the server fail rather than
continuing with an unsafe owner state.

## Shutdown

On Unix, the main binary installs a Tokio-backed signal supervisor for `SIGTERM` and
`SIGINT`. A signal sets the shared stop flag, causing reactors and TLS workers to
stop accepting, drain admitted work and join. Successful shutdown flushes the
journal and logs that workers joined. `--shutdown-deadline-ms` bounds the join
window (1 to 600,000 ms); exhaustion logs `forced termination: shutdown deadline exceeded`
and exits non-zero. The focused tests cover graceful signal draining and journal
recovery, as well as bounded forced termination for Mio, Tokio and TLS transports:
`tests/server_signal_shutdown.rs` and `tests/shutdown_deadline.rs`.

Protocol `SHUTDOWN` and a managed `ServerHandle` are additional in-process stop
paths. They should not be confused with abruptly killing the process: only the
supervised signal path provides the configured graceful drain and deadline.

## Persistence and auxiliary binaries

The optional persistence layer is a private RESP journal. Transaction groups carry
CRC32 checksums and may carry an HMAC-SHA256 chain; a local ownership lock prevents
a second writer. Fsync policy defines the acknowledgement window: `always` syncs
before the reply, `everysec` syncs during maintenance, and `no` leaves durability to
the OS and orderly shutdown. Rewrites are cooperative bounded slices; there is no
RDB writer, forked rewrite or background rewrite.

`rillcache-backup` is an offline utility with `create`, `verify`, `restore` and
`anchor` actions. It locks a quiescent journal, writes a versioned archive containing
the journal length and CRC32, validates archives by replay in a temporary path,
refuses existing output, and publishes restores without overwriting an existing
destination. An HMAC key is accepted for authenticated journals. It is not online
backup or point-in-time recovery.

`rillcache-audit-collector` is an independent bounded UDP sink for
`--audit-syslog`. It accepts a bounded datagram size, appends to a bounded rotating
file, optionally verifies an HMAC key or keyring, and can stop after a configured
number of datagrams. UDP remains best-effort: delivery can be lost, duplicated or
reordered, and sender identity and transport encryption are not authenticated.

## Boundaries and related reading

There is no replication, failover, Sentinel, cluster bus, module system, Lua, RDB
format or multiple logical databases. The journal lock is local and advisory, and
backup/restore are quiescent operations. For socket handoff and frontend details see
[network frontends](network-frontends.md); for owner routing see
[ownership and sharding](ownership-and-sharding.md). Request-level sequencing is in
[request lifecycle](request-lifecycle.md), while deployment knobs and health probes
are in [configuration and startup](../operations/configuration-and-startup.md) and
[observability and health](../operations/observability-and-health.md).
