---
type: architecture
title: Request lifecycle
description: Trace a request from socket bytes through bounded RESP or inline parsing, session authorization and dispatch, owner execution or ordered deferred completion, reply conversion, persistence effects, and connection shutdown.
tags: [request-path, resp, sessions, dispatch, ownership, ordering]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T07:42:51.447Z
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
generated: { by: "openwiki/0.9.0", at: "2026-12-02T07:42:51.447Z" }
---

# Request lifecycle

Rillcache separates connection-local policy from data ownership. A frontend buffers
bytes and controls framing, while `Session` owns protocol mode, authentication, ACL
context, transactions, subscriptions, blocking and reply suppression. Data execution
is performed through an `Execution` implementation: the default store bridge copies
borrowed arguments into an owned request, while multi-owner mode batches eligible
commands by owner. This separation is the central invariant: borrowed socket data and
`Data` do not cross an owner boundary.

## Request path

```mermaid
sequenceDiagram
    participant Client
    participant Frontend as Socket frontend
    participant Parser
    participant Session
    participant Router as Owner router
    participant Owner as Owner actor
    participant Journal
    participant Observers
    participant Output
    Client->>Frontend: socket bytes
    Frontend->>Parser: buffered frame
    alt incomplete frame
        Parser-->>Frontend: need more bytes
        Frontend->>Frontend: retain suffix and assembly deadline
    else malformed frame
        Parser-->>Frontend: ProtocolError
        Frontend->>Output: protocol error reply
        Output-->>Client: error then close
    else complete RESP or inline command
        Parser->>Session: borrowed arguments
        Session->>Session: budget, pause, auth, ACL and subscriber gates
        alt connection-local or excluded command
            Session->>Session: transaction, blocking, pubsub or control work
        else eligible deferred command
            Session->>Router: copy command and submit bounded batch
            Router->>Owner: owned request
            Owner-->>Router: owned reply or owner failure
            Router-->>Session: complete original pipeline slot
        else ordinary owner turn
            Session->>Router: bounded request/reply hop
            Router->>Owner: execute command
            Owner->>Journal: capture and append mutation records when enabled
            Journal-->>Owner: append result or failure
            Owner->>Observers: publish lifecycle and keyspace events after append
            Owner-->>Router: RESP2 reply
            Router-->>Session: reply bytes
        end
        Session->>Session: RESP3 conversion and suppression
        Session->>Output: append in request order
        Output-->>Client: bounded flush
    end
```

*The sequence shows normal owner execution, connection-local handling, and deferred
owner batches, including reply ordering, observer publication, and failure returns.*

The diagram's deferred branch is used only when connection state and the configured
observers permit it. The owner reply is not visible until its original pipeline slot
is ready; a synchronous tail is held behind an earlier deferred command. A protocol
error is connection-fatal, whereas authorization, overload, ACL, journal and command
errors are command replies. The owner-failure branch is fail-stop rather than a
retry with potentially partial state.

## Framing and transport

`dispatch_request` accepts RESP arrays of non-null bulk strings and Redis inline
commands. RESP arguments borrow from the input buffer; inline parsing owns decoded
tokens only for the callback. Advertised lengths are checked before payload use, and
frame, bulk and argument limits are enforced. The default limits are a 2 MiB frame,
1 MiB bulk strings, and a frame-derived argument cap. A complete command invokes its
callback once and returns the bytes consumed, so pipelined commands remain separate
([`src/protocol.rs`](../../src/protocol.rs#L1-L126)).

Frontends retain an incomplete suffix instead of executing it. The multi-owner reactor
parses complete frames in a bounded run quantum, leaves a partial frame in the client
input, and turns parser errors into `-ERR Protocol error: ...` followed by closing.
When a complete request is deferred, already-read commands are removed from the socket
buffer but their replies remain in ordered slots ([`src/server/multi.rs`](../../src/server/multi.rs#L301-L455)).
The ordinary server loop applies the same one-frame-at-a-time dispatch contract
([`src/server.rs`](../../src/server.rs#L1608-L1715)). Tokio uses a separate async loop:
its read chunk is capped at 16 KiB, its command pass at 64 commands, and its output
flush at 64 KiB; cold or paused/blocked work is copied to a single-permit executor
rather than placed on Tokio's unbounded blocking queue ([`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L14-L22), [`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L126-L223)).

A frontend must not read indefinitely: output is flushed before more input is accepted,
and blocked, paused, monitored and subscribed sessions are serviced through their
special polling paths. EOF with a partial command is reported as an unexpected-end
protocol error; EOF after complete commands is a teardown condition, not a synthetic
command result. The parser's property corpus verifies fragmented valid frames,
random bytes, tight limits, inline input and exact pipeline consumption
([`tests/protocol_fuzz.rs`](../../tests/protocol_fuzz.rs#L32-L220)).

## Session policy and dispatch

`Session::execute_on` records client activity and applies overload admission before
ordinary command recording or execution. AUTH, HELLO and QUIT remain handshake
exemptions. The common path then handles pause state, observation timing, command
recording, authentication and ACL authorization. Authentication failures return
`NOAUTH`; ACL failures return `NOPERM` and dirty an active `MULTI` transaction. RESP2
subscribers are restricted to subscription commands, PING, QUIT and RESET. `RESET`
clears connection state before authentication checks ([`src/session/mod.rs`](../../src/session/mod.rs#L126-L347), [`src/session/dispatch.rs`](../../src/session/dispatch.rs#L139-L229)).

The session handles connection-local commands and state transitions: `MULTI` queues
commands and `EXEC` replays them; blocking commands register blocked state; pub/sub
commands maintain subscriptions; `SHUTDOWN` returns `Action::Close` after the store
accepts the request. A worker may execute only a narrow local set—eligible `PING`,
`ECHO` and `QUIT`; transactions, subscriptions, monitoring, blocking, pause state,
security and enabled observers force migration to the owner ([`src/session/mod.rs`](../../src/session/mod.rs#L151-L183), [`src/session/dispatch.rs`](../../src/session/dispatch.rs#L230-L398)).
These exclusions are semantic, not merely performance choices: deferring `MULTI` or
`EXEC` could separate queued state from its connection, deferring blocking or pub/sub
would lose wakeups or subscription delivery, and deferring monitoring, latency or
commandstats would bypass the session's accounting and timing epilogue. The deferred
predicate therefore checks every such state before `store.defer`, while local-worker
selection additionally rejects security and all enabled observer paths
([`src/session/dispatch.rs`](../../src/session/dispatch.rs#L63-L131), [`src/session/mod.rs`](../../src/session/mod.rs#L151-L183)).
The observer matrix tests preserve replies, error counts, command counts and slowlog
behavior across RESP2 and RESP3 configurations ([`src/session/observability_tests.rs`](../../src/session/observability_tests.rs#L32-L140)).

The store emits RESP2. In RESP3 mode the session parses reply boundaries and converts
nulls, arrays and scalar values without searching payload bytes; command-aware hash
pair and `EXEC` conversions preserve nested framing. `CLIENT REPLY OFF` remains off,
while `SKIP` suppresses one command and then returns to `On`; suppression removes only
that command's output and does not undo state or accounting ([`src/session/dispatch.rs`](../../src/session/dispatch.rs#L400-L457), [`src/session/reply.rs`](../../src/session/reply.rs#L1-L120)).

## Owner execution and handoff

The compatibility bridge places copying inside a capacity-one admission lock. It copies
borrowed arguments, sends an owned closure through a synchronous channel, and copies
owned reply bytes back. A bridge submission or owner receive failure marks
`owner_failed`, requests shutdown and returns the operation's failure fallback rather
than continuing data service ([`src/engine/bridge.rs`](../../src/engine/bridge.rs#L301-L430)).

Multi-owner routing classifies commands by key ownership. Single-owner work makes one
owned request/reply hop. A command spanning owners reserves participants in increasing
owner order, fences data turns, validates and executes against bounded scratch state,
and transplants only written keys. Owner actors keep `Data` thread-confined; a
reservation progresses through granted, decided and applied before release. A failed
scoped operation marks the owner failed and requests shutdown ([`src/engine/router.rs`](../../src/engine/router.rs#L1-L28), [`src/engine/owner_actor.rs`](../../src/engine/owner_actor.rs#L1-L18), [`src/engine/owner_actor.rs`](../../src/engine/owner_actor.rs#L238-L335)).

Deferred execution is deliberately narrower than ordinary execution. It rejects
transactions, subscriptions, monitoring, blocking, pause state, latency and
commandstats, excludes connection/control commands, and requires the store's
`can_defer` decision. The session returns a `DeferredCommand` containing owned
arguments and an owner id; a full deferred lane returns the original commands for
retry without another copy ([`src/session/dispatch.rs`](../../src/session/dispatch.rs#L63-L131), [`src/engine/router.rs`](../../src/engine/router.rs#L128-L156)).

Each connection has at most one active deferred run. Commands are grouped into bounded
same-owner batches, submitted through bounded byte budgets, and completed by polling
rather than blocking the reactor. Reply slots retain original pipeline positions;
completion emits only the next contiguous slot, then appends any synchronous tail.
If submission or completion fails, pending slots become internal-store-error replies,
the store is poisoned, and the connection closes ([`src/server/multi.rs`](../../src/server/multi.rs#L40-L151), [`src/server/multi.rs`](../../src/server/multi.rs#L481-L610)). Deferred slowlog timing starts before handoff, so queue and owner-hop time are included ([`src/server/multi.rs`](../../src/server/multi.rs#L514-L531)).

## Persistence and publication

Persistence is an owner-side effect of a successful mutation, not a frontend step. When
journalling is enabled, the owner captures the mutation's journal records and appends
them before publishing the corresponding keyspace or lifecycle notifications. An
internal journal-lock/data-borrow failure or append failure changes the command reply
and suppresses publication; maintenance eviction has a separate failure policy. An
append is not automatically an fsync guarantee: durability depends on the configured
journal policy ([`src/engine/journal.rs`](../../src/engine/journal.rs#L1686-L1870)).

## Output, backpressure and shutdown

Reply conversion and suppression happen before output ordering is finalized. The
frontend stops accepting more work while output is pending, flushes queued bytes, and
keeps already-consumed pipeline replies even when a later suffix is invalid. `Action::Close`
means stop accepting commands, not discard queued output. During shutdown the reactor
drains clients until its configured deadline, then force-closes remaining connections;
connection removal unregisters the socket and releases its admission capacity
([`src/server.rs`](../../src/server.rs#L1608-L1650), [`src/server/multi.rs`](../../src/server/multi.rs#L650-L720)).

## Focused tests

- `tests/core_dispatch.rs` verifies authentication and ACL ordering, RESP3 null and
  binary-safe framing, transaction queue/`EXEC` order, and distinct RESP2/RESP3
  subscriber paths ([`tests/core_dispatch.rs`](../../tests/core_dispatch.rs#L1-L122)).
- `tests/protocol_fuzz.rs` verifies that fragmented valid frames are not dispatched
  early, random input stays bounded and non-panicking, inline tokens execute at most
  once, and pipelined parsing consumes exactly one command ([`tests/protocol_fuzz.rs`](../../tests/protocol_fuzz.rs#L32-L220)).
- `tests/frame_assembly_deadline.rs` exercises trickled and silent partial-frame expiry,
  admission release, pause buffering, and complete requests surviving beyond the
  assembly timeout across Mio, Tokio and worker configurations
  ([`tests/frame_assembly_deadline.rs`](../../tests/frame_assembly_deadline.rs#L20-L203)).

See [ownership and sharding](ownership-and-sharding.md), [client sessions and discovery](../protocol/client-sessions-and-discovery.md), [transactions, blocking and pub/sub](../features/transactions-blocking-and-pubsub.md) and [persistence and recovery](../storage/persistence-and-recovery.md) for adjacent detail.
