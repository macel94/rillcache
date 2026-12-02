---
type: feature
title: Transactions, blocking and Pub/Sub
description: Explains which transaction, watch, blocked-command, pause, subscription, and notification state belongs to a connection versus an owner. Documents wakeup polling, queue bounds, ordering, sharded delivery, and persistence boundaries.
tags: [transactions, watch, blocking, pubsub, notifications, sessions]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T21:01:29.744Z
sources:
  - id: openwiki-source-25016b93f9cf5f97ffcc38b0
    resource: repo://docs/collections.md
  - id: openwiki-source-f423c2121b5be8a6e4c32b01
    resource: repo://docs/pubsub.md
  - id: openwiki-source-37a426f7584544f2585efc9a
    resource: repo://docs/transactions.md
  - id: openwiki-source-084743025f42ef1296943886
    resource: repo://src/engine/blocking.rs
  - id: openwiki-source-81ac41e8a8c922cbaa96ea6a
    resource: repo://src/engine/clients.rs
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
  - id: openwiki-source-e47f271fd02564aa694d672a
    resource: repo://tests/client_pause.rs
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
  - id: openwiki-source-6516f9d4305e1cfdaf1a1967
    resource: repo://tests/stream_pending.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T21:01:29.744Z" }
---

# Transactions, blocking and Pub/Sub

These features have two different ownership boundaries. `Session` contains
connection-local state: the `MULTI` queue and dirty bit, `WATCH` snapshots, a
blocked continuation, one paused command, subscription sets, and the outbound
Pub/Sub sender ([session state](../../src/session/mod.rs#L46-L79)). Owners contain
key entries, versions, expiry state, journal work, and the Pub/Sub registration
hub. Session state is not owner data and is not durable journal or replication
state.

This distinction also limits unsafe deferral. The ordinary command deferral path
is used only when the session is not in `MULTI`, Pub/Sub subscriber mode,
`MONITOR`, blocked, paused, or reply-suppressed, and when latency/commandstats
observation is not active. Connection commands are excluded as well
([deferral gate](../../src/session/dispatch.rs#L81-L109), [owner dispatch](../../src/session/dispatch.rs#L399-L424)). A worker may therefore defer ordinary owner work, but it must not move connection-local protocol state to an owner.

## Transactions and optimistic `WATCH`

`MULTI` creates one session-local queue and returns `+OK`; nested `MULTI` is
rejected. Queueing validates the command table, arity, session-command policy,
and a 10,000-command limit. Unknown commands, wrong arity, `SHUTDOWN`, and
session commands—including blocking commands—return an error and dirty the
queue; `EXEC` then returns `EXECABORT` without replay. `WATCH` is rejected inside
`MULTI` without dirtying the queue. `PUBLISH` and `SPUBLISH` are data commands:
they queue normally and publish only when replay reaches them
([queue validation](../../src/session/transaction.rs#L9-L23), [queueing](../../src/session/transaction.rs#L150-L199)).

`EXEC` authorizes every queued command again. This re-check covers command,
key, keyspace, channel, and authentication permissions, closing the gap between
queueing and execution ([EXEC authorization](../../src/session/transaction.rs#L39-L91)). A successful execution produces one RESP array in queue order. An individual command error is an array element; it does not roll back earlier successful writes ([transaction turn](../../src/engine/transaction.rs#L104-L145), [transaction tests](../../src/engine/transaction_tests.rs#L105-L143)).

`WATCH` takes an owner-local snapshot after logically expiring requested keys.
Each token records owner, key, mutation version, logical presence, and store
epoch. `EXEC` rechecks all tokens before replay. A version, presence, or epoch
mismatch emits a null array and executes no queued command. Version tracking is
bounded; when uncertainty is introduced by capacity or a flush, the epoch makes
the watch fail closed rather than accept an unsafe transaction
([watch tokens](../../src/engine/transaction.rs#L14-L82), [snapshot and EXEC](../../src/engine/transaction.rs#L93-L143), [bounded tracking test](../../src/engine/transaction_tests.rs#L145-L181)). `DISCARD`, `EXEC`, `UNWATCH`, reset, and disconnect clear the applicable session state.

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
    Router->>Owners: reserve participants in order
    Router->>Owners: recheck watches and replay queue
    alt watch conflict
        Owners-->>Router: changed token
        Router-->>Session: null array
    else replay
        Owners-->>Router: ordered command replies
        Router-->>Session: RESP array
    end
```

*The transaction path separates connection validation and authorization from the owner-fenced execution turn.*

### Multi-owner transactions

The router derives participants from watched keys and queued commands, sorts and
deduplicates them, reserves them together, probes watches, then holds the
reservation while replaying the batch ([participant selection](../../src/engine/router.rs#L1201-L1275)). For cross-owner work it clones affected entries into bounded scratch data and scatters only the affected keys back; entries never migrate between owners ([gather/scatter](../../src/engine/router.rs#L1278-L1330), [scratch data](../../src/engine/data.rs#L440-L500)). This prevents interleaving during the turn, but it is not distributed rollback or a durability promise: reservation, gather, scatter, finalization, and journal failures are internal errors. The scratch capacity is an implementation bound, not an atomic-commit guarantee.

## Blocking commands, wakeups, and cancellation

List, sorted-set, stream, and `WAITAOF` blocking commands first attempt their
operation. If it is empty or not yet satisfied, the session stores a typed
continuation, its keys, and an optional deadline; it emits no reply and the
connection stops parsing subsequent requests. A zero timeout means no deadline.
Timeout syntax and range are validated before the blocked record is installed
([blocked state](../../src/session/blocking.rs#L15-L110)).

The owner lane polls blocked sessions at roughly 10 ms intervals. It retries the
owner operation rather than registering a condition-variable waiter, so an
unrelated write or eviction is not itself a wakeup guarantee. Polling ends on a
value, wrong-type or journal error, timeout, cancellation, disconnect, or
shutdown. The blocked flag is synchronized to client observability
([polling](../../src/session/blocking.rs#L430-L575), [polling contract](../../src/engine/blocking.rs#L1-L8), [unrelated eviction test](../../tests/blocked_clients.rs#L215-L262)).

`CLIENT UNBLOCK id TIMEOUT` installs a one-shot timeout result for that specific
client; `ERROR` installs the `UNBLOCKED` error. The next poll consumes it and a
second unblock returns `0`. In RESP3, the timeout form is converted to a null
value ([unblock command](../../src/session/client.rs#L278-L309), [unblock poll](../../src/session/blocking.rs#L436-L456), [focused tests](../../tests/client_unblock.rs#L105-L180)). Pipelined commands run only after the blocked reply, preserving wire order; an idle timeout does not drop a blocked connection ([ordering tests](../../tests/blocking.rs#L88-L121)).

A successful blocking mutation performs its owner mutation and journal commit
before publishing its keyspace notification and completing the reply. List
moves and pops therefore expose the committed owner state before their
notification ([blocking owner operation](../../src/engine/blocking.rs#L24-L87)). Stream blocking reuses the same session continuation, but consumer groups
retain pending-entry ownership until acknowledgement and can redeliver or claim
those pending entries; a destructive list pop removes the value without a
pending-entry/redelivery record ([stream group test](../../tests/stream_block_group.rs#L101-L164), [stream pending behavior](../../tests/stream_pending.rs#L1-L220)).

```mermaid
stateDiagram-v2
    [*] --> Ready
    Ready --> Attempt: blocking command
    Attempt --> Ready: immediate result or error
    Attempt --> Blocked: empty result
    Blocked --> Polling: owner poll
    Polling --> Blocked: still empty
    Polling --> Ready: value or timeout
    Blocked --> Ready: one-shot CLIENT UNBLOCK
    Blocked --> Closed: disconnect or shutdown
```

*Blocked state is held by the session; polling is the wakeup mechanism and the owner operation supplies the result.*

Cross-owner blocking uses the same owner reservation and gather/scatter scratch
boundary as multi-owner transactions. The continuation remains connection-local
and is neither shared nor persisted ([cross-owner path](../../src/engine/router.rs#L1278-L1330)).

## Pause and connection ordering

`CLIENT PAUSE timeout WRITE` installs a process-wide write pause; each affected
connection can retain at most one deferred command, while reads continue. `ALL`
also defers reads. A finite timeout releases the command when it expires, and
`UNPAUSE` releases it sooner; a zero timeout is a no-op. Repeated pauses keep the
later deadline, and an active `ALL` pause is not weakened by a later `WRITE`
pause. `CLIENT PAUSE`,
`CLIENT UNPAUSE`, `AUTH`, `HELLO`, and `QUIT` remain management or handshake
exceptions, so a client can end or replace a pause. The stored command is polled
until the pause no longer applies and then executed. Pause is not a wakeup
mechanism for a blocked continuation ([pause implementation](../../src/session/pause.rs#L9-L66), [pause command](../../src/session/client.rs#L241-L286), [pause tests](../../tests/client_pause.rs#L104-L231)).

## Pub/Sub and sharded delivery

The hub maintains separate normal-channel, pattern, and sharded-channel maps.
`SUBSCRIBE`/`PSUBSCRIBE` and `SSUBSCRIBE` update both the session sets and the
hub; unsubscribe, reset, and disconnect remove the registrations. `PUBLISH`
reaches exact normal channels and matching patterns. `SPUBLISH` reaches only the
sharded map: equal channel bytes do not bridge the two namespaces. `PUBSUB`
introspection has separate normal and sharded operations
([hub maps](../../src/engine/pubsub.rs#L13-L105), [session commands](../../src/session/pubsub.rs#L35-L115), [namespace test](../../tests/sharded_pubsub.rs#L92-L176)).

Every registration has a synchronous queue capped at 1,024 formatted frames.
Publishing uses non-blocking `try_send`. A full queue removes that registration
and increments the full-queue counter; a disconnected queue also removes it but
does not increment that counter. Neither case blocks the publisher or other
subscribers. The connection loop drains the queue, keeping pushed frames
separate from ordinary replies ([queue and fan-out](../../src/engine/pubsub.rs#L1-L12), [delivery](../../src/engine/pubsub.rs#L119-L193), [drop accounting](../../src/engine/pubsub.rs#L265-L273), [queue test](../../tests/pubsub_queue.rs#L1-L81)).

RESP2 subscriber mode permits only subscription operations, `PING`, `QUIT`, and
`RESET`. RESP3 retains ordinary commands and represents subscription
confirmations and messages as push frames. `RESET` removes subscriptions and
returns the connection to normal RESP2 behavior ([subscriber-mode tests](../../tests/pubsub.rs#L199-L254)).

```mermaid
sequenceDiagram
    participant Publisher
    participant Hub
    participant Queue
    participant Connection
    Publisher->>Hub: PUBLISH or SPUBLISH
    Hub->>Queue: try_send formatted frame
    alt queue full or disconnected
        Hub-->>Hub: remove registration
    else accepted
        Queue->>Connection: loop drains frame
        Connection-->>Connection: write push or array frame
    end
```

*Publication is a non-blocking fan-out into per-registration queues; the connection loop owns socket delivery.*

Pub/Sub is process-local and at-most-once. Frames are not journaled, persisted,
replicated, acknowledged, replayed, or queued for reconnect. A subscriber that
disconnects can miss messages; resubscription starts with an empty delivery
history, and a process restart loses all registrations and in-flight frames as
well ([pub/sub implementation](../../src/engine/pubsub.rs#L1-L12), [reconnect test](../../tests/pubsub.rs#L199-L267)). This is delivery loss, not replication lag: Pub/Sub does not make an owner’s data durable or copy it to another owner.

## Keyspace notifications and persistence ordering

`K` and `E` select keyspace and keyevent channel shapes. `g`, `$`, `l`, `s`, `h`,
`z`, `t`, `x`, and `e` select generic, string, list, set, hash, sorted-set,
stream, expired, and evicted categories. `m` and `n` additionally select key
miss and new-key events. `A` expands the ordinary categories but not `m` or `n`;
unknown and module classes are rejected ([flag parser](../../src/engine/notify.rs#L1-L78)).

Lifecycle records are bounded queues with oldest-first discard at 1,024 entries.
During journal commit, expired, evicted, expired-field, deleted, miss, new-key,
and compound-hash lifecycle events are drained and published before the command's
own mutation events. The journal append happens before either notification stream
is published; an append or journal-lock failure suppresses publication and turns
the command into an error rather than exposing an unjournaled mutation. A blocking
pop's notification is later than its journal commit. Notifications use the same
in-process Pub/Sub delivery path, so they are observations for connected clients,
not an audit log or durable work queue ([lifecycle bounds](../../src/engine/data.rs#L431-L469), [journal ordering and failure](../../src/engine/journal.rs#L1751-L1888), [lifecycle publication](../../src/engine/journal.rs#L1881-L1930), [blocking ordering](../../src/engine/blocking.rs#L66-L87)).

## Focused tests and change guide

- Transaction exclusivity, WATCH invalidation, bounded tracking, and non-rollback command errors: [`src/engine/transaction_tests.rs`](../../src/engine/transaction_tests.rs#L1-L181); wire-level MULTI cases are in [`tests/reference_baseline.rs`](../../tests/reference_baseline.rs#L1440-L1530).
- Blocking readiness, timeout, wrong type, pipeline order, idle behavior, and MULTI rejection: [`tests/blocking.rs`](../../tests/blocking.rs#L43-L192) and [`tests/blocked_clients.rs`](../../tests/blocked_clients.rs#L145-L262).
- Pause modes, management exceptions, and release ordering: [`tests/client_pause.rs`](../../tests/client_pause.rs#L80-L192).
- Targeted unblock modes and RESP3 timeout shape: [`tests/client_unblock.rs`](../../tests/client_unblock.rs#L105-L180).
- Normal/pattern delivery, subscriber restrictions, RESP3 pushes, and reconnect gaps: [`tests/pubsub.rs`](../../tests/pubsub.rs#L80-L267).
- Sharded namespace separation and introspection: [`tests/sharded_pubsub.rs`](../../tests/sharded_pubsub.rs#L92-L176).
- Queue overflow and full-queue accounting: [`tests/pubsub_queue.rs`](../../tests/pubsub_queue.rs#L1-L81).
- Notification flags, lifecycle ordering, and reconnect behavior: [`tests/notifications.rs`](../../tests/notifications.rs#L240-L410), [`tests/notifications_reconnect.rs`](../../tests/notifications_reconnect.rs#L193-L239).

Related architecture: [ownership and sharding](../architecture/ownership-and-sharding.md), [request lifecycle](../architecture/request-lifecycle.md), [client sessions and discovery](../protocol/client-sessions-and-discovery.md), [data model and expiry](../storage/data-model-and-expiry.md), and [persistence and recovery](../storage/persistence-and-recovery.md).
