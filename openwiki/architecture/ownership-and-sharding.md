---
type: architecture
title: Ownership and sharding
description: How Rillcache assigns mutable data to thread-confined owners, routes keys through immutable partitions, bounds mailbox admission, coordinates cross-owner operations, and shuts down without losing admitted work.
tags: [ownership, sharding, mailboxes, concurrency, atomicity, blocking]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-01T19:24:51.024Z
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
  - id: openwiki-source-231e0f89c89fa04fc6819752
    resource: repo://tests/sharded_pubsub.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-01T19:24:51.024Z" }
---

# Ownership and sharding

Rillcache has two deliberately different ownership boundaries. A socket worker
owns the progress of a connection, including its session and reply order. A
data owner owns mutable `Data` and its indexes on one thread. These are not
interchangeable notions of thread safety: a cross-owner operation must use the
router’s coordination protocol, rather than sharing a data reference.

The default path is one local data owner. The opt-in multi-owner path keeps each
owner’s `Data` on its own thread; `ShardExecutor` stores it in a `RefCell` and
carries an `Rc` marker, so it is intentionally neither `Send` nor `Sync`. The
thread-safe `Store` API submits owned requests through a bounded bridge.
External callers are serialised for admission, while local socket work can
execute directly without that bridge.

`storage_owners` is independent of socket-worker count and Tokio I/O. The
default (`None`) and explicit `Some(1)` paths retain one local owner: ordinary
plain readiness-I/O commands execute directly against that owner's
`ShardExecutor`. The legacy socket handoff path is an opt-in connection-sharing
mechanism in that single-owner arrangement; it lends complete clients between
socket workers but never moves `Data`. On Unix, `Some(2..=64)` instead selects
`MultiOwner`, seeds replayed entries, and only then accepts clients.
Configuration rejects zero and values above 64. Multiple owners are not
replication, failover, clustering or cross-process durability.

## Connection, session and data ownership

The owner holds entries, expiry indexes, versions, eviction state, payload
accounting and owner-local rewrite state. Connection/session state remains with
the socket abstraction or its coordinator: transactions, `WATCH`,
authentication and ACL, `SELECT`, pub/sub, monitoring, blocking state, pause
state and reply ordering are not split between data owners. These states are
barriers to ordinary deferred keyed work.

A socket may be lent temporarily to a handoff coordinator, but this does not
move `Data` or change key placement. Lending happens after socket progress. The
original worker performs no I/O while lent; the coordinator returns the complete
client, including session, input/output buffers and pub/sub receiver, before the
worker resumes it. A stopping coordinator drops rather than resurrects a loan.

```mermaid
sequenceDiagram
    participant Worker as Socket worker
    participant Lease as Client lease
    participant Coordinator as Handoff coordinator
    participant Owner as Data owner
    Worker->>Lease: lend after socket progress
    Lease->>Coordinator: transfer client state and buffers
    Coordinator->>Owner: submit owner-local work
    Owner-->>Coordinator: return owned reply
    Coordinator-->>Lease: return complete client
    Lease-->>Worker: restore socket ownership
```
This sequence shows temporary client lending; the `Data` instance remains on its original owner.

This is temporary socket processing, not migration of owner-local data.

## Placement and routing

`ShardRouter` hashes binary key bytes with XXH3, adds a process-random seed,
runs a SplitMix64 finaliser and masks the result. Its own layout accepts only
power-of-two shard counts up to 64. Placement is stable for that layout, but a
new process seed may choose a different owner; this is dispersion, not a
cryptographic HashDoS defence.

`PartitionLayout` adapts routing to storage owners. One owner uses one partition;
more than one uses 64 virtual partitions, with partition `p` assigned to owner
`p % owner_count`. Non-power-of-two owner counts are therefore valid and the
virtual partitions are balanced within one layout. The layout is immutable:
there is no live resharding, migration or rebalancing. In multi-owner mode, a
restart constructs the new layout, seeds owners from replayed entries, and only
then serves clients.

```mermaid
flowchart LR
    Key["binary key"] --> Hash["seeded XXH3 and SplitMix64"]
    Hash --> Partition["fixed virtual partition"]
    Partition --> Placement["partition modulo owner count"]
    Placement --> Data["owner-local Data"]
```
This flow shows the immutable placement decision from binary key to owner-local state.

Each key resolves to one owner in one process layout. Commands whose keys span
owners must not be reduced to independent single-owner calls.

## Owner actors and mailbox admission

Multi-owner execution starts one current-thread Tokio runtime and `LocalSet` per
owner. `OwnerCore` keeps the executor and mutable data on that thread. An actor
awaits inbox readiness only between turns; DATA and CONTROL handlers do not
await, so a turn has exclusive access to its `Data`.

Each owner has separate bounded DATA and CONTROL lanes. DATA is disabled while
an owner is reserved; CONTROL remains available for reservation, decision,
scoped read/apply, release, abort and stop. A lane has separate byte and message
budgets. Admission atomically reserves both the retained input bytes and one
message slot, and only then constructs or retains the command. Input credit is
released when the retained work is consumed or discarded; reply bytes have a
separate budget.

A non-blocking readiness submission returns `None` when a lane is full, allowing
the reactor to service other connections. The original command vector remains
attached and is retried: a full lane is not permission to enqueue part of a
batch. Oversize, closed or failed mailboxes are errors. Async owner callers may
await credit; the synchronous adapter uses blocking admission outside an owner
runtime.

CONTROL has priority, but an unfenced owner admits at most eight consecutive
CONTROL deliveries before a ready DATA delivery can run. This bounds mailbox
service order, not end-to-end latency or throughput.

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
This sequence shows all-or-nothing mailbox admission and the owner turn that consumes the retained work.

## Deferred work and ordering

The readiness multi-owner adapter groups eligible keyed commands into one
`BatchRun` per connection. It defers only ordinary single-owner keyed work.
Transactions, subscriptions, monitoring, blocking, paused sessions and
latency/command-stat-accounted paths remain synchronous. Keyless shared and
whole-keyspace commands—including `DBSIZE`, `KEYS`, `RANDOMKEY`, `SCAN`,
`FLUSHALL`, `FLUSHDB`, `INFO` and `MEMORY`—use coordinator handling. Sharded
pub/sub is a session-level feature: `SSUBSCRIBE` and `SPUBLISH` are kept
separate from ordinary key ownership and are tested across all execution modes.

A connection has at most one active run. Same-owner commands may share a
mailbox batch, but original pipeline positions are retained. Owner completions
may arrive out of order; the reactor emits only the next contiguous ready slot.
A synchronous command is a barrier and cannot overtake earlier deferred replies.
If input, lane or deferred-reply admission is full, the run is retried without
partial application. This is the cross-owner ordering rule: local owner order
is preserved by the mailbox, while connection order is restored by `BatchRun`.

## Fenced cross-owner operations

A multi-key operation discovers its keys, sorts and deduplicates participating
owners, and reserves them in increasing owner order. Reservation disables DATA
on every participant while CONTROL remains available. The coordinator then
reads or applies only the requested keys through bounded scratch state and
scatters touched keys back to the owners. Scratch retention is capped
independently from process payload credits (currently 32 MiB).

`MSET`, `MGET`, `RENAME`, `COPY`, watched `MULTI`/`EXEC` and cross-owner blocking
pops use this mechanism. It gives the one atomic operation coherent visibility
across participating owners, but does not change transaction semantics: a
runtime error in `EXEC` does not roll back commands already executed. A fence
coordinates owners; it does not execute their owner turns in parallel.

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
This state machine shows the owner-side reservation fence and its fail-stop path.

The owner-side lifecycle is shown here; DATA is disabled from `Granted` through
`Applied`.

An owner records `Granted`, `Decided` and `Applied`. Abort is legal only before
decision; release is legal only after apply. A lost grant acknowledgement is
aborted. Once a decision is recorded, cancellation or stop is not a normal
abort: a later failure marks the owner failed, requests server shutdown and
prevents continued partial service. A closed control channel or failed
acknowledgement is likewise a failure, not permission to continue.

## Blocking, accounting and shutdown

Blocking list and sorted-set attempts borrow data for one owner turn and do not
hold a data borrow while waiting. Readiness is retried at roughly 10 ms
intervals; this is bounded polling, not a push or condition-variable guarantee.
Cross-owner blocking work uses the same fence and scratch executor.

Payload accounting is process-wide: each owner publishes its contribution into
shared credits. Aggregate `INFO`, `MEMORY`, `STATS` and `DBSIZE` reads are
coordinated for the command rather than independently observing owners. O(N)
work remains an owner-turn workload with no per-command cancellation or CPU
quota; it is an operational consideration, not a latency guarantee.

Shutdown closes DATA admission, sends CONTROL stop, waits for acknowledgements
and joins every owner thread before closing request, reply and deferred-reply
budgets. Admitted work is allowed to finish, so shutdown tests deliberately
pause an admitted request and verify that joining waits for it. An owner cannot
stop after a reservation decision. An owner failure or control acknowledgement
failure requests server shutdown rather than leaving a partially serving
process.

```mermaid
flowchart LR
    Client["socket worker and session"] -->|owned command| Router["process-local router"]
    Router --> OwnerA["owner 0: thread-confined Data"]
    Router --> OwnerB["owner 1..63: thread-confined Data"]
    OwnerA --> Journal["one append-only journal writer"]
    OwnerB --> Journal
    Recovery["restart or verified archive restore"] -->|must claim lock first| Journal
```
This topology shows separate socket and data ownership converging on one local journal writer; recovery is not a second writer.

Append-only journal ownership is process-exclusive: startup claims
`<journal>.lock` before opening the journal, and a second process using the same
journal is rejected. This is a local-filesystem advisory lock, not shared-
filesystem or distributed coordination; shared or network filesystems are
outside the supported availability boundary. On Linux, a stale lock is
reclaimed only when the recorded process is gone or its PID has been reused.
Malformed, unreadable or unverifiable lock state fails closed rather than being
treated as proof that the old writer stopped. Clean shutdown removes only the
lock record belonging to that process. Owners do not replicate the journal or
permit concurrent appenders.

Recovery must therefore stop or otherwise positively account for the previous
process, then start exactly one server against the directory (or restore into a
verified empty destination). It must not promote a replacement while the old
writer may still be alive, and it must not start a second writer merely because
replay is needed. The backup reader uses the same ownership lock and will not
repair a live source or truncate a torn source tail; recovery and backup are
single-writer boundaries, not failover or cluster coordination.

## Focused verification

- `src/server/storage_ownership_tests.rs` covers deferred batch ordering,
  barriers and cross-owner atomic commands for two- and four-owner layouts.
- `src/engine/owner_actor/tests.rs`, `src/engine/router/tests.rs` and mailbox
  tests cover locality, routing, reservation transitions and bounded admission.
- `tests/owner_capacity.rs` protects the declared single-owner capacity
  envelope; `tests/owner_work_contract.rs` protects the advisory O(N) work
  contract.
- `src/server/handoff_ownership_tests.rs` checks that an admitted request is not
  destroyed during plain/TLS shutdown and that handoff preserves client state.
- `tests/sharded_pubsub.rs` verifies sharded and ordinary pub/sub behaviour in
  single-owner and multi-owner execution modes.
- `tests/journal_ownership.rs` checks exclusive journal ownership, stale-lock
  reclamation, clean release and restart behaviour.

See [request lifecycle](request-lifecycle.md) for connection-level sequencing,
[transactions, blocking and pub/sub](../features/transactions-blocking-and-pubsub.md)
for command semantics, and [persistence and recovery](../storage/persistence-and-recovery.md)
for journal and replay boundaries.
