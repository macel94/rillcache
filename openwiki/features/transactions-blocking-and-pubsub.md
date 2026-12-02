---
type: feature
title: Transactions, blocking and Pub/Sub
description: Session-local transactions, optimistic watches, blocked commands, pause handling, Pub/Sub, and keyspace notifications. Explains owner reservations, queue and delivery bounds, and the limits of multi-owner atomicity.
tags: [transactions, watch, blocking, pubsub, notifications, sessions]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T07:42:51.447Z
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
  - id: openwiki-source-97481e3068f82b8807e4a145
    resource: repo://src/session/client.rs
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
generated: { by: "openwiki/0.9.0", at: "2026-12-02T07:42:51.447Z" }
---

# Transactions, blocking and Pub/Sub

These features have two deliberately different state boundaries. A `Session` keeps
connection-local queues and state: the `MULTI` queue and dirty bit, `WATCH` tokens,
a blocked continuation, a paused command, subscriptions, and the outbound
Pub/Sub sender. Owners keep key entries, versions, expiry state and journal work.
The session structures are neither owner data nor durable journal or replication
state ([session fields](../../src/session/mod.rs#L55-L87), [owner transaction state](../../src/engine/transaction.rs#L16-L31)).

## `MULTI`, authorization, and optimistic `WATCH`

`MULTI` creates one queue and returns `+OK`; nested `MULTI` is rejected. Queueing
validates the command table, arity, session-command restrictions, and a 10,000
command limit. Unknown commands, wrong arity, `SHUTDOWN`, and session commands
(including blocking commands) immediately return an error and set the dirty bit;
`EXEC` then returns `EXECABORT` without replaying the queue. `WATCH` is rejected
inside `MULTI` without dirtying the queue. `PUBLISH`, `SPUBLISH`, and `WAITAOF`
are ordinary queueable commands; they happen only when replay reaches them
([queue validation](../../src/session/transaction.rs#L14-L22), [queue implementation](../../src/session/transaction.rs#L139-L199)).

Authorization is checked again for every queued command at `EXEC`, including
command, key, keyspace, channel, and authentication checks. This closes the
window in which ACL state changes between queueing and execution; it is separate
from queue-time validation ([EXEC authorization](../../src/session/transaction.rs#L39-L91)).

`WATCH` records an owner, key, mutation version, logical presence, and store
epoch. Taking a snapshot expires logically due keys first. At `EXEC`, every token
is rechecked while participating owners are reserved. A changed version,
presence, or epoch returns a null array and runs no queued command. `DISCARD`,
`EXEC`, `UNWATCH`, reset, and disconnect clear the relevant session state. Version
metadata is bounded and a flush changes the epoch, so a conservative abort is
preferred to accepting an uncertain watch ([tokens and validation](../../src/engine/transaction.rs#L20-L83), [snapshot and execution](../../src/engine/transaction.rs#L93-L143)).

A successful transaction emits one RESP array. Individual command errors occupy
array elements and do not roll back earlier writes: this is an execution and
journal ordering boundary, not a crash-recovery, replication, or rollback
protocol.

```mermaid
sequenceDiagram
    participant Client
    participant Session
    participant Router
    participant Owners
    Client->>Session: MULTI and commands
    Session-->>Client: OK and QUEUED replies
    Client->>Session: EXEC
    Session->>Router: queue and watch tokens
    Router->>Owners: reserve owners in order
    Router->>Owners: recheck watches and replay queue
    alt watch conflict
        Owners-->>Router: changed token
        Router-->>Session: null array
    else success
        Owners-->>Router: ordered command replies
        Router-->>Session: RESP array
    end
```

This lifecycle separates session authorization and queueing from the owner-fenced
execution turn.

### Multi-owner limit

The router computes participants from watched keys and each queued command. It
sorts and deduplicates owners, reserves them together, probes watches, then
executes the batch while the reservation is held ([participant selection and transaction turn](../../src/engine/router.rs#L1201-L1275)).
For cross-owner work, it gathers cloned entries into a bounded scratch executor,
then scatters back only affected keys; the entries never move between owners
([scratch gather/scatter](../../src/engine/router.rs#L1278-L1330), [scratch data model](../../src/engine/data.rs#L440-L500)).
This prevents interleaving during the reserved turn, but reservation, gather,
scatter, finalization, or journal failure is an internal error—not a promise that
all owners can be rolled back atomically. The 32 MiB scratch limit is an
implementation capacity bound, not a durability guarantee.

## Blocking commands and cancellation

A blocking list, sorted-set, stream, or `WAITAOF` command attempts immediately.
If it is not ready, the session stores a `Blocked` record with keys, an optional
deadline, and a typed continuation; it emits no reply and the connection stops
parsing subsequent requests. A zero timeout has no deadline. Invalid, negative,
non-finite, or out-of-range timeouts are rejected by the command parser
([blocked record and list path](../../src/session/blocking.rs#L15-L110)).

The owner polls blocked continuations about every 10 ms rather than registering a
condition-variable waiter. Each poll retries the owner operation, so an
unrelated write is not itself a wake-up event. Success, timeout, or cancellation
clears the record and returns a complete reply. Pipelined commands run only after
that reply, preserving connection order ([polling and reply completion](../../src/session/blocking.rs#L436-L500), [polling contract](../../src/engine/blocking.rs#L1-L8)).

`CLIENT UNBLOCK id [TIMEOUT|ERROR]` places a one-shot mode on the target client;
the next poll returns a null reply for `TIMEOUT` or an `UNBLOCKED` error for
`ERROR`. A second request returns `0`. Reset and disconnect cleanup also remove
blocked state ([unblock command](../../src/session/client.rs#L278-L309), [unblock poll](../../src/session/blocking.rs#L436-L456)).

```mermaid
stateDiagram-v2
    [*] --> Ready
    Ready --> Attempt: blocking command
    Attempt --> Ready: value or error
    Attempt --> Blocked: empty result
    Blocked --> Polling: owner poll
    Polling --> Blocked: still empty
    Polling --> Ready: value or timeout
    Blocked --> Ready: CLIENT UNBLOCK
    Blocked --> Closed: reset or disconnect
```

For keys owned by multiple owners, the router reserves all participants, gathers
entries into scratch state, performs one blocking operation, and scatters writes
before releasing the reservation ([cross-owner blocking](../../src/engine/router.rs#L1278-L1330)).
That is one owner-fenced data turn; it does not make the continuation shared or
durable. A successful blocking pop commits journal work before its pop
notification and reply ([blocking pop commit and notification](../../src/engine/blocking.rs#L24-L87)).

Streams use the same session continuation but retain durable stream entries. A
consumer group additionally records consumer progress and pending ownership;
claims and acknowledgements provide its recovery semantics. Plain list pops
remove the value before replying and have neither replay nor acknowledgement.

## Pub/Sub subscriptions and delivery

Normal channels, patterns, and sharded channels have separate registration maps.
`SUBSCRIBE`/`PSUBSCRIBE` and `SSUBSCRIBE` update both the session and hub;
unsubscribe removes them. `PUBLISH` reaches exact and matching pattern
registrations, while `SPUBLISH` reaches only the sharded map. Equal channel bytes
do not cross namespaces, and `PUBSUB` has separate normal and sharded
introspection ([hub maps and registration](../../src/engine/pubsub.rs#L13-L105), [session subscription commands](../../src/session/pubsub.rs#L35-L115)).

Each registration has a synchronous queue of 1,024 formatted frames. Publishing
uses non-blocking `try_send`: a full or disconnected queue removes that
registration, increments the process-lifetime full-queue counter only for a full
queue, and never stalls other subscribers or the publisher. The connection loop
drains the queue, so pushed frames remain distinct from ordinary replies
([queue and fan-out](../../src/engine/pubsub.rs#L1-L12), [delivery behavior](../../src/engine/pubsub.rs#L119-L180), [drop accounting](../../src/engine/pubsub.rs#L265-L273)).

RESP2 subscriber mode permits only subscription commands, `PING`, `QUIT`, and
`RESET`; RESP3 keeps ordinary commands available and formats messages and
confirmations as push frames. `RESET` removes subscriptions and returns to RESP2.
Subscription/introspection commands are not queued in `MULTI`; `PUBLISH` and
`SPUBLISH` are queued and fan out when `EXEC` reaches them.

```mermaid
sequenceDiagram
    participant Publisher
    participant Hub
    participant Queue
    participant Connection
    Publisher->>Hub: PUBLISH or SPUBLISH
    Hub->>Queue: try_send formatted frame
    alt full or disconnected
        Hub-->>Hub: remove registration
    else accepted
        Queue->>Connection: owning loop drains frame
        Connection-->>Connection: write frame
    end
```

Pub/Sub is process-local and at-most-once: it has no persistence, replication,
acknowledgement, replay, dead-letter queue, reconnect replay, or cross-publisher
ordering contract. Sharded Pub/Sub is a separate namespace, not key-slot routing
([normal/sharded integration tests](../../tests/sharded_pubsub.rs#L92-L176), [queue-bound test](../../tests/pubsub_queue.rs#L1-L81)).

## Keyspace notifications

`--notify-keyspace-events` and `CONFIG SET notify-keyspace-events` select Redis-shaped
channels:

```text
__keyspace@0__:<key>     payload: <event>
__keyevent@0__:<event>   payload: <key>
```

`K` and `E` select channel shape. `g$lshztxe` selects generic, string, list, set,
hash, sorted-set, stream, expired, and evicted categories. `A` expands to those
categories but not `m` key-miss or `n` new-key; unknown and module classes are
rejected ([flag parser](../../src/engine/notify.rs#L1-L78)).

Lifecycle observations are bounded to 1,024 entries per queue, with oldest-first
discard. Expiry, eviction, deletion, key-miss, new-key, and compound-hash records
are published in lifecycle order before the command's own mutation events;
transaction command events retain queue execution order. Blocking pops publish
after their journal commit. Notifications are emitted only to currently connected
in-process subscribers; they are not an audit log or durable work queue
([lifecycle bounds](../../src/engine/data.rs#L431-L469), [lifecycle publication](../../src/engine/journal.rs#L1890-L1930), [blocking notification](../../src/engine/blocking.rs#L66-L87)).

## Pause, monitoring, and cleanup boundaries

`CLIENT PAUSE timeout [WRITE|ALL]` defers at most one command on a session. `WRITE`
defers writes; `ALL` defers reads too. `CLIENT PAUSE`, `CLIENT UNPAUSE`, `AUTH`,
`HELLO`, and `QUIT` remain management or handshake exceptions. The stored command
runs when the pause no longer applies; pause does not wake a blocked continuation
([pause storage and polling](../../src/session/pause.rs#L9-L64)).

`MONITOR` observes accepted commands through the common dispatch path, including
commands that queue and the later `EXEC`; it is not a durable notification
stream. Blocked, paused, subscribed, watched, and transaction states are
connection-local and independently cleaned up; owner reservations and journal
append do not turn any of them into durable state.

## Focused tests

- Transaction execution and owner behavior: [`src/engine/transaction_tests.rs`](../../src/engine/transaction_tests.rs), [`tests/reference_baseline.rs`](../../tests/reference_baseline.rs).
- Blocking readiness, timeout, pipeline ordering, and MULTI rejection: [`tests/blocking.rs`](../../tests/blocking.rs#L91-L192).
- Targeted cancellation and RESP3 timeout shape: [`tests/client_unblock.rs`](../../tests/client_unblock.rs#L105-L180).
- Queue overflow, disconnect removal, and no replay: [`tests/pubsub_queue.rs`](../../tests/pubsub_queue.rs#L1-L81).
- Normal/sharded separation and subscriber restrictions: [`tests/sharded_pubsub.rs`](../../tests/sharded_pubsub.rs#L92-L176).
- Keyspace event flags and ordering: [`tests/notifications.rs`](../../tests/notifications.rs#L100-L180).
- `WAITAOF` blocking and its transaction behavior: [`tests/waitaof.rs`](../../tests/waitaof.rs#L100-L180).

Related architecture: [ownership and sharding](../architecture/ownership-and-sharding.md), [request lifecycle](../architecture/request-lifecycle.md), and [client sessions and discovery](../protocol/client-sessions-and-discovery.md).
