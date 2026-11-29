---
type: feature
title: Transactions, blocking and Pub/Sub
description: How connection-local transactions and watches are validated, how blocked sessions poll and resume, and how bounded Pub/Sub and keyspace-notification delivery behave across owners and reconnects.
tags: [transactions, watch, blocking, pubsub, notifications, delivery]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T16:32:45.362Z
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
  - id: openwiki-source-bdb6200ca6ace0a9eb8c731e
    resource: repo://tests/notifications_reconnect.rs
  - id: openwiki-source-7625d5d5bc504a45e266b479
    resource: repo://tests/pubsub_queue.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T16:32:45.362Z" }
---

# Transactions, blocking and Pub/Sub

These features split responsibilities at the connection boundary and the data
ownership boundary. A session owns transaction, subscription, blocked and paused
state; an owner (or the router coordinating several owners) performs data work,
journal commits and notification publication. This distinction matters when a
connection is disconnected: ephemeral session state is not a durable store
feature.

## MULTI, EXEC and WATCH

`MULTI` creates connection-local state and replies `+OK`; nesting is an error.
Commands are copied into the queue and acknowledged with `+QUEUED`. The queue is
bounded at 10,000 commands. Unknown commands, wrong arity, session commands
(`HELLO`, `CLIENT`, `SELECT`, `AUTH`, subscription commands and `PUBSUB`), blocking
commands and `SHUTDOWN` make it dirty. `EXEC` then returns `EXECABORT` without
running the queue. `QUIT` is immediate and discards transaction state, while
`WATCH` inside `MULTI` is rejected without dirtying the queue.

Before execution, every queued command is authorised again. An ACL change between
queueing and `EXEC` therefore cannot allow a revoked command to run. In a
single-owner turn, `EXEC` checks watches and executes the queue in order, emitting
one RESP array. A command error is an array element; earlier successful writes are
not rolled back.

In multi-owner mode the router derives all participating owners from both the
queued commands and watched keys. It reserves those owners, probes every watch,
then replays the batch while the reservation is held. Commands are not independently
routed and another data operation cannot interleave between them. This is the
transaction atomicity boundary; it is not a claim that the queue is durable or
that a failed command rolls back earlier commands.

```mermaid
sequenceDiagram
    participant Session
    participant Router
    participant Owners
    Session->>Session: copy queued commands
    Session->>Router: EXEC with watch tokens
    Router->>Owners: reserve participants
    Owners-->>Router: probe versions and presence
    alt watch changed
        Router-->>Session: null array
    else watches valid
        Router->>Owners: replay commands in order
        Owners-->>Session: one RESP array
    end
```

This sequence shows the reservation and watch-check path shared by single- and multi-owner execution.

`WATCH key ...` snapshots each key's mutation version, logical presence and owner
store epoch. `UNWATCH`, `DISCARD`, `EXEC`, `QUIT` and disconnect clear the snapshot.
At `EXEC`, a version, presence/expiry or epoch mismatch aborts with a null array and
changes no data. `FLUSHDB`/`FLUSHALL`, or exhaustion of the bounded 65,536-entry
version table (or its 4 MiB key-byte budget), advances the epoch and fails
outstanding watches closed: a false abort is preferred to missing a mutation.

## Blocking commands and wakeups

Blocking list, list-move, sorted-set, stream and `WAITAOF` commands first attempt
the operation. If it is not ready, the session stores a `Blocked` record containing
keys, a deadline and a command-specific continuation. It emits no reply and stops
parsing that connection; pipelined input remains ordered behind the blocked command
and runs after its reply. Blocked clients are exempt from ordinary socket inactivity,
but still honour the command timeout. Zero waits forever. Invalid, negative, NaN,
infinite or out-of-range values are rejected (with the command-specific parser
where applicable).

The relevant owner operation is retried by bounded polling at about 10 ms. This is
not a condition-variable wakeup and does not guarantee a precise latency. A
successful pop/move commits journal records and publishes its keyspace events
before the session makes the reply available. A timeout or `CLIENT UNBLOCK` clears
the record; `CLIENT UNBLOCK` can request either a null timeout reply or an
`UNBLOCKED` error. Disconnect and reset/shutdown cleanup also clear blocked state.
The state is exposed through blocked-client counters and `INFO`/`CLIENT LIST`
observability.

```mermaid
stateDiagram-v2
    [*] --> Ready
    Ready --> Attempt: blocking command
    Attempt --> Ready: value available
    Attempt --> Blocked: empty
    Blocked --> Polling: owner poll
    Polling --> Blocked: still empty
    Polling --> Ready: value or timeout
    Blocked --> Ready: CLIENT UNBLOCK
    Blocked --> Closed: disconnect or reset
```

This lifecycle is session state; the owner performs each retry and mutation.

Blocking and connection-local commands are rejected while queueing rather than
being allowed to suspend `EXEC`. `BLMPOP`, `BZMPOP` and blocking `XREAD` variants
accepted by the command table execute one non-blocking attempt when replayed by
`EXEC`.

For a multi-owner blocking operation, the router reserves the participating owners,
gathers the relevant entries into a scratch executor, applies the operation, and
scatters changed entries back before releasing the reservation. This keeps a
cross-owner attempt coherent, but the blocked continuation is still session-local;
it is not a persistent waiter or a cross-process notification subscription.

## Pub/Sub and session modes

`SUBSCRIBE`/`PSUBSCRIBE`, `SSUBSCRIBE` and their unsubscribe commands use separate
exact-channel, pattern and sharded-channel tables. Matching normal and sharded
channel bytes therefore does not cross-deliver. Each subscriber has a bounded
1,024-frame synchronous queue. Publishers use `try_send`; a full or disconnected
queue removes that subscriber rather than blocking the publisher or another
subscriber. Frames are formatted before enqueue and drained by the owning
connection loop, so pushes do not interleave with that connection's ordinary reply
stream.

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
    Hub->>Queue: try_send formatted frame
    alt queue full or disconnected
        Hub-->>Hub: remove subscriber and drop frame
    else accepted
        Queue->>Connection: drain frame
        Connection-->>Connection: write complete frame
    end
```

This flow shows why a slow subscriber cannot stall publishers or healthy subscribers.

Delivery is process-local and at-most-once: it is not persisted or replicated and
has no acknowledgement, replay, dead-letter queue or cross-owner ordering contract.
A reconnect receives only messages published after it subscribes. Sharded Pub/Sub
is a namespace split, not cluster hash-slot routing; `SPUBLISH` reaches only
sharded subscribers and `PUBLISH` reaches only normal/pattern subscribers.

## Keyspace notifications and ordering

`--notify-keyspace-events` and `CONFIG SET notify-keyspace-events` enable Redis-shaped
channels:

```text
__keyspace@0__:<key>     payload: <event>
__keyevent@0__:<event>   payload: <key>
```

`K` and `E` select the channel shape. `g$lshztxe` select generic, string, list,
set, hash, sorted-set, stream, expired and evicted categories. `A` expands to those
categories. The implementation also supports explicit `m` key-miss and `n` new-key
categories; module notifications are not supported and unknown flags are rejected.
A mutation that did not take effect (for example a rejected conditional, wrong type
or payload error) emits no mutation event.

Expiry, eviction and related lifecycle queues are bounded at 1,024 records and drop
their oldest records under pressure. Lifecycle events are drained around the
triggering command or maintenance pass before that command's own mutation events;
within a transaction, command events retain execution order. Blocking pops publish
their pop events after the owner commits the mutation. No event is queued for an
offline subscriber. Notification delivery is process-local, at-most-once,
non-persistent and non-replicated, so notifications are not an audit log or durable
work queue.

## MONITOR and CLIENT PAUSE interactions

MONITOR observes accepted commands through the common execution path, including
commands that later queue or execute as part of a transaction. Monitor lines are
bounded and credentials are redacted; monitoring does not turn Pub/Sub or
notifications into a durable stream.

`CLIENT PAUSE` defers at most one command on a connection. A write-only pause
defers writes while allowing reads; an all-command pause also defers reads.
`CLIENT PAUSE`, `CLIENT UNPAUSE`, `AUTH`, `HELLO` and `QUIT` remain usable as
management/handshake exceptions. A deferred command runs when the pause ends, so a
pause can delay `EXEC`, a publish, a notification-producing mutation or a blocked
command's transition without changing their connection-local state rules. Paused
and blocked connections remain visible to session/observability counters; a pause
does not itself wake a blocked data wait.

Transactions, blocking waits, Pub/Sub delivery and pause are separate session
states: a connection cannot parse new commands while blocked, cannot use ordinary
RESP2 commands while subscribed, and may have one paused command waiting for the
pause to end. Owner reservations protect each data turn, but do not make ephemeral
queues, notifications or blocked continuations durable across disconnect or process
boundaries.

## Focused tests

- `tests/blocking.rs` covers wake-up after a push, key-order selection, timeout,
  wrong-type handling, pipelining behind a blocked command and idle-timeout exemption.
- `tests/client_unblock.rs` covers targeted timeout/error wakeups and RESP3 timeout
  representation.
- `tests/pubsub_queue.rs` pins the 1,024-frame bound, overflow accounting,
  disconnected-subscriber removal and non-replay on resubscription.
- `tests/sharded_pubsub.rs` checks normal/sharded namespace separation and execution
  in single- and multi-worker modes.
- `tests/notifications_reconnect.rs` checks channel ordering, no-op silence and
  loss across disconnect/reconnect.
- `src/engine/transaction_tests.rs` exercises watch conflict, queue validation
  and execution ordering.
