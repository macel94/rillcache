---
type: architecture
title: Ownership and sharding
description: How Rillcache separates connection and socket-worker control from owner-local data, routes keys through fixed partitions, bounds owner mailboxes, and coordinates fenced multi-owner work and shutdown.
tags: [ownership, sharding, mailboxes, concurrency, atomicity, blocking]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T16:32:45.362Z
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
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-879290b4e204edae388f4406
    resource: repo://src/server/multi.rs
  - id: openwiki-source-24a66ac673c5f61cbcd03906
    resource: repo://src/session/dispatch.rs
  - id: openwiki-source-f5087e9b0873aef8436f7104
    resource: repo://tests/journal_ownership.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T16:32:45.362Z" }
---

# Ownership and sharding

Rillcache has one default data owner and an opt-in multi-owner layout. A socket
worker or client thread owns parsing, connection state and reply ordering; an
owner owns the mutable `Data` containing entries, expiry indexes, versions,
eviction state and payload accounting. `Data` is not sent through a mailbox or
exposed through a shared borrowed guard. Multi-owner commands use a bounded
scratch `Data` copy only for the keys participating in one fenced operation.

## The default path and its boundaries

The normal configuration has one owner (`storage_owners: None` in
`Config`, equivalent to one local owner). Plain readiness I/O executes ordinary
commands directly on the socket worker's `ShardExecutor`; it does not introduce
an owner hop. The compatibility `Store` API is a separate synchronous boundary:
external callers cross a bounded bridge and receive an owned reply, while
`Data` remains on its executor. Admission is taken before argument copying and
is serialised for external calls, so callers cannot create an unbounded retained
request queue. Journal replay initially uses that compatibility owner, then
multi-owner startup takes the replayed entries and seeds their eventual owners
before serving clients.

Connection-local or coordinator-owned behaviour stays on the synchronous path.
This includes `MULTI`/`EXEC`/`DISCARD`, `WATCH`, `SELECT`, authentication and
ACL, `CLIENT`, `PING`, `HELLO`, `RESET`, `QUIT`, monitoring, pub/sub, blocking
commands, `WAITAOF`, `SHUTDOWN`, session pause state and commands whose replies
change connection state. Keyless shared control work is coordinated through
owner 0 rather than being deferred as ordinary data work.

`--storage-owners N` is an opt-in multi-owner data execution mode for `N` from 1
to 64 (more than one owner is selected by the Unix plain-server startup path).
It is independent of `--threads` and `--io-mode tokio`; it is not replication,
failover, cluster routing or cross-process durability. The multi-owner reactor
keeps at most one active run per connection, and preserves the connection's
pipeline order even when owner replies arrive out of order.

## Fixed routing and placement

`ShardRouter` hashes the binary key with XXH3, adds a process seed and applies a
SplitMix64 finaliser before masking. A standalone router accepts 1, 2, 4, 8,
16, 32 or 64 shards. The result is stable for the lifetime of that layout, but
is seed-sensitive across processes and is not a cryptographic HashDoS defence.

`PartitionLayout` is the multi-owner placement layer. One owner uses one
partition; more than one owner uses 64 virtual partitions, with partition `p`
assigned to owner `p % owner_count`. Thus any owner count from 1 to 64 is
valid and approximately balanced. There is no live resharding: a new process
constructs a new layout and seeds owners before accepting clients.

```mermaid
flowchart LR
    K["binary key"] --> H["seeded XXH3 and SplitMix64"]
    H --> P["fixed virtual partition"]
    P --> O["partition modulo owner count"]
    O --> D["owner-local Data"]
```

*This shows the immutable key-to-owner placement path.*

## Owner actors and mailbox admission

The opt-in router starts one current-thread Tokio runtime and `LocalSet` per
owner. `OwnerCore` keeps its `ShardExecutor` and mutable `Data` on that owner
thread. `OwnerActor` awaits inbox readiness only between turns; a DATA or
CONTROL turn itself does not await. A DATA turn therefore runs with exclusive
access to that owner's data.

Each owner has two bounded lanes:

- **DATA** carries ordinary single-owner work and is disabled while fenced.
- **CONTROL** carries reservation, decision, scoped read/apply, release, abort
  and stop messages and remains available while DATA is fenced.

Input bytes, message slots and reply bytes are separate budgets. DATA admission
reserves the relevant input-byte and message credits atomically; a full lane is
reported as `Full` rather than parking the readiness reactor. Credits are
released when retained work or a reply is consumed or discarded. CONTROL has
priority, but the inbox services ready DATA after eight consecutive CONTROL
messages while active, preventing indefinite data starvation. Owner-published
payload totals feed shared credits, so `max_data_bytes` remains a process-wide
limit rather than being multiplied by the number of owners.

```mermaid
sequenceDiagram
    participant Socket as Socket worker
    participant Budget as Bounded budgets
    participant Inbox as Owner mailbox
    participant Owner as Owner actor
    Socket->>Budget: reserve input and lane slot
    Budget-->>Socket: admission or Full
    Socket->>Inbox: enqueue owned command
    Inbox->>Owner: dispatch one DATA turn
    Owner-->>Socket: owned reply
    Socket->>Budget: release input and reply credits
```

*This is the ordinary deferred single-owner path; connection state and reply
ordering remain with the socket worker.*

## What may be deferred

The multi-owner socket adapter first parses a pipeline into a `BatchRun`. A
command is eligible only when the session is not in a transaction, subscribed,
monitoring, blocked or paused, latency/command-stat accounting is not enabled,
and the router classifies it as a single-owner key command. Ordinary commands
for the same owner are batched, but their original pipeline positions remain in
the run.

Owner replies may complete in any order; the reactor emits only the next
contiguous ready slot and applies the session's reply conversion and slow-log
accounting then. A synchronous command encountered after a deferred run is a
barrier, not a command that is silently reordered. If input, lane or deferred
reply capacity is unavailable, the command vectors remain attached to the run
and are retried; no part of that batch is applied.

Global keyspace commands (`DBSIZE`, `KEYS`, `RANDOMKEY`, `SCAN`, `FLUSHALL`,
`FLUSHDB`, `INFO` and `MEMORY`) are coordinator-owned and run synchronously
across the required owners. Multi-key commands involving more than one owner,
including the atomic paths described below, are also not eligible for ordinary
deferred batching. `KEYS` and `DBSIZE`, for example, gather owner results under
a whole-owner fence, while `SCAN` maps its cursor across owners.

## Exclusive reservation fences

A cross-owner operation sorts and deduplicates its participating owners before
reserving them. Reservation is an exclusive fence: DATA is rejected while the
owner is reserved, but CONTROL continues to run. The coordinator validates the
command, gathers only the specified keys into a scratch `Data`, executes once
without interleaving, and scatters back only touched keys. The scratch retention
bound is 32 MiB per command, independently of payload credits. A rejected
operation publishes no mutation; a same-value write still advances `WATCH`
versions through the normal data implementation.

`MSET`, `MGET`, `RENAME`, `COPY`, watched `MULTI`/`EXEC`, cross-owner blocking
pops and stream reads use the reservation machinery when their keys span owners.
A runtime error inside `EXEC` retains normal non-rollback semantics for commands
already executed. A write that needs global payload accounting may fence all
owners rather than only the owners named by its keys.

```mermaid
stateDiagram-v2
    [*] --> Active
    Active --> Granted: reserve owners
    Granted --> Active: abort before decision
    Granted --> Decided: coordinator decision
    Decided --> Applied: scoped apply
    Applied --> Active: release
    Granted --> Failed: owner or grant failure
    Decided --> Failed: apply failure
    Applied --> Failed: release or owner failure
    Failed --> [*]
```

*The owner-side lifecycle; DATA is disabled from Granted through Applied.*

The coordinator records **granted**, **decided** and **applied** stages. A lost
grant acknowledgement is aborted. Once a decision is recorded, stopping or
cancelling the reservation is not accepted as a normal abort; a failure after
decision is fail-stop rather than continued partial service.

## Blocking operations

A blocked connection stops parsing subsequent commands until its operation
succeeds or times out. List and sorted-set blocking attempts borrow data only
for an individual owner turn and never hold a data borrow while waiting. The
owner/lane path checks readiness at roughly 10 ms intervals: this is a bounded
latency-versus-CPU trade-off, not a condition-variable or push guarantee. When
keys span owners, the router fences the relevant owners and evaluates the pop
or move against one coherent scratch executor.

## Shutdown and failure ownership

Shutdown closes DATA admission first, allowing already admitted work to finish.
It then submits CONTROL stop to each owner, waits for acknowledgement, joins the
owner thread and finally closes request, reply and deferred-reply budgets. An
owner cannot stop after a reservation decision has been recorded. A closed
CONTROL channel, owner-thread failure or failed acknowledgement marks shared
fail-stop state, requests server shutdown and prevents safe continuation with
partial data.

Journal ownership is a separate process-wide invariant: append-only startup
claims the journal lock, and a second process cannot use the same journal. The
storage-owner layout does not provide journal replication or permit two
processes to append concurrently.

## Focused contracts

`tests/owner_capacity.rs` protects the default single-owner configuration and
explicit client-capacity refusal. `tests/owner_work_contract.rs` documents why
large O(N) work is outside the latency contract. The multi-owner integration
coverage lives in `src/server/storage_ownership_tests.rs`, while the owner actor
and router unit tests cover fence transitions and owner-local work. Finally,
`tests/journal_ownership.rs` verifies exclusive append-only ownership, stale-lock
reclamation and clean release on shutdown.

See [transactions, blocking and pub/sub](../features/transactions-blocking-and-pubsub.md)
for the connection-level reply and unblocking contract, and
[network frontends](./network-frontends.md) for socket-worker and transport
selection.
