---
type: feature
title: Transactions, blocking and Pub/Sub
description: Session-local transactions, optimistic watches, blocked commands, pause handling and in-process Pub/Sub/keyspace notifications, including their ownership, queue and delivery boundaries.
tags: [transactions, watch, blocking, pubsub, notifications, sessions]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T06:28:50.086Z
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
  - id: openwiki-source-2d83b8f3eb99936a26e47924
    resource: repo://src/engine/streams.rs
  - id: openwiki-source-16d5a915c8d16cb1ab8f97b3
    resource: repo://src/engine/transaction_tests.rs
  - id: openwiki-source-25333cc3d57e3513eb3cde72
    resource: repo://src/engine/transaction.rs
  - id: openwiki-source-e1669575eac993a1c0965ce5
    resource: repo://src/session/blocking.rs
  - id: openwiki-source-398af0f08423ef84077edcbb
    resource: repo://src/session/command.rs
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
  - id: openwiki-source-b48410a307972d5de7964aac
    resource: repo://tests/blocking.rs
  - id: openwiki-source-e3f1dc4a877677708b48ab6d
    resource: repo://tests/client_unblock.rs
  - id: openwiki-source-bdb6200ca6ace0a9eb8c731e
    resource: repo://tests/notifications_reconnect.rs
  - id: openwiki-source-7625d5d5bc504a45e266b479
    resource: repo://tests/pubsub_queue.rs
  - id: openwiki-source-90e2a98d4d22408cc99ad3cc
    resource: repo://tests/pubsub.rs
  - id: openwiki-source-231e0f89c89fa04fc6819752
    resource: repo://tests/sharded_pubsub.rs
  - id: openwiki-source-f973395715fc1b666fbe1c33
    resource: repo://tests/stream_block_group.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T06:28:50.086Z" }
---

# Transactions, blocking and Pub/Sub

These features keep transient state at the connection boundary while data work
runs in an owner turn. A `Session` owns the transaction queue, watch snapshots,
subscriptions, blocked continuation and paused command. The execution owner
performs data access and publication. None of these queues or continuations is
durable storage or replication state.

## Transactions and optimistic watches

`MULTI` starts queueing on one session and returns `+OK`; nested `MULTI` is an
error. Queue-time validation checks the command table, arity, queue limit (10,000)
and session restrictions. Unknown commands, arity errors, and session/connection commands (including
`BLPOP` and `BRPOP`) produce an immediate error and mark the transaction dirty,
so `EXEC` returns `EXECABORT` without running it. The queue-time guard is a
command classification rule, not a blanket rule for every command whose name
starts with `B`; commands not classified as session commands can still be
queued and are executed by the owner path at `EXEC`.
`WATCH` inside `MULTI` is rejected without dirtying the queue. `PUBLISH` and
`SPUBLISH` are queueable and publish only when replayed by `EXEC`.

`EXEC` performs an authorisation check again for every queued command. It then
reserves every participating owner in increasing order, rechecks all watch
tokens while those owners are fenced, and replays the queue in order. This is a
non-interleaved execution turn, not a durable commit protocol. For a
multi-owner transaction, the router gathers cloned entries into a bounded
scratch executor and scatters only keys that the command actually touched; the
scratch copy is capped at 32 MiB. Reservation, gathering or finalisation
failure is reported as an internal error and does not provide a partial
transaction guarantee.

The result is one RESP array (or its RESP3 conversion): a command error occupies
one element and does not roll back earlier writes. A watch conflict returns a
null array and executes no queued command. `DISCARD`, `EXEC`, `QUIT` and
disconnect clear transaction/watch state. A watch token records its owner, key,
mutation version, logical presence and store epoch. Snapshot/checking makes
expiry observable, so a changed version, presence or epoch aborts. Version
metadata is bounded; exhaustion fails closed, and a flush advances the epoch.
This is optimistic locking, not a replication or crash-recovery guarantee.

```mermaid
sequenceDiagram
    participant Client
    participant Session
    participant Router
    participant Owners
    Client->>Session: MULTI and commands
    Session-->>Client: OK and QUEUED replies
    Client->>Session: EXEC
    Session->>Router: queued commands and watch tokens
    Router->>Owners: reserve participating owners
    Router->>Owners: recheck watches and execute in order
    alt watch changed
        Owners-->>Router: abort
        Router-->>Session: null array
    else valid
        Owners-->>Router: command results
        Router-->>Session: one RESP array
    end
```

This shows the session queue, the router reservation boundary and the owner-local
execution turn.

## Blocking, polling and cancellation

A blocking list, sorted-set, stream or `WAITAOF` command first attempts its
operation. If it is not ready, the session stores a `Blocked` record containing
keys, deadline and a command-specific continuation, emits no reply and stops
parsing that connection. Commands already pipelined behind it run only after
the blocked command has produced its complete reply. A zero timeout has no
deadline; invalid, negative, non-finite or out-of-range timeout values are
rejected by the relevant parser.

The server polls the continuation rather than registering a condition-variable
waiter; the owner polls a ready list at roughly 10 ms intervals. Each poll
retries the owner operation, so an unrelated eviction is not a wake-up event.
Success or timeout clears the session record and produces the reply.
`CLIENT UNBLOCK` targets one blocked client and clears it with either a null
timeout reply or an `UNBLOCKED` error; a second unblock returns zero.
Disconnect, reset and shutdown cleanup also remove session state.

A cross-owner blocking operation reserves all participating owners, gathers the
relevant entries into a scratch executor, runs the blocking operation once, and
scatters only its writes before releasing the reservations. Thus it can provide
one owner-fenced data turn, but it does not turn the session continuation into
shared or durable state. A successful blocking pop commits the mutation and
journal work before publishing its pop notification and exposing the reply.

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

This is session-local state: polling and mutation are owner-local, not a
cross-owner notification subscription. Blocking commands are rejected while
queueing in `MULTI`, so `EXEC` cannot suspend part-way through.

### Streams and consumer groups are a different coordination choice

`XREAD BLOCK` and `XREADGROUP BLOCK` use the same session-local blocked
continuation and polling machinery, but streams provide durable entries rather
than one-shot list delivery. A consumer group also records consumer progress
and pending ownership in the stream data model; use it when readers need
consumer identity, pending-entry recovery or explicit acknowledgement (`XACK`).
That pending-entry model is where redelivery belongs: a group can make an
existing pending entry visible again through its claim or recovery paths, and
`XACK` completes that ownership lifecycle. It is not a Pub/Sub delivery
guarantee. A plain blocked list pop has none of those replay or acknowledgement
semantics: a successful pop removes the value before the reply. Blocking stream
reads therefore offer the stream/group coordination model, not a wake-up
channel for other blocked commands.

## Pub/Sub subscriptions and delivery

Normal channels, patterns and sharded channels use separate registration maps.
`SUBSCRIBE`/`PSUBSCRIBE` and `SSUBSCRIBE` update both the session and the hub;
unsubscribe variants remove those registrations. `PUBLISH` reaches exact and
matching pattern registrations, while `SPUBLISH` reaches only the independent
sharded namespace. Equal bytes in normal and sharded channels do not cross
deliver. `PUBSUB` exposes normal and sharded introspection commands.

Each registration has a synchronous queue bounded to 1,024 frames. The
publisher uses non-blocking `try_send`; a full or disconnected queue removes
that registration rather than blocking the publisher or other subscribers.
Frames are formatted before enqueue and drained by the owning connection loop,
so pushed messages do not interleave with that connection's ordinary reply
stream. The queue-full counter is process-lifetime accounting for failed full
sends, not a delivery ledger.

In RESP2 subscriber mode only subscription commands, `PING`, `QUIT` and `RESET`
are allowed. RESP3 keeps ordinary commands available and represents messages
and confirmations as push frames. `RESET` removes subscriptions and returns the
session to RESP2. Subscription and `PUBSUB` introspection commands are not
queued in `MULTI`; `PUBLISH` and `SPUBLISH` are queued normally and fan out when
`EXEC` reaches them.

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

This shows why a slow subscriber cannot stall publishers or healthy subscribers.

Delivery is process-local and at-most-once: it is not persisted or replicated,
has no acknowledgement, replay or dead-letter queue, and has no cross-publisher
ordering contract. Reconnects must subscribe again and receive no messages
published while disconnected. Sharded Pub/Sub is a separate namespace, not
cluster hash-slot routing.

## Keyspace notifications

`--notify-keyspace-events` and `CONFIG SET notify-keyspace-events` enable
Redis-shaped channels:

```text
__keyspace@0__:<key>     payload: <event>
__keyevent@0__:<event>   payload: <key>
```

`K` and `E` select channel shape. `g$lshztxe` select generic, string, list, set,
hash, sorted-set, stream, expired and evicted categories; `A` expands to those
categories but deliberately does not enable `m` or `n`. The implementation also
supports explicit `m` key-miss and `n` new-key categories. Module notifications
and unknown flags are rejected. Events are published for actual supported
changes or configured miss/new/lifecycle observations; rejected, wrong-type and
other non-mutating writes do not create mutation events.

Lazy-expiry, eviction, deletion, key-miss, new-key and compound-hash lifecycle
records are held in separate bounded per-kind queues, each with a 1,024-entry
capacity; the oldest record in a full queue is discarded. On a journal commit,
lifecycle queues are drained and published before the command's own mutation
events. The same lifecycle-first publication also applies to idle eviction
maintenance. Within a transaction, command events retain execution order.
Blocking pops publish their pop event after the owner commits. If append-only
journal publication fails, the command reply is changed to an error and the
notification publication path is not completed. No event is queued for an
offline subscriber and reconnect does not replay it. Notifications are
therefore process-local, at-most-once and unsuitable as an audit log or durable
work queue; cross-owner or cross-connection global ordering is not promised.

When enabled, mutation capture and publication use the store's exclusive
transaction gate. Publication happens after changed keys are captured and
journal append succeeds, but before the mutating client reply is written; this
does not establish a global happens-before order between independent
connections.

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

- Transaction queueing, ACL re-checks, watch conflicts, bounded versions,
  exclusive execution and no-rollback replies: [`src/session/transaction.rs`](../../src/session/transaction.rs),
  [`src/engine/transaction.rs`](../../src/engine/transaction.rs),
  [`src/engine/transaction_tests.rs`](../../src/engine/transaction_tests.rs) and
  [transaction baseline scenarios](../../tests/reference_baseline.rs).
- Blocking success, timeout, wrong type, pipeline ordering and idle behaviour:
  [blocking tests](../../tests/blocking.rs),
  [blocked-client visibility](../../tests/blocked_clients.rs),
  [unblock tests](../../tests/client_unblock.rs),
  [`src/session/blocking.rs`](../../src/session/blocking.rs) and
  [`src/engine/blocking.rs`](../../src/engine/blocking.rs).
- Stream blocking and consumer-group progress, including timeout and replay of
  an existing group-visible entry: [stream group blocking tests](../../tests/stream_block_group.rs),
  [`src/engine/streams.rs`](../../src/engine/streams.rs).
- Normal and sharded namespace separation, RESP3 framing, subscriber-mode
  restrictions and queue capacity: [Pub/Sub tests](../../tests/pubsub.rs),
  [sharded tests](../../tests/sharded_pubsub.rs) and
  [queue tests](../../tests/pubsub_queue.rs).
- Notification flags, event ordering, blocking-pop publication and reconnect
  loss: [notification tests](../../tests/notifications.rs) and
  [reconnect tests](../../tests/notifications_reconnect.rs), with lifecycle
  ownership in [`src/engine/data.rs`](../../src/engine/data.rs) and publication
  ordering in [`src/engine/journal.rs`](../../src/engine/journal.rs).
- Pause expiry, management exceptions and deferred-command ordering:
  [pause tests](../../tests/client_pause.rs),
  [inactive-pause tests](../../tests/inactive_pause.rs).

Related architecture: [ownership and sharding](../architecture/ownership-and-sharding.md),
[request lifecycle](../architecture/request-lifecycle.md), and
[client sessions and discovery](../protocol/client-sessions-and-discovery.md).
