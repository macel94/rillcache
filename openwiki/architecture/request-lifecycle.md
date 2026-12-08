---
type: architecture
title: Request lifecycle
description: Trace a request from socket acceptance through bounded framing, session policy, owner execution, ordered replies, persistence and publication, and close or failure handling.
tags: [request-path, resp, sessions, dispatch, ownership, ordering]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T21:01:29.744Z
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
  - id: openwiki-source-8d6035e11cc4f934114c7438
    resource: repo://tests/fixed_worker_latency.rs
  - id: openwiki-source-b02c1992776a5de81c5a8eb9
    resource: repo://tests/frame_assembly_deadline.rs
  - id: openwiki-source-0bc71f0932833b3c08525798
    resource: repo://tests/protocol_fuzz.rs
  - id: openwiki-source-ffeb9f2d8f9cde98f744eef4
    resource: repo://tests/xadd_journal_delta.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T21:01:29.744Z" }
---

# Request lifecycle

Rillcache separates transport, connection policy, and data ownership. A frontend owns
socket buffers and framing; `Session` owns identity and connection-local state; an
owner executor owns thread-confined `Data`; and the router owns bounded admission and
cross-owner coordination. Parsed RESP arguments may borrow the input buffer, so the
owner boundary copies them into owned storage. Replies cross that boundary as owned
bytes.

## End-to-end flow

```mermaid
sequenceDiagram
    participant Client
    participant Frontend as Socket frontend
    participant Parser
    participant Session
    participant Router as Owner router
    participant Owner as Owner actor
    participant Journal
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
        Session->>Session: admission, pause, auth and ACL
        alt local or connection-local command
            Session->>Session: transaction, blocking, pubsub or control work
        else owner command
            Session->>Router: copy arguments and bounded submit
            Router->>Owner: owned request
            Owner->>Journal: capture and append mutation records
            Owner-->>Router: owned reply or owner failure
            Router-->>Session: reply for original slot
        end
        Session->>Session: RESP3 conversion and suppression
        Session->>Output: append reply in request order
        Output-->>Client: bounded flush
    end
```

*This sequence shows the boundaries between parsing, policy, execution, persistence and transport close.*

Parsing failure is connection-fatal. Authentication, ACL, overload, command and
journal failures are normally encoded as command replies. An owner or router failure
is fail-stop: pending deferred work is completed with an internal-store error, the
store is marked failed, and service is not retried against potentially partial state.

## Acceptance, framing and transport

The server accepts a socket, creates a `Session`, records its peer, registers the
client, installs bounded buffers and acquires admission capacity. The reactor watches
readability and adds writability only while output is pending. Detaching unregisters
the client and releases connection resources ([`src/server/reactor.rs`](../../src/server/reactor.rs#L171-L210), [`src/server/reactor.rs`](../../src/server/reactor.rs#L334-L369)).

`dispatch_request` parses exactly one RESP array of non-null bulk strings or one Redis
inline command. RESP slices borrow from the input buffer; inline quoting and escapes
produce short-lived owned tokens. Lengths are validated before payload use, and frame,
bulk and argument limits are enforced. The default limits are a 2 MiB frame, 1 MiB
bulk strings and a frame-derived argument cap. A complete command invokes its callback
once and reports only the bytes consumed, leaving pipelined input untouched
([`src/protocol.rs`](../../src/protocol.rs#L8-L132)). This describes framing support,
not full Redis protocol compatibility: command behavior is selected later by the
engine dispatch layer and session.

Frontends retain an incomplete suffix and attach a frame-assembly deadline; they do
not execute a partial command. The multi-owner reactor runs a bounded quantum and
maps deferred batches back to original pipeline positions. Tokio reads are capped at
16 KiB, command passes at 64 commands and output passes at 64 KiB. Cold work obtains a
bounded permit before copying request and session state rather than entering an
unbounded blocking queue ([`src/server/multi.rs`](../../src/server/multi.rs#L1-L151), [`src/server/multi.rs`](../../src/server/multi.rs#L302-L455), [`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L15-L23), [`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L157-L223)).

Output is flushed before more work is accepted when output is pending. Blocked, paused,
subscribed and monitored sessions use their dedicated polling paths. EOF with an
incomplete frame is an unexpected-end protocol error; EOF after complete commands is
teardown. Frame deadlines are checked by maintenance as well as socket activity, so a
silent partial frame eventually releases admission ([`tests/frame_assembly_deadline.rs`](../../tests/frame_assembly_deadline.rs#L20-L203)).

## Session policy and local dispatch

`Session::execute_on` applies overload admission before ordinary recording or
execution. `AUTH`, `HELLO` and `QUIT` remain handshake exemptions. The common path
then applies pause handling, observation, authentication and ACL authorization.
Unauthenticated commands return `NOAUTH`; ACL failures return `NOPERM` and dirty an
active `MULTI`. RESP2 subscribers are restricted to subscription commands, PING,
QUIT and RESET. `RESET` clears connection state before normal authentication handling
([`src/session/mod.rs`](../../src/session/mod.rs#L126-L347), [`src/session/dispatch.rs`](../../src/session/dispatch.rs#L139-L229)).

Connection-local state includes `MULTI` queueing and `EXEC`, blocking registration and
wakeups, subscriptions and delivery, monitoring, pause state, shutdown, and reply
controls. The connection-local fast path is deliberately narrow: eligible PING, ECHO
and QUIT require no transaction, subscription, blocking, pause, security or enabled
observer path. This is a semantic exclusion, not merely an optimization: deferral
must not detach transaction state, lose wakeups, bypass accounting, or reorder
subscription effects ([`src/session/mod.rs`](../../src/session/mod.rs#L151-L183), [`src/session/dispatch.rs`](../../src/session/dispatch.rs#L19-L131)).

The store produces RESP2. In RESP3 mode the session parses reply boundaries
recursively and converts nulls, arrays and scalars without searching payload bytes;
hash-pair and `EXEC` conversions preserve nested framing. `CLIENT REPLY OFF` remains
off, while `SKIP` suppresses one command and returns to `On`. Suppression removes
output only, not state changes or accounting ([`src/session/dispatch.rs`](../../src/session/dispatch.rs#L400-L457), [`src/session/reply.rs`](../../src/session/reply.rs#L1-L120)).

## Owner hand-off and execution

The compatibility bridge is a capacity-one boundary. It copies borrowed arguments,
sends an owned closure through a synchronous channel, and copies reply bytes back.
Admission, send, receive, or owner-thread failure marks `owner_failed`, requests
shutdown, and returns the operation's failure fallback; it does not continue serving
data ([`src/engine/bridge.rs`](../../src/engine/bridge.rs#L301-L430)).

Multi-owner routing classifies commands by key ownership. Single-owner commands make
one owned request/reply hop. Cross-owner operations reserve participants in increasing
owner order, fence data turns, execute against bounded scratch state, and transplant
only written keys. Owner actors keep `Data` on their own thread; reservation proceeds
through grant, decision and apply before release. A failed scoped operation marks the
owner failed and requests shutdown ([`src/engine/router.rs`](../../src/engine/router.rs#L1-L28), [`src/engine/owner_actor.rs`](../../src/engine/owner_actor.rs#L238-L335)).

Deferral is narrower than ordinary execution. It rejects transactions, subscriptions,
monitoring, blocking, pause state, latency and commandstats, excludes connection
commands, requires `store.can_defer`, and copies only after owner admission. A full
lane returns the original commands for retry, avoiding a second copy
([`src/session/dispatch.rs`](../../src/session/dispatch.rs#L63-L131), [`src/session/dispatch.rs`](../../src/session/dispatch.rs#L354-L398), [`src/engine/router.rs`](../../src/engine/router.rs#L128-L156)).

Each connection has at most one active deferred run. Same-owner commands are grouped
into bounded byte batches and polled without blocking the reactor. Reply slots retain
original pipeline positions; emission stops at the first incomplete slot and resumes
only when the contiguous prefix is complete. Synchronous replies after a deferred
slot therefore cannot overtake it. Deferred slowlog timing starts before hand-off,
including queue and owner-hop time. Submission or completion failure fills pending
slots with `-ERR internal store error`, poisons the store and closes the connection
([`src/server/multi.rs`](../../src/server/multi.rs#L40-L151), [`src/server/multi.rs`](../../src/server/multi.rs#L481-L610)).

```mermaid
sequenceDiagram
    participant Session
    participant Slots as Pipeline slots
    participant Owner as Owner batch
    participant Output
    Session->>Slots: reserve positions 1 and 2
    Session->>Owner: submit command for position 2
    Session->>Slots: execute synchronous command at position 3
    Owner-->>Slots: position 2 reply
    Slots-->>Output: emit position 1 when complete
    Slots-->>Output: emit contiguous position 2
    Slots-->>Output: emit position 3
```

*The ordering path holds later replies until the earliest incomplete pipeline slot is ready.*

## Persistence and publication

Persistence is an owner-side effect of a successful mutation, not a frontend step. The
owner captures changes and lifecycle events, builds journal records, and appends them
before publishing lifecycle or keyspace notifications. Borrow or journal-lock failure
changes the command reply to an internal journal error and suppresses publication;
append failure has the same no-publication outcome. Append is not automatically an
`fsync` guarantee: durability follows the configured journal policy. Compact deltas
are used where supported; plain `XADD` records the appended entry and replay restores
the full stream ([`src/engine/journal.rs`](../../src/engine/journal.rs#L1686-L1870), [`src/engine/journal.rs`](../../src/engine/journal.rs#L2355-L2360), [`tests/xadd_journal_delta.rs`](../../tests/xadd_journal_delta.rs#L1-L95)).

## Close, backpressure and shutdown

Frontends stop accepting additional work while output or deferred work is pending,
flush queued bytes, and retain already-consumed pipeline replies even if a later suffix
is invalid. `Action::Close` stops new commands; queued output is drained when the
frontend can do so. Connection removal unregisters the client and releases admission.
During server shutdown the reactor stops accepting clients, drains admitted connections
until the configured client-drain deadline, then force-closes the remainder
([`src/server.rs`](../../src/server.rs#L1608-L1715), [`src/server/multi.rs`](../../src/server/multi.rs#L650-L720)).

## Focused tests

- `tests/protocol_fuzz.rs` checks fragmented valid frames are not dispatched early,
  random input remains bounded and non-panicking, inline tokens execute at most once,
  and pipelined parsing consumes exactly one command ([`tests/protocol_fuzz.rs`](../../tests/protocol_fuzz.rs#L32-L220)).
- `tests/core_dispatch.rs` checks authentication and ACL ordering, RESP3 null and
  binary-safe framing, transaction queue/`EXEC` order, and distinct RESP2/RESP3
  subscriber paths ([`tests/core_dispatch.rs`](../../tests/core_dispatch.rs#L1-L122)).
- `tests/frame_assembly_deadline.rs` checks trickled and silent partial-frame expiry,
  admission release, pause buffering, and complete requests surviving the assembly
  timeout across frontends ([`tests/frame_assembly_deadline.rs`](../../tests/frame_assembly_deadline.rs#L20-L203)).
- `tests/fixed_worker_latency.rs` checks idle worker response, progress for another
  client during a busy stream, and service of more clients than workers. It documents
  a bounded cooperative-progress contract, not a real-time guarantee
  ([`tests/fixed_worker_latency.rs`](../../tests/fixed_worker_latency.rs#L2-L106)).

See [ownership and sharding](ownership-and-sharding.md), [client sessions and discovery](../protocol/client-sessions-and-discovery.md), and [persistence and recovery](../storage/persistence-and-recovery.md) for adjacent detail.
