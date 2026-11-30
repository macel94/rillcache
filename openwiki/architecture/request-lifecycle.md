---
type: architecture
title: Request lifecycle
description: Trace a command from accepted socket bytes through bounded framing, RESP parsing, session gates, owner execution, reply conversion, notifications and append-only persistence.
tags: [request-path, resp, dispatch, journal, sessions, ownership]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-30T21:50:54.501Z
sources:
  - id: openwiki-source-ccfe8cc4504f25c304787a46
    resource: repo://src/engine.rs
  - id: openwiki-source-39b0609b5d3153459fb6d632
    resource: repo://src/engine/bridge.rs
  - id: openwiki-source-ad8899f1c7d3f26ff3767f9f
    resource: repo://src/engine/dispatch/mod.rs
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
  - id: openwiki-source-a0714dfdfeb616719c1a0319
    resource: repo://src/server/tokio_io.rs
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
  - id: openwiki-source-0bc71f0932833b3c08525798
    resource: repo://tests/protocol_fuzz.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-30T21:50:54.501Z" }
---

# Request lifecycle

Rillcache keeps connection state in a `Session` and keeps data execution behind an
owner boundary. The frontend owns socket buffering, deadlines, parsing, output
backpressure and close/drain behaviour; it never gives borrowed request arguments
to an owner after the parse callback returns. A command may therefore take a local
session path, a synchronous owner turn, or a bounded deferred owner path.

## End-to-end sequence

```mermaid
sequenceDiagram
    participant Client
    participant Accept as Acceptor
    participant Frontend as Reactor or Tokio I/O
    participant Parser as RESP parser
    participant Session
    participant Owner as Data owner
    participant Journal
    participant Notify as Notification delivery
    Client->>Accept: connect
    Accept->>Frontend: admitted stream and Session
    Client->>Frontend: request bytes
    Frontend->>Frontend: bounded read and frame deadline
    Frontend->>Parser: buffered bytes
    alt incomplete frame
        Parser-->>Frontend: need more bytes
        Frontend->>Frontend: retain suffix and keep original deadline
    else protocol error
        Parser-->>Frontend: ProtocolError
        Frontend->>Frontend: queue error and close after flush
    else complete command
        Parser->>Session: borrowed RESP arguments
        Session->>Session: observe, budget, authentication and ACL
        alt bare PING fast path
            Session-->>Frontend: PONG or bulk payload
        else local session command
            Session->>Session: update transaction, subscription or connection state
        else owner command
            Session->>Owner: copied bounded request
            Owner->>Journal: capture and append mutation records
            Journal-->>Owner: append result
            Owner->>Notify: publish lifecycle and keyspace events
            Owner-->>Session: RESP2 reply and action
        end
        Session->>Session: convert reply for RESP3 and account it
        Session-->>Frontend: ordered reply bytes
    end
    Frontend->>Client: bounded flush or close after drain
```

*The sequence separates connection-local session work from owner-executed data work and shows where persistence and notifications become visible.*

The diagram shows the normal boundaries; blocking, paused and subscribed sessions
also use periodic polling and notification queues rather than a simple read/execute
turn.

## Admission, framing and transport

The accept helper applies a bounded Linux kernel read timeout before switching the
listener to blocking mode. If timeout setup fails, blocking accept is not enabled;
other platforms retain the non-blocking accept/backoff behaviour
([`src/server/accept.rs`](../../src/server/accept.rs#L1-L38)). The reactor accepts a
bounded quantum, sets accepted streams non-blocking with `TCP_NODELAY`, rejects over-
limit clients, creates the `Session` and registers the stream for readable interest
([`src/server/reactor.rs`](../../src/server/reactor.rs#L146-L222)). Admission is also
held by a per-client permit, so closing a connection releases capacity for a
replacement. The pooled frontend uses the same `Client` ownership model: input and
output are separate, reads are limited by the remaining `max_frame_bytes`, and output
is written in bounded chunks ([`src/server/pool.rs`](../../src/server/pool.rs#L79-L159),
[`src/server/pool.rs`](../../src/server/pool.rs#L163-L220)).

There are two serving implementations. The Mio reactor queues ready connections,
limits each connection pass, registers writable interest only while output is
pending, and periodically revisits blocked, paused, subscribed and monitored
sessions. It also stops accepting during shutdown, drains clients until a deadline,
and then force-closes them ([`src/server/reactor.rs`](../../src/server/reactor.rs#L301-L371),
[`src/server/reactor.rs`](../../src/server/reactor.rs#L424-L610)). Tokio's connection
loop applies the same command and output quanta, but waits asynchronously; it routes
cold commands, paused work and maintenance through a single bounded cold executor
rather than an unbounded blocking-task queue ([`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L165-L242),
[`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L693-L889)).

`dispatch_request` parses RESP arrays of non-null bulk strings and Redis inline
commands without interpreting payloads as UTF-8. RESP arguments borrow the input
buffer and the callback is invoked exactly once only for a complete valid request;
inline tokens are owned only for the callback. Advertised lengths are checked before
payload allocation. The default limits are a 2 MiB frame, a 1 MiB bulk string and a
bounded argument cap, with malformed lengths or terminators, empty arrays, null
arguments and excess arguments reported as protocol errors
([`src/protocol.rs`](../../src/protocol.rs#L1-L126)). The canonical one-argument
RESP `PING` frame has a parser fast path, but fragmented or non-canonical frames use
the full parser ([`src/protocol.rs`](../../src/protocol.rs#L78-L121)).

A partial frame starts a monotonic assembly deadline on its first incomplete
observation; later fragments do not extend it. Complete buffered commands are
processed before expiry checks, whereas EOF with an incomplete suffix produces an
unexpected-end protocol error. A full frame is not rejected merely because the
connection then idles. The shared deadline state and both pooled and Tokio loops
implement these rules ([`src/frame_deadline.rs`](../../src/frame_deadline.rs#L1-L48),
[`src/server/pool.rs`](../../src/server/pool.rs#L163-L341),
[`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L788-L889)).

## Session dispatch and the PING distinction

`Session::execute_on` retains a dedicated bare-PING fast path only when the session
has no transaction, subscription, monitoring, blocking or pause state and the
store's hot-path gates are clear. It still records the command and applies the
relevant observer accounting. All other requests enter `execute_inner`, which
records and monitors the command, applies overload admission (with handshake
exceptions), checks authentication, authorises ACL command/key/keyspace/channel
access, enforces RESP2 subscriber restrictions, and then selects connection-local or
store execution ([`src/session/mod.rs`](../../src/session/mod.rs#L188-L245),
[`src/session/dispatch.rs`](../../src/session/dispatch.rs#L135-L218)). A rejected
budget admission returns an overload error without executing, recording or observing
the command; reply suppression still applies.

This is distinct from the owner-level dispatcher. Once an admitted owner turn exists,
`ShardExecutor::execute_command` handles PING first, then the GET/SET/ECHO hot string
entry, then routes the remaining command families through `engine/dispatch/mod.rs`;
transaction markers and blocking variants remain session concerns
([`src/engine.rs`](../../src/engine.rs#L1620-L1640),
[`src/engine/dispatch/mod.rs`](../../src/engine/dispatch/mod.rs#L1-L67),
[`src/session/dispatch.rs`](../../src/session/dispatch.rs#L1-L42)). Thus “PING is
fast” does not mean it bypasses authentication or that generic commands share its
path.

The session owns protocol mode, reply mode, authentication identity, transactions
and watches, subscriptions, monitoring, blocking and pause state. Connection commands
such as `HELLO`, `AUTH`, `CLIENT`, `ACL`, `SELECT`, pub/sub, blocking operations and
`SHUTDOWN` therefore execute locally or synchronously. `MULTI` queues commands and
`EXEC` replays store commands through the owner execution boundary; `SHUTDOWN` yields
`Action::Close` only when accepted ([`src/session/mod.rs`](../../src/session/mod.rs#L40-L184),
[`src/session/dispatch.rs`](../../src/session/dispatch.rs#L218-L340)).

## Ownership, deferral and ordering

The compatibility bridge copies borrowed arguments inside a bounded admission lock,
sends one request through a capacity-one mailbox to the owner executor, and returns
only an action plus owned reply bytes. It never transfers `Data` or a borrowed socket
buffer across the boundary ([`src/engine/bridge.rs`](../../src/engine/bridge.rs#L351-L430)).
The router preserves the stronger multi-owner invariant: single-owner work is one
owner request/reply hop, while multi-owner commands reserve participating owners in
order and use a bounded scratch execution; only written keys are transplanted back
([`src/engine/router.rs`](../../src/engine/router.rs#L1-L28)).

Deferral is allowed only when it cannot alter connection-local state, observation or
reply order: no transaction, subscription, monitoring, blocking or pause state, and
no latency or commandstats collection. Connection commands and commands the router
cannot batch remain synchronous ([`src/session/dispatch.rs`](../../src/session/dispatch.rs#L45-L112)).
The multi-owner frontend copies a deferrable command into a bounded owner batch. If
the lane is full, it retains the original command for retry rather than consuming it
twice. Replies are appended at original pipeline positions; a synchronous tail cannot
overtake an earlier deferred batch ([`src/server/multi.rs`](../../src/server/multi.rs#L321-L435),
[`src/server/multi.rs`](../../src/server/multi.rs#L480-L548)).

Worker reactors execute only the narrowly safe local commands, such as eligible PING,
ECHO and QUIT. Before transaction, subscription, monitoring, blocking, pause or data
state is touched, the connection migrates to the owner reactor
([`src/session/mod.rs`](../../src/session/mod.rs#L144-L184),
[`src/server/pool.rs`](../../src/server/pool.rs#L354-L470)). This prevents a network
worker from becoming an accidental owner of session state.

## Persistence and notifications

During a journaled mutation the owner captures changed keys, lifecycle state and
keyspace events after execution. It encodes deterministic RESP commands, using
collection or stream deltas where possible and a bounded record budget. The commit
ordering is: capture the reply and effects, append records while holding the journal
boundary, mark versions only after a successful append, then publish lifecycle and
keyspace events ([`src/engine/journal.rs`](../../src/engine/journal.rs#L1702-L1798)).

A missing or poisoned journal lock changes the command reply to an internal journal
error; an append failure changes it to an append-only write error. Failed appends do
not publish the captured events. Successful lifecycle events are then delivered in
categories such as expired, evicted, deleted, key-miss and new-key, subject to the
configured notification flags ([`src/engine/journal.rs`](../../src/engine/journal.rs#L1799-L1888)).
The journal has exclusive local-filesystem ownership, and shutdown can flush the
shared journal handle without routing through an owner that may already have stopped
([`src/engine/journal.rs`](../../src/engine/journal.rs#L570-L665),
[`src/engine/bridge.rs`](../../src/engine/bridge.rs#L450-L480)).

## Reply conversion, backpressure and close

Store execution produces RESP2. For RESP3, the session converts only the reply for
the current command, parsing nested frame boundaries so CRLF inside bulk data remains
payload. Nulls and command-aware hash-pair or `EXEC` replies receive their RESP3
forms ([`src/session/dispatch.rs`](../../src/session/dispatch.rs#L400-L457),
[`src/session/reply.rs`](../../src/session/reply.rs#L1-L120)). `CLIENT REPLY OFF` or
`SKIP` suppresses the selected wire reply without undoing command state; accounting
still occurs in the common session epilogue.

When output is pending, the frontend stops parsing more input and flushes bounded
chunks. A write stall has its own deadline, independent of read idleness; `Action::Close`
marks the client closing but queued bytes are drained before teardown
([`src/server/pool.rs`](../../src/server/pool.rs#L79-L130),
[`src/server/pool.rs`](../../src/server/pool.rs#L163-L220)). Normal close unregisters
the client and releases admission. Shutdown first stops accepting, drains queued
responses and closes remaining clients at the configured deadline
([`src/server/reactor.rs`](../../src/server/reactor.rs#L424-L510)).

## Focused tests

- `tests/core_dispatch.rs` verifies authentication and ACL gates precede storage,
  transaction queueing and EXEC, binary-safe replies, and the distinct RESP2 versus
  RESP3 subscriber PING paths ([`tests/core_dispatch.rs`](../../tests/core_dispatch.rs#L13-L122)).
- `tests/frame_assembly_deadline.rs` covers trickled frames, silent partial-frame
  expiry, admission release, buffered commands held by `CLIENT PAUSE`, complete
  requests that outlive the assembly timeout, and all supported frontend modes
  ([`tests/frame_assembly_deadline.rs`](../../tests/frame_assembly_deadline.rs#L1-L203)).
- `tests/protocol_fuzz.rs` exercises the bounded parser against malformed and
  arbitrary byte input; it is a parser-safety check, not a claim of general Redis
  compatibility ([`tests/protocol_fuzz.rs`](../../tests/protocol_fuzz.rs#L1-L220)).
- `tests/server.rs` covers server-level lifecycle and transport behaviour, while
  the focused dispatch tests above pin the session/owner boundary and reply forms
  ([`tests/server.rs`](../../tests/server.rs#L1-L120)).

These tests establish the documented invariants for the implemented paths; passing a
focused test does not by itself establish compatibility with every Redis command or
client.

See [ownership and sharding](ownership-and-sharding.md), [client sessions and discovery](../protocol/client-sessions-and-discovery.md) and [persistence and recovery](../storage/persistence-and-recovery.md) for adjacent ownership, negotiation and replay detail.
