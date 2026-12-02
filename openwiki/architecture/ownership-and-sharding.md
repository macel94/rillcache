---
type: architecture
title: Ownership and sharding
description: How Rillcache assigns mutable data to thread-confined owners, routes keys through immutable partitions, bounds mailbox admission, coordinates cross-owner operations, preserves connection order, and fails or shuts down safely.
tags: [ownership, sharding, mailboxes, concurrency, atomicity, blocking]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T06:28:50.086Z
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
  - id: openwiki-source-231e0f89c89fa04fc6819752
    resource: repo://tests/sharded_pubsub.rs
  - id: openwiki-source-269fe455062a5519417e42bf
    resource: repo://tests/tenant_boundary.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T06:28:50.086Z" }
---

# Ownership and sharding

Rillcache has two distinct ownership boundaries. A socket worker owns a
connection's progress, session, and reply order. A data owner owns mutable
`Data` and its indexes on one thread. Cross-owner work uses router
coordination; it never shares a mutable data reference.

The default is one local data owner. `ShardExecutor` wraps `Data` in a
`RefCell` and carries an `Rc` marker, so the executor is deliberately neither
`Send` nor `Sync` ([executor](../../src/engine.rs#L449-L468)). The thread-safe
`Store` API is an external bridge that serializes admission and sends owned
requests to the executor; local socket commands can use the executor directly
([bridge](../../src/engine/bridge.rs#L108-L154)). A bridge failure is an
internal error followed by shutdown, not failover to another data owner.

`storage_owners` is independent of socket-worker count. `None` and `Some(1)`
remain single-owner modes. On Unix, `Some(2..=64)` enables the **experimental**
`MultiOwner` path: it seeds replayed entries before accepting clients and then
runs the multi-owner reactor ([startup](../../src/server.rs#L1190-L1220)).
Owners are not replicas, a cluster, or a failover set. The experimental setting
should therefore be treated as an operational opt-in, not a way to obtain
redundancy or live resharding.

## Connection, session, and data ownership

An owner-local executor holds entries, expiry indexes, versions, eviction state,
payload accounting, and owner-local journal-rewrite state. Connection/session
state remains with the client abstraction and shared services: transactions,
`WATCH`, authentication and ACL, `SELECT`, pub/sub, monitoring, blocking and
pause state, and reply ordering are not split between data owners. These states
are barriers to ordinary deferred keyed work.

The legacy handoff path temporarily lends a complete client to a coordinator;
it does not move `Data` or change key placement. The loan preserves the socket,
session, input/output buffers, and pub/sub receiver, and returns the client
once. During stopping, a loan is dropped rather than resurrected
([loan lifecycle](../../src/server/multi.rs#L93-L143), [handoff tests](../../src/server/handoff_ownership_tests.rs#L1-L190)).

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

## Placement and routing

`ShardRouter` hashes binary key bytes with XXH3, adds a process-random seed,
runs a SplitMix64 finalizer, and masks the result. Its shard count is a power
of two from 1 through 64 ([router](../../src/engine/shard.rs#L42-L83)).
`PartitionLayout` adapts this to storage owners: one owner uses one partition;
multiple owners use 64 virtual partitions, with partition `p` assigned to owner
`p % owner_count` ([layout](../../src/engine/partition.rs#L42-L108)). Thus
non-power-of-two owner counts are valid at the storage layer and remain
balanced in one immutable layout.

A process seed can change placement after restart. There is no live resharding,
migration, or rebalancing. Multi-owner startup replays into the original store,
then routes each recovered key to its new owner before serving clients. A key
has exactly one owner in a layout, but a command with keys on several owners
must use the multi-owner path.

On Unix, `--storage-owners N` (or `Config.storage_owners = Some(N)`) enables
this path only for `N > 1`; `N` is validated from 1 through 64. The setting is
independent of `worker_threads`, `socket_workers`, and I/O mode: more socket
workers do not create more data owners ([configuration](../../src/main.rs#L274-L291), [selection](../../src/server.rs#L1190-L1208)).

```mermaid
flowchart LR
    Key["binary key"] --> Hash["seeded XXH3 and SplitMix64"]
    Hash --> Partition["fixed virtual partition"]
    Partition --> Placement["partition modulo owner count"]
    Placement --> Data["owner-local Data"]
```
This flow shows the immutable placement decision from binary key to owner-local state.

## Single-owner and multi-owner command paths

In single-owner mode, the connection executes a command turn against its one
thread-confined executor. In experimental multi-owner mode, an ordinary keyed
command is classified, grouped into same-owner batches, admitted through a
bounded mailbox, and returned to the connection by its original position. A
multi-key operation instead reserves every participating owner, gathers the
needed entries into bounded scratch state, applies the operation, and scatters
only the touched keys back.

```mermaid
sequenceDiagram
    participant Client as Connection
    participant Route as Router
    participant One as Single owner
    participant Mail as Owner mailboxes
    participant Owners as Participating owners
    Client->>Route: parsed command
    alt single-owner mode
        Route->>One: synchronous owner turn
        One-->>Client: reply
    else ordinary keyed command
        Route->>Mail: reserve bytes and message slot
        Mail->>Owners: same-owner batch
        Owners-->>Route: owned reply
        Route-->>Client: next contiguous reply slot
    else multi-key command
        Route->>Owners: reserve in owner-id order
        Owners-->>Route: scoped reads
        Route->>Route: validate and execute bounded scratch work
        Route->>Owners: apply touched keys
        Owners-->>Route: release acknowledgements
        Route-->>Client: atomic-operation reply
    end
```
This diagram contrasts the local turn, deferred same-owner batch, and fenced multi-owner path, including reservation and reply return.

## Owner actors and bounded mailboxes

`MultiOwner::start` creates one current-thread Tokio runtime and `LocalSet` per
owner. `OwnerCore` keeps the executor and mutable data on that thread; an owner
actor awaits inbox readiness only between turns. DATA and CONTROL handlers do
not await while operating, so each turn has exclusive access to that owner's
data ([startup](../../src/engine/router.rs#L256-L341), [actor](../../src/engine/owner_actor.rs#L74-L135)).

Each owner has separate bounded DATA and CONTROL lanes. A reservation disables
DATA while CONTROL remains available for reserve, decision, scoped read/apply,
release, abort, and stop. Each lane has independent byte and message budgets.
Admission reserves retained input bytes and one message slot atomically, then
constructs the command. Input credit is released when retained work is
consumed or discarded; ordinary reply and deferred-reply bytes use separate
budgets ([mailbox](../../src/engine/mailbox.rs#L90-L210)).

These are retained-memory bounds, not throughput promises. With
`max_frame_bytes = F` and `max_clients = C`, router sizing clamps the process
request budget to `F * 4` within 1 MiB–256 MiB, the ordinary reply budget to
`F * 16` within 1 MiB–512 MiB, and the deferred-reply budget to
`F * clamp(C, 16, 4096)` within 1 MiB–512 MiB. A deferred batch is capped at 64
commands and at the deferred budget divided by one per-request reply
reservation. A single multi-owner scratch copy is separately capped at 32 MiB.
These budgets bound retained command and reply storage; owner-local payload
accounting is a separate process-wide limit ([sizing](../../src/engine/router.rs#L39-L84)).

Readiness submission is non-blocking: a full lane returns `None`, the caller
retains the original command vector, and retry does not partially enqueue a
batch. Oversize, closed, and failed lanes are errors. Async owner callers can
await credit; the synchronous adapter blocks outside an owner runtime. CONTROL
has priority, but the actor admits at most eight consecutive CONTROL deliveries
before a ready DATA delivery can run ([scheduling](../../src/engine/mailbox.rs#L360-L449)).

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
This sequence shows all-or-nothing mailbox admission and the owner turn that consumes retained work.

## Deferred execution and reply ordering

The readiness multi-owner adapter defers only ordinary keyed commands with one
owner. It batches commands per owner and keeps their original connection
positions. Transactions, subscriptions, monitoring, blocking, paused sessions,
and commands requiring synchronous accounting remain on the synchronous path.
Keyless shared commands and whole-keyspace commands—including `DBSIZE`, `KEYS`,
`RANDOMKEY`, `SCAN`, `FLUSHALL`, `FLUSHDB`, `INFO`, and `MEMORY`—are coordinator
barriers. Sharded pub/sub is a session-level feature, separate from ordinary
key placement.

A connection has at most one active `BatchRun`. Owner replies may complete out
of order, but the reactor emits only the next contiguous ready slot; a
synchronous command cannot overtake earlier deferred replies. Full input, lane,
or deferred-reply admission leaves the run intact for retry. This restores
request order at the connection boundary even though owner mailboxes preserve
order only within an owner batch ([batch slots](../../src/server/multi.rs#L65-L137), [submission and emission](../../src/server/multi.rs#L479-L590)).
There is no failover: an owner or router error poisons the run, emits an
internal error/close response, and requests server shutdown.

## Fenced multi-owner operations

For a multi-key operation, the router discovers keys, sorts and deduplicates
participating owners, and reserves them in increasing owner order. Reservation
disables DATA for every participant while CONTROL remains available. The
coordinator gathers requested entries into bounded scratch state, executes the
operation there when needed, and scatters touched keys back to their owners.
The scratch limit is 32 MiB, independent of process payload credits
([reservation order](../../src/engine/router.rs#L668-L724), [scratch execution](../../src/engine/router.rs#L881-L982)).

`MSET`, `MGET`, `RENAME`, `COPY`, and watched `MULTI`/`EXEC` use this
coordination when their discovered keys span owners; global commands reserve
every owner, and cross-owner blocking operations use the same fence. The fence
gives one atomic operation coherent visibility across participants; it does not
change transaction semantics, so a runtime error in `EXEC` does not roll back
commands already executed. The multikey tests also verify binary keys,
duplicates, ordering, payload-limit rejection before partial output, and that
concurrent `MSETNX` does not expose a partial pair ([tests](../../tests/multikey.rs#L1-L156)).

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
This state machine shows the owner-side reservation fence; DATA is disabled from `Granted` through `Applied`.

An owner records `Granted`, `Decided`, and `Applied`. Abort is legal only
before decision; release is legal only after apply. A lost grant acknowledgement
is aborted. Once a decision is recorded, cancellation or stop is not a normal
abort: a later failure marks the owner failed, requests server shutdown, and
prevents continued partial service ([transitions](../../src/engine/owner_actor.rs#L180-L327)).

## Blocking, accounting, and shutdown

Blocking list and sorted-set operations borrow data for one owner turn and do
not hold the borrow while waiting. Readiness retries at roughly 10 ms; this is
bounded polling, not a push or condition-variable guarantee. Cross-owner
blocking work uses the same reservation fence.

Payload accounting is process-wide: each owner publishes its contribution into
shared credits. Aggregate `INFO`, `MEMORY`, `STATS`, and `DBSIZE` reads are
coordinated rather than independently observing owners. O(N) commands have no
per-command deadline, cancellation, or CPU quota; `tests/owner_work_contract.rs`
keeps that operational boundary explicit ([test](../../tests/owner_work_contract.rs#L1-L86)).
The capacity test likewise treats limits as an enforced envelope, not a
throughput SLO ([capacity](../../tests/owner_capacity.rs#L1-L108)).

Shutdown closes DATA admission, sends CONTROL stop, waits for acknowledgements,
and joins every owner before closing request, reply, and deferred-reply budgets.
Admitted work is allowed to finish; an owner cannot stop after a reservation
decision. Owner failure or a failed control acknowledgement requests shutdown
rather than leaving a partially serving process ([shutdown](../../src/engine/router.rs#L361-L409)).

Journal ownership is process-exclusive: startup claims `<journal>.lock` before
opening the journal, and a second process using the same journal is rejected.
The lock is local-filesystem advisory coordination, not distributed ownership;
shared or network filesystems are outside the supported boundary. Stale locks
are reclaimed only when the recorded process is gone or its PID has been reused;
malformed or unverifiable state fails closed. Clean shutdown removes only the
current process's lock. Owners do not replicate the journal or permit concurrent
appenders ([journal tests](../../tests/journal_ownership.rs#L1-L168)).

Storage ownership is not tenant isolation. ACL key patterns constrain direct
key access, but keyspace-wide commands require an all-key grant; pub/sub
introspection and memory, connection, and process limits remain shared
([tenant boundary](../../tests/tenant_boundary.rs#L1-L168)).

## Focused verification

- [Multi-owner storage tests](../../src/server/storage_ownership_tests.rs#L1-L300) cover deferred ordering, barriers, atomic multi-key commands, and owner layouts.
- [Owner actor tests](../../src/engine/owner_actor/tests.rs#L1-L480), [router tests](../../src/engine/router/tests.rs#L1-L400), and [mailbox tests](../../src/engine/mailbox/tests.rs#L1-L400) cover locality, routing, reservation transitions, and bounded admission.
- [Multikey tests](../../tests/multikey.rs#L1-L156) cover binary keys, duplicate ordering, atomicity, and cross-owner concurrency; [owner work contract](../../tests/owner_work_contract.rs#L1-L86) records the O(N) operational boundary.
- [Handoff ownership tests](../../src/server/handoff_ownership_tests.rs#L1-L190) verify client-state preservation and shutdown behavior; [journal ownership](../../tests/journal_ownership.rs#L1-L168) checks exclusive ownership and stale-lock handling.
- [Tenant boundary](../../tests/tenant_boundary.rs#L1-L168) confirms that storage ownership is not tenant isolation.

See [request lifecycle](request-lifecycle.md) for connection-level sequencing,
[transactions, blocking and pub/sub](../features/transactions-blocking-and-pubsub.md)
for command semantics, and [persistence and recovery](../storage/persistence-and-recovery.md)
for journal and replay boundaries.
