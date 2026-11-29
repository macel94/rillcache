---
type: architecture
title: Network frontends
description: How Rillcache accepts plaintext RESP and native TLS connections, selects Unix Mio, opt-in Tokio or managed worker transports, hands sessions to the data owner, and bounds I/O and transport failures.
tags: [networking, mio, tokio, tls, backpressure]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T16:32:45.362Z
sources:
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-c3dea3a700b281662bc6753a
    resource: repo://src/server/accept.rs
  - id: openwiki-source-69ecfbcf3f50c54e935ee26e
    resource: repo://src/server/handoff.rs
  - id: openwiki-source-cee75ed2a6d71c1c027b379c
    resource: repo://src/server/ocsp.rs
  - id: openwiki-source-826a4ccc1ae5223deb619db9
    resource: repo://src/server/pool.rs
  - id: openwiki-source-c2ebcdb8436eca5e8dd3652a
    resource: repo://src/server/reactor.rs
  - id: openwiki-source-0f296229415aa5168299027b
    resource: repo://src/server/tls.rs
  - id: openwiki-source-a0714dfdfeb616719c1a0319
    resource: repo://src/server/tokio_io.rs
  - id: openwiki-source-b677509f3d7eabbfd760e3a9
    resource: repo://src/server/topology.rs
  - id: openwiki-source-b02c1992776a5de81c5a8eb9
    resource: repo://tests/frame_assembly_deadline.rs
  - id: openwiki-source-decd3d2436e24c1119cf9879
    resource: repo://tests/native_tls.rs
  - id: openwiki-source-3db94691943bea6f6ca8fe88
    resource: repo://tests/tls_write_stall.rs
  - id: openwiki-source-5ba236a56b1d53c865b1b6c1
    resource: repo://tests/transport_topology.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T16:32:45.362Z" }
---

# Network frontends

Rillcache exposes two distinct TCP listeners: `--bind` for plaintext RESP and,
when configured, `--tls-bind` for native TLS carrying the same RESP session
engine. These are transport frontends, not HTTP or replication endpoints. The
listener choice is made at bind time; session and command processing remain
shared after a connection has been admitted.

## Listener selection and admission

On Unix, the normal plaintext path is the Mio readiness reactor. `--io-mode
tokio` is an explicit opt-in, and is available only without fixed worker
threads, append-only persistence, an ACL file, an audit log or audit syslog.
Fixed `worker_threads` selects the managed blocking worker-pool path (and is
also the portable fallback). Unsupported or non-Unix readiness setup retains
that fallback. A configured TLS listener always has its own accept thread and
client workers; it also forces an external data owner when combined with a
plain listener.

```mermaid
flowchart TD
    Bind["Bind plaintext listener"] --> Policy{"Bind-time transport policy"}
    Policy -->|"Unix default"| Mio["Mio edge-triggered reactor"]
    Policy -->|"Explicit Unix Tokio"| Tokio["Current-thread Tokio runtimes"]
    Policy -->|"Fixed workers or fallback"| Pool["Managed blocking workers"]
    Mio --> Admit["Register admitted client"]
    Tokio --> Admit
    Pool --> Admit
    Admit --> Session["Shared RESP session loop"]
    TLS["Optional TLS listener"] --> TLSWorker["TLS accept thread and client workers"]
    TLSWorker --> Session
```

This is the listener-to-session control flow; TLS has a separate accept path
rather than becoming a Tokio or Mio plaintext listener.

Every path checks the live `max_clients` count before registering a client.
Mio and the managed fallback write `-ERR max number of clients reached` before
closing an over-capacity plaintext peer; Tokio attempts the same bounded reply
with its poll tick. The TLS accept path rejects over-capacity peers by closing
them. Admission is released when the connection is unregistered, including
handshake failure and worker shutdown.

### Mio readiness path

The reactor uses edge-triggered readiness (epoll on Linux and kqueue where
supported). It accepts at most 64 sockets per pass and services at most 256
runnable turns. Unfinished work stays in a runnable queue until `WouldBlock`, so
it does not depend on a second readiness edge. Slot indices are recycled, but
selector tokens are monotonic and checked against the live slot; a stale event
therefore cannot operate on a replacement connection. The listener remains
ready after a bounded accept batch so a still-non-empty kernel queue is revisited.

The default Unix policy uses one socket-owning reactor. `socket_workers` can opt
into 2–16 shared-store connection-owning reactors; the first/owner reactor runs
store maintenance and workers migrate before stateful or data work. Persistence,
ACL, audit or TLS configurations force one reactor because their owner/cold-I/O
boundaries need the external owner.

## Socket handoff and data ownership

A worker reactor may execute only connection-local `PING`, `ECHO` and `QUIT`.
It must migrate before a transaction, subscription, monitor, blocked or paused
session, or any data command. Migration transfers the socket, buffered bytes,
session and pub/sub receiver; the owner registers the transferred connection
with a fresh selector token. This is a change of connection executor, not a
second copy of the keyspace.

```mermaid
sequenceDiagram
    participant Kernel
    participant Worker as Socket worker
    participant Owner as Owner reactor
    participant Store as Data owner
    Kernel->>Worker: Readiness for accepted socket
    Worker->>Worker: Execute local PING ECHO QUIT
    Worker->>Owner: Transfer socket buffers session pubsub receiver
    Owner->>Owner: Register fresh selector token
    Owner->>Store: Execute first data or stateful command
    Store-->>Owner: Reply and session state
    Owner-->>Kernel: Flush reply under writable readiness
```

The handoff boundary preserves one logical data owner while allowing connection
work to move between reactors. The non-readiness fallback can instead lend a
busy client briefly to a bounded existing worker; quiet connections return to
their blocking owner, and a handoff epoch is capped rather than retained by
continuous traffic.

## Tokio opt-in and mixed topology

Plain Tokio uses current-thread runtimes. With no TLS listener it runs one
network runtime and installs `Data` locally, avoiding a storage bridge. With a
TLS listener, or more than one network runtime, it publishes one external
compatibility owner and uses a bounded cold-I/O service for operations such as
ACL `GENPASS`, paused/blocked resumption and maintenance that may touch disk.
The Tokio topology is N network runtimes plus that separately accounted cold
service, not an extra accept runtime. Runtime zero preserves the launcher's CPU
affinity; remote runtimes may attempt distinct CPUs inside the inherited
cpuset, and failure to pin is non-fatal.

Tokio accepts clients through bounded task capacity and routes accepted sockets
to runtime lanes without dropping a pending socket merely because another lane
is full. Client tasks are joined on shutdown. The server first stops acceptance
and closes controls, then joins tasks and lanes, drains the cold service and
joins it; panics in transport tasks are reported as shutdown errors, while
connection-local I/O errors close only that session.

## Native TLS frontend

`--tls-bind` creates a separate nonblocking listener, but its accepted sockets
are made blocking before a per-client `rillcache-tls-client` worker performs the
handshake. Rustls is configured for TLS 1.3 only. The certificate chain and
private key are PEM files; SNI may select configured identities. A client CA
and optional CRL enable client-certificate verification. A fingerprint mapping
can attach an enabled ACL user, and an unmapped or missing certificate is
rejected when that mapping is configured. TLS is native RESP transport: the
repository does not claim HTTP or replication support here.

```mermaid
sequenceDiagram
    participant Listener as TLS listener
    participant Client as TLS client worker
    participant Rustls
    participant Session
    Listener->>Client: Accept socket and register client
    Client->>Rustls: Load current generation and handshake
    alt Handshake or certificate mapping fails
        Rustls-->>Client: Error or timeout
        Client->>Client: Unregister and close
    else Handshake and identity succeed
        Rustls-->>Client: Encrypted stream
        Client->>Session: Enter shared RESP loop
        Session-->>Client: Bounded encrypted replies
    end
```

The handshake has its own `tls_handshake_timeout`; read and write socket
budgets are reset afterwards. A reload trigger is checked when a handshake
starts. A complete certificate, SNI, OCSP and client-mapping generation is
atomically published only after it builds successfully; a failed reload keeps
the previous valid generation, and established connections retain the
configuration generation they already use.

OCSP input is bounded to 1 MiB and must be a valid, successful
`id-pkix-ocsp-basic` response with `good` statuses, acceptable `producedAt` and
`thisUpdate`, and an unexpired `nextUpdate`. Revoked, unknown, malformed, stale
or freshness-indeterminate staples reject generation. `--tls-require-ocsp`
requires a staple for the default and every SNI identity. These checks do not
replace the client's certificate-ID binding check.

## Bounded I/O, deadlines and failure handling

Plain and TLS clients have bounded input and output work. The protocol frame
limit produces `-ERR Protocol error: request frame limit exceeded` and closes
the connection. An incomplete frame starts `frame_assembly_timeout`; an idle
connection uses `idle_timeout`; pending output uses `write_stall_timeout`,
limited to no more than `idle_timeout`. A complete buffered request is processed
before inactivity checks, so scheduler delay does not discard already-valid
work. A complete frame clears its assembly deadline.

TLS writes are especially bounded: plaintext reply bytes are fed to rustls in
8 KiB chunks and encrypted output is drained after each chunk. A timeout,
`WouldBlock` or zero progress is treated as a write stall. Plaintext uses the
same stall policy through its socket write timeout. A slow reader is therefore
closed and unsent reply bytes are discarded; a reader that continues making
progress is retained even when a large reply takes time to drain.

```mermaid
stateDiagram-v2
    [*] --> Ready
    Ready --> Reading: readable
    Reading --> Ready: complete request or WouldBlock
    Reading --> FrameDeadline: incomplete frame
    FrameDeadline --> Ready: more bytes arrive
    FrameDeadline --> Closed: assembly deadline expires
    Ready --> Writing: reply buffered
    Writing --> Ready: write progress
    Writing --> Stalled: no write progress
    Stalled --> Ready: write progress
    Stalled --> Closed: stall deadline expires
    Ready --> Closed: idle timeout or protocol error
    Closed --> [*]
```

On Linux, the managed fallback can install a 10 ms receive timeout before
switching the listening socket to blocking mode; if that setup fails it never
makes `accept` blocking and retains the nonblocking loop. Other platforms do
not use this Linux-specific accept-timeout optimisation. Across all modes,
handshake failures, deadline expiry, protocol errors and connection-local I/O
failures unregister the client; server and transport threads are joined rather
than detached.

## Operational guidance and focused coverage

Use Mio for the default Unix plaintext deployment. Select Tokio only when its
Unix-only, no-fixed-workers and no-filesystem-backed-ACL/audit/AOF constraints
are acceptable. Use fixed workers when an explicit managed worker count or
portable fallback is required. Tune `max_clients`, `max_frame_bytes`,
`idle_timeout`, `frame_assembly_timeout` and `write_stall_timeout` together:
increasing frame or reply capacity increases the exposure of each admitted
connection unless slow-reader shedding remains suitably short.

`tests/network_modes.rs` exercises fragmented, pipelined, blocked and pub/sub
sessions in Mio, Tokio and fixed-worker modes. `tests/native_tls.rs` covers
TLS 1.3, SNI, client certificates, OCSP capture and generation reload failure
retention. `tests/tls_write_stall.rs` verifies that a non-reading TLS peer is
shed while a progressing reader survives, in readiness and fixed-worker
configurations. `tests/transport_topology.rs` checks Tokio affinity inheritance,
remote worker pinning and the mixed-TLS thread topology.

For the downstream command/session sequence, see [request lifecycle](request-lifecycle.md).
