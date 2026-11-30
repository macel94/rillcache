---
type: architecture
title: Network frontends
description: How Rillcache accepts plaintext RESP and native TLS connections, chooses Mio, Tokio or managed worker execution, hands connections between reactors, bounds I/O, reloads TLS generations and shuts transport down without changing ownership or failure boundaries.
tags: [networking, mio, tokio, tls, backpressure]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-30T21:50:54.501Z
sources:
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-c3dea3a700b281662bc6753a
    resource: repo://src/server/accept.rs
  - id: openwiki-source-69ecfbcf3f50c54e935ee26e
    resource: repo://src/server/handoff.rs
  - id: openwiki-source-cee75ed2a6d71c1c027b379c
    resource: repo://src/server/ocsp.rs
  - id: openwiki-source-6547ad77aa21e207968c77ed
    resource: repo://src/server/ocsp/authentication.rs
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
generated: { by: "openwiki/0.9.0", at: "2026-11-30T21:50:54.501Z" }
---

# Network frontends

Rillcache has two independent TCP frontends: `--bind` carries plaintext RESP and
`--tls-bind` carries the same RESP session over native TLS. TLS is an additional
listener, not a replacement for plaintext, and neither listener is an HTTP or
replication endpoint. Once admitted, both paths use the common session and
command machinery.

## Listener and execution selection

The bind-time policy is deliberately conservative. On Unix, plaintext defaults
to the Mio readiness reactor. `--io-mode tokio` is an explicit opt-in and is
only eligible without fixed workers, append-only persistence, an ACL file, an
audit log or audit syslog. Fixed `worker_threads` selects the managed worker
frontend; it is also the portable or unsupported-readiness fallback. A plain
Mio deployment may explicitly select shared connection-owning reactors with
`socket_workers`; this partitions I/O ownership, not the keyspace.

```mermaid
flowchart TD
    Bind["Bind plaintext and optional TLS listeners"] --> Policy{"Bind-time policy"}
    Policy -->|"Unix default"| Mio["Mio readiness reactor"]
    Policy -->|"Explicit eligible Tokio"| Tokio["Current-thread Tokio runtimes"]
    Policy -->|"Fixed workers or fallback"| Pool["Managed worker lanes"]
    Mio --> Admit["Bounded admission and registration"]
    Tokio --> Admit
    Pool --> Admit
    Bind -->|"TLS configured"| TLSAccept["Dedicated TLS accept thread"]
    TLSAccept --> TLSWorkers["Per-client TLS workers"]
    TLSWorkers --> Admit
    Admit --> RESP["Shared RESP session loop"]
```

*Figure: bind-time selection of plaintext and TLS frontend execution paths.*

This diagram shows selection and hand-off into the shared protocol layer; it is
not an availability or fairness guarantee. The Mio policy is established in
`src/server.rs`; the Tokio eligibility predicate and topology are also decided
there (`src/server.rs#L809-L823`, `src/server.rs#L919-L983`).

Admission is live rather than a startup-only check. Mio and the managed path
send `-ERR max number of clients reached` before closing an over-limit plaintext
peer; Tokio makes the same bounded attempt, while TLS closes an over-limit peer
without a plaintext reply. A permit/registry entry is released on unregister,
including handshake failure, connection failure and worker shutdown.

## Mio reactor and ownership hand-off

The default Unix reactor uses edge-triggered readiness (epoll on Linux and
kqueue where supported). It accepts at most 64 sockets per pass and services at
most 256 runnable turns. Work remains queued until `WouldBlock`, so correctness
does not depend on receiving another readiness edge. Slot indices are reusable,
but selector tokens are monotonic and checked against the live slot; a stale
event cannot operate on a replacement connection (`src/server/reactor.rs#L1-L22`,
`#L101-L157`, `#L494-L524`).

With shared socket workers, the owner reactor is the only reactor that performs
ordinary data-backed work. A worker can execute only connection-local commands
such as `PING`, `ECHO` and `QUIT`; it migrates before transactions,
subscriptions, MONITOR, blocked or paused sessions, or data commands. The
transfer moves the socket, input/output buffers, session and pub/sub receiver;
the owner deregisters the old identity and registers a fresh selector token.
This changes the connection executor, not the data-owner boundary.

```mermaid
sequenceDiagram
    participant Kernel
    participant Worker as Worker reactor
    participant Owner as Owner reactor
    participant Data as Data owner
    Kernel->>Worker: Readiness for accepted socket
    Worker->>Worker: Run connection-local command
    Worker->>Owner: Transfer socket buffers session and pubsub receiver
    Owner->>Owner: Register fresh selector token
    Owner->>Data: Execute stateful or data command
    Data-->>Owner: Reply and session state
    Owner-->>Kernel: Flush under writable readiness
```

*Figure: a connection-local command may remain on its reactor, while stateful work is handed to the data owner.*

The sequence describes the ownership boundary, not parallel data execution.
The non-readiness fallback instead uses managed client workers. On small CPU
capacity hints, a busy client may briefly lend its socket to an existing worker;
quiet clients return to their blocking owners. The lease has one outstanding
loan, bounded channels, 50 microseconds on one CPU or 100 microseconds on small
multicore budgets, and a 100 ms maximum epoch. It is enabled only through
capacity hints up to four CPUs; two temporary coordinators require Linux to
report SMT disabled. These are scheduling hints, not CPU, latency, fairness or
scaling guarantees (`src/server.rs#L34-L46`, `src/server/handoff.rs#L1-L14`).

Fixed workers use nonblocking round-robin polling. A shared admission counter
covers active clients, queued clients and transfers; workers poll for at most a
50-microsecond active window after progress and do not renew it on empty scans.
The window is bounded polling, not readiness notification (`src/server/pool.rs#L1-L31`,
`src/server/pool.rs#L511-L524`).

## Tokio topology

Eligible plain Tokio uses current-thread runtimes and installs the data owner
locally on the accepting runtime, avoiding a synchronous storage hop for normal
commands. With TLS or multiple network runtimes, Rillcache instead uses one
external compatibility owner and a single bounded cold-I/O service. The service
has one queued job and one permit; it handles disk-capable or compatibility work
such as paused/blocked resumption and `ACL GENPASS`, while ordinary local
commands remain local. ACL-file configurations stay on the fallback because
ACL SAVE/LOAD hold the authorisation lock during filesystem I/O.

Runtime zero also accepts connections and preserves the launcher's affinity.
Only remote current-thread runtimes attempt affinity within the inherited CPU
set, and failure to pin is non-fatal. This is N network runtimes plus one
separately accounted cold-service thread, not an extra accept runtime
(`src/server/tokio_io.rs#L261-L378`, `#L379-L435`).

Tokio routes admitted sockets through bounded lanes without dropping a pending
socket merely because another lane is full. Client tasks are joined. Shutdown
stops acceptance and controls first, joins tasks and remote lanes, drains the
cold service and then joins it; transport-task panics become server errors,
whereas connection-local I/O errors close only that session.

## Native TLS

`--tls-bind` creates a separate nonblocking listener. Each accepted socket is
made blocking before a `rillcache-tls-client` worker performs the handshake.
Rustls is configured for TLS 1.3 only. PEM certificate and key files support
SNI identities; an optional PEM CA and CRL enable client-certificate
verification. With no configured SNI identities, any SNI name uses the default
identity; once identities are configured, the name is matched case-insensitively
and an unknown name is rejected rather than falling back to the default. A
fingerprint mapping can attach an enabled ACL user, and a missing or unmapped
certificate is rejected when mapping is configured. The handshake completes
before the shared RESP loop and has its own `tls_handshake_timeout`; established
connections then receive idle and bounded write-stall timeouts. The configured
handshake timeout defaults to 5 seconds; it is an absolute phase deadline,
including rustls work that can complete from already-buffered bytes
(`src/server.rs#L431-L445`, `src/server/tls.rs#L318-L358`).

```mermaid
sequenceDiagram
    participant Listener as TLS listener
    participant Client as TLS worker
    participant Rustls
    participant RESP as RESP session
    Listener->>Client: Accept socket and register client
    Client->>Rustls: Load current generation and handshake
    alt Timeout or certificate mapping failure
        Rustls-->>Client: Error
        Client->>Client: Unregister and close
    else Successful handshake and identity
        Rustls-->>Client: Encrypted stream
        Client->>RESP: Enter shared session loop
        RESP-->>Client: Bounded encrypted replies
    end
```

*Figure: native TLS validation completes before the encrypted stream enters the shared RESP loop.*

The diagram covers handshake failure and successful entry to RESP; it does not
claim that TLS improves availability or admission fairness.

A reload trigger is checked when a handshake starts. Rillcache builds the full
certificate, SNI, OCSP and client-mapping generation before atomically publishing
it. A failed build retains the previous valid generation; established
connections retain the generation they already captured. Certificate mappings
are validated against enabled ACL users. Configuration accepts at most 128 SNI
identities and 4,096 certificate-to-user mappings; TLS certificate, key, CA,
CRL and mapping files are each bounded to 1 MiB
(`src/server.rs#L500-L550`, `src/server/tls.rs#L69-L91`, `src/server/tls.rs#L279-L371`).

OCSP is read from the configured file; the server does not fetch status from
an OCSP responder. Input is bounded to 1 MiB and must be a successful
`id-pkix-ocsp-basic` response. The parser scans at most 256 `SingleResponse`
entries, although issuer authentication requires exactly one entry matching the
served leaf and issuer. Every response must be `good`, have acceptable
`producedAt` and `thisUpdate`, and provide an unexpired `nextUpdate`; malformed,
revoked, unknown, stale or freshness-indeterminate staples reject the generation.
`tls-require-ocsp` requires a staple for the default and every SNI identity.
These checks do not replace the client's certificate-ID binding check
(`src/server/ocsp.rs#L1-L22`, `#L55-L91`, `#L160-L245`,
`src/server/tls.rs#L699-L716`).

## Bounded I/O and failure behaviour

All frontends bound input, output and inactivity. If an incomplete RESP frame
exceeds `max_frame_bytes`, the connection receives
`-ERR Protocol error: request frame limit exceeded` and closes. An incomplete
frame uses `frame_assembly_timeout`; idle connections use `idle_timeout`; a
pending reply uses `write_stall_timeout`, capped by `idle_timeout` where the
transport applies both. Complete buffered requests are processed before
inactivity checks, and a completed frame clears its assembly deadline.

Plain readiness and fixed-worker clients track write progress and close a
non-reading peer after the stall deadline. Tokio writes in 64 KiB chunks with a
per-progress timeout. TLS feeds rustls in 8 KiB plaintext chunks and drains
encrypted output after each chunk; `WouldBlock`, timeout or zero progress is a
stall, while successful progress clears it. A progressing reader is retained
even
when a large reply takes time; a stalled reader is closed and unsent bytes are
discarded (`src/server/pool.rs#L82-L190`, `src/server/tokio_io.rs#L637-L666`,
`src/server/tls.rs#L575-L629`).

```mermaid
stateDiagram-v2
    [*] --> Ready
    Ready --> Reading: readable
    Reading --> Ready: complete request or WouldBlock
    Reading --> FrameDeadline: incomplete frame
    FrameDeadline --> Closed: assembly deadline expires
    FrameDeadline --> Ready: more bytes arrive
    Ready --> Writing: reply buffered
    Writing --> Ready: write progress
    Writing --> Stalled: no write progress
    Stalled --> Ready: write progress
    Stalled --> Closed: stall deadline expires
    Ready --> Closed: idle timeout or protocol error
    Closed --> [*]
```

*Figure: transport-local frame, idle and write-stall states and their close paths.*

The state machine shows transport-local deadlines; it does not promise hard
real-time scheduling. On Linux the managed fallback installs a 10 ms receive
timeout before switching the listener to blocking accept. If setup fails, it
keeps nonblocking accept; other platforms do not use this optimisation
(`src/server/accept.rs#L1-L39`, `#L42-L106`).

## Shutdown and focused coverage

Shutdown stops admission, closes registered controls, drains or force-closes
clients after the bounded drain interval, and joins client, network, TLS and
cold-service threads. A journal flush remains an outer server boundary when
append-only persistence is enabled. Panics and worker exits are reported rather
than silently detached (`src/server.rs#L1133-L1161`, `#L1318-L1360`,
`src/server/tokio_io.rs#L408-L435`).

Use Mio for the supported default Unix plaintext deployment. Use Tokio only when
its explicit opt-in and filesystem-backed configuration constraints are
acceptable; use fixed workers when a managed worker count or portable fallback
is required. Tune `max_clients`, `max_frame_bytes`, `idle_timeout`,
`frame_assembly_timeout` and `write_stall_timeout` together. None of these
settings supplies an unsupported fairness, availability or total-memory
promise.

Focused tests cover the boundaries rather than benchmark assumptions:

- `tests/network_modes.rs` exercises fragmented and pipelined RESP, live
  connection limits, blocked and pub/sub sessions across Mio, Tokio and fixed
  workers.
- `tests/native_tls.rs` covers TLS 1.3, SNI, client certificates, OCSP capture,
  handshake limits and generation reload retention.
- `tests/tls_write_stall.rs` checks that a non-reading TLS peer is shed while a
  progressing reader survives.
- `tests/transport_topology.rs` checks Tokio affinity inheritance, remote pinning
  and the mixed-TLS thread topology.
- `tests/frame_assembly_deadline.rs` verifies incomplete-frame deadlines and
  complete-buffer precedence.

For command and session sequencing, see [request lifecycle](request-lifecycle.md).
