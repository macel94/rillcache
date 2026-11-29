---
type: architecture
title: Ownership and sharding
description: How Rillcache keeps mutable data on a single owner or an opt-in set of owners, routes keys through fixed partitions, bounds mailbox admission, coordinates fenced multi-owner work, and shuts down safely.
tags: [ownership, sharding, mailboxes, concurrency, atomicity, blocking]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T20:24:47.149Z
sources:
  - id: openwiki-source-7a09dbb0baa88f9ef6cce112
    resource: repo://docs/owner-work-guidance.md
  - id: openwiki-source-9e3e91a7a80c4050450be096
    resource: repo://docs/plans/multi-owner-execution.md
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
  - id: openwiki-source-69ecfbcf3f50c54e935ee26e
    resource: repo://src/server/handoff.rs
  - id: openwiki-source-879290b4e204edae388f4406
    resource: repo://src/server/multi.rs
  - id: openwiki-source-24a66ac673c5f61cbcd03906
    resource: repo://src/session/dispatch.rs
  - id: openwiki-source-f5087e9b0873aef8436f7104
    resource: repo://tests/journal_ownership.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T20:24:47.149Z" }
---

# Ownership and sharding

Rillcache has a zero-hop, single-owner default and an opt-in multi-owner data
path. The state owner is a `ShardExecutor`: it holds mutable `Data` (entries,
expiry indexes, versions, eviction state and payload accounting) behind a
`RefCell`, and is deliberately `!Send`/`!Sync`. A socket worker executes local
commands on that executor; the public `Store` API instead crosses a bounded
compatibility bridge carrying owned requests and replies. `Data` itself is not
sent through that bridge or exposed as a shared guard. [The bridge boundary is
important when adding a caller or transport](../../docs/sharding.md).

## Choosing the execution model

`storage_owners: None` or `Some(1)` retains one local data owner. On the Unix
plain-server path, `Some(2..=64)` starts `MultiOwner`; it seeds replayed journal
entries into their routed owners before accepting clients. This setting is
separate from socket worker count and from Tokio I/O: it is not replication,
failover, clustering or cross-process durability. The configuration validator
rejects counts outside `1..=64`.

The concurrency invariant is owner locality: one owner thread has exclusive
access to its `Data` for each turn, and no other owner may borrow it. Connection
state remains session-owned by the socket worker or coordinator, including
transactions, `WATCH`, authentication and ACL, `SELECT`, pub/sub, monitoring,
blocking state and reply ordering. These paths are barriers rather than ordinary
deferred data work.

## Routing and placement

`ShardRouter` hashes binary key bytes with XXH3, adds a process-random seed and
uses a SplitMix64 finaliser before masking. Its standalone layout accepts only
power-of-two shard counts up to 64; placement is stable for that layout's
lifetime and seed-sensitive between processes. This is dispersion, not a
cryptographic HashDoS defence.

`PartitionLayout` adapts that router for storage owners. One owner uses one
partition; more than one uses 64 virtual partitions, with partition `p` assigned
to owner `p % owner_count`. Consequently non-power-of-two owner counts are
valid and approximately balanced. The layout is immutable: there is no live
resharding, migration or rebalancing. A new process constructs the layout and
seeds owners before serving clients.

```mermaid
flowchart LR
    K["binary key"] --> H["seeded XXH3 and SplitMix64"]
    H --> P["fixed virtual partition"]
    P --> O["partition modulo owner count"]
    O --> D["owner-local Data"]
```

*This shows the state-owner and key-placement relationship; a key has one owner
within a process layout.*

## Owner actors and mailbox admission

Multi-owner execution starts one current-thread Tokio runtime and `LocalSet` per
owner. `OwnerCore` keeps its executor and mutable data on that owner thread.
`OwnerActor` awaits inbox readiness only between turns; the DATA or CONTROL turn
itself does not await. The owner-local invariant is therefore exclusive access
to `Data` during a turn.

Each owner has separate bounded DATA and CONTROL lanes. DATA carries ordinary
single-owner work and is disabled during a reservation fence; CONTROL carries
reservation, decision, scoped read/apply, release, abort and stop messages and
remains available. Each lane charges retained input bytes and message slots
atomically before copying or retaining arguments. A non-blocking full admission
returns `None`/`Full` to the caller for retry rather than parking the readiness
reactor. Reply bytes have a separate budget.

CONTROL has priority, but on an unfenced owner at most eight consecutive CONTROL
deliveries may precede ready admitted DATA. This is a mailbox-delivery bound, not
a latency or throughput SLO. Fenced DATA remains disabled regardless of that
counter, so release, abort and stop can still progress.

```mermaid
sequenceDiagram
    participant Socket as Socket worker
    participant Budget as Bounded budgets
    participant Inbox as Owner mailbox
    participant Owner as Owner actor
    Socket->>Budget: reserve bytes and message slot
    Budget-->>Socket: admission or Full
    Socket->>Inbox: enqueue owned command
    Inbox->>Owner: dispatch one DATA turn
    Owner-->>Socket: owned reply
    Socket->>Budget: release retained credits
```

*The ordinary deferred path leaves connection state and reply ordering with the
socket worker.*

## Deferred work and barriers

The readiness multi-owner adapter parses a pipeline into one `BatchRun` per
connection. It defers only commands that are eligible single-owner keyed work;
transaction, subscription, monitoring, blocking, paused, latency-accounted and
command-stat-accounted sessions stay synchronous. Keyless shared commands and
whole-keyspace operations such as `DBSIZE`, `KEYS`, `RANDOMKEY`, `SCAN`,
`FLUSHALL`, `FLUSHDB`, `INFO` and `MEMORY` use coordinator handling. Multi-key
commands spanning owners use the reservation path below.

Same-owner deferred commands share a mailbox batch, but their original pipeline
positions remain in the run. Owner replies may complete out of order; the reactor
emits only the next contiguous ready slot. A synchronous command is a barrier,
so it cannot overtake earlier deferred replies. There is at most one active run
per connection. If input, lane or deferred-reply admission is full, the command
vectors remain attached to the run and are retried; no part of that batch is
applied.

The default path is materially cheaper in the repository's measurements: deferred
cross-thread round trips cost tens to hundreds of microseconds on the development
container, and the later advisory sample still did not beat the one-owner path at
pipeline 16. These are measured trade-offs, not correctness guarantees; absolute
rates vary with host load. The separate owner-work guidance likewise reports
hundreds-of-milliseconds occupancy for some O(N) commands at 20,000 items and
makes no latency SLO claim. Large O(N) work occupies its owner turn and has no
cancellation or CPU quota.

## Fenced cross-owner operations

A cross-owner operation discovers its keys, sorts and deduplicates participating
owners, then reserves them in increasing owner order. Reservation is an exclusive
fence: DATA is rejected while an owner is reserved, while CONTROL remains
available. The coordinator reads or applies only the requested keys through a
bounded scratch executor and scatters touched keys back to the owners. Scratch
retention is bounded independently of process payload credits.

`MSET`, `MGET`, `RENAME`, `COPY`, watched `MULTI`/`EXEC`, and cross-owner blocking
pops use this machinery. It preserves atomic visibility across participating
owners, but it does not change ordinary transaction semantics: a runtime error
inside `EXEC` does not roll back commands already executed. There is no
cross-owner parallelism within one atomic command; participants are fenced.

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

*The owner-side reservation lifecycle; DATA is disabled from Granted through
Applied.*

The owner records `Granted`, `Decided` and `Applied`. Abort is legal only before
decision; release is legal only after apply. A lost grant acknowledgement is
aborted. Once a decision is recorded, cancellation or stop is not a normal abort:
a failure after decision marks the owner failed, requests server shutdown and
prevents continued partial service.

## Blocking and shared accounting

Blocking list and sorted-set attempts borrow data only for an individual owner
turn and never hold a data borrow while waiting. Readiness is retried at roughly
10 ms intervals, a bounded CPU/latency trade-off rather than a condition-variable
or push guarantee. Cross-owner blocking work uses the same fence and scratch
executor so the participating key set is coherent.

Payload accounting is process-wide: owners publish their contributions into a
shared credit total. Aggregate `INFO`, `MEMORY`, `STATS` and `DBSIZE` reads are
coordinated for the duration of the command rather than independently observing
owners.

## Migration, journal ownership and shutdown

There is no live client or data migration between owners. Client socket ownership
is distinct from data ownership: handoff may temporarily lend a client to a
coordinator, but it does not move `Data` or alter key placement. A client has one
active deferred run and its session state remains with the client abstraction.

Append-only journal ownership is process-exclusive. Startup claims
`<journal>.lock`; a second process using the same journal is rejected, a lock from
a dead process can be reclaimed, and clean shutdown removes the lock. Storage
owners do not replicate the journal or permit concurrent appenders.

Shutdown closes DATA admission, sends CONTROL stop and waits for acknowledgements,
then joins every owner thread before closing request, reply and deferred-reply
budgets. An owner cannot stop after a reservation decision. A closed CONTROL
channel, failed acknowledgement or owner-thread failure is fail-stop: the server
requests shutdown rather than continuing with partial data. Admitted work is
allowed to finish, which is why the focused ownership tests exercise shutdown
while a request is paused.

## Focused verification

- `src/server/storage_ownership_tests.rs` checks deferred batch ordering across
  owners, barriers and cross-owner atomic commands for two- and four-owner
  layouts.
- Owner actor, router and mailbox tests cover locality, reservation transitions,
  bounded admission, control priority and failed-owner behaviour.
- `tests/owner_capacity.rs` and `tests/owner_work_contract.rs` protect the
  single-owner capacity and O(N)-work expectations.
- `tests/journal_ownership.rs` checks exclusive journal ownership, stale-lock
  reclamation, clean release and restart behaviour.

See [transactions, blocking and pub/sub](../features/transactions-blocking-and-pubsub.md)
for connection-level semantics, and
[persistence and recovery](../storage/persistence-and-recovery.md) for journal
and replay boundaries.
