---
type: architecture
title: Network frontends
description: How Rillcache accepts plaintext and TLS connections, schedules readiness work, migrates sessions to the data owner, and sheds work under backpressure or deadlines.
tags: [networking, mio, tokio, tls, reactors, backpressure]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T10:44:47.088Z
sources:
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-69ecfbcf3f50c54e935ee26e
    resource: repo://src/server/handoff.rs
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
  - id: openwiki-source-3db94691943bea6f6ca8fe88
    resource: repo://tests/tls_write_stall.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T10:44:47.088Z" }
---

# Network frontends

Rillcache has one command engine but several transport arrangements. Startup policy
selects the listener implementation, the owner of `Data`, and the lifecycle used
to stop client I/O. Plaintext and TLS listeners are separate: `--bind` serves
plaintext and `--tls-bind` adds a TLS listener, with distinct addresses required.

## Plaintext selection and acceptance

On Unix, the default non-fixed-worker path is the Mio readiness reactor. `IoMode`
defaults to `Mio`; `--io-mode tokio` is an explicit opt-in for the supported
Tokio configuration. Fixed `--threads N` selects the portable lane pool instead.
The server always bounds admission with `max_clients`; an over-capacity plaintext
peer receives `-ERR max number of clients reached` when it can still be written,
then is closed.

```mermaid
flowchart TD
    Bind["Bind plaintext listener"] --> Select{"Transport policy"}
    Select -->|"Mio"| Events["Poll readiness events"]
    Select -->|"Tokio"| Runtime["Accept on current-thread runtime"]
    Select -->|"fixed threads"| Lanes["Admit to bounded worker lanes"]
    Events --> Queue["Queue validated connection token"]
    Queue --> Turns["Service at most 256 runnable turns"]
    Runtime --> Tasks["Spawn bounded client task or route lane"]
    Lanes --> Turns
    Turns --> RESP["RESP parse and command execution"]
    Tasks --> RESP
    RESP --> Flush["Flush replies and re-arm writable interest"]
    Flush --> Queue
```

This diagram shows the mutually selected plaintext acceptance paths and their common RESP work.

The Mio reactor uses edge-triggered readiness, but does not depend on another edge
for unfinished work. It keeps connections in a runnable queue until a read/write
operation returns `WouldBlock`; each pass accepts at most 64 sockets and services
at most 256 queued turns. Connection slots are recycled, while selector tokens are
monotonic and validated against the live slot, so a stale queued event cannot act
on a replacement connection. The listener remains considered ready after a
bounded accept batch so an un-drained kernel queue is revisited.

Each client has bounded input and output buffers. A pass processes a bounded
command/output quantum (one reply may cross the soft output chunk), flushes before
reading more, and enables writable interest only while output remains. Thus a
slow reader cannot make the reactor continue consuming unlimited input. The
frame limit is separate from the frame-assembly deadline: a partial frame is
closed when its configured assembly deadline expires, while a complete buffered
request is processed before that deadline is applied. This is also true when a
client is paused or blocked; the focused deadline tests cover Mio, Tokio, and
fixed-worker modes.

## Socket workers and owner migration

On Unix without fixed workers, plain Mio socket workers default to one. The
explicit `socket_workers` value is validated from 1 to 16, but append-only
persistence, an ACL file, an audit sink, or TLS forces one reactor because those
paths require the external/bridge owner. More socket workers add accept and local
command capacity; they do not partition the keyspace.

The first reactor installs the owner-local `ShardExecutor`. Worker reactors execute
only connection-local `PING`, `ECHO`, and `QUIT`. Before a transaction,
subscription, monitor, blocked, paused, or data command is attempted, the worker
moves the socket, buffers, session, and pub/sub receiver to the owner reactor; the
owner registers it with a fresh selector token. The connection is therefore
migrated, not copied into a second keyspace owner.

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

This sequence shows the boundary between connection-local work and the single ordinary data owner.

Shutdown sets the shared stop flag, stops acceptance, drains or force-closes
clients at the deadline, joins every socket worker, and reports the first join
failure. The separate multi-owner router is an opt-in execution path, not a
consequence of increasing `socket_workers`; see [ownership and sharding](ownership-and-sharding.md).

## Tokio frontend

The plain Tokio frontend is available on Unix only when there is no fixed worker
count, append-only persistence, ACL file, audit log, or audit syslog, and when
`io_mode` is `Tokio`. In the plain case one current-thread runtime accepts and
serves clients with `Data` installed locally, so ordinary commands do not cross a
bridge. Tokio's compatibility arrangement for mixed TLS or multiple network
runtimes uses an external owner instead.

Tokio keeps disk-capable cold work away from network runtimes. A separately joined
cold-service thread receives at most one queued job and has one semaphore permit;
it handles ACL `GENPASS`, paused/blocked resumption, and maintenance operations
that may touch disk. Network runtimes are current-thread runtimes: runtime zero
preserves launcher affinity, while remote workers may attempt per-worker
affinity. Shutdown stops acceptance, joins client tasks and network lanes, drains
cold work, then joins the cold thread.

## TLS acceptance and session handoff

`--tls-bind` creates a second listener. The accept loop admits a socket, then a
per-client TLS thread performs the rustls handshake before entering the ordinary
RESP client loop. The server configuration permits TLS 1.3 only, loads a PEM
certificate chain and private key, and can select up to the configured SNI
identities. A client CA enables mutual TLS; certificate-to-user mappings are
checked against enabled ACL users. The handshake has its own deadline, so a peer
that does not complete it does not consume a client indefinitely.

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

This flow distinguishes handshake failure, optional certificate identity checks, and post-handshake write-stall handling.

After the handshake, read idleness uses `idle_timeout`. A pending TLS write uses
the configured `write_stall_timeout`, capped by `idle_timeout`; a non-reading peer
is closed once that stall deadline elapses, even if its read-idle deadline is much
longer. A reader that continues making write progress is retained. The same
write-stall rule is applied by the plaintext client poller: the stall clock starts
when a nonblocking flush would block and is cleared by progress. Closing sheds
unsent reply bytes and releases admission, rather than waiting for the peer.

TLS-owned state is kept independent of a reactor-owned local store: a TLS listener
forces the shared external owner, and TLS connections do not use the busy-client
lease path. Reloading a configured TLS generation affects later handshakes while
active connections continue with their established generation.

## Backpressure, deadlines, and operations

The important failure order is bounded admission, bounded buffering, then
connection-local shedding. Input reaching `max_frame_bytes` gets the protocol
frame-limit error and closes. A partial RESP frame starts the frame-assembly
clock; inactivity alone uses `idle_timeout`; a blocked output uses
`write_stall_timeout`. Already-buffered complete commands and replies are serviced
before an inactivity check, so scheduler delay does not discard valid work.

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

This state flow summarises the independent frame, idle, and write-stall failure paths.

Operationally, choose Mio for the general Unix readiness path, Tokio only when its
configuration constraints are acceptable, and fixed lanes when an explicit
portable worker count is required. Tune `max_clients`, frame limits, idle and
assembly timeouts, and the write-stall timeout together: increasing a frame or
reply limit without considering slow-reader shedding increases per-connection
resource exposure. Shutdown is joined rather than detached; the transport half
therefore completes before the command lifecycle described in [request lifecycle](request-lifecycle.md).
