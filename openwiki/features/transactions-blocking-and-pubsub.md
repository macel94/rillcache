---
type: feature
title: Transactions, blocking and Pub/Sub
description: Session-local transactions, optimistic watches, blocked commands, pause handling and in-process Pub/Sub/keyspace notifications, including their ownership, queue and delivery boundaries.
tags: [transactions, watch, blocking, pubsub, notifications, sessions]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T20:24:47.149Z
sources:
  - id: openwiki-source-25016b93f9cf5f97ffcc38b0
    resource: repo://docs/collections.md
  - id: openwiki-source-f423c2121b5be8a6e4c32b01
    resource: repo://docs/pubsub.md
  - id: openwiki-source-37a426f7584544f2585efc9a
    resource: repo://docs/transactions.md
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
generated: { by: "openwiki/0.9.0", at: "2026-11-29T20:24:47.149Z" }
---

# Transactions, blocking and Pub/Sub

These facilities combine connection-owned state with owner-local data turns. A
`Session` owns transaction queues, watch tokens, subscriptions, blocked
continuations and a deferred paused command; the execution owner performs data
access and publication. None of these ephemeral queues or continuations is a
replicated or durable store feature.

## Transactions and optimistic watches

`MULTI` starts queueing on one session and returns `+OK`; nested `MULTI` is an
error. Supported commands are copied into the session queue and acknowledged
with `+QUEUED`, up to 10,000 commands. Unknown commands, table-arity errors,
connection/session commands, blocking commands and `SHUTDOWN` report an
immediate error and dirty the transaction, so `EXEC` returns `EXECABORT` without
running the queue. `WATCH` inside `MULTI` is rejected without dirtying it.
`PUBLISH` and `SPUBLISH` are ordinary queueable commands and publish only when
replayed by `EXEC`.

At `EXEC`, every queued command is authorised again, protecting against an ACL
change after queueing. The owner checks all watch tokens and then executes the
queue in order as one synchronous turn. It returns one RESP array (or the RESP3
conversion); a command error occupies an array element and does not roll back
earlier writes. A watch conflict returns a null array and executes no queued
command. `DISCARD`, `EXEC`, `QUIT` and disconnect clear transaction/watch state.

A watch records the owner, key, mutation version, logical presence and store
epoch. Expiry is made observable during snapshot/checking, so a changed
version, presence or epoch aborts. The bounded version metadata fails closed
when its capacity is exhausted or a flush advances the epoch: conservative
aborts are preferable to missing a mutation. This is optimistic locking, not a
durable transaction log, replication guarantee or crash-recovery commit.

```mermaid
sequenceDiagram
    participant Client
    participant Session
    participant Owner
    Client->>Session: MULTI and commands
    Session-->>Client: OK and QUEUED replies
    Client->>Session: EXEC
    Session->>Owner: re-authorise and validate watches
    alt watch changed
        Owner-->>Session: null array
    else valid
        Owner->>Owner: execute queued commands in order
        Owner-->>Session: one RESP array
    end
```

This sequence shows the session queue and the owner-local atomic execution turn.

## Blocking, polling and cancellation

A blocking list, sorted-set, stream or `WAITAOF` command first attempts its
operation. If it is not ready, the session stores a `Blocked` record containing
keys, deadline and a command-specific continuation, emits no reply and stops
parsing that connection. Pipelined commands therefore remain behind the
blocked command and are processed only after its complete reply. A zero timeout
has no deadline; invalid, negative, non-finite or out-of-range timeout values
are rejected by the relevant parser.

The server polls the blocked continuation rather than registering a
condition-variable waiter. Each poll retries the owner operation; success or
timeout clears the session record and produces the reply. `CLIENT UNBLOCK`
clears it with either a null timeout reply or an `UNBLOCKED` error. Disconnect,
reset and shutdown cleanup also remove the session state. Blocking status is
reported to the client/observability layer, but the continuation is not a
persistent queue. Owner turns commit successful pops before their keyspace
events are published, and only then does the session expose the reply.

```mermaid
stateDiagram-v2
    [*] --> Ready
    Ready --> Attempt: blocking command
    Attempt --> Ready: operation ready
    Attempt --> Blocked: operation empty
    Blocked --> Polling: owner poll
    Polling --> Blocked: still empty
    Polling --> Ready: value or timeout
    Blocked --> Ready: CLIENT UNBLOCK
    Blocked --> Closed: disconnect or reset
```

This lifecycle is session-local; polling and the mutation are owner-local, not a
cross-owner notification subscription. Blocking commands are rejected while
queueing in `MULTI`, so `EXEC` cannot suspend part-way through. A replayed
blocking-shaped command is consequently not a deferred wait.

## Pub/Sub subscriptions and delivery

Normal channels, patterns and sharded channels have separate owner-local
registrations. `SUBSCRIBE`/`PSUBSCRIBE` and `SSUBSCRIBE` update the session and
hub; their unsubscribe variants remove them. `PUBLISH` reaches exact and
matching pattern registrations, while `SPUBLISH` reaches only the independent
sharded namespace. Equal bytes in a normal and sharded channel do not cross
deliver. `PUBSUB` introspection reports the corresponding namespace.

Each admitted subscriber has a synchronous queue bounded to 1,024 frames. The
publisher uses non-blocking `try_send`; a full or disconnected queue removes
that registration rather than blocking the publisher or other subscribers.
Frames are formatted before enqueue and drained by the owning connection loop,
so pushed messages do not interleave with that connection's ordinary reply
stream. The queue-full counter is process-lifetime accounting for failed full
sends, not a delivery ledger.

In RESP2 subscriber mode only subscription commands, `PING`, `QUIT` and
`RESET` are allowed. RESP3 keeps ordinary commands available and represents
messages and confirmations as push frames. `RESET` removes subscriptions and
returns the session to RESP2. Subscription and `PUBSUB` introspection commands
are not queued in `MULTI`; `PUBLISH` and `SPUBLISH` are queued normally and
fan out when `EXEC` reaches them.

```mermaid
sequenceDiagram
    participant Publisher
    participant Hub
    participant Queue
    participant Connection
    Publisher->>Hub: PUBLISH or SPUBLISH
    Hub->>Queue: non-blocking send of formatted frame
    alt full or disconnected
        Hub-->>Hub: remove registration and drop frame
    else accepted
        Queue->>Connection: owning loop drains frame
        Connection-->>Connection: write complete frame
    end
```

This sequence shows why a slow subscriber cannot stall publishers or healthy
subscribers.

Delivery is process-local and at-most-once: it is not persisted or replicated,
has no acknowledgement, replay or dead-letter queue, and provides no ordering
contract across independent publishers. Reconnects must subscribe again and
receive no messages published while disconnected. Sharded Pub/Sub is a separate
namespace, not cluster hash-slot routing.

## Keyspace notifications

`--notify-keyspace-events` and `CONFIG SET notify-keyspace-events` enable
Redis-shaped channels:

```text
__keyspace@0__:<key>     payload: <event>
__keyevent@0__:<event>   payload: <key>
```

`K` and `E` select channel shape. `g$lshztxe` select generic, string, list, set,
hash, sorted-set, stream, expired and evicted categories; `A` expands to those
categories. The implementation also supports `m` key-miss and `n` new-key
categories. Module notifications and unknown flags are rejected. Events are
published only for actual supported changes or configured miss/new/lifecycle
observations; rejected, wrong-type and other non-mutating writes do not create
mutation events.

Lifecycle records are held in bounded per-kind queues of 1,024 entries and older
records can be dropped under pressure. They are drained around the triggering
command or maintenance pass before that command's own mutation events. Within a
transaction, command events retain execution order. Blocking pops publish their
pop event after the owner commits. No event is queued for an offline subscriber
and reconnect does not replay it. Notifications are therefore process-local,
at-most-once and unsuitable as an audit log or durable work queue; cross-owner
or cross-connection global ordering is not promised.

When enabled, mutation capture and publication use the store's exclusive
transaction gate. Publication happens after changed keys are captured and
before the mutating client reply is written, but this does not establish a
global happens-before order between independent connections.

## Pause, monitoring and boundaries

`CLIENT PAUSE` can defer at most one command on a session. Write-only pause
defers writes; all-command pause also defers reads. `CLIENT PAUSE`,
`CLIENT UNPAUSE`, `AUTH`, `HELLO` and `QUIT` remain management/handshake
exceptions. The deferred command runs when the pause no longer applies, so
`EXEC`, a publish or a notification-producing mutation may be delayed without
changing its session-local rules. Pause does not itself wake a blocked command.

`MONITOR` observes accepted commands through the common execution path,
including commands that later queue or execute in `EXEC`; it is not a durable
Pub/Sub or notification stream. A connection cannot parse ordinary pipelined
commands while blocked, RESP2 ordinary commands are restricted while
subscribed, and a paused session holds one deferred command. These are separate
session states; owner reservations/data turns do not make their queues durable.

## Focused tests and source map

- Transaction control flow, queue limits, ACL re-checks, watch conflicts and
  no-rollback execution: `src/session/tests.rs`, `src/engine/transaction_tests.rs`
  and `tests/transaction_tests.rs`.
- Blocking success, timeout, wrong type, pipeline ordering, unblock and idle
  behaviour: `tests/blocking.rs` and the blocking/session tests.
- Normal and sharded namespace separation, push framing and queue behaviour:
  `tests/pubsub.rs`, `tests/sharded_pubsub.rs` and `tests/pubsub_queue.rs`.
- Notification flags, event ordering, blocking-pop publication and reconnect
  loss: `tests/notifications.rs` and `tests/notifications_reconnect.rs`.

The implementation boundaries are [transactions](../../docs/transactions.md),
[Pub/Sub](../../docs/pubsub.md), [notifications](../../docs/notifications.md),
`src/session/transaction.rs`, `src/session/blocking.rs`,
`src/session/pubsub.rs`, `src/engine/transaction.rs`, `src/engine/blocking.rs`,
`src/engine/pubsub.rs` and `src/engine/notify.rs`.
