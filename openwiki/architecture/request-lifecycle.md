---
type: architecture
title: Request lifecycle
description: Trace a Rillcache command from bounded socket input through RESP framing, session admission and authorisation, owner execution, journalling, reply adaptation and ordered socket flushing.
tags: [request-path, resp, dispatch, journal, session, replies]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T16:32:45.362Z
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
  - id: openwiki-source-b02c1992776a5de81c5a8eb9
    resource: repo://tests/frame_assembly_deadline.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T16:32:45.362Z" }
---

# Request lifecycle

A connection is admitted by the listener, represented by a stateful `Session`, and
then progressed through bounded receive, frame parsing, policy checks, execution,
reply conversion and bounded writeback. The socket loop never retains a `Data`
borrow: data belongs to an owner executor, while connection state and reply order
remain with the session. The main implementation boundaries are
[`protocol.rs`](../../src/protocol.rs), [`pool.rs`](../../src/server/pool.rs),
[`reactor.rs`](../../src/server/reactor.rs), [`dispatch.rs`](../../src/session/dispatch.rs)
and [`bridge.rs`](../../src/engine/bridge.rs).

## End-to-end sequence

```mermaid
sequenceDiagram
    participant Listener as Listener
    participant Reactor as Socket reactor
    participant Parser as RESP parser
    participant Session as Session
    participant Owner as Data owner
    participant Journal as Journal and notifier
    Listener->>Reactor: accept TCP connection
    Reactor->>Reactor: enforce max_clients and create Session
    loop bounded polling
        Reactor->>Reactor: read up to available frame room
        Reactor->>Parser: buffered input
        alt incomplete frame
            Parser-->>Reactor: no request
            Reactor->>Reactor: retain bytes and arm frame deadline
        else invalid or oversized frame
            Parser-->>Reactor: ProtocolError
            Reactor->>Reactor: queue protocol error and close after flush
        else complete request
            Parser->>Session: borrowed RESP arguments
            Session->>Session: budget, auth, ACL, subscriber and MULTI gates
            alt connection-local command
                Session-->>Reactor: reply and Action
            else deferred ordinary data command
                Session->>Owner: bounded owner batch
                Owner-->>Session: reply for original pipeline slot
            else synchronous data command
                Session->>Owner: one owner turn
                Owner->>Owner: execute and mutate Data
                opt journal or notifications enabled
                    Owner->>Journal: append captured records
                    Journal-->>Owner: commit
                    Owner->>Journal: publish lifecycle and keyspace effects
                end
                Owner-->>Session: RESP2 reply and Action
            end
            Session->>Session: RESP3 conversion and observation epilogue
            Session-->>Reactor: ordered output bytes
        end
        Reactor->>Reactor: flush bounded output chunk
    end
```

*The sequence shows the normal, deferred and failure paths for one connection.*

## 1. Acceptance, buffering and framing

The listener sets non-blocking mode and `TCP_NODELAY`, records the connection, and
rejects it at `max_clients` with an error before closing it. Accepted clients get a
connection id, peer metadata, a bounded pub/sub queue and a permit which is released
when the client is dropped. This is implemented in both the pooled and readiness
reactors; the latter also uses generation-checked tokens so a recycled slot cannot
service an old readiness event ([`reactor.rs`](../../src/server/reactor.rs)).

`Client::receive` reads only into the remaining `Limits.max_frame_bytes` room. A full
input buffer queues a protocol error and marks the connection closing. Output is
written in chunks of at most 64 KiB; a partial write retains the unsent suffix and a
`WouldBlock` arms the write-stall timer ([`pool.rs`](../../src/server/pool.rs)).

`dispatch_request` accepts RESP arrays of non-null bulk strings and Redis inline
commands. RESP payloads borrow slices of the input buffer; inline tokens own decoded
bytes only for the callback. `Ok(None)` means that more bytes are needed, and the
callback is called exactly once only for a complete valid frame. Invalid CRLF,
invalid lengths, empty arrays, null bulk arguments, excessive bulk/frame sizes and
too many arguments produce distinct protocol errors. The default limits are a 2 MiB
frame, a 1 MiB bulk string and `max_frame_bytes / 6` arguments clamped to 1,024 and
1 Mi; therefore the default argument cap is 349,525. The exact canonical
`*1\r\n$4\r\nPING\r\n` frame uses the 14-byte fast path; fragmented and non-canonical
forms use the bounded parser ([`protocol.rs`](../../src/protocol.rs)).

An incomplete frame has a monotonic deadline which starts on the first incomplete
observation and is not extended by subsequent fragments. Completing a frame clears
it, and an already complete buffered request is processed before expiry checks. A
write-stall deadline is separate from idle timeout, so a client that stops draining
replies is closed even if it remains otherwise active. `frame_assembly_deadline.rs`
checks trickled and silent partial frames, complete buffered requests and valid
fragmented pipelines ([`frame_deadline.rs`](../../src/frame_deadline.rs),
[`tests/frame_assembly_deadline.rs`](../../tests/frame_assembly_deadline.rs)).

## 2. Session admission and authorisation

`Session` owns protocol mode, authenticated identity, `MULTI`/`WATCH`, subscriptions,
monitoring, blocking and pause state, reply suppression, and any deferred command.
`execute_on` records the command and monitor event, handles `RESET`, and applies
command-budget admission before execution. `AUTH`, `HELLO` and `QUIT` remain
handshake exceptions when a budget is exhausted. Authentication and ACL checks run
before ordinary store routing, including command, key, keyspace and channel
permissions. A denial is both a reply and an audit/denial event; command and
key-related denials dirty an active transaction. RESP2 subscriber restrictions then
allow only the subscriber command set, PING, QUIT and RESET ([`dispatch.rs`](../../src/session/dispatch.rs)).

Connection-local commands are handled without a data-owner turn: `RESET`,
`MULTI`/`EXEC`/`WATCH`, `AUTH`, `HELLO`, `CLIENT`, `ACL`, `SELECT`, pub/sub,
blocking operations, `WAITAOF` and `SHUTDOWN` all preserve their session semantics.
Bare `PING` is additionally a hot path when the security and observer gates are
clear. In a socket-worker topology, a worker may execute only plain `PING`, `ECHO`
and `QUIT` under the same safe conditions; the first data or stateful command
migrates the connection to the owner reactor ([`mod.rs`](../../src/session/mod.rs),
[`reactor.rs`](../../src/server/reactor.rs)).

The dispatch contract is exercised by [`core_dispatch.rs`](../../tests/core_dispatch.rs):
a command cannot read or mutate storage before authentication and ACL checks, RESP3
null/binary replies remain correctly framed, transaction queueing is preserved, and
RESP2 and RESP3 subscriber paths remain distinct.

## 3. Synchronous owner execution and deferral

The `Execution` boundary separates the session from storage. `ShardExecutor` keeps
`Data` on its owner thread and executes a command in one turn. The compatibility
`Store` copies arguments inside serial admission, sends one bounded request to its
owner mailbox, waits for the result, and reports an internal store error plus
shutdown if the owner fails. The owner thread is joined on drop; it is not detached
([`bridge.rs`](../../src/engine/bridge.rs)).

In the multi-owner router, `may_defer` admits only ordinary work which the store can
batch without changing session state, observer accounting, or reply order. The
following stay synchronous: transactions, subscriptions, monitoring, blocking and
pause state, latency and commandstats collection, reply modes other than `On`, and
connection-local commands. Deferral itself produces no reply at admission. The
router copies the command and start time into a bounded owner batch; completion is
put back into the original pipeline slot. If a synchronous command follows a batch,
it is held as a tail rather than overtaking deferred work. A full admission leaves
input unconsumed so retry cannot duplicate or skip a request
([`router.rs`](../../src/engine/router.rs), [`dispatch.rs`](../../src/session/dispatch.rs)).

Deferred completion records its original start time for slowlog, converts the owner
reply for the session's protocol, and appends it in order. This is why deferral is
not merely a worker queue: it is an ordering contract between the router and the
connection. `owner_work_contract.rs` verifies that owner work has no per-command
deadline, cancellation or CPU quota and that small commands still operate across
execution modes ([`tests/owner_work_contract.rs`](../../tests/owner_work_contract.rs)).

## 4. Effects, journal commit and notifications

After command execution, the engine captures the changes made since the command's
journal and flush marks. A full flush becomes a `FLUSHALL` image; otherwise changed
keys are encoded as deterministic RESP commands, with collection and stream deltas
where applicable and a bounded record budget. The append-only journal is therefore
replayed through normal command semantics rather than a private binary format
([`journal.rs`](../../src/engine/journal.rs)).

The commit order is significant:

1. execute and capture the command's reply, changed keys, lifecycle events and
   keyspace notification events;
2. append the journal records while holding the journal boundary;
3. mark the successfully journaled versions;
4. publish lifecycle and keyspace events only after append succeeds.

If the journal or its lock is unavailable, or append fails, the command reply is
truncated and replaced with an internal or append-only error. Notifications are not
published for a failed append. Journal ownership is exclusive to one local process;
startup replay happens before the serving owner is installed, and an owner failure
marks the service failed and requests shutdown ([`bridge.rs`](../../src/engine/bridge.rs),
[`journal.rs`](../../src/engine/journal.rs)). Persistence and replay details belong in
[persistence and recovery](../storage/persistence-and-recovery.md).

## 5. Reply adaptation and accounting

The engine emits RESP2. For RESP3 clients the session converts only the newly
appended reply. Conversion parses RESP frame boundaries recursively, so CRLF-like
bytes inside bulk payloads are not mistaken for framing; bulk strings, arrays,
simple strings, errors and integers are handled, and null bulk/array values become
RESP3 nulls. Hash-pair replies and `EXEC` replies use command-aware conversion. If
internal output is malformed or has trailing bytes, conversion returns it unchanged
rather than partially rewriting it ([`reply.rs`](../../src/session/reply.rs),
[`dispatch.rs`](../../src/session/dispatch.rs)).

The common epilogue accounts for commandstats, latency and errors, and records
slowlog information after a reply exists. Deferred work is accounted for when its
reply arrives, including queue/hop time. `CLIENT REPLY OFF` suppresses a reply while
retaining state changes; `SKIP` suppresses the selected reply mode. `Action::Close`
marks the connection for closure but the transport drains already queued bytes, so
QUIT, SHUTDOWN and protocol errors do not lose their final response.

## 6. Ordered flushing, backpressure and close

Each pooled pass processes at most 64 requests and stops when the output quantum is
reached. The readiness reactor runs bounded accept and service quanta, retains a
runnable connection after `EINTR`, and does not depend on a second edge-triggered
readiness event. It drains complete buffered input before reading again, but stops
parsing while output is pending. A slow reader therefore applies backpressure rather
than causing unbounded output growth ([`pool.rs`](../../src/server/pool.rs),
[`reactor.rs`](../../src/server/reactor.rs)).

On shutdown, listeners stop accepting, clients first shut down their read side and
are given a drain interval, then are forcibly closed at the deadline. Normal close
also unregisters the client and releases its admission permit. EOF with an incomplete
frame is an unexpected-end protocol close; EOF after complete buffered commands is
allowed to finish the buffered work. A completed command can outlive the frame
assembly timeout, as the focused deadline tests demonstrate.

See [network frontends and client handoff](network-frontends.md) for listener and
handoff topology, [client protocol, sessions and discovery](../protocol/client-sessions-and-discovery.md)
for negotiation, [ownership and sharding](ownership-and-sharding.md) for owner
placement, and [persistence and recovery](../storage/persistence-and-recovery.md)
for durable replay.
