---
type: architecture
title: Ownership and sharding
description: How Rillcache assigns mutable data to thread-confined owners, routes keys through immutable partitions, bounds mailbox admission, coordinates multi-key fences, and hands sockets back safely during shutdown.
tags: [ownership, sharding, mailboxes, concurrency, atomicity, blocking]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-30T08:08:42.578Z
sources:
  - id: openwiki-source-7a09dbb0baa88f9ef6cce112
    resource: repo://docs/owner-work-guidance.md
  - id: openwiki-source-9e3e91a7a80c4050450be096
    resource: repo://docs/plans/multi-owner-execution.md
  - id: openwiki-source-ccfe8cc4504f25c304787a46
    resource: repo://src/engine.rs
  - id: openwiki-source-084743025f42ef1296943886
    resource: repo://src/engine/blocking.rs
  - id: openwiki-source-39b0609b5d3153459fb6d632
    resource: repo://src/engine/bridge.rs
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
generated: { by: "openwiki/0.9.0", at: "2026-11-30T08:08:42.578Z" }
---

# Ownership and sharding

Rillcache’s default data path is single-owner and local to the socket worker.
The opt-in multi-owner path keeps each owner’s mutable `Data` on its own thread.
`ShardExecutor` contains that data in a `RefCell` and carries an `Rc` marker, so
it is deliberately neither `Send` nor `Sync`; data references do not cross the
external API. The thread-safe `Store` API instead submits owned requests through
a bounded bridge, while a local socket worker can execute directly.
[The bridge boundary](../../docs/sharding.md) is therefore an extension point:
new callers must choose an owner-local path or account for the bridge’s admission
and failure behaviour.

## Execution models and ownership boundaries

`storage_owners` is independent of socket-worker count and Tokio I/O. `None` and
`Some(1)` use one owner. On Unix, the plain-server path uses `Some(2..=64)` to
start `MultiOwner`; it replays and routes initial entries before accepting
clients. The configuration validator rejects zero and counts above 64. Multiple
owners are not replication, failover, clustering or cross-process durability.

The owner owns entries, expiry indexes, versions, eviction state, payload
accounting and owner-local rewrite state. Connection/session state stays with the
socket abstraction or its temporary coordinator: transactions, `WATCH`,
authentication and ACL, `SELECT`, pub/sub, monitoring, blocking state, pause
state and reply ordering are not split between data owners. These session states
are barriers to ordinary deferred work.

A socket can temporarily be lent to a handoff coordinator, but that does not
transfer `Data` or change key placement. The original worker’s handle performs no
I/O while lent; the coordinator returns the complete client, including session,
input/output buffers and pub/sub receiver, before the worker resumes it.

```mermaid
sequenceDiagram
    participant Worker as Socket worker
    participant Lease as Client lease
    participant Coordinator as Handoff coordinator
    participant Owner as Data owner
    Worker->>Lease: lend after socket progress
    Lease->>Coordinator: transfer client state and buffers
    Coordinator->>Owner: execute owner-local work
    Owner-->>Coordinator: return owned reply
    Coordinator-->>Lease: return complete client
    Lease-->>Worker: restore blocking socket ownership
```

This shows temporary socket lending; it does not imply migration of owner-local
data.

## Routing and placement

`ShardRouter` hashes binary key bytes with XXH3, adds a process-random seed and
applies a SplitMix64 finaliser before masking. Its own layout therefore accepts
only power-of-two shard counts up to 64. A key has one stable partition for the
lifetime of that layout, but a fresh process seed can change placement; this is
dispersion, not a cryptographic HashDoS defence.

`PartitionLayout` adapts this to storage owners. One owner uses one partition;
more than one uses 64 virtual partitions, with partition `p` assigned to owner
`p % owner_count`. Thus non-power-of-two owner counts are valid and the virtual
partitions are balanced within one partition. The layout is immutable: there is
no live resharding, migration or rebalancing. A restarted process creates a new
layout and seeds owners before serving clients.

```mermaid
flowchart LR
    Key["binary key"] --> Hash["seeded XXH3 and SplitMix64"]
    Hash --> Partition["fixed virtual partition"]
    Partition --> Placement["partition modulo owner count"]
    Placement --> Data["owner-local Data"]
```

The diagram shows one process layout: each key resolves to one owner.

## Owner actors and mailbox admission

A multi-owner server starts one current-thread Tokio runtime and `LocalSet` per
owner. `OwnerCore` keeps the executor and mutable data on that thread. The actor
awaits inbox readiness only between turns; DATA and CONTROL handlers do not
await, so a turn has exclusive access to its `Data`.

Every owner has separate bounded DATA and CONTROL lanes. DATA is ordinary
single-owner work and is disabled while an owner is reserved. CONTROL carries
reserve, decision, scoped read/apply, release, abort and stop operations and
remains available during a fence. Each lane atomically reserves retained input
bytes and a message slot before constructing or retaining the command. A full
non-blocking admission returns `None` for retry rather than parking the
readiness reactor. Reply bytes have a separate budget.

CONTROL has priority, but an unfenced owner admits at most eight consecutive
CONTROL deliveries before a ready DATA delivery can run. This bounds mailbox
service order, not end-to-end latency or throughput. A closed control channel,
failed acknowledgement or owner failure is an error, not permission to continue
with partial service.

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

Input credit remains charged until the retained work is consumed or discarded;
this is why constructing a command before admission is unsafe.

## Deferred work, barriers and ordering

The readiness multi-owner adapter groups eligible keyed commands into one
`BatchRun` per connection. It defers only ordinary single-owner keyed work.
Transactions, subscriptions, monitoring, blocking, paused sessions and
latency/command-stat-accounted paths remain synchronous. Keyless shared and
whole-keyspace operations, including `DBSIZE`, `KEYS`, `RANDOMKEY`, `SCAN`,
`FLUSHALL`, `FLUSHDB`, `INFO` and `MEMORY`, use coordinator handling.

Commands spanning owners use the fence below. Same-owner work can share a
mailbox batch, but original pipeline positions are retained. Owner completions
may arrive out of order; the reactor emits only the next contiguous ready slot.
A synchronous command is a barrier and cannot overtake earlier deferred replies.
There is at most one active run per connection. If input, lane or deferred-reply
admission is full, the command vectors stay attached to the run and are retried;
no partial batch is applied.

## Fenced multi-owner operations

A multi-key operation discovers its keys, sorts and deduplicates participating
owners, and reserves them in increasing owner order. Reservation disables DATA
on every participant while CONTROL remains available. The coordinator then
reads or applies only the requested keys through bounded scratch state and
scatters touched keys back to the owners. Scratch retention is bounded
independently from process payload credits.

`MSET`, `MGET`, `RENAME`, `COPY`, watched `MULTI`/`EXEC` and cross-owner blocking
pops use this mechanism. It gives atomic visibility across participating owners,
but does not change transaction semantics: a runtime error in `EXEC` does not
roll back commands already executed. One atomic operation fences participants;
it does not execute their owner turns in parallel.

```mermaid
stateDiagram-v2
    [*] --> Active
    Active --> Granted: reserve owners
    Granted --> Active: abort before decision
    Granted --> Decided: record decision
    Decided --> Applied: scoped apply
    Applied --> Active: release
    Granted --> Failed: grant or owner failure
    Decided --> Failed: apply failure
    Applied --> Failed: release failure
    Failed --> [*]
```

The owner-side reservation lifecycle is shown here; DATA is disabled from
`Granted` through `Applied`.

An owner records `Granted`, `Decided` and `Applied`. Abort is legal only before
decision; release is legal only after apply. A lost grant acknowledgement is
aborted. Once a decision is recorded, cancellation or stop is not a normal
abort: a later failure marks the owner failed, requests server shutdown and
prevents continued partial service.

## Blocking, accounting and shutdown

Blocking list and sorted-set attempts borrow data for one owner turn and never
hold a data borrow while waiting. Readiness is retried at roughly 10 ms
intervals; this is a bounded polling trade-off, not a push or condition-variable
guarantee. Cross-owner blocking work uses the same fence and scratch executor.

Payload accounting is process-wide: each owner publishes its contribution into
shared credits. Aggregate `INFO`, `MEMORY`, `STATS` and `DBSIZE` reads are
coordinated for the command rather than independently observing owners.

Shutdown closes DATA admission, sends CONTROL stop, waits for acknowledgements
and joins every owner thread before closing request, reply and deferred-reply
budgets. An owner cannot stop after a reservation decision. Admitted work is
allowed to finish, so shutdown tests deliberately pause an admitted request and
verify that joining waits for it. A failed owner or control acknowledgement
requests server shutdown rather than leaving a partially serving process.

Append-only journal ownership is process-exclusive: startup claims
`<journal>.lock`; a second process using the same journal is rejected, a stale
lock can be reclaimed, and clean shutdown removes the lock. Owners do not
replicate the journal or permit concurrent appenders.

## Focused verification

- `src/server/storage_ownership_tests.rs` covers deferred batch ordering,
  barriers and cross-owner atomic commands for two- and four-owner layouts.
- `src/engine/owner_actor/tests.rs`, `src/engine/router/tests.rs` and mailbox
  tests cover locality, routing, reservation transitions and bounded admission.
- `tests/multikey.rs` and `tests/owner_work_contract.rs` cover multi-key routing
  and owner-work expectations; `tests/owner_capacity.rs` protects the
  single-owner capacity contract.
- `src/server/handoff_ownership_tests.rs` checks that an admitted request is not
  destroyed during plain/TLS shutdown and that single-owner transactions avoid
  bridge crossings. `src/server/handoff_tests.rs` covers idle handoff, ready
  input and coordinator epochs.
- `tests/journal_ownership.rs` checks exclusive journal ownership, stale-lock
  reclamation, clean release and restart behaviour.

See [transactions, blocking and pub/sub](../features/transactions-blocking-and-pubsub.md)
for connection-level semantics, and
[persistence and recovery](../storage/persistence-and-recovery.md) for journal
and replay boundaries.
