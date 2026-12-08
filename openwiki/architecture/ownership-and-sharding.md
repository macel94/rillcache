---
type: architecture
title: Ownership and sharding
description: Defines Rillcache’s process-local storage ownership, seeded key placement, bounded owner mailboxes, deferred execution, cross-owner reservations, handoff boundaries, and fail-stop shutdown behavior.
tags: [ownership, sharding, mailboxes, concurrency, blocking]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T21:01:29.744Z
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
  - id: openwiki-source-d402d56395e0acf598d11162
    resource: repo://tests/handoff_evidence.rs
  - id: openwiki-source-f5087e9b0873aef8436f7104
    resource: repo://tests/journal_ownership.rs
  - id: openwiki-source-9e6cff8624459bc2edae8891
    resource: repo://tests/multikey.rs
  - id: openwiki-source-231e0f89c89fa04fc6819752
    resource: repo://tests/sharded_pubsub.rs
  - id: openwiki-source-269fe455062a5519417e42bf
    resource: repo://tests/tenant_boundary.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T21:01:29.744Z" }
---

# Ownership and sharding

Rillcache separates two ownership boundaries. A socket worker owns parsing,
connection/session state, socket progress, and reply order. A storage owner
exclusively owns mutable `Data`, its indexes, expiry and eviction state, and
owner-local accounting. `Data` stays on the owner thread: the external
thread-safe `Store` bridge transports owned requests and replies, never a `Data`
reference or borrow ([executor confinement](../../src/engine.rs#L431-L468),
[bridge boundary](../../src/engine/bridge.rs#L100-L154)).

Multi-owner execution is an opt-in **local process-sharding** mode. It is not
cluster routing, replication, failover, or Redis Cluster hash-slot behavior.
There is no live migration or rebalancing; changing the layout is a restart and
replay boundary. If an owner fails, the service poisons the affected operation
and requests shutdown rather than silently reassigning its data.

## Selecting owners and starting the layout

The default configuration has one storage owner. `storage_owners` accepts
`1..=64`; only a value greater than one selects the Unix multi-owner frontend.
`worker_threads`, socket-worker count, and I/O mode affect connection execution,
not the number of storage owners ([configuration](../../src/server.rs#L191-L225),
[validation](../../src/server.rs#L575-L585), [selection and seeding](../../src/server.rs#L1222-L1254)).

Startup creates one owner thread per configured owner. Each owner builds a
current-thread Tokio runtime and `LocalSet`, receives the same shared services,
and keeps its own executor. Replayed entries are routed and seeded before the
multi-owner frontend accepts clients. Shutdown closes DATA admission, sends
CONTROL stop messages, waits for acknowledgements, joins every owner, and
reports an owner failure instead of continuing with partial service
([owner startup](../../src/engine/router.rs#L256-L326), [shutdown](../../src/engine/router.rs#L337-L409)).

The journal has a separate process-exclusive ownership rule. Its local
`<journal>.lock` rejects a live second writer, may reclaim a verified dead-owner
lock, and fails closed for malformed or unverifiable state. This is local
filesystem coordination, not distributed ownership or failover
([journal lock](../../src/engine/journal.rs#L573-L704), [ownership tests](../../tests/journal_ownership.rs#L1-L168)).

## Seeded placement and virtual partitions

`ShardRouter` hashes binary key bytes with XXH3, adds a process-random seed,
passes the result through a SplitMix64 finalizer, and masks it. A router accepts
power-of-two shard counts up to 64 and is stable for the lifetime of its
layout, but a different seed can place a key differently in a later process
([router](../../src/engine/shard.rs#L40-L90)).

`PartitionLayout` uses one partition for one owner and 64 virtual partitions
otherwise. Partition `p` maps to owner `p % owner_count`, so owner counts from 2
through 64 are supported and balanced. Empty and binary keys still resolve to
one owner; the same layout is shared by routing and the owner workers
([partition layout](../../src/engine/partition.rs#L42-L108)).

```mermaid
flowchart LR
    Key["binary key"] --> Hash["seeded XXH3 and SplitMix64"]
    Hash --> Partition["immutable virtual partition"]
    Partition --> Owner["partition modulo local owner count"]
    Owner --> Data["owner-local Data"]
```
This flow shows local execution placement; it does not advertise slots or route
requests between processes.

## Owner turns and command classification

A single-owner keyed command is copied into an owned request and executed as one
owner turn. The owner returns an owned reply; `Data` never crosses the mailbox.
The router distinguishes three classes:

- **Shared/keyless work** uses coordinator handling and does not pretend to
  belong to a key owner.
- **Bounded keyed work** is sent to the one owner (or grouped into a per-owner
  deferred batch).
- **Global work** reserves every owner. `DBSIZE`, `KEYS`, `RANDOMKEY`, `SCAN`,
  `FLUSHALL`, `FLUSHDB`, `INFO`, and `MEMORY` are global classifications
  ([classification](../../src/engine/router.rs#L221-L251), [routing](../../src/engine/router.rs#L445-L468)).

Connection-local state remains with the session. Transactions, `WATCH`,
`MULTI`/`EXEC`, authentication and ACL, `SELECT`, blocking and pause state,
monitoring, pub/sub, and reply conversion are not split between owners. The
session only permits deferral when it is safe to hand ordinary keyed work to an
owner; connection commands and stateful modes stay synchronous
([deferral predicate](../../src/session/dispatch.rs#L19-L105)). Sharded pub/sub
is session/control-plane behavior, not ordinary key placement
([sharded pub/sub](../../tests/sharded_pubsub.rs#L84-L194)).

```mermaid
sequenceDiagram
    participant Client as Connection
    participant Router as Local router
    participant Owner as Storage owner
    participant Owners as Participating owners
    participant Scratch as Bounded scratch executor
    Client->>Router: parsed command
    alt one owner
        Router->>Owner: owned request
        Owner-->>Router: owned reply
    else deferred keyed work
        Router->>Owner: bounded owner batch
        Owner-->>Router: ordered replies
    else cross-owner work
        Router->>Owners: reserve in owner order
        Owners-->>Router: scoped reads
        Router->>Scratch: validate and execute cloned entries
        Scratch->>Owners: scatter touched keys
        Owners-->>Router: release acknowledgements
    end
    Router-->>Client: reply in pipeline order
```
This sequence describes the process-local paths and their ownership boundary.

## Bounded mailboxes and owner scheduling

Each owner has independent bounded DATA and CONTROL lanes. Admission reserves
retained input bytes and one message slot atomically, before the retained
command envelope is constructed. Credit is released when the envelope is
consumed or discarded. Reply and deferred-reply budgets are separate, and reply
credit remains charged while an owned result is retained in a reply channel,
reply slot, or guard ([budget implementation](../../src/engine/mailbox.rs#L1-L20),
[admission](../../src/engine/mailbox.rs#L90-L210), [reply retention](../../src/engine/mailbox.rs#L430-L501)).

Readiness submission is non-blocking: a full lane returns `None` and the caller
keeps the original command vector for retry; oversize or closed lanes are
errors. Synchronous socket and bridge callers can use blocking admission outside
an owner runtime, while owner-runtime callers await credit. CONTROL has
priority, but after eight consecutive CONTROL deliveries a ready DATA message
gets a turn. A reservation disables DATA reception while leaving CONTROL
available for reserve, decision, scoped read/apply, release, abort, and stop
([scheduling](../../src/engine/mailbox.rs#L360-L464), [owner state](../../src/engine/owner_actor.rs#L1-L12)).

These are retained-memory and admission bounds, not throughput, latency, or CPU
promises. Router sizing derives request capacity from four frame sizes, ordinary
reply capacity from sixteen frame sizes, and deferred-reply capacity from one
frame per clamped client count, with MiB clamps. Deferred batches are capped at
64 commands and scratch state has an independent 32 MiB limit
([sizing](../../src/engine/router.rs#L39-L84), [batch admission](../../src/engine/router.rs#L501-L566), [scratch bound](../../src/engine/router.rs#L881-L932)).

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
This flow shows all-or-nothing admission and bounded retained work.

## Deferred batches and connection order

A connection has at most one active `BatchRun`. Commands are grouped by owner,
but every deferred reply is stored in its original pipeline slot. The reactor
polls pending batches without blocking and emits only the next contiguous ready
slot, so a later owner completion cannot overtake an earlier reply. If request,
owner-lane, or deferred-reply admission is full, the complete command vector
stays attached to the batch and is retried rather than partially enqueued
([batch state](../../src/server/multi.rs#L63-L141), [submit and retry](../../src/server/multi.rs#L477-L539)).

```mermaid
stateDiagram-v2
    [*] --> Queued
    Queued --> Submitted: all budgets admitted
    Queued --> Queued: full lane retains whole batch
    Submitted --> Ready: owner replies arrive
    Ready --> Emitted: next contiguous slot
    Emitted --> [*]: run complete
    Submitted --> Failed: owner or router error
    Failed --> Emitted: internal error and close
```
This state machine shows ordering and the fail-stop completion path.

## Cross-owner reservations and scratch execution

For a multi-key operation, the router discovers keys, sorts and deduplicates the
participating owners, and reserves them in increasing owner order. Each owner
moves through `Granted`, `Decided`, and `Applied`; DATA is fenced throughout,
while CONTROL remains available ([reservation order](../../src/engine/router.rs#L651-L730), [owner transitions](../../src/engine/owner_actor.rs#L174-L327)).

The coordinator gathers only required entries into bounded scratch `Data`,
rejects work over 32 MiB before successful publication, executes the command,
and scatters only touched keys back to their owners. A rejected operation does
not publish a partial result; same-value writes retain normal versioning
semantics. This fence is a visibility and ownership boundary, not a universal
rollback guarantee for ordinary transaction errors ([gather/scatter](../../src/engine/router.rs#L881-L1000), [multi-key tests](../../tests/multikey.rs#L1-L156)).

Abort is legal only before decision; release is legal only after apply. If a
grant is lost it is aborted. Once a decision is recorded, an apply or release
failure marks the owner failed and requests shutdown rather than continuing
partial service.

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
This lifecycle explains why post-decision failure is fail-stop rather than
abort or failover.

## Blocking, handoff, and shutdown boundaries

Blocking operations borrow owner data for one synchronous turn and do not hold
the borrow while waiting; readiness retries at roughly 10 ms. Their
cross-owner form uses the same reservation fence. Process-wide payload credits
make aggregate `INFO`, `MEMORY`, `STATS`, and `DBSIZE` coordinated views rather
than independent owner snapshots ([blocking contract](../../src/engine/blocking.rs#L1-L80), [aggregate routing](../../src/engine/router.rs#L1551-L1572)). O(N) work has no per-command deadline, cancellation, or CPU quota.

Client handoff is a different mechanism: it lends a complete client lease to a
temporary coordinator after socket progress, preserving the socket, buffers,
session, and pub/sub receiver. The lease returns exactly once, or is dropped on
shutdown. It never moves owner-local `Data` ([lease lifecycle](../../src/server/handoff.rs#L93-L143), [handoff evidence](../../tests/handoff_evidence.rs#L1-L80)).

Shutdown first closes DATA admission, then sends CONTROL stop, waits for
acknowledgements, and joins owners. Admitted work may finish; an owner cannot
stop after a reservation decision. A deferred connection receives an internal
error and closes on router/owner failure rather than being silently reassigned.

Storage ownership is not tenant isolation. ACL key patterns constrain direct
key access, but keyspace-wide authorization, pub/sub visibility, and memory,
connection, and process limits remain shared ([tenant boundary](../../tests/tenant_boundary.rs#L105-L168)).

## Focused verification

- [Owner capacity](../../tests/owner_capacity.rs#L53-L108) verifies the default single-owner envelope and explicit client-capacity refusal.
- [Owner work contract](../../tests/owner_work_contract.rs#L1-L86) records that O(N) work is outside the latency contract; [migration](../../tests/migration.rs#L105-L190) verifies replay/import boundaries rather than live data migration.
- [Sharded pub/sub](../../tests/sharded_pubsub.rs#L84-L194), [multi-key behavior](../../tests/multikey.rs#L1-L156), and [tenant boundaries](../../tests/tenant_boundary.rs#L105-L168) exercise the shared session/control-plane and cross-owner semantics.
- [Journal ownership](../../tests/journal_ownership.rs#L1-L168) checks exclusive local-writer and stale-lock handling; [handoff evidence](../../tests/handoff_evidence.rs#L1-L80) covers the evidence-generation boundary for client handoff.

See [request lifecycle](request-lifecycle.md) for connection sequencing and
[transactions, blocking and pub/sub](../features/transactions-blocking-and-pubsub.md)
for command semantics.
