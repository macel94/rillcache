---
type: architecture
title: Request lifecycle
description: Trace a Rillcache command from bounded socket input through RESP framing, session admission and authorisation, local or deferred execution, effect commit, reply conversion and ordered socket flushing.
tags: [request-path, resp, dispatch, journal, session, replies]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T10:44:47.088Z
sources:
  - id: openwiki-source-ccfe8cc4504f25c304787a46
    resource: repo://src/engine.rs
  - id: openwiki-source-350cb0ce838ab0c30fe785a9
    resource: repo://src/engine/journal.rs
  - id: openwiki-source-b138603b71267515f1605cc6
    resource: repo://src/protocol.rs
  - id: openwiki-source-879290b4e204edae388f4406
    resource: repo://src/server/multi.rs
  - id: openwiki-source-826a4ccc1ae5223deb619db9
    resource: repo://src/server/pool.rs
  - id: openwiki-source-24a66ac673c5f61cbcd03906
    resource: repo://src/session/dispatch.rs
  - id: openwiki-source-bf6cda76234f60dd7eecaa7f
    resource: repo://src/session/mod.rs
  - id: openwiki-source-cf4980b5015623603aeae602
    resource: repo://src/session/reply.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T10:44:47.088Z" }
---

# Request lifecycle

A command crosses bounded framing, per-connection policy, owner execution, effect
commit and transport writeback. The separation is important: socket code never
holds an owner data borrow, while the session retains ordering and connection-local
state.

## End-to-end path

```mermaid
sequenceDiagram
    participant Socket as Socket loop
    participant Parser as RESP parser
    participant Session as Session
    participant Owner as Owner executor
    participant Journal as Journal and notifications
    Socket->>Parser: bounded buffered bytes
    alt incomplete frame
        Parser-->>Socket: no request yet
        Socket->>Socket: retain input and read more
    else malformed or oversized frame
        Parser-->>Socket: protocol error
        Socket->>Socket: queue error and close after flush
    else complete command
        Parser->>Session: borrowed RESP arguments
        Session->>Session: budget, auth, ACL, subscriber and MULTI gates
        alt local connection command
            Session-->>Socket: local reply and action
        else eligible deferred data command
            Session->>Owner: ordered owner batch
            Owner-->>Session: owner reply in pipeline slot
        else synchronous data command
            Session->>Owner: one owner turn
            Owner->>Owner: mutate data
            opt journal or notifications enabled
                Owner->>Journal: capture, append and publish after append
                Journal-->>Owner: commit or error
            end
            Owner-->>Session: RESP2 reply and action
        end
        Session->>Session: RESP3 conversion and accounting
        Session-->>Socket: output buffer
        Socket->>Socket: bounded flush
    end
```

*The sequence shows normal, deferred and failure exits from one parsed request.*

## 1. Receive and frame

The pool reads into a connection buffer with room capped by `Limits.max_frame_bytes`
and uses a bounded output chunk. If the input buffer is full, it queues a protocol
error and closes; partial writes leave output in place, so a slow reader applies
backpressure rather than causing unbounded queueing. A poll pass processes at most
64 commands and stops when the output quantum is reached.

`dispatch_request` accepts RESP arrays of bulk strings and Redis inline commands.
RESP argument payloads borrow slices of the input buffer; inline tokens own decoded
bytes only while the callback runs. Advertised lengths are checked before payload
use, and `Ok(None)` means that more bytes are needed. The callback is invoked once
only for a complete valid frame. Null bulk arguments, empty arrays, invalid CRLF,
oversized bulk or frame lengths and too many arguments are distinct protocol
errors.

The defaults are a 2 MiB frame, a 1 MiB bulk string and an argument cap calculated
from the frame (`max_frame_bytes / 6`, clamped between 1,024 and 1 Mi). Thus the
default argument cap is 349,525, not 1,024; custom limits can change all three
values. The exact canonical `*1\r\n$4\r\nPING\r\n` frame takes a 14-byte fast path,
while fragmented and non-canonical PING frames use the normal bounded parser.

## 2. Session admission and policy

`Session` owns protocol mode, identity, authentication, `MULTI`/`WATCH`,
subscriptions, monitor and blocking/pause state, reply suppression and the
optional deferred command. `execute_on` also admits against command budgets before
execution; AUTH, HELLO and QUIT remain handshake exceptions when a budget is
exhausted.

For the common path, execution records the command and optional `MONITOR` event,
handles `RESET`, then applies authentication and ACL checks (including key and
channel permissions). RESP2 subscriber restrictions follow. `MULTI` queueing and
connection-local commands such as `HELLO`, `CLIENT`, `AUTH`, `ACL`, `SELECT`, pub/sub,
blocking operations and `SHUTDOWN` are handled before ordinary store dispatch.
Denials are replies and audit/denial events; command, key, keyspace and channel
denials dirty an active transaction.

## 3. Synchronous and deferred execution

Ordinary store commands use the `Execution` boundary, implemented by the shard
executor and compatibility store. The owner refreshes configuration when its epoch
changes and runs a command in one synchronous turn; no `Data` borrow survives into
socket I/O.

In multi-owner mode, `may_defer` admits only an ordinary command that the store can
batch without changing session state or reply order. Transactions, subscriptions,
monitoring, blocking, pause, latency collection and commandstats disable deferral;
connection commands are explicitly synchronous. A deferred command produces no
reply at admission: its command and start time enter an ordered owner batch, and
its reply is appended in the original pipeline position. If a later command cannot
join an existing batch, the router keeps it as a synchronous tail rather than
letting it overtake the batch.

`PING`, `GET`, `SET` and `ECHO` have session-side fast handling where permitted;
other data commands go through family routing. The owner is the safe extension
boundary for command implementations because it preserves mutation, journalling
and notification ordering.

## 4. Effects and journal commit

When journalling or notifications are disabled, the executor skips effect capture.
Otherwise it records journal and flush sequence marks before execution, then asks
`Data` for changes since those marks. A flush produces a full `FLUSHALL` image;
otherwise changed keys are encoded as canonical writes, with collection and stream
deltas where applicable and bounded journal-record sizing.

Journal append happens before notifications are published. An append failure
truncates the command's already-produced reply and replaces it with an append-only
error; inability to borrow data or the journal is likewise surfaced as an internal
journal error. Lifecycle and keyspace events are published only after a successful
append (or after effect capture when no journal is configured). The journal stores
write records; recovery replays those records through the normal command semantics.

## 5. Reply conversion and accounting

The engine writes RESP2 bytes. The session converts the newly written reply only for
RESP3 clients. Conversion parses RESP frame boundaries recursively: bulk payloads,
arrays, simple strings, errors and integers are handled without searching inside
payloads; null bulk and null arrays become RESP3 nulls. Hash-pair replies and
`EXEC` replies have command-aware conversions. If internal output is malformed or
has trailing bytes, conversion returns it unchanged rather than partially rewriting
it.

After a non-deferred command, the epilogue records commandstats and latency where
enabled, records slowlog data (including queue time for deferred replies when they
arrive), and records error statistics for error replies. `CLIENT REPLY OFF` and
`SKIP` suppress the session's reply while preserving state transitions. `Action::Close`
causes the transport to stop after pending output has been flushed; protocol errors,
QUIT and requested shutdown therefore do not discard their final reply.

## 6. Flushing and failure behaviour

The pool flushes at most a bounded chunk per pass. It drains complete buffered input
before reading again, but stops parsing when output is pending, so a slow client
cannot make the output queue grow indefinitely. A partial write retains the
unsent suffix. Frame assembly deadlines close connections stuck on incomplete input,
and a write-stall deadline closes connections that stop draining replies.

In the single-owner path, inline execution naturally preserves pipeline order. In
multi-owner mode, complete frames are consumed into bounded batches, while a
partial frame remains buffered. Deferred replies and any synchronous tail are
recombined in their original order; a full deferred admission leaves input
unconsumed for retry, avoiding duplication or skipped commands.

See [network frontends and client handoff](network-frontends.md) for the transport
handoff and [client protocol, sessions and discovery](../protocol/client-sessions-and-discovery.md)
for negotiation. Durability and replay are covered by
[persistence and recovery](../storage/persistence-and-recovery.md).
