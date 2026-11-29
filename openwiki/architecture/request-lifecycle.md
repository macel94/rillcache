---
type: architecture
title: Request lifecycle
description: Trace a request from bounded socket input and RESP parsing through session security, local or deferred owner execution, reply encoding, journalling and orderly close.
tags: [request-path, resp, dispatch, journal, sessions, ownership]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T20:24:47.149Z
sources:
  - id: openwiki-source-ccfe8cc4504f25c304787a46
    resource: repo://src/engine.rs
  - id: openwiki-source-39b0609b5d3153459fb6d632
    resource: repo://src/engine/bridge.rs
  - id: openwiki-source-350cb0ce838ab0c30fe785a9
    resource: repo://src/engine/journal.rs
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
  - id: openwiki-source-24a66ac673c5f61cbcd03906
    resource: repo://src/session/dispatch.rs
  - id: openwiki-source-bf6cda76234f60dd7eecaa7f
    resource: repo://src/session/mod.rs
  - id: openwiki-source-cf4980b5015623603aeae602
    resource: repo://src/session/reply.rs
  - id: openwiki-source-48b67f530493343084c06f5f
    resource: repo://tests/core_dispatch.rs
  - id: openwiki-source-b02c1992776a5de81c5a8eb9
    resource: repo://tests/frame_assembly_deadline.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T20:24:47.149Z" }
---

# Request lifecycle

Rillcache keeps connection state in a `Session`, while data is executed behind an
`Execution` boundary. The socket-facing loop bounds input, parsing and output work;
it does not hand borrowed request bytes to an owner after the parse call. Ordinary
commands may be deferred by the multi-owner router, but session-sensitive commands
and commands whose observation or ordering would change remain synchronous.

## End-to-end sequence

```mermaid
sequenceDiagram
    participant Client
    participant Frontend as Socket frontend
    participant Parser as RESP parser
    participant Session
    participant Owner as Data owner
    participant Journal
    Client->>Frontend: connect and send bytes
    Frontend->>Frontend: enforce admission and read limits
    Frontend->>Parser: buffered input
    alt incomplete frame
        Parser-->>Frontend: need more bytes
        Frontend->>Frontend: retain input and arm assembly deadline
    else protocol error
        Parser-->>Frontend: ProtocolError
        Frontend->>Frontend: queue error and mark closing
    else complete command
        Parser->>Session: borrowed RESP arguments
        Session->>Session: command budget, authentication and ACL
        alt local or stateful command
            Session->>Session: update session and create reply
        else deferrable data command
            Session->>Owner: bounded copied batch
            Owner-->>Session: reply in pipeline slot
        else synchronous data command
            Session->>Owner: owner execution turn
            Owner->>Journal: append captured mutation records
            Journal-->>Owner: append result
            Owner-->>Session: RESP2 reply and action
        end
        Session->>Session: RESP3 conversion and accounting
        Session-->>Frontend: ordered reply bytes
    end
    Frontend->>Client: bounded flush or close after drain
```

This sequence covers the normal, deferred, persistence-failure and close boundaries;
not every command takes the same owner or journalling path.

## Acceptance, buffering and framing

`Server::bind`/`spawn` creates the configured frontend and `serve_client` owns the
blocking socket loop. The accepted client receives a `Session`, a connection permit,
configured parser limits and a frame-assembly deadline. On Linux, the accept helper
only switches the listener to blocking mode after installing a bounded kernel read
timeout; a failed timeout setup never enables blocking accept
([`src/server/accept.rs`](../../src/server/accept.rs#L1-L38)).

The pooled client stores input and output separately. `receive` reads only into the
remaining `Limits.max_frame_bytes` room; it refuses further input when that bound is
reached. Output is flushed in bounded chunks, and a write-stall timeout can close a
client which stops draining replies ([`src/server/pool.rs`](../../src/server/pool.rs#L105-L190)).
The ordinary server loop likewise processes at most 64 commands in one pass and
flushes at 64 KiB or when an action requests close
([`src/server.rs`](../../src/server.rs#L1470-L1578)).

`dispatch_request` accepts RESP arrays of non-null bulk strings and Redis inline
commands. RESP arguments borrow the input buffer; inline decoding owns tokens only
for the callback. `Ok(None)` means that the frame is incomplete and the callback is
not called. The default limits are a 2 MiB frame, a 1 MiB bulk string and
`max_frame_bytes / 6` arguments clamped between 1,024 and 1 Mi; malformed lengths or
terminators, empty arrays, null bulk arguments, oversized bulk/frame data and excess
arguments become protocol errors ([`src/protocol.rs`](../../src/protocol.rs#L1-L128)).

A partial frame starts a monotonic assembly deadline on its first incomplete
observation; later fragments do not extend it. Complete buffered commands are
processed before expiry checks. EOF with an incomplete suffix produces an unexpected-
end protocol error in the pooled frontend, whereas a complete buffered request is
allowed to finish ([`src/server/pool.rs`](../../src/server/pool.rs#L250-L360)). The
focused tests cover trickled frames, silent partial frames, buffered commands held by
`CLIENT PAUSE`, and completed requests which outlive the assembly timeout
([`tests/frame_assembly_deadline.rs`](../../tests/frame_assembly_deadline.rs#L1-L181)).

## Session gates and command routing

`Session::execute_inner` records the command and monitor observation before applying
security gates. Commands exempt from authentication are handled as such; otherwise a
missing authenticated identity returns `-NOAUTH`. When security or ACL policy is
active, `authorize` runs before storage routing and can deny the command, a key, a
keyspace operation or a channel. Denials are logged and command/key denials dirty an
active `MULTI` transaction ([`src/session/dispatch.rs`](../../src/session/dispatch.rs#L135-L210)).
In RESP2 subscriber mode, only the subscriber command set, PING, QUIT and RESET are
then permitted.

The session owns protocol mode, authentication identity, transactions and watches,
subscriptions, monitoring, blocking/paused state and reply mode. `HELLO`, `AUTH`,
`CLIENT`, `ACL`, `SELECT`, pub/sub, blocking operations and `SHUTDOWN` therefore
remain session-facing operations. `MULTI` queues commands and `EXEC` executes the
transaction; `SHUTDOWN` returns `Action::Close` only when shutdown is accepted
([`src/session/dispatch.rs`](../../src/session/dispatch.rs#L210-L340)). The core
dispatch tests verify that unauthenticated or ACL-denied commands cannot reach
storage, that transaction queueing survives, and that RESP2 and RESP3 subscriber
semantics differ ([`tests/core_dispatch.rs`](../../tests/core_dispatch.rs#L13-L122)).

## Owner execution and deferral

The compatibility `Store` uses `ShardExecutor` as an owner boundary: it copies
arguments into an owner request, sends one bounded mailbox operation and waits for a
reply. The owner executes against its own `Data`; the socket-facing API receives
only an action and encoded bytes ([`src/engine/bridge.rs`](../../src/engine/bridge.rs#L381-L430)).

The multi-owner frontend first asks `Session::may_defer`. Deferral is allowed only
when the session is not in `MULTI`, subscribed, monitoring, blocked or paused, and
when latency or commandstats observation is disabled; connection commands and
commands the router cannot batch are rejected for deferral. A deferred command is
copied into a bounded owner batch. If a batch is full, the original input is retained
and retried, rather than consumed twice or skipped ([`src/session/dispatch.rs`](../../src/session/dispatch.rs#L55-L112), [`src/server/multi.rs`](../../src/server/multi.rs#L321-L435)).

Replies are emitted by original pipeline position. A synchronous command following a
deferred run becomes a tail and cannot overtake it; completion also records the
original start time for slowlog and applies the session's RESP3 conversion
([`src/server/multi.rs`](../../src/server/multi.rs#L480-L548)). This ordering rule is
why deferral is an execution-and-reply contract, not merely a worker queue. Multi-key
or global commands can involve several owners or all owners, so command paths must
not be documented as one universal shard route ([`src/engine/router.rs`](../../src/engine/router.rs#L1-L45)).

## Journalling and side effects

For journaled mutation, the engine captures changed keys, lifecycle events and
keyspace notifications after execution. It encodes deterministic RESP commands,
using collection/stream deltas where possible and a bounded record budget; replay
therefore uses normal command semantics rather than a private binary format
([`src/engine/journal.rs`](../../src/engine/journal.rs#L1-L10), [`src/engine/journal.rs`](../../src/engine/journal.rs#L1761-L1798)).

The ordering invariant is:

1. execute and capture the reply and effects;
2. append records while holding the journal boundary;
3. mark versions only after a successful append; and
4. publish lifecycle and keyspace events afterwards.

A missing or poisoned journal lock replaces the command reply with an internal
journal error; an append failure replaces it with an append-only write error. The
publish step is after both checks, so failed appends do not publish the captured
events ([`src/engine/journal.rs`](../../src/engine/journal.rs#L1799-L1848)). The
journal has exclusive local-filesystem ownership, and server shutdown can flush it
through the shared journal handle even after the owner executor has stopped
([`src/engine/journal.rs`](../../src/engine/journal.rs#L570-L665), [`src/engine/bridge.rs`](../../src/engine/bridge.rs#L450-L480)).

## Reply conversion, backpressure and close

The engine produces RESP2. For RESP3, the session converts only the reply appended
for the current command. Conversion parses nested frame boundaries, so CRLF bytes
inside bulk payloads are data; malformed output or trailing bytes is left unchanged.
Null bulk and array replies become RESP3 nulls, while hash-pair and `EXEC` replies
have command-aware conversion ([`src/session/reply.rs`](../../src/session/reply.rs#L1-L120)).

`CLIENT REPLY OFF` suppresses wire output without undoing command state; `SKIP`
suppresses the selected reply mode. Errors are still accounted for by the common
session epilogue, and deferred replies are accounted for when emitted. `Action::Close`
marks the client closing but queued bytes are flushed before transport teardown. In
the worker-reactor topology, workers execute only local commands and migrate before
touching transactions, subscriptions, blocking, pause or data-owner state
([`src/server/pool.rs`](../../src/server/pool.rs#L390-L500)).

When output is pending, the frontend stops parsing more input and applies
backpressure. Normal close unregisters the client and releases admission; shutdown
stops accepting, drains queued responses and then closes clients at the configured
deadline. The frame tests exercise all configured frontend modes and worker choices,
including admission release after a timed-out partial frame
([`tests/frame_assembly_deadline.rs`](../../tests/frame_assembly_deadline.rs#L20-L105)).

See [network frontends and client handoff](network-frontends.md), [ownership and
sharding](ownership-and-sharding.md), [client sessions and discovery](../protocol/client-sessions-and-discovery.md)
and [persistence and recovery](../storage/persistence-and-recovery.md) for adjacent
topology, ownership, negotiation and replay detail.
