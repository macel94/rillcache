---
type: architecture
title: Request lifecycle
description: Trace a request from socket acceptance through bounded framing, session policy, owner execution, ordered replies, persistence and publication, and close or failure handling.
tags: [request-path, resp, sessions, dispatch, ownership, ordering]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T13:51:26.449Z
sources:
  - id: openwiki-source-ccfe8cc4504f25c304787a46
    resource: repo://src/engine.rs
  - id: openwiki-source-39b0609b5d3153459fb6d632
    resource: repo://src/engine/bridge.rs
  - id: openwiki-source-ad8899f1c7d3f26ff3767f9f
    resource: repo://src/engine/dispatch/mod.rs
  - id: openwiki-source-350cb0ce838ab0c30fe785a9
    resource: repo://src/engine/journal.rs
  - id: openwiki-source-1873045dd0db32850e322c32
    resource: repo://src/engine/owner_actor.rs
  - id: openwiki-source-74d568dc47e4ce6770c164e9
    resource: repo://src/engine/router.rs
  - id: openwiki-source-0f462242e3ff3eed32ba938e
    resource: repo://src/frame_deadline.rs
  - id: openwiki-source-b138603b71267515f1605cc6
    resource: repo://src/protocol.rs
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
  - id: openwiki-source-24a66ac673c5f61cbcd03906
    resource: repo://src/session/dispatch.rs
  - id: openwiki-source-bf6cda76234f60dd7eecaa7f
    resource: repo://src/session/mod.rs
  - id: openwiki-source-37f17626b3a21801ddbbcf46
    resource: repo://src/session/observability_tests.rs
  - id: openwiki-source-cf4980b5015623603aeae602
    resource: repo://src/session/reply.rs
  - id: openwiki-source-48b67f530493343084c06f5f
    resource: repo://tests/core_dispatch.rs
  - id: openwiki-source-b02c1992776a5de81c5a8eb9
    resource: repo://tests/frame_assembly_deadline.rs
  - id: openwiki-source-0bc71f0932833b3c08525798
    resource: repo://tests/protocol_fuzz.rs
  - id: openwiki-source-ffeb9f2d8f9cde98f744eef4
    resource: repo://tests/xadd_journal_delta.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T13:51:26.449Z" }
---

# Request lifecycle

Rillcache keeps connection policy with `Session` and data ownership with an
`Execution` implementation. Frontends own socket buffers and framing; parsed RESP
arguments normally borrow from those buffers, while every hand-off to an owner copies
arguments into owned storage. This boundary prevents borrowed network data and
thread-confined `Data` from crossing an owner boundary.

## End-to-end path

```mermaid
sequenceDiagram
    participant Client
    participant Frontend as Socket frontend
    participant Parser
    participant Session
    participant Router as Owner router
    participant Owner as Owner actor
    participant Journal
    participant Notifier
    participant Output
    Client->>Frontend: socket bytes
    Frontend->>Parser: bounded buffered input
    alt incomplete frame
        Parser-->>Frontend: need more bytes
        Frontend->>Frontend: retain suffix and assembly deadline
    else malformed frame
        Parser-->>Frontend: ProtocolError
        Frontend->>Output: protocol error reply
        Output-->>Client: flush error then close
    else complete command
        Parser->>Session: borrowed arguments
        Session->>Session: admission, pause, auth, ACL and session gates
        alt local or connection command
            Session->>Session: transaction, blocking, pubsub or control work
        else deferred owner command
            Session->>Router: copy arguments and submit bounded batch
            Router->>Owner: owned request
            Owner-->>Router: owned reply or owner failure
            Router-->>Session: fill original pipeline slot
        else synchronous owner turn
            Session->>Router: bounded request and reply hop
            Router->>Owner: execute command
            Owner->>Journal: capture and append mutation records
            Owner->>Notifier: publish after append
            Owner-->>Router: RESP2 reply
            Router-->>Session: reply bytes
        end
        Session->>Session: RESP3 conversion and reply suppression
        Session->>Output: append in request order
        Output-->>Client: bounded flush
    end
```

*The sequence shows ownership moving from the socket frontend to the session and then to an owner executor, with replies returning through the session-owned output buffer.*

This sequence distinguishes parsing failure, connection-local work, deferred owner
work, persistence, publication and output. A protocol error is connection-fatal;
authentication, ACL, overload, command and journal errors are command replies. An
owner or router failure is fail-stop: pending deferred slots become internal-store
errors and the store is poisoned rather than retried against possibly partial state.

The principal deferred-run states are:

```mermaid
stateDiagram-v2
    [*] --> Reading
    Reading --> Reading: incomplete frame
    Reading --> Dispatching: complete frame
    Reading --> Closing: protocol error or partial EOF
    Dispatching --> LocalReply: connection-local or excluded command
    Dispatching --> Deferred: owner hand-off accepted
    Dispatching --> OwnerTurn: synchronous owner execution
    Deferred --> Deferred: wait or bounded admission full
    Deferred --> OrderedReply: next contiguous slot completed
    OwnerTurn --> OrderedReply: owner reply or command error
    LocalReply --> OrderedReply
    OrderedReply --> Reading: output drained and connection open
    OrderedReply --> Closing: Action Close or owner failure
    Closing --> [*]: output drained or shutdown deadline expires
```

*The states describe the connection's read, dispatch, deferred completion, output, and close ownership transitions.*

The state machine describes connection lifecycle, not individual command semantics:
`Action::Close` stops new commands, while already queued output is still drained when
the frontend can do so.

Ownership boundaries are deliberate: the frontend owns socket input, incomplete-frame
deadlines, pipeline slots, output bytes, and transport close; `Session` owns identity,
transaction, subscription, blocking, pause, protocol, and reply-mode state; the router
owns admission, partition classification, bounded mailboxes, and ordering metadata; an
owner executor owns thread-confined `Data`, journal capture, and notification commit.
Only owned argument and reply buffers cross the session/router/owner boundary
([`src/session/mod.rs`](../../src/session/mod.rs#L126-L183), [`src/engine/router.rs`](../../src/engine/router.rs#L1-L28), [`src/engine/bridge.rs`](../../src/engine/bridge.rs#L333-L418)).

## Acceptance, framing and transport

A readiness event is turned into a live connection only after the server accepts the
socket, creates a `Session`, records the peer address, registers the client, installs a
bounded input buffer and acquires an admission permit. The reactor registers the
socket for readable interest and queues it for service; later writable interest is
added only while the output buffer is non-empty. Detach removes the readiness token
and unregisters the client, so the permit and pub/sub registration are released with
the connection ([`src/server/reactor.rs`](../../src/server/reactor.rs#L171-L210), [`src/server/reactor.rs`](../../src/server/reactor.rs#L334-L369)).

`dispatch_request` parses one RESP array of non-null bulk strings or one Redis inline
command. RESP argument slices borrow from the input buffer; inline decoding owns token
bytes only for the callback. Advertised lengths are checked before payload use, and
frame, bulk and argument limits are enforced. Defaults are a 2 MiB frame, 1 MiB bulk
strings and a frame-derived argument cap. A complete command invokes its callback once
and returns exactly the bytes consumed, leaving later pipelined commands untouched
([`src/protocol.rs`](../../src/protocol.rs#L8-L126)). The parser accepts RESP arrays of
non-null bulk strings and Redis inline lines; inline quoting and escapes create
short-lived owned tokens, whereas canonical one-argument `PING` takes a guarded
exact-frame fast path. The engine then keeps command-family routing inside
`src/engine/dispatch/mod.rs`; its `Action` result is the control signal consumed by
the session and frontend rather than a second reply protocol
([`src/protocol.rs`](../../src/protocol.rs#L76-L132), [`src/engine/dispatch/mod.rs`](../../src/engine/dispatch/mod.rs#L1-L67)).

Frontends retain an incomplete suffix and attach a frame-assembly deadline; they do
not execute a partial command. The multi-owner reactor processes at most its run
quantum, removes consumed commands from the socket buffer, and retains deferred
replies in pipeline slots. Its `BatchRun` maps owner batches back to original request
positions, so completion can be polled without blocking other clients
([`src/server/multi.rs`](../../src/server/multi.rs#L1-L151), [`src/server/multi.rs`](../../src/server/multi.rs#L302-L455)).
The ordinary reactor applies the same one-frame contract, while the Tokio frontend
caps reads at 16 KiB, command passes at 64 commands and output passes at 64 KiB. Tokio
cold work obtains a single permit before copying the request and session state; it is
not sent to an unbounded blocking queue ([`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L14-L22), [`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L157-L223)).

Output is flushed before a frontend accepts more work when output is pending. Blocked,
paused, subscribed and monitored sessions use their dedicated polling paths. EOF with
an incomplete command produces an unexpected-end protocol error; EOF after complete
commands is teardown, not a synthetic command result. Frame deadlines are checked by
maintenance as well as socket activity, so a silent partial frame releases client
admission. Complete buffered requests do not inherit an assembly deadline after their
frame is finished ([`src/server/multi.rs`](../../src/server/multi.rs#L431-L455), [`src/server/reactor.rs`](../../src/server/reactor.rs#L524-L557), [`tests/frame_assembly_deadline.rs`](../../tests/frame_assembly_deadline.rs#L49-L203)).

## Session policy and dispatch

`Session::execute_on` records the client activity path and applies overload admission
before ordinary command recording or execution. AUTH, HELLO and QUIT are handshake
exemptions from command-budget rejection. The common path then applies pause handling,
observation, authentication and ACL authorization. Unauthenticated commands return
`NOAUTH`; ACL failures return `NOPERM` and dirty an active `MULTI`. RESP2 subscribers
are restricted to subscription commands, PING, QUIT and RESET. `RESET` clears
connection state before the normal authentication path ([`src/session/mod.rs`](../../src/session/mod.rs#L126-L347), [`src/session/dispatch.rs`](../../src/session/dispatch.rs#L139-L229)).

Connection-local state includes `MULTI` queueing and `EXEC`, blocking registration and
wakeups, pub/sub subscriptions and delivery, monitoring, pause state, `SHUTDOWN`, and
connection controls. A worker-local fast path is limited to eligible PING, ECHO and
QUIT and requires no transaction, subscription, blocking, pause, security or enabled
observer path. These exclusions are semantic: deferring them could detach queued
transaction state, lose wakeups or subscription delivery, or bypass accounting and
observer epilogues ([`src/session/mod.rs`](../../src/session/mod.rs#L151-L183), [`src/session/dispatch.rs`](../../src/session/dispatch.rs#L19-L131)).

The store emits RESP2. In RESP3 mode the session parses reply boundaries recursively
and converts nulls, arrays and scalars without searching payload bytes. Hash-pair and
`EXEC` conversions are command-aware and preserve nested framing. `CLIENT REPLY OFF`
remains off; `SKIP` suppresses one command and then returns to `On`. Suppression
removes only output, not state changes or accounting ([`src/session/dispatch.rs`](../../src/session/dispatch.rs#L400-L457), [`src/session/reply.rs`](../../src/session/reply.rs#L1-L120)).

## Owner execution and hand-off

The compatibility bridge puts copying inside a capacity-one admission lock. It copies
borrowed arguments, sends an owned closure through a synchronous channel, then copies
reply bytes back. Submission, receive or owner-thread failure sets `owner_failed`,
requests shutdown and returns the operation's failure fallback; it does not continue
data service ([`src/engine/bridge.rs`](../../src/engine/bridge.rs#L301-L430)).

Multi-owner routing classifies commands by key ownership. Single-owner commands make
one owned request/reply hop. Cross-owner operations reserve participants in increasing
owner order, fence data turns, execute against bounded scratch state, and transplant
only written keys. Owner actors keep `Data` thread-confined; a reservation moves
through grant, decision and apply before release. A failed scoped operation marks the
owner failed and requests shutdown ([`src/engine/router.rs`](../../src/engine/router.rs#L1-L28), [`src/engine/owner_actor.rs`](../../src/engine/owner_actor.rs#L238-L335)).

Deferred execution is narrower than ordinary execution. It rejects transactions,
subscriptions, monitoring, blocking, pause state, latency and commandstats, excludes
connection/control commands, requires `store.can_defer`, and only copies once the
owner hand-off is admitted. A full deferred lane returns commands for retry without
another copy ([`src/session/dispatch.rs`](../../src/session/dispatch.rs#L63-L131), [`src/session/dispatch.rs`](../../src/session/dispatch.rs#L354-L398), [`src/engine/router.rs`](../../src/engine/router.rs#L128-L156)).

Each connection has at most one active deferred run. Same-owner commands are grouped
into bounded byte batches and every batch is polled rather than blocking the reactor.
Reply slots retain original pipeline positions; emission stops at the first incomplete
slot, then releases the contiguous prefix and appends the synchronous tail. Deferred
slowlog timing begins before hand-off, including queue and owner-hop time. Submission
or completion failure fills pending slots with `-ERR internal store error`, poisons the
store and closes the connection ([`src/server/multi.rs`](../../src/server/multi.rs#L40-L151), [`src/server/multi.rs`](../../src/server/multi.rs#L481-L610)).

## Persistence and publication

Persistence is an owner-side effect of a successful mutation, not a frontend step. The
owner captures changes and lifecycle events, builds journal records, and appends them
before publishing lifecycle or keyspace notifications. A data-borrow or journal-lock
failure changes the command reply to an internal journal error and suppresses
publication; append failure similarly replaces the reply and publishes nothing. Idle
maintenance eviction has a separate journal path. An append is not automatically an
`fsync` guarantee: durability follows the configured journal policy. The capture
also chooses compact deltas where supported: plain `XADD` records the appended
entry rather than re-encoding the whole stream, while replay restores the full
stream ([`src/engine/journal.rs`](../../src/engine/journal.rs#L1686-L1870), [`src/engine/journal.rs`](../../src/engine/journal.rs#L2355-L2360), [`tests/xadd_journal_delta.rs`](../../tests/xadd_journal_delta.rs#L1-L95)).

## Backpressure, close and shutdown

Reply conversion and suppression occur before the output stream is finalized. Frontends
stop accepting additional work while output or deferred work is pending, flush queued
bytes, and retain already-consumed pipeline replies even if a later suffix is invalid.
Connection removal unregisters the client and releases admission capacity. During server
shutdown the reactor stops accepting clients, drains admitted connections until the
configured client-drain deadline, then force-closes the remainder
([`src/server.rs`](../../src/server.rs#L1608-L1715), [`src/server/multi.rs`](../../src/server/multi.rs#L650-L720)).

## Focused tests

- `tests/core_dispatch.rs` verifies authentication and ACL ordering, RESP3 null and
  binary-safe framing, transaction queue/`EXEC` order, and distinct RESP2/RESP3
  subscriber paths ([`tests/core_dispatch.rs`](../../tests/core_dispatch.rs#L1-L122)).
- `tests/protocol_fuzz.rs` verifies fragmented valid frames are not dispatched early,
  random input remains bounded and non-panicking, inline tokens execute at most once,
  and pipelined parsing consumes exactly one command ([`tests/protocol_fuzz.rs`](../../tests/protocol_fuzz.rs#L32-L220)).
- `tests/frame_assembly_deadline.rs` exercises trickled and silent partial-frame expiry,
  admission release, pause buffering, and complete requests surviving beyond the
  assembly timeout across Mio, Tokio and worker configurations
  ([`tests/frame_assembly_deadline.rs`](../../tests/frame_assembly_deadline.rs#L20-L203)).

See [ownership and sharding](ownership-and-sharding.md), [client sessions and discovery](../protocol/client-sessions-and-discovery.md), [transactions, blocking and pub/sub](../features/transactions-blocking-and-pubsub.md) and [persistence and recovery](../storage/persistence-and-recovery.md) for adjacent detail.
