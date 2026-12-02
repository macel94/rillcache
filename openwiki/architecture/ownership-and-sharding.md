---
type: architecture
title: Ownership and sharding
description: How Rillcache separates socket-worker progress from thread-confined mutable data, places keys in seeded partitions, bounds mailbox admission, coordinates cross-owner commands, preserves connection order, and fails closed.
tags: [ownership, sharding, mailboxes, concurrency, blocking]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T07:42:51.447Z
sources:
  - id: openwiki-source-305ffd806180900c66f1a2a1
    resource: repo://docs/availability.md
  - id: openwiki-source-ccfe8cc4504f25c304787a46
    resource: repo://src/engine.rs
  - id: openwiki-source-084743025f42ef1296943886
    resource: repo://src/engine/blocking.rs
  - id: openwiki-source-39b0609b5d3153459fb6d632
    resource: repo://src/engine/bridge.rs
  - id: openwiki-source-350cb0ce838ab0c30fe785a9
    resource: repo://src/engine/journal.rs
  - id: openwiki-source-241f8c6fa81fab831059d7e2
    resource: repo://src/engine/mailbox.rs
  - id: openwiki-source-1873045dd0db32850e322c32
    resource: repo://src/engine/owner_actor.rs
  - id: openwiki-source-1175156fb44a03b0865370f2
    resource: repo://src/engine/partition.rs
  - id: openwiki-source-74d568dc47e4ce6770c164e9
    resource: repo://src/engine/router.rs
  - id: openwiki-source-813e413ea8b50bfccc2f9bf9
    resource: repo://src/engine/shard.rs
  - id: openwiki-source-b55a21a31ede1b56cd31a6a6
    resource: repo://src/main.rs
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-bd088c1f1283657851f0b773
    resource: repo://src/server/handoff_ownership_tests.rs
  - id: openwiki-source-69ecfbcf3f50c54e935ee26e
    resource: repo://src/server/handoff.rs
  - id: openwiki-source-879290b4e204edae388f4406
    resource: repo://src/server/multi.rs
  - id: openwiki-source-24a66ac673c5f61cbcd03906
    resource: repo://src/session/dispatch.rs
  - id: openwiki-source-f5087e9b0873aef8436f7104
    resource: repo://tests/journal_ownership.rs
  - id: openwiki-source-9e6cff8624459bc2edae8891
    resource: repo://tests/multikey.rs
  - id: openwiki-source-231e0f89c89fa04fc6819752
    resource: repo://tests/sharded_pubsub.rs
  - id: openwiki-source-269fe455062a5519417e42bf
    resource: repo://tests/tenant_boundary.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T07:42:51.447Z" }
---

# Ownership and sharding

Rillcache has two separate ownership boundaries:

- A **socket worker** owns a connection's parsing and progress, session state, and
  reply order.
- A **storage owner** exclusively owns mutable `Data`, its indexes, expiry and
  eviction state, and owner-local accounting. The owner executes a command turn
  without moving a `Data` reference to another thread.

Bridges copy or carry owned requests and replies, not `Data` or a `Data` borrow.
The external `Store` bridge is thread-safe, but its owner executor is deliberately
`!Send` and `!Sync`: `ShardExecutor` wraps `Data` in `RefCell` and includes an
`Rc` marker ([thread-confined executor](../../src/engine.rs#L431-L468)). A bridge
or owner failure requests process shutdown; it is not failover.

## Storage owners are not socket workers

The default is one local storage owner. `storage_owners = None` and `Some(1)`
therefore retain the single-owner path. On Unix, `Some(2..=64)` selects the
experimental `MultiOwner` server path. Startup starts the owners, seeds them
from replayed entries, and only then accepts clients ([selection and seeding](../../src/server.rs#L1194-L1224)).

Storage owners are not replicas, a cluster, or a failover set. Multi-owner mode
is **experimental, non-replicated, non-failover, and not live resharding**. It is
an operational concurrency option, not redundancy. The number of socket workers,
Tokio workers, and I/O mode does not create additional storage owners.

Connection/session state remains at the connection boundary: transactions,
`WATCH`, authentication and ACL, `SELECT`, pub/sub, monitoring, blocking and
pause state, and reply conversion/order are not split between owners. Commands
that can change or depend on that state stay synchronous; the dispatch predicate
also keeps latency and command-stat observers on that path ([deferred-command boundary](../../src/session/dispatch.rs#L12-L105)).

The older handoff path may temporarily lend a complete client to a coordinator.
That loan preserves the socket, buffers, session, and pub/sub receiver; it never
moves `Data` or changes key placement, and a stopping loan is dropped rather
than resurrected ([loan lifecycle](../../src/server/multi.rs#L93-L143), [handoff tests](../../src/server/handoff_ownership_tests.rs#L1-L190)).

```mermaid
sequenceDiagram
    participant Worker as Socket worker
    participant Lease as Client lease
    participant Coordinator as Coordinator
    participant Owner as Storage owner
    Worker->>Lease: lend client after socket progress
    Lease->>Coordinator: transfer client state and buffers
    Coordinator->>Owner: submit owned request
    Owner-->>Coordinator: return owned reply
    Coordinator-->>Lease: return complete client
    Lease-->>Worker: restore socket ownership
```
This sequence shows temporary client lending; the mutable `Data` instance remains on its storage owner.

## Seeded placement and immutable partitions

`ShardRouter` hashes the binary key with XXH3, adds a process-random seed,
applies a SplitMix64 finalizer, and masks the result. Its shard count is a
power of two from 1 through 64 ([router](../../src/engine/shard.rs#L42-L87)).
For storage owners, `PartitionLayout` uses one partition for one owner and 64
virtual partitions otherwise. Partition `p` maps to owner `p % owner_count`,
so every owner count from 1 through 64 is supported and the fixed layout is
balanced within one partition ([layout](../../src/engine/partition.rs#L42-L108)).

A key has exactly one owner in a layout, including empty and binary keys. The
seed is process-local, so placement can differ after restart. Multi-owner
startup replays the original store, then routes recovered entries into the
selected owners before serving clients. There is no live migration, resharding,
or rebalancing; changing the layout is an operational restart boundary.

```mermaid
flowchart LR
    Key["binary key"] --> Hash["seeded XXH3 and SplitMix64"]
    Hash --> Partition["immutable virtual partition"]
    Partition --> Placement["partition modulo owner count"]
    Placement --> Data["owner-local Data"]
```
This flow shows the immutable placement decision from binary key to owner-local mutable state.

## Owner turns and command paths

In single-owner mode, a connection executes a command turn against its one
thread-confined executor. In experimental multi-owner mode, an ordinary keyed
command is classified, copied into same-owner batches, admitted to bounded
mailboxes, and returned to the connection by its original pipeline position.
A multi-key command reserves every participating owner, gathers only the needed
entries into bounded scratch state, executes there when appropriate, and
scatters touched keys back. The request crossing is an owned request/reply hop;
it never carries `Data`.

```mermaid
sequenceDiagram
    participant Client as Connection
    participant Router as Router
    participant Local as One owner
    participant Mailbox as Owner mailboxes
    participant Owners as Participating owners
    Client->>Router: parsed command
    alt single-owner mode
        Router->>Local: synchronous owner turn
        Local-->>Client: reply
    else ordinary keyed command
        Router->>Mailbox: reserve bytes and slot
        Mailbox->>Owners: same-owner batch
        Owners-->>Router: owned reply
        Router-->>Client: next contiguous reply slot
    else multi-owner command
        Router->>Owners: reserve in owner-id order
        Owners-->>Router: scoped reads
        Router->>Router: validate and execute bounded scratch work
        Router->>Owners: apply touched keys
        Owners-->>Router: release acknowledgements
        Router-->>Client: command reply
    end
```
This flow contrasts local execution, deferred same-owner work, and fenced multi-owner work without implying a stronger transaction guarantee than the command semantics provide.

`OwnerCore` keeps the executor and mutable data on its owner thread. The actor
awaits inbox readiness only between turns; DATA and CONTROL handlers do not
await while operating. A reservation fences DATA but leaves CONTROL available
for reserve, decision, scoped read/apply, release, abort, and stop ([owner actor](../../src/engine/owner_actor.rs#L2-L12), [owner lifecycle](../../src/engine/owner_actor.rs#L74-L135)).

## Mailbox admission and retained-memory bounds

Each owner has separate bounded DATA and CONTROL lanes. A lane admission
reserves retained input bytes and one message slot under one lock, atomically;
no command vector is partially enqueued. Input credit is released when the
retained envelope is consumed or discarded. Reply bytes and deferred-reply
bytes have separate budgets ([budget and admission](../../src/engine/mailbox.rs#L2-L20), [reservation APIs](../../src/engine/mailbox.rs#L90-L210)).

Readiness submission is non-blocking: a full lane returns `None`, leaving the
original command vector available for retry. Oversize and closed lanes are
errors. Async owner callers can await credit; the synchronous socket adapter
waits on a condition variable outside an owner runtime. CONTROL is prioritized,
but the actor admits at most eight consecutive CONTROL deliveries before a
ready DATA delivery can run ([scheduling](../../src/engine/mailbox.rs#L360-L449)).

These are retained-memory bounds, not throughput or latency promises. Router
sizing derives request capacity from `max_frame_bytes * 4`, reply capacity from
`max_frame_bytes * 16`, and deferred-reply capacity from
`max_frame_bytes * clamp(max_clients, 16, 4096)`, with the configured MiB
clamps. Deferred batches are bounded by their reply budget and a 64-command
limit. Multi-owner scratch state has a separate 32 MiB cap
([sizing](../../src/engine/router.rs#L39-L84), [scratch limit](../../src/engine/router.rs#L881-L932)).

```mermaid
sequenceDiagram
    participant Caller as Socket or bridge caller
    participant Budget as Byte and slot budgets
    participant Inbox as Owner mailbox
    participant Actor as Owner actor
    Caller->>Budget: reserve input and message credit
    Budget-->>Caller: admission or Full
    Caller->>Inbox: enqueue owned command
    Inbox->>Actor: dispatch one non-awaiting turn
    Actor-->>Caller: owned reply
    Caller->>Budget: release retained credit
```
This sequence shows all-or-nothing admission and release of retained work credit.

## Deferred work and reply ordering

The readiness adapter defers only ordinary keyed commands that can safely cross
the owner boundary. Transactions, subscriptions, monitoring, blocking, paused
sessions, observer-sensitive commands, and connection commands remain on the
synchronous path. Keyless and whole-keyspace commands are coordinator barriers;
`DBSIZE`, `KEYS`, `RANDOMKEY`, `SCAN`, `FLUSHALL`, `FLUSHDB`, `INFO`, and `MEMORY`
therefore do not pretend to be one-owner operations. Sharded pub/sub is a
session-level feature, separate from ordinary key placement ([dispatch rules](../../src/session/dispatch.rs#L12-L105), [sharded pub/sub test](../../tests/sharded_pubsub.rs#L1-L220)).

A connection has at most one active `BatchRun`. Owner replies may finish out of
order, but the reactor emits only the next contiguous slot, so a synchronous
command cannot overtake earlier deferred replies. Full input, mailbox, or
deferred-reply admission keeps the run intact for retry. This restores order at
the connection boundary even though work is grouped by owner ([batch slots](../../src/server/multi.rs#L65-L137), [submission and emission](../../src/server/multi.rs#L479-L590)).

```mermaid
stateDiagram-v2
    [*] --> Queued
    Queued --> Submitted: all-or-retry admission
    Submitted --> Ready: owner replies arrive
    Ready --> Emitted: next contiguous slot
    Emitted --> [*]: run complete
    Submitted --> Failed: router or owner error
    Failed --> [*]
```
This state machine shows deferred-run ordering and its fail-stop error path.

## Fences, ordering, and atomicity boundaries

For a multi-key operation, the router discovers keys, sorts and deduplicates
participating owners, and reserves them in increasing owner order. Each owner
enters `Granted`, `Decided`, and `Applied`; DATA is disabled throughout the
fence while CONTROL remains available ([reservation order](../../src/engine/router.rs#L651-L730), [owner transitions](../../src/engine/owner_actor.rs#L180-L327)).

The coordinator gathers entries into a scratch executor, rejects work over the
32 MiB scratch bound before publishing a successful result, and scatters only
keys touched by the command ([scratch execution](../../src/engine/router.rs#L881-L1000)).
This gives the fenced operation coherent visibility across participating owners
at that boundary. It does **not** make every command or transaction rollback:
normal transaction semantics still apply, including runtime errors in `EXEC`.
The focused multikey tests cover duplicates, ordering, binary keys, rejection
before partial output, and concurrent `MSETNX` behavior ([multikey tests](../../tests/multikey.rs#L1-L156)).

Abort is legal only before decision; release is legal only after apply. A lost
grant acknowledgement is aborted. Once a decision is recorded, cancellation or
stop is not a normal abort: a later failure marks the owner failed and stops the
server rather than continuing partial service.

## Blocking, shutdown, and owner failure

Blocking list and sorted-set work borrows an owner for one turn and does not
hold that borrow while waiting. Readiness retries at roughly 10 ms; this is
bounded polling, not a push or condition-variable guarantee. Cross-owner
blocking work uses the same reservation fence. Process-wide payload credits are
published by owners, so aggregate `INFO`, `MEMORY`, `STATS`, and `DBSIZE` are
coordinated views rather than independent owner snapshots. There is no
per-command deadline, cancellation, or CPU quota for O(N) work
([blocking implementation](../../src/engine/blocking.rs#L1-L180), [work contract](../../tests/owner_work_contract.rs#L1-L86)).

Shutdown closes DATA admission, sends CONTROL stop, waits for acknowledgements,
and joins each owner before closing request, reply, and deferred-reply budgets.
Admitted work is allowed to finish; an owner cannot stop after a reservation
decision. A failed owner, failed control acknowledgement, bridge failure, or
router error requests shutdown. Deferred connections receive an internal error
and close rather than being silently reassigned ([router shutdown](../../src/engine/router.rs#L351-L409), [deferred failure](../../src/server/multi.rs#L503-L590)).

```mermaid
stateDiagram-v2
    [*] --> Active
    Active --> Granted: reserve owners
    Granted --> Active: abort before decision
    Granted --> Decided: record decision
    Decided --> Applied: scoped apply
    Applied --> Active: release
    Granted --> Failed: grant failure
    Decided --> Failed: apply failure
    Applied --> Failed: release failure
    Failed --> Shutdown: request server stop
    Shutdown --> [*]
```
This state machine shows why a post-decision failure is fail-stop rather than an abort or failover.

## Journal and tenant boundaries

Journal ownership is process-exclusive: startup claims `<journal>.lock` before
opening the journal, and a second process using the same journal is rejected.
The local-filesystem advisory lock is not distributed ownership; shared or
network filesystems are outside the supported boundary. Malformed or
unverifiable lock state fails closed, and clean shutdown removes only the
current process's lock ([journal ownership tests](../../tests/journal_ownership.rs#L1-L168)).

Storage ownership is not tenant isolation. ACL key patterns constrain direct
key access, but keyspace-wide commands require an all-key grant; pub/sub
introspection and memory, connection, and process limits remain shared
([tenant boundary](../../tests/tenant_boundary.rs#L1-L168)).

## Focused verification

- [Storage-ownership tests](../../src/server/storage_ownership_tests.rs#L1-L300) exercise deferred ordering, barriers, multi-key behavior, and owner layouts.
- [Owner actor tests](../../src/engine/owner_actor/tests.rs#L1-L480), [router tests](../../src/engine/router/tests.rs#L1-L400), and [mailbox tests](../../src/engine/mailbox/tests.rs#L1-L400) cover locality, reservation transitions, and admission.
- [Owner capacity tests](../../tests/owner_capacity.rs#L1-L108) treat capacity as an enforced envelope, not a throughput SLO; [owner work contract](../../tests/owner_work_contract.rs#L1-L86) records the O(N) boundary.
- [Handoff ownership tests](../../src/server/handoff_ownership_tests.rs#L1-L190) verify client-state preservation and shutdown behavior; [journal ownership](../../tests/journal_ownership.rs#L1-L168) checks exclusive ownership and stale-lock handling.

See [request lifecycle](request-lifecycle.md) for connection sequencing,
[transactions, blocking and pub/sub](../features/transactions-blocking-and-pubsub.md)
for command semantics, and [persistence and recovery](../storage/persistence-and-recovery.md)
for journal and replay boundaries.
