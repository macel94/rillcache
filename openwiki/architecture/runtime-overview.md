---
type: architecture
title: Runtime overview
description: Describes Rillcache 1.0.0 process startup, configuration materialisation, transport and ownership modes, lifecycle supervision and bounded shutdown. Also records declared-profile readiness, Cargo/toolchain policy and release boundaries.
tags: [architecture, runtime, startup, shutdown, transport, delivery]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-30T23:14:51.557Z
sources:
  - id: openwiki-source-651d1fb6c9e49916a916ab51
    resource: repo://Cargo.toml
  - id: openwiki-source-c23acd0ff2503357d054416d
    resource: repo://docs/production-readiness-gaps.md
  - id: openwiki-source-d14d7037d52021570d76e5ef
    resource: repo://docs/releases/v1.0.0.md
  - id: openwiki-source-012f2c78e3b1446dfc35803f
    resource: repo://Makefile
  - id: openwiki-source-b7793decf9d7c9ba48e57e0f
    resource: repo://rust-toolchain.toml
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
generated: { by: "openwiki/0.9.0", at: "2026-11-30T23:14:51.557Z" }
---

# Runtime overview

Rillcache is a single-process Redis-compatible server. The library exposes the
runtime; the `rillcache` binary adds command-line/config-file parsing, readiness
reporting and Unix signal supervision. Multiple storage owners or socket workers
change the in-process topology only: they do not provide clustering, replication
or failover.

> **Release boundary:** the repository records `1.0.0` as a published stable
> release and the readiness checklist as **PRODUCTION READY** for its declared
> profile. That is profile-scoped evidence and maintainer acceptance, not a claim
> of full Redis compatibility or independent third-party security review; the
> release record explicitly preserves those limits.

## Build and delivery constraints

`Cargo.toml` declares package `rillcache` version `1.0.0`, Rust edition 2024,
`rust-version = "1.99"`, `publish = false`, and `default-run = "rillcache"`.
Application code forbids unsafe code and denies unused `must_use` results. Mio,
Tokio and core affinity are exact dependency versions; rustls is configured with
`ring`, `std` and `tls12` features at `0.23.46`, but is not written as an
exact-version requirement. The checked-in `rust-toolchain.toml` selects channel
`1.100.0` with minimal profile plus `clippy` and `rustfmt`. Thus the package's
declared minimum and the repository's reviewed toolchain are distinct constraints.

The normal Makefile commands use `cargo --locked --offline`. `make test` runs the
library and integration suites for worker modes `0`, `1` and `4`; `make check`
also runs formatting, Clippy, readiness-loop, constrained one-CPU and explicit
Tokio coverage. `make ci` runs that check path plus release smoke and the core
benchmark. Benchmark comparisons, container checks, storage-fault tests and
production acceptance checks are separate targets. A green CI run therefore
records reproducible repository evidence, not an operational guarantee or
production authorisation.

## Startup and configuration materialisation

```mermaid
flowchart TD
    Args["CLI arguments"] --> File["Optional bounded config file"]
    File --> Override["Later CLI options override"]
    Override --> Check["Config::validate"]
    Check --> Materialise["Load auth, TLS, audit and journal material"]
    Materialise --> Replay["Construct and replay journal when enabled"]
    Replay --> Bind["Bind plaintext and optional TLS listeners"]
    Bind --> Supervisor["Install signal supervisor"]
    Supervisor --> Ready["Announce readiness"]
```
This diagram shows the binary path up to readiness; readiness is announced only after binding and supervisor installation have succeeded.

The startup file is a Rillcache format rather than a complete `redis.conf`: it
accepts one directive and one value per line, comments and quoted values, with a
1 MiB per-file and 4 MiB aggregate read limit. Unsupported directives, malformed
quoting and multi-value lines fail closed. Config-file arguments are inserted as
if they appeared at that point, so later command-line options override them.
`--check-config` parses and validates options but deliberately does not bind
sockets or test whether server resources can be opened. The standalone default is
`127.0.0.1:6379`; `--healthcheck` is a separate one-second read-only PING/status
probe.

`Config::default` uses 128 clients, a 64 MiB key/value payload budget, 30-second
idle timeout, 60-second incomplete-frame timeout, 30-second write-stall timeout,
25-second shutdown deadline and 5-second TLS handshake timeout. Validation caps
the shutdown, frame-assembly and write-stall deadlines at 600 seconds and
requires the shutdown deadline to be non-zero. A configured resident-memory bound
is converted into a payload budget at bind time; that budget excludes allocator,
thread, map and network overhead.

`Server::bind` validates first, then loads authentication, TLS certificate
mappings, audit keys and journal authentication material. Append-only mode builds
the journal-backed store and replays it before serving. It binds a non-blocking
plaintext listener and, when configured, a second native TLS 1.3 listener with
its own acceptor and handshake deadline. Validation, materialisation, replay,
TLS setup or either bind failing aborts startup; there is no degraded-listener
mode.

## Process and worker topology

```mermaid
flowchart LR
    Process["rillcache process"] --> Signal["signal supervisor"]
    Process --> Server["Server"]
    Server --> Plain["plain listener"]
    Server --> TLS["optional TLS listener"]
    Plain --> Transport["Mio or opt-in Tokio"]
    Plain --> Fixed["fixed workers or managed clients"]
    TLS --> TlsWorkers["TLS accept and client workers"]
    Transport --> Session["one Session per connection"]
    Fixed --> Session
    Session --> Owner["local or multi-owner executor"]
    Owner --> Journal["optional append-only journal"]
```
This component view distinguishes admission and protocol state from the executor that owns mutable data.

On Unix, the default plain transport is a Mio readiness reactor and one local
data owner. `--threads 1..=64` selects fixed standard-library I/O/execution
lanes with bounded active polling; more than one lane also has a cooperative run
quantum. On non-Unix systems, or for unsupported/cold configurations, the
managed blocking-client path supplies bounded admission and joined worker
shutdown.

`--io-mode tokio` is an explicit opt-in and is only selected for a warm plain
configuration on Unix: fixed workers, append-only mode, ACL-file loading, audit
sinks and mixed TLS retain the compatibility path. The current-thread Tokio
plain path reports one Tokio worker for the ordinary warm case. A TLS listener
is separate from plaintext; it keeps the external compatibility owner involved
rather than silently merging the transports.

`--socket-workers N` accepts 1..=16. Additional readiness reactors own
connection-local commands, but a data command migrates the connection to the
data owner while retaining the `Session` and reply order. Readiness queues hold
runnable connections until `WouldBlock` and use bounded accept/run quanta; these
are scheduling policies, not kernel ordering guarantees.

`--storage-owners N` accepts 1..=64 and is independent of socket workers. Values
greater than one on Unix create a `MultiOwner`, seed it from the initial store and
route commands to owner-local executors. The router batches by owner and restores
request order; router failure becomes an internal store error. Owners remain
threads in one process, not replicas.

## Session, store and journal boundary

A `Session` owns connection state: RESP mode, client identity, authentication,
transactions and watches, subscriptions, blocking/paused state, reply
suppression and migration metadata. It is moved during socket-worker handoff;
it is not shared between clients. The session dispatches protocol commands and
adapts engine results to its connection's wire replies.

The engine's shared services carry authentication, limits, observations, client
tracking, pub/sub, journal and shutdown state. A `ShardExecutor` confines
mutable data to its owner thread. The multi-owner route submits work instead of
sharing mutable store references, allowing connection-local work to move without
making the session or data store concurrently mutable.

```mermaid
sequenceDiagram
    participant Acceptor
    participant Reactor
    participant Session
    participant Owner
    participant Journal
    Acceptor->>Reactor: Admit bounded connection
    Reactor->>Session: Parse bounded request turn
    Session->>Owner: Execute local or deferred batch
    Owner-->>Session: Return ordered replies
    Session->>Journal: Append transaction when enabled
    Journal-->>Session: Acknowledge or report persistence error
    Session-->>Reactor: Queue response bytes
    Reactor-->>Acceptor: Flush until writable or drained
```
This sequence shows an in-process ownership handoff, not a network hop.

`max_clients` bounds admission. Request assembly and pending reply writes have
separate limits: an incomplete frame can hit its assembly deadline, while a
non-reading client can hit the write-stall deadline even if its read-side idle
timeout has not expired. These bounds are implemented across readiness, fixed
worker and Tokio clients, with different polling mechanisms.

## Library lifecycle APIs

`Server::run` serves until protocol shutdown or an unrecoverable error.
`Server::run_until` additionally observes a caller-owned stop flag and flushes an
enabled journal after serving returns. `Server::spawn` runs the server on a
managed thread and returns `ServerHandle`; `ServerHandle::shutdown` sets the
shared stop flag, joins the thread and flushes the journal. These library APIs do
not install the binary's process-level signal deadline.

Protocol `SHUTDOWN` is validated before it is accepted: invalid modifiers and
transactional use leave the server alive, while accepted shutdown closes the
caller and stops the server. Journal-enabled shutdown is tested by restarting and
reading the acknowledged value back from the journal.

## Signal supervision and bounded shutdown

```mermaid
stateDiagram-v2
    [*] --> Serving
    Serving --> Stopping: SIGINT or SIGTERM
    Serving --> Stopping: handle or SHUTDOWN
    Stopping --> Draining: stop admission and half-close reads
    Draining --> Joining: drain admitted replies
    Joining --> Flush: join frontends and owners
    Flush --> Complete: journal flush succeeds
    Flush --> Failed: serving or flush error
    Joining --> Forced: one-second transport drain expires
    Stopping --> Forced: another signal
    Joining --> Forced: shutdown deadline expires
    Complete --> [*]
    Failed --> [*]
    Forced --> [*]
```
This lifecycle separates the transport's one-second drain window from the outer process deadline.

The binary creates the signal supervisor before it announces plaintext and TLS
addresses. The first signal sets the shared stop flag; frontends stop accepting,
half-close reads for admitted clients, drain replies, and join workers. A reply
already admitted before SIGTERM is drained where possible. After the one-second
transport drain, remaining sockets are force closed. The serving path flushes an
enabled journal and reports completion. The supervisor waits up to
`shutdown_deadline` (25 seconds by default, maximum 600 seconds); a second signal
or expiry logs `forced termination: ...` and exits non-zero.

The signal tests cover plaintext and opt-in Tokio shutdown, joined workers,
journal flush/recovery, cancellation without replaying pending mutations,
second-signal non-zero termination and the bounded unread-reply drain. The
library shutdown tests cover default, one-worker and four-worker modes, modifier
validation and journal persistence. These are behavioural checks of the current
implementation; they do not replace production acceptance controls.

## Operational boundary

There is one process and one logical server even with multiple owners, plaintext
and TLS listeners, or several frontends. The runtime has no replication,
failover, Sentinel, cluster bus, RDB format, HTTP protocol or multiple logical
databases. For listener and handoff detail see [network frontends](network-frontends.md);
for owner routing see [ownership and sharding](ownership-and-sharding.md).
Operational flags and probes are described in [configuration and startup](../operations/configuration-and-startup.md),
and request execution in [request lifecycle](request-lifecycle.md).
