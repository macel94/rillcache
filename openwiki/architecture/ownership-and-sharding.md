---
type: architecture
title: Ownership and sharding
description: How Rillcache separates socket-worker control from thread-local storage ownership, routes keys to bounded owner mailboxes, and coordinates fenced multi-owner operations, blocking waits, batching and shutdown.
tags: [ownership, sharding, mailboxes, concurrency, atomicity, blocking]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T10:44:47.088Z
sources:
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
  - id: openwiki-source-879290b4e204edae388f4406
    resource: repo://src/server/multi.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T10:44:47.088Z" }
---

# Ownership and sharding

Rillcache separates *I/O ownership* from *data ownership*. A socket reactor or
client thread parses requests and schedules work; a `ShardExecutor` owns the
mutable `Data` that contains entries, expiry indexes, versions, eviction state
and payload accounting. Data is never sent through a mailbox or shared as a
borrowed guard. The exception is a bounded transaction scratch copy containing
only keys participating in one fenced operation.

## The default owner

`ShardExecutor` keeps `Data` in `RefCell<Data>` and is deliberately `!Send` and
`!Sync`. The normal local path installs it on the socket worker before requests
start, so ordinary commands, complete transactions, expiry and effects execute
in one synchronous owner turn. Journal replay uses a temporary executor before
startup completes and transfers the restored data into the later owner; it does
not route replay through the bridge.

The synchronous `Store` compatibility API is different: complete owned
operations and owned replies cross a bounded one-message bridge. Admission is
acquired before argument copying, preventing concurrent callers from building an
unbounded retained queue. Journal, ACL-file, audit-log and audit-syslog setups
use the external compatibility owner rather than the local installation. This
boundary moves operations and replies, never `Data`.

## Virtual partitions and placement

`ShardRouter` hashes a borrowed binary key with XXH3, a process seed and a
SplitMix64 finaliser, then masks the result. A router has one to 64 shards and
requires a power-of-two shard count. Placement is stable for the life of a
process, seed-sensitive across processes, and not a cryptographic HashDoS
 defence.

Multi-owner layouts use 64 virtual partitions when there is more than one owner.
`PartitionLayout` maps partition `p` to owner `p % owner_count`; therefore any
owner count from 1 to 64 is valid and balanced within one partition. There is no
live resharding or rebalancing: a new process starts with a new layout and
replays entries to their new owners before accepting clients.

```mermaid
flowchart LR
    K["binary key"] --> H["seeded XXH3 + SplitMix64"]
    H --> P["64 virtual partitions"]
    P --> O["partition modulo owner count"]
    O --> D["owner-local Data"]
```

*The routing path from a binary key to the owner-local data structure.*

## Owner actors and bounded mailboxes

`--storage-owners N` starts one current-thread Tokio runtime and `LocalSet` per
owner. Its `OwnerActor` only awaits mailbox readiness between turns; a command
turn itself does not await. Each owner has two lanes:

- **DATA** carries ordinary owned command work and is disabled while the owner
  is fenced.
- **CONTROL** carries reservation, decision, scoped read/apply, release, abort
  and stop messages and remains available while DATA is fenced.

Input bytes, message slots and reply bytes are separate bounded budgets. A
reservation takes the relevant byte and slot resources atomically; a full lane
returns `Full` rather than parking the reactor. Credits are released when the
retained work or reply is consumed or discarded. CONTROL has burst priority,
but the inbox must service ready DATA after eight consecutive CONTROL deliveries
when the owner is not fenced, preventing indefinite data starvation.

The router classifies commands as shared control work (owner 0), a bounded list
of participating owners, or global whole-keyspace work. Single-owner key
commands make one owned request/reply hop. Global commands such as `KEYS`,
`SCAN`, `DBSIZE`, `FLUSHALL`, `INFO` and `MEMORY` gather across owners as
required. Process-wide payload accounting is published by owners into shared
credits, so `max_data_bytes` is not multiplied by the owner count.

## Fences and cross-owner transactions

For a multi-owner operation, the router sorts and deduplicates owners, then
reserves them in increasing order. While fenced, each owner rejects DATA but
continues to process CONTROL. The router validates once, gathers only the
specified keys into a scratch `Data`, executes the operation without interleaving,
and scatters back only keys actually changed. A same-value write still advances
`WATCH` versions; a rejected operation publishes no mutation. Scratch retention
is capped at 32 MiB per command, independently of payload credits.

```mermaid
stateDiagram-v2
    [*] --> Active
    Active --> Granted: Reserve
    Granted --> Decided: Decide
    Granted --> Active: Abort
    Decided --> Applied: scoped apply
    Applied --> Active: Release
    Granted --> Failed: owner or acknowledgement failure
    Decided --> Failed: apply failure
    Applied --> Failed: release or owner failure
    Failed --> [*]
```

*The owner-side fence lifecycle; DATA is disabled from Granted until Release.*

The recorded stages are **granted**, **decided** and **applied**. A lost grant
acknowledgement aborts the fence. A failure after decision is fail-stop rather
than continued partial service, and cancellation aborts all grants already
acquired. Cross-owner `MSET`, `MGET`, `RENAME`, `COPY`, watched `MULTI`/`EXEC`,
blocking pops and stream reads use this mechanism. `EXEC` runtime errors retain
the normal non-rollback behaviour for commands already run.

## Deferred socket batches

The multi-owner socket adapter parses a pipeline into one `BatchRun`. Ordinary
single-owner commands are grouped by owner, but their original pipeline
positions remain in the run. Owner replies can complete in any order; the
reactor emits only the next contiguous ready slot, preserving request order and
slow-log argument storage.

Deferred reply bytes have a budget separate from synchronous control/data reply
credits. Admission is non-blocking: if input, lane or deferred-reply capacity is
full, the original command vectors remain attached to the batch and are retried;
no part of that batch is applied. Cross-owner atomic commands, shared/keyless
commands, blocking operations and session barriers stay on the synchronous path.

## Blocking operations

A blocked connection stops parsing subsequent commands until its operation
succeeds or times out. List and sorted-set blocking attempts borrow data only
for the individual owner turn; they do not hold a data borrow while waiting.
The owner/lane checks readiness at roughly 10 ms intervals, a bounded
latency-versus-CPU trade-off rather than a condition-variable or push guarantee.
When keys span owners, the router fences all relevant owners and runs the pop or
move against one scratch executor, giving the command a coherent key set.

See [transactions, blocking and pub/sub](../features/transactions-blocking-and-pubsub.md)
for the connection-level reply and unblocking contract.

## Shutdown and failure invariants

Shutdown first closes DATA admission, allowing already admitted work to finish.
It then sends CONTROL stop to each owner, waits for the acknowledgement, joins
the owner thread and finally closes request, reply and deferred-reply budgets.
Owners reject stopping a reservation whose decision has already been recorded;
owner failure marks the shared fail-stop state, requests server shutdown and
prevents safe continuation with partial data. A closed control channel is also
an owner failure, not a retryable full mailbox.

`--storage-owners` and `--io-mode tokio` are independent opt-ins. Neither
provides replication, failover, cluster routing or cross-process durability. The
focused contracts are exercised by the owner capacity and owner-work tests,
the migration path, tenant-boundary checks, and the owner-actor/router tests.
