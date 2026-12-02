---
type: architecture
title: Ownership and sharding
description: How Rillcache separates socket-worker progress from thread-confined mutable data, places keys in seeded partitions, bounds mailbox admission, coordinates cross-owner commands, preserves connection order, and fails closed.
tags: [ownership, sharding, mailboxes, concurrency, blocking]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T13:02:59.063Z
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
generated: { by: "openwiki/0.9.0", at: "2026-12-02T13:02:59.063Z" }
---

# Ownership and sharding

Rillcache has two deliberately separate ownership boundaries:

- A **socket worker** owns parsing, connection/session state, socket progress, and
  reply order.
- A **storage owner** exclusively owns mutable `Data`, its indexes, expiry and
  eviction state, and owner-local accounting. A command runs as an owner turn;
  a `Data` reference or borrow never crosses to another thread.

The external `Store` API is thread-safe, but the executor holding `Data` is
thread-confined: the bridge sends owned requests and replies, not `Data` or a
`Data` borrow ([bridge boundary](../../src/engine/bridge.rs#L1-L16), [store and owner lifecycle](../../src/engine/bridge.rs#L89-L154)). An owner panic or failed bridge requests process shutdown; it is not failover.

## Owner selection and lifecycle

The default is one local storage owner. The Unix multi-owner path is selected
only when `storage_owners > 1`; socket-worker count, Tokio worker count, and I/O
mode do not create more data owners. The configured count is accepted from 1
through 64. Multi-owner startup creates the router, seeds it from replayed
entries, and only then serves clients ([configuration and selection](../../src/server.rs#L421-L424), [startup and seeding](../../src/server.rs#L1190-L1224)).

Multi-owner mode is an experimental, in-process concurrency option. Owners are
not replicas, a cluster, or a failover set. There is no live migration,
resharding, or rebalancing; changing the layout is an operational restart
boundary. A failed owner poisons the service and stops it rather than silently
reassigning its data.

Connection/session state stays at the connection boundary: transactions,
`WATCH`, authentication and ACL, `SELECT`, pub/sub, monitoring, blocking and
pause state, observer accounting, and reply conversion/order are not split
between owners. The dispatch predicate keeps these commands synchronous and
permits deferral only for ordinary keyed work ([deferred-command boundary](../../src/session/dispatch.rs#L19-L105)). Sharded pub/sub is session-level behavior, not ordinary key placement ([sharded pub/sub test](../../tests/sharded_pubsub.rs#L84-L194)).

The separate handoff mechanism lends a complete client lease to a temporary
coordinator after socket progress. It preserves the socket, buffers, session,
and pub/sub receiver, and returns the lease exactly once; it never moves
owner-local `Data`. If stopping, a loan is dropped rather than returned to a
worker ([lease lifecycle](../../src/server/handoff.rs#L93-L143), [handoff tests](../../src/server/handoff_ownership_tests.rs#L1-L190)).

```mermaid
sequenceDiagram
    participant Worker as Socket worker
    participant Lease as Client lease
    participant Coordinator as Coordinator
    participant Owner as Storage owner
    Worker->>Lease: lend complete client after progress
    Lease->>Coordinator: transfer buffers and session
    Coordinator->>Owner: submit owned request
    Owner-->>Coordinator: return owned reply
    Coordinator-->>Lease: return complete client
    Lease-->>Worker: resume socket ownership
```
This sequence shows client lending; mutable `Data` remains on its storage owner.

## Seeded placement and immutable partitions

`ShardRouter` hashes binary key bytes with XXH3, adds a process-random seed,
passes the result through a SplitMix64 finalizer, and masks it. Its shard count
is a power of two from 1 through 64, and placement is stable for that process
layout but seed-sensitive across layouts ([router](../../src/engine/shard.rs#L40-L90)).

`PartitionLayout` uses one partition for one owner and 64 virtual partitions
otherwise. Partition `p` maps to owner `p % owner_count`, so every owner count
through 64 is supported and the fixed partition set is balanced ([layout](../../src/engine/partition.rs#L42-L108)). Empty and binary keys still have exactly one owner. A fresh process seed can therefore place the same key differently after restart; replayed entries are routed into the new layout before serving.

These virtual partitions are an **in-process execution-placement layer**, not
Redis Cluster routing: they do not advertise hash slots, redirect clients, or
coordinate nodes. There is one shared layout for the router and all owners, and
there is no live migration or rebalancing. Changing the owner count or process
seed is consequently a restart/replay boundary, not a cluster reshard.

```mermaid
flowchart LR
    Key["binary key"] --> Hash["seeded XXH3 and SplitMix64"]
    Hash --> Partition["immutable virtual partition"]
    Partition --> Placement["partition modulo owner count"]
    Placement --> Data["owner-local Data"]
```
This flow shows the process-local placement decision from key bytes to mutable state.

## Owner turns and command paths

In single-owner mode, the connection executes a command turn against its local
executor. In multi-owner mode, the router classifies the command:

1. A single-owner keyed command becomes an owned request/reply hop. Arguments
   are copied into owned storage; `Data` does not travel.
2. The readiness server groups ordinary commands by owner into deferred batches.
   The owner runs each command in its turn and returns owned replies.
3. A multi-owner operation reserves all participating owners, reads the required
   entries into bounded scratch state, executes there, scatters touched keys,
   and releases the fence.
4. Keyless and whole-keyspace commands use coordinator handling rather than
   pretending to belong to one owner. `DBSIZE`, `KEYS`, `RANDOMKEY`, `SCAN`,
   `FLUSHALL`, `FLUSHDB`, `INFO`, and `MEMORY` are global classifications
   ([classification](../../src/engine/router.rs#L221-L251), [owner routing](../../src/engine/router.rs#L501-L590)).

```mermaid
sequenceDiagram
    participant Client as Connection
    participant Router as Router
    participant Local as Local owner
    participant Owners as Participating owners
    participant Scratch as Bounded scratch executor
    Client->>Router: parsed command
    alt one owner
        Router->>Local: owned request
        Local-->>Router: owned reply
    else deferred keyed command
        Router->>Local: same-owner batch
        Local-->>Router: ordered batch replies
    else multi-owner command
        Router->>Owners: reserve in owner-id order
        Owners-->>Router: scoped reads
        Router->>Scratch: validate and execute cloned entries
        Scratch->>Owners: scatter touched keys
        Owners-->>Router: release acknowledgements
    end
    Router-->>Client: reply at original position
```
This flow describes the three execution paths without implying rollback beyond the command's normal semantics.

## Mailbox admission and owner turns

Each owner has separate bounded DATA and CONTROL lanes. A lane admission
reserves retained input bytes and one message slot under one lock, before the
retained envelope is constructed; input credit is released when the envelope
is consumed or discarded. Reply bytes and deferred-reply bytes use separate
budgets, and reply credit remains charged while the owned result is retained in a reply slot or guard ([budget invariants](../../src/engine/mailbox.rs#L1-L20), [admission and credit](../../src/engine/mailbox.rs#L90-L210), [retained reply accounting](../../src/engine/mailbox.rs#L430-L501), [lanes](../../src/engine/mailbox.rs#L250-L330)).

Readiness submission is non-blocking. A full lane returns `None`, and the caller
keeps the original command vector for retry; oversize and closed lanes are
errors. Async owner callers can await credit, while synchronous socket and
bridge callers use blocking admission outside an owner runtime. CONTROL has
priority, but after eight consecutive CONTROL deliveries a ready DATA delivery
gets a turn. A reservation disables DATA reception but leaves CONTROL available
for reserve, decision, scoped read/apply, release, abort, and stop
([scheduling](../../src/engine/mailbox.rs#L360-L449), [owner state](../../src/engine/owner_actor.rs#L1-L12)). DATA and CONTROL are independent: saturating or closing DATA does not consume CONTROL capacity. These are retained-memory and admission bounds, not throughput, latency, or CPU guarantees.

These are retained-memory bounds, not throughput or latency promises. Router
sizing derives request capacity from four frame sizes, ordinary reply capacity
from sixteen frame sizes, and deferred-reply capacity from one frame per
clamped client count, with configured MiB clamps. Deferred batches are bounded
by reply budget and a 64-command limit; multi-owner scratch state has an
independent 32 MiB cap ([sizing](../../src/engine/router.rs#L39-L84), [batch admission](../../src/engine/router.rs#L501-L566), [scratch limit](../../src/engine/router.rs#L881-L932)).

```mermaid
sequenceDiagram
    participant Caller as Socket or bridge caller
    participant Budget as Byte and slot budgets
    participant Inbox as Owner mailbox
    participant Actor as Owner actor
    Caller->>Budget: reserve bytes and message credit
    Budget-->>Caller: admission or full
    Caller->>Inbox: enqueue owned command
    Inbox->>Actor: dispatch one owner turn
    Actor-->>Caller: owned reply
    Caller->>Budget: release retained credit
```
This sequence shows all-or-nothing admission and credit release.

## Deferred runs and original pipeline order

A connection has at most one active `BatchRun`. It stores each deferred reply in
the command's original pipeline slot, even when batches are grouped by owner.
The reactor polls pending batches without blocking, emits only the next
contiguous ready slot, and keeps a full batch intact for a later admission
attempt. Thus a later owner completion or a synchronous barrier cannot overtake
an earlier deferred reply ([run slots](../../src/server/multi.rs#L44-L141), [submit and retry](../../src/server/multi.rs#L477-L539), [emit and failure](../../src/server/multi.rs#L540-L590)).

```mermaid
stateDiagram-v2
    [*] --> Queued
    Queued --> Submitted: all budgets admitted
    Queued --> Queued: full lane keeps whole batch
    Submitted --> Ready: owner replies arrive
    Ready --> Emitted: next contiguous slot
    Emitted --> [*]: run complete
    Submitted --> Failed: router or owner error
    Failed --> Emitted: internal error and close
```
This state machine shows deferred-run ordering and its fail-stop path.

## Reservation stages and atomicity boundary

For a multi-key operation, the router discovers keys, sorts and deduplicates the
participating owners, and reserves them in increasing owner order. Each owner
moves through `Granted`, `Decided`, and `Applied`; DATA is fenced throughout,
while CONTROL remains available ([reservation order](../../src/engine/router.rs#L651-L730), [owner transitions](../../src/engine/owner_actor.rs#L174-L327)).

The coordinator gathers only the required entries into a scratch `Data`, rejects
work over the 32 MiB scratch bound before successful publication, executes the
command, and scatters only touched keys back to their owners. A rejected command
therefore publishes no partial result; same-value writes still follow the
command's normal versioning semantics ([gather and scatter](../../src/engine/router.rs#L881-L1000)). Focused tests cover binary keys, duplicate ordering, rejection before partial output, and concurrent `MSETNX` behavior ([multi-key tests](../../tests/multikey.rs#L1-L156)).

Abort is legal only before decision; release is legal only after apply. If a
reservation grant is lost it is aborted. Once a decision is recorded, a later
apply or release failure marks the owner failed and requests shutdown rather
than continuing partial service. This is a visibility and ownership fence, not
a universal transaction rollback guarantee: ordinary transaction errors, such
as an error during `EXEC`, retain their command semantics.

```mermaid
stateDiagram-v2
    [*] --> Active
    Active --> Granted: reserve owners
    Granted --> Active: abort before decision
    Granted --> Decided: record decision
    Decided --> Applied: apply scoped work
    Applied --> Active: release
    Granted --> Failed: grant failure
    Decided --> Failed: post-decision failure
    Applied --> Failed: release failure
    Failed --> Shutdown: request server stop
    Shutdown --> [*]
```
This lifecycle explains why post-decision failure is fail-stop rather than abort or failover.

## Blocking, shutdown, and operational boundaries

Blocking list and sorted-set operations borrow owner data for one turn and do
not hold that borrow while waiting; readiness retries at roughly 10 ms. Their
cross-owner form uses the same reservation fence. Process-wide payload credits
make aggregate `INFO`, `MEMORY`, `STATS`, and `DBSIZE` coordinated views rather
than independent owner snapshots ([blocking contract](../../src/engine/blocking.rs#L1-L80), [aggregate routing](../../src/engine/router.rs#L1551-L1572)). There is no per-command deadline, cancellation, or CPU quota for O(N) work.

Shutdown closes DATA admission, sends CONTROL stop, waits for acknowledgements,
and joins each owner before closing request, reply, and deferred-reply budgets.
Admitted work may finish; an owner cannot stop after a reservation decision. A
router error, failed owner, or failed control acknowledgement requests shutdown.
A deferred connection receives an internal error and closes rather than being
silently reassigned ([shutdown](../../src/engine/router.rs#L341-L409), [deferred failure](../../src/server/multi.rs#L503-L590)).

Journal ownership is separate from data placement. On Linux, startup claims
`<journal>.lock`; a second live process is rejected, a verified dead-process
lock may be reclaimed, malformed or unverifiable state fails closed, and clean
shutdown removes the current process's lock. This is a local-filesystem
advisory lock, not distributed ownership or failover ([journal tests](../../tests/journal_ownership.rs#L1-L168)).

Storage ownership is not tenant isolation. ACL key patterns constrain direct key
access, but keyspace-wide commands require an all-key grant; pub/sub
introspection and memory, connection, and process limits remain shared
([tenant boundary](../../tests/tenant_boundary.rs#L105-L168)).

## Focused verification

- [Storage-ownership tests](../../src/server/storage_ownership_tests.rs#L1-L240) cover deferred ordering, owner layouts, seeding, and multi-key behavior; [owner capacity](../../tests/owner_capacity.rs#L1-L108) documents the default single-owner envelope and explicit client-capacity refusal.
- [Owner work contract](../../tests/owner_work_contract.rs#L1-L86) keeps O(N) work outside the latency contract; [owner actor](../../src/engine/owner_actor.rs#L180-L327), [router](../../src/engine/router.rs#L651-L1000), and [mailbox](../../src/engine/mailbox.rs#L90-L501) define reservation, confinement, and retained-byte admission invariants.
- [Multi-key tests](../../tests/multikey.rs#L1-L156), [sharded pub/sub](../../tests/sharded_pubsub.rs#L84-L194), and [tenant boundary](../../tests/tenant_boundary.rs#L105-L168) exercise atomic cross-owner work and the shared control-plane boundaries.
- [Handoff ownership tests](../../src/server/handoff_ownership_tests.rs#L1-L190) verify client-state preservation and shutdown behavior; [journal ownership](../../tests/journal_ownership.rs#L1-L168) checks exclusive ownership and stale-lock handling.

See [request lifecycle](request-lifecycle.md) for connection sequencing,
[transactions, blocking and pub/sub](../features/transactions-blocking-and-pubsub.md)
for command semantics, and [persistence and recovery](../storage/persistence-and-recovery.md)
for journal and replay boundaries.
