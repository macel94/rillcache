---
type: architecture
title: Network frontends
description: How Rillcache accepts plaintext and TLS connections, selects Mio, Tokio or fixed-worker transport, hands sessions to the data owner, and sheds work under backpressure or deadlines.
tags: [networking, mio, tokio, tls, ocsp, backpressure]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T13:56:47.521Z
sources:
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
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
generated: { by: "openwiki/0.9.0", at: "2026-11-29T13:56:47.521Z" }
---

# Network frontends

Rillcache has one command engine but several transport arrangements. `--bind`
serves plaintext and `--tls-bind` adds a separate TLS listener; the addresses
must be distinct. Startup selects the I/O implementation and the owner of
`Data`, while the protocol/session code remains shared.

## Plaintext selection and acceptance

On Unix, the default non-fixed-worker path is the Mio readiness reactor. Tokio is
selected only by the explicit `--io-mode tokio` option. Fixed `--threads N`
selects the portable worker-pool path. All paths bound admission with
`max_clients`; Mio and the fallback path can write
`-ERR max number of clients reached` before closing an over-capacity peer.

```mermaid
flowchart TD
    Bind["Bind plaintext listener"] --> Select{"Transport policy"}
    Select -->|"Mio"| Events["Poll readiness events"]
    Select -->|"Tokio"| Runtime["Accept on current-thread runtime"]
    Select -->|"fixed threads"| Lanes["Admit to bounded worker lanes"]
    Events --> Queue["Queue validated connection token"]
    Queue --> Turns["Service at most 256 runnable turns"]
    Runtime --> Tasks["Run bounded client tasks"]
    Lanes --> Turns
    Turns --> RESP["RESP parse and command execution"]
    Tasks --> RESP
    RESP --> Flush["Flush replies and re-arm writable interest"]
    Flush --> Queue
```

This shows the selected plaintext acceptance paths and their common RESP work.

The Mio reactor uses edge-triggered readiness but retains unfinished work in a
runnable queue until `WouldBlock`. Each pass accepts at most 64 sockets and
services at most 256 runnable turns. Slots are recycled, whereas selector tokens
are monotonic and checked against the live slot, preventing a stale event from
acting on a replacement connection. The listener remains ready after a bounded
accept batch so an undrained kernel queue is revisited.

Each client has bounded input and output buffers. A pass processes a bounded
command/output quantum, flushes before reading more, and enables writable
interest only while output remains. A slow reader therefore cannot make the
reactor consume unlimited input. A partial RESP frame has its own assembly
deadline; a complete buffered request is processed before deadline checks. Tests
exercise this ordering across Mio, Tokio and fixed-worker modes.

## Socket workers and owner migration

On Unix without fixed workers, the plain-Mio socket-worker count defaults to one;
an explicit `socket_workers` value is limited to 1 through 16. In the plain-Mio
policy, append-only persistence, an ACL file, an audit log or syslog sink, or a
TLS listener selects one socket worker so the external/bridge owner remains
available. TLS still has its own accept worker, and Tokio mixed transport uses
its compatibility owner rather than becoming a Mio socket-worker topology.

The first reactor installs the owner-local `ShardExecutor`. Worker reactors run
only connection-local `PING`, `ECHO` and `QUIT`. Before a transaction,
subscription, monitor, blocked, paused or data command, the worker transfers the
socket, buffers, session and pub/sub receiver to the owner, which registers a
fresh selector token. This is migration, not a copied second keyspace owner.

```mermaid
sequenceDiagram
    participant Kernel
    participant Worker as Worker reactor
    participant Owner as Owner reactor
    participant Data as Data owner
    Kernel->>Worker: Readiness for accepted socket
    Worker->>Worker: Run bare PING ECHO QUIT locally
    Worker->>Owner: Transfer socket buffers session and pubsub receiver
    Owner->>Owner: Register fresh token and drain inbox
    Owner->>Data: Execute first data or stateful command
    Data-->>Owner: Reply and session state
    Owner-->>Kernel: Flush reply under writable readiness
```

This sequence shows the boundary between connection-local work and the ordinary
data owner. Shutdown stops acceptance, joins workers and reports join failures;
TLS and the transport runtime are joined rather than detached.

## Tokio frontend

The plain Tokio frontend is available on Unix only without fixed workers,
append-only persistence, an ACL file, an audit log or audit syslog, and only when
`io_mode` is `Tokio`. Plain Tokio uses one current-thread runtime with `Data`
installed locally. Mixed TLS compatibility instead publishes an external owner;
there are N current-thread network runtimes plus one separately joined cold
service, not an extra accept runtime. Runtime zero preserves launcher affinity;
remote workers may attempt distinct per-worker affinity within the inherited
cpuset. The topology tests cover both this affinity contract and mixed TLS
thread accounting.

The cold service has a one-job channel and one semaphore permit. It handles ACL
`GENPASS`, paused/blocked resumption and maintenance that may touch disk, keeping
that cold work away from network runtimes. Shutdown stops acceptance, joins
client tasks and network lanes, drains cold work, and joins the cold thread.

## TLS handshake, OCSP and reload

`--tls-bind` creates a second listener. Its accept loop admits a socket and a
per-client TLS worker performs the rustls handshake before entering the ordinary
RESP loop. The server configuration permits TLS 1.3 only, loads a PEM
certificate chain and private key, and supports configured SNI identities. A
client CA enables mutual TLS; a configured fingerprint-to-user mapping must name
an enabled ACL user. The handshake has its own deadline, and failure or timeout
unregisters the client.

```mermaid
flowchart TD
    Accept["Accept TLS socket"] --> Handshake{"TLS 1.3 handshake before deadline"}
    Handshake -->|"failure or timeout"| Close["Close and unregister"]
    Handshake -->|"success"| Verify{"Optional client certificate mapping"}
    Verify -->|"missing or unmapped"| Reject["Reject and unregister"]
    Verify -->|"valid or not configured"| RESP["Enter ordinary RESP loop"]
    RESP --> Reply["Write encrypted reply"]
    Reply --> Stall{"Write progress within deadline?"}
    Stall -->|"yes"| RESP
    Stall -->|"no"| Close
```

This distinguishes handshake failure, certificate identity checks and
post-handshake write-stall handling.

An OCSP file is bounded and must be a valid DER sequence. The semantic validator
requires a successful `id-pkix-ocsp-basic` response, only `good` certificate
statuses, non-future `producedAt` and `thisUpdate` values within clock skew, and
an unexpired `nextUpdate` for every response. Revoked, unknown, malformed,
stale or freshness-indeterminate staples refuse TLS generation; certificate
`certID` binding remains the client's check. `--tls-require-ocsp` additionally
requires an OCSP file for the default and every SNI identity.

A reload trigger is checked when a new handshake begins. A changed trigger builds
and atomically publishes a complete identity, OCSP and client-mapping generation;
a failed build retains the last valid generation. Existing connections retain
their established generation, while later handshakes use the new one. Focused
native-TLS tests cover certificate/SNI rotation, invalid-generation retention,
OCSP capture, CRL and client-certificate mapping reloads.

After the handshake, read idleness uses `idle_timeout`. A pending TLS write uses
the configured `write_stall_timeout`, capped by `idle_timeout`; a non-reading
peer is closed once that deadline elapses, even if its read-idle deadline is much
longer. Successful write progress clears the stall state. The same bounded
write-stall rule applies to plaintext; closing sheds unsent reply bytes and
releases admission.

## Backpressure, deadlines and operations

The failure order is bounded admission, bounded buffering, then connection-local
shedding. Input reaching `max_frame_bytes` gets the protocol frame-limit error
and closes. A partial frame starts the frame-assembly clock; inactivity alone
uses `idle_timeout`; blocked output uses `write_stall_timeout`. Already-buffered
complete commands and replies are serviced before inactivity checks, so scheduler
delay does not discard valid work.

```mermaid
stateDiagram-v2
    [*] --> Ready
    Ready --> Reading: readable
    Reading --> Ready: complete request or WouldBlock
    Reading --> FrameDeadline: incomplete frame
    FrameDeadline --> Ready: more bytes arrive
    FrameDeadline --> Closed: assembly deadline expires
    Ready --> Writing: reply buffered
    Writing --> Ready: write makes progress
    Writing --> Stalled: WouldBlock arms stall clock
    Stalled --> Ready: write makes progress
    Stalled --> Closed: stall deadline expires
    Ready --> Closed: idle timeout or protocol error
    Closed --> [*]
```

This summarises the independent frame, idle and write-stall failure paths.

Operationally, choose Mio for the general Unix readiness path, Tokio only when
its configuration constraints are acceptable, and fixed lanes when an explicit
portable worker count is required. Tune `max_clients`, frame limits, idle and
assembly timeouts, and the write-stall timeout together: increasing a frame or
reply limit without considering slow-reader shedding increases per-connection
resource exposure. Shutdown is joined, and the transport half therefore
completes before the command lifecycle described in [request lifecycle](request-lifecycle.md).
