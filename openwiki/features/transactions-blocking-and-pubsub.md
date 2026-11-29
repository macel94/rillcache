---
type: feature
title: Transactions, blocking and pub/sub
description: How connection-local MULTI/EXEC and WATCH state is reserved and checked, how blocked sessions poll and resume, and how pub/sub, monitoring and keyspace notifications interact with RESP sessions.
tags: [transactions, watch, blocking, pubsub, notifications, delivery]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T10:44:47.088Z
sources:
  - id: openwiki-source-25016b93f9cf5f97ffcc38b0
    resource: repo://docs/collections.md
  - id: openwiki-source-f423c2121b5be8a6e4c32b01
    resource: repo://docs/pubsub.md
  - id: openwiki-source-084743025f42ef1296943886
    resource: repo://src/engine/blocking.rs
  - id: openwiki-source-b156f0c5004fc1ca4c6d7464
    resource: repo://src/engine/data.rs
  - id: openwiki-source-350cb0ce838ab0c30fe785a9
    resource: repo://src/engine/journal.rs
  - id: openwiki-source-4391be2df097d2c8de6ea07e
    resource: repo://src/engine/monitor.rs
  - id: openwiki-source-91490506fb475e263ea9c0a2
    resource: repo://src/engine/notify.rs
  - id: openwiki-source-7f97436ed7b8fa082ad61059
    resource: repo://src/engine/pubsub.rs
  - id: openwiki-source-74d568dc47e4ce6770c164e9
    resource: repo://src/engine/router.rs
  - id: openwiki-source-25333cc3d57e3513eb3cde72
    resource: repo://src/engine/transaction.rs
  - id: openwiki-source-e1669575eac993a1c0965ce5
    resource: repo://src/session/blocking.rs
  - id: openwiki-source-24a66ac673c5f61cbcd03906
    resource: repo://src/session/dispatch.rs
  - id: openwiki-source-bf6cda76234f60dd7eecaa7f
    resource: repo://src/session/mod.rs
  - id: openwiki-source-85abdb7e634c38848967718d
    resource: repo://src/session/pause.rs
  - id: openwiki-source-7961d265231bc3dc15731437
    resource: repo://src/session/transaction.rs
  - id: openwiki-source-6ec7c3dd489d0274afe6d278
    resource: repo://tests/blocked_clients.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T10:44:47.088Z" }
---

# Transactions, blocking and pub/sub

These facilities keep state at the connection boundary while data and reservations
belong to the engine. A session decides whether a command is queued, deferred,
subscriber-only or paused; an owner executes the resulting data operation and
commits its journal and notification work.

## MULTI, EXEC and WATCH

`MULTI` creates connection-local state and replies `+OK`; nesting is an error.
Queued commands are copied by value, acknowledged with `+QUEUED`, and limited to
10,000 entries. Unknown commands, wrong arity, session commands (`HELLO`,
`CLIENT`, `SELECT`, `AUTH`, subscription commands and `PUBSUB`), blocking commands
and `SHUTDOWN` make the queue dirty. `EXEC` then returns `EXECABORT` without
running the queue. `QUIT` is immediate and discards transaction state; `WATCH`
inside `MULTI` is rejected without dirtying the queue.

Before execution, the session authorises every queued command again. Thus an ACL
change after queueing cannot make a revoked command run. In a single-owner turn,
`EXEC` validates watches and emits one RESP array while executing commands in
order. A command error is an array element and does not roll back earlier writes.

In multi-owner mode the router calculates every participating owner, takes one
reservation across them, rechecks all watch tokens, then replays the queue while
the reservation is held. This is the cross-owner atomicity boundary: constituent
commands are not independently routed and another data operation cannot
interleave between them.

```mermaid
sequenceDiagram
    participant Session
    participant Router
    participant Owners
    Session->>Session: queue copied commands
    Session->>Router: EXEC with watch tokens
    Router->>Owners: reserve all participants
    Owners-->>Router: validate versions and presence
    alt watch changed
        Router-->>Session: null array
    else valid
        Router->>Owners: execute queue in order
        Owners-->>Session: one RESP array
    end
```

The diagram shows the reservation and watch-check path for both single- and multi-owner execution.

`WATCH key ...` snapshots each key's mutation version, logical presence and owner
store epoch. `UNWATCH`, `DISCARD`, `EXEC`, `QUIT` and disconnect clear the snapshot.
At `EXEC`, a version, presence/expiry or epoch mismatch aborts with a null array and
changes no data. `FLUSHDB`/`FLUSHALL`, or exhaustion of the bounded 65,536-entry
version table (and its key-byte budget), advances the epoch and fails outstanding
watches closed: a false abort is preferred to missing a mutation.

## Blocking commands and wakeups

Blocking list, list-move, sorted-set, stream and `WAITAOF` commands first attempt
the operation. If it is not ready, the session stores a `Blocked` record containing
keys, a deadline and a command-specific continuation, emits no reply, and stops
parsing that connection. Pipelined input stays in the bounded input buffer and is
processed in order after the blocked command completes. The wait is exempt from
ordinary socket inactivity, but honours the command timeout; zero waits forever and
invalid, negative, NaN, infinite or out-of-range values are rejected.

The owner polls the relevant operation roughly every 10 ms. This is bounded
polling, not a condition-variable wakeup or a push notification. A successful
pop/move commits journal records and keyspace notifications before its reply is
made available. Timeout, `CLIENT UNBLOCK`, disconnect and shutdown clear the
blocked flag; `CLIENT UNBLOCK` can return either a null timeout reply or an
`UNBLOCKED` error. The blocked state is exposed through `INFO` and `CLIENT LIST`.

```mermaid
stateDiagram-v2
    [*] --> Ready
    Ready --> Attempt: blocking command
    Attempt --> Ready: value available
    Attempt --> Blocked: empty
    Blocked --> Blocked: poll at about 10 ms
    Blocked --> Ready: value, timeout or CLIENT UNBLOCK
    Blocked --> Closed: disconnect or shutdown
```

This lifecycle describes session state; the owner performs the actual retry and mutation.

Blocking and connection-local commands are rejected while queueing rather than
being allowed to suspend `EXEC`. `BLMPOP`, `BZMPOP` and blocking `XREAD` variants
accepted by the command table execute a single non-blocking attempt at `EXEC`.

## Pub/sub and session modes

`SUBSCRIBE`/`PSUBSCRIBE`, `SSUBSCRIBE` and their unsubscribe commands use separate
exact-channel, pattern and sharded-channel namespaces. Matching normal and sharded
channel bytes therefore does not cross-deliver. Each subscriber has a bounded
1,024-frame queue; publishers use `try_send`, and remove full or disconnected
subscribers instead of blocking. Frames are formatted before enqueue and drained
and written by the owning connection loop, so pushes do not interleave with that
connection's normal reply stream.

RESP2 subscriber mode permits only subscribe/unsubscribe variants, `PING`, `QUIT`
and `RESET`. RESP3 retains ordinary commands and represents messages and
subscription replies as push frames. `RESET` removes subscriptions and returns the
session to RESP2. Subscription changes and `PUBSUB` introspection are not queued
in `MULTI`; `PUBLISH` and `SPUBLISH` are ordinary queued commands and publish when
`EXEC` reaches them.

```mermaid
sequenceDiagram
    participant Publisher
    participant Hub
    participant Queue
    participant Connection
    Publisher->>Hub: PUBLISH or SPUBLISH
    Hub->>Queue: non-blocking frame send
    alt queue full or disconnected
        Hub-->>Hub: remove subscriber and drop frame
    else accepted
        Queue->>Connection: drain frame
        Connection-->>Connection: write complete frame
    end
```

This flow shows why a slow subscriber cannot stall publishers or other subscribers.

Delivery is process-local and at-most-once: it is not persisted or replicated and
has no acknowledgement, replay, dead-letter queue or cross-publisher ordering
contract. Sharded pub/sub is a namespace split, not cluster hash-slot routing.

## Keyspace notifications and ordering

`--notify-keyspace-events` and `CONFIG SET notify-keyspace-events` enable Redis-shaped
channels:

```text
__keyspace@0__:<key>     payload: <event>
__keyevent@0__:<event>   payload: <key>
```

`K` and `E` select the channel shape. `g$lshztxe` select generic, string, list,
set, hash, sorted-set, stream, expired and evicted categories. `A` expands to those
categories. The implementation also supports the explicit `m` key-miss and `n` new-key
categories; module notifications are not supported, and unknown flags are rejected. A mutation that did not take effect (for example a rejected conditional,
wrong type or payload error) emits no mutation event.

Lifecycle queues for expiry, eviction and related key events are bounded at 1,024
records and drop their oldest records under pressure. Lifecycle events are drained
around the triggering command/maintenance pass before that command's own mutation
events; within a transaction, command events retain execution order. Blocking pops
emit their pop events after the owner commits the mutation. No event is queued for
an offline subscriber. Notification delivery is at-most-once, process-local,
non-persistent and non-replicated, so notifications are not an audit log or durable
work queue.

## MONITOR and CLIENT PAUSE interactions

MONITOR observes accepted commands through the session's common execution path,
including commands that later queue or execute as part of a transaction. Monitor
lines are bounded and credentials are redacted; monitoring does not turn pub/sub
or notifications into a durable stream.

`CLIENT PAUSE` defers at most one command on a connection. A write-only pause
defers writes while allowing reads; an all-command pause also defers reads.
`CLIENT PAUSE`, `CLIENT UNPAUSE`, `AUTH`, `HELLO` and `QUIT` remain usable as
management/handshake exceptions. A deferred command is executed when the pause
ends, so pause can delay an `EXEC`, a publish, a notification-producing mutation
or a blocked-command transition without changing their connection-local state
rules. Paused and blocked connections remain visible to the session/observability
counters, and a pause does not itself wake a blocked data wait.

Transactions, blocking waits, pub/sub delivery and pause are therefore separate
session states: a connection cannot parse new commands while blocked, cannot use
ordinary RESP2 commands while subscribed, and may have one paused command waiting
for the pause to end. The owner reservation still protects each data turn.
