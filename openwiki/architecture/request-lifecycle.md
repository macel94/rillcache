---
type: architecture
title: Request lifecycle
description: Trace a command from accepted socket bytes through bounded framing, RESP or inline parsing, session gates, owner execution, deferred and blocking replies, encoding, persistence and shutdown observability.
tags: [request-path, resp, dispatch, journal, sessions, ownership]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-01T20:41:26.228Z
sources:
  - id: openwiki-source-ccfe8cc4504f25c304787a46
    resource: repo://src/engine.rs
  - id: openwiki-source-39b0609b5d3153459fb6d632
    resource: repo://src/engine/bridge.rs
  - id: openwiki-source-ad8899f1c7d3f26ff3767f9f
    resource: repo://src/engine/dispatch/mod.rs
  - id: openwiki-source-350cb0ce838ab0c30fe785a9
    resource: repo://src/engine/journal.rs
  - id: openwiki-source-0f462242e3ff3eed32ba938e
    resource: repo://src/frame_deadline.rs
  - id: openwiki-source-b138603b71267515f1605cc6
    resource: repo://src/protocol.rs
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-879290b4e204edae388f4406
    resource: repo://src/server/multi.rs
  - id: openwiki-source-826a4ccc1ae5223deb619db9
    resource: repo://src/server/pool.rs
  - id: openwiki-source-c2ebcdb8436eca5e8dd3652a
    resource: repo://src/server/reactor.rs
  - id: openwiki-source-a0714dfdfeb616719c1a0319
    resource: repo://src/server/tokio_io.rs
  - id: openwiki-source-24a66ac673c5f61cbcd03906
    resource: repo://src/session/dispatch.rs
  - id: openwiki-source-bf6cda76234f60dd7eecaa7f
    resource: repo://src/session/mod.rs
  - id: openwiki-source-cf4980b5015623603aeae602
    resource: repo://src/session/reply.rs
  - id: openwiki-source-48b67f530493343084c06f5f
    resource: repo://tests/core_dispatch.rs
  - id: openwiki-source-b02c1992776a5de81c5a8eb9
    resource: repo://tests/frame_assembly_deadline.rs
  - id: openwiki-source-0bc71f0932833b3c08525798
    resource: repo://tests/protocol_fuzz.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-01T20:41:26.228Z" }
---

# Request lifecycle

Rillcache keeps connection state in a `Session` and keeps data execution behind an
owner boundary. A frontend owns socket buffering, frame deadlines, parsing, output
backpressure and close/drain behaviour. A command consequently takes one of three
routes: connection-local session work, an owner execution turn, or a bounded deferred
owner turn. RESP arguments are borrowed only until the dispatch callback returns;
work crossing a thread boundary copies the request and returns owned reply bytes.

## End-to-end and cross-thread flow

```mermaid
sequenceDiagram
    participant Client
    participant Frontend as Mio or Tokio frontend
    participant Parser
    participant Session
    participant Cold as Bounded cold worker
    participant Owner as Shard owner
    participant Journal
    participant Wire
    Client->>Frontend: accepted bytes
    Frontend->>Frontend: bounded read and frame deadline
    Frontend->>Parser: buffered frame
    alt partial frame
        Parser-->>Frontend: need more bytes
        Frontend->>Frontend: retain suffix and deadline
    else protocol error
        Parser-->>Frontend: ProtocolError
        Frontend->>Wire: error then close
    else complete RESP or inline command
        Parser->>Session: borrowed arguments
        Session->>Session: budget, pause, auth, ACL and state gates
        alt cold or migrated cross-thread work
            Session->>Cold: copy frame and session state
            Cold->>Owner: execute with owned data
            Owner-->>Cold: owned reply and session
            Cold-->>Session: restore reply and state
        else ordinary owner turn
            Session->>Owner: bounded request
            Owner->>Journal: append mutation effects
            Journal-->>Owner: commit result
            Owner-->>Session: RESP2 reply and action
        end
        Session->>Session: RESP3 conversion and accounting
        Session-->>Wire: ordered or suppressed reply
    end
    Wire-->>Client: bounded flush or drained close
```

This diagram shows the cross-thread path used by the Tokio cold executor as well as
the logical owner boundary. It also shows why parsing, session gates and reply
conversion remain connection responsibilities even when execution is moved.

The decisive ordering and failure branches are easier to audit as a separate control
flow. A parser error closes only the offending connection after emitting its error;
an admission rejection is a command-level reply and does not enter storage; a
journal failure changes the mutation result and prevents publication; transport EOF
or a drain deadline is a connection teardown, not a command result.

```mermaid
flowchart TD
    Read["read bounded input"] --> Parse{"complete frame"}
    Parse -->|no| Deadline{"assembly deadline expired"}
    Deadline -->|no| Read
    Deadline -->|yes| Close["close without executing suffix"]
    Parse -->|protocol error| WireError["write protocol error"]
    WireError --> Close
    Parse -->|yes| Admit{"command admitted"}
    Admit -->|no| Reject["overload reply and no execution"]
    Admit -->|yes| Gate["auth ACL pause and session gates"]
    Gate --> Execute["owner or bounded deferred execution"]
    Execute --> Journal{"journal required"}
    Journal -->|append fails| JournalError["internal or append error and no publication"]
    Journal -->|success or disabled| Reply["convert and place reply in order"]
    Reject --> Reply
    JournalError --> Reply
    Reply --> Flush{"output flushes"}
    Flush -->|yes| Read
    Flush -->|no| Backpressure["stop reading and retry flush"]
    Backpressure --> Flush
```

This control flow distinguishes an incomplete suffix from a malformed complete
frame, and distinguishes deferred completion from output backpressure. It also
captures the invariant that admission happens before command observation/storage and
that journal publication follows a successful append ([`src/session/mod.rs`](../../src/session/mod.rs#L231-L286), [`src/server/pool.rs`](../../src/server/pool.rs#L331-L389), [`src/engine/journal.rs`](../../src/engine/journal.rs#L1686-L1818)).

## Admission, framing and transport

The Mio reactor accepts a bounded quantum, puts accepted streams in non-blocking mode
with `TCP_NODELAY`, rejects connections over `max_clients`, creates a `Session` and
registers readable interest. Each live connection holds an admission permit until it
is removed, so closing it releases capacity ([`src/server/reactor.rs`](../../src/server/reactor.rs#L146-L222)).
The Tokio frontend applies the same live connection limit to admission and task start;
configuration can raise or lower the limit without closing already admitted clients
([`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L45-L91), [`tests/network_modes.rs`](../../tests/network_modes.rs#L78-L119)).

`dispatch_request` accepts RESP arrays of non-null bulk strings and Redis inline
commands. RESP arguments borrow the input buffer; inline tokens own decoded escape
bytes only for the callback. Advertised lengths are checked before payload allocation.
The defaults are a 2 MiB frame, a 1 MiB bulk string and a frame-derived bounded
argument cap. Empty arrays, null arguments, malformed lengths or terminators, excess
arguments and oversized frames become `ProtocolError` rather than invoking the
callback ([`src/protocol.rs`](../../src/protocol.rs#L1-L126)). The canonical exact
one-argument RESP `PING` frame has a fast parser path; fragmented and non-canonical
frames use the general bounded parser.

A partial frame starts a monotonic assembly deadline when an incomplete suffix is
observed; later fragments do not extend it. Complete buffered commands are processed
before expiry checks. EOF with an incomplete suffix produces an unexpected-end
protocol error, while a complete frame is not rejected merely because the connection
then idles. The reactor, pooled client and Tokio loop apply these rules
([`src/frame_deadline.rs`](../../src/frame_deadline.rs#L1-L48), [`src/server/pool.rs`](../../src/server/pool.rs#L240-L341), [`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L788-L889)).
A parser error is written as `-ERR Protocol error: ...` and the connection closes;
commands already consumed from the same pipeline retain their replies, while the
invalid suffix is not executed ([`src/server.rs`](../../src/server.rs#L1608-L1650), [`tests/network_modes.rs`](../../tests/network_modes.rs#L127-L175)).

Both frontends bound work per pass and stop reading more input while output is
backpressured. The Mio loop revisits blocked, paused, subscribed and monitored
sessions on timer ticks; Tokio polls those states and routes cold work through one
bounded executor rather than an unbounded blocking-task queue
([`src/server/reactor.rs`](../../src/server/reactor.rs#L424-L610), [`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L165-L242)).

## Session gates and dispatch

`Session::execute_on` has a guarded bare-PING fast path only for a plain, unblocked,
unpaused, unsubscribed and non-monitoring session when the store hot-path gates are
clear. It still records and monitors the command and performs the configured
collector accounting. Otherwise the common path applies overload admission, pause
handling, command recording and monitoring, authentication and ACL authorisation,
RESP2 subscriber restrictions, then connection-local or store execution
([`src/session/mod.rs`](../../src/session/mod.rs#L212-L347), [`src/session/dispatch.rs`](../../src/session/dispatch.rs#L139-L229)).
The owner dispatcher is a separate layer: `ShardExecutor::execute_command` handles
PING, the GET/SET/ECHO string hot path and then command-family routing
([`src/engine.rs`](../../src/engine.rs#L1620-L1640), [`src/engine/dispatch/mod.rs`](../../src/engine/dispatch/mod.rs#L1-L67)).

Overload admission happens before command recording, monitoring or execution. A
rejected command increments the budget-rejection counter and returns a global or
per-user overload error; AUTH, HELLO and QUIT remain handshake exemptions, and reply
suppression still applies. `RESET` is handled before authentication and resets session
state. For admitted requests, authentication and ACL failures return `NOAUTH` or
`NOPERM`; denied command, key, keyspace or channel access dirties an active `MULTI`
transaction. RESP2 subscribers may run only the allowed subscription, PING, QUIT and
RESET family ([`src/session/mod.rs`](../../src/session/mod.rs#L250-L347), [`src/session/dispatch.rs`](../../src/session/dispatch.rs#L139-L229)).

The session owns protocol mode, reply mode, authentication identity, transactions and
watches, subscriptions, monitoring, blocking and pause state. `MULTI` queues commands
and `EXEC` replays them through the owner boundary. Connection commands and blocking
or pub/sub operations stay synchronous because they change connection-local state or
reply ordering; accepted `SHUTDOWN` returns `Action::Close`
([`src/session/dispatch.rs`](../../src/session/dispatch.rs#L230-L398)). A worker reactor
may execute only eligible local `PING`, `ECHO` and `QUIT`; it migrates before touching
transaction, subscription, monitoring, blocking, pause or data state
([`src/session/mod.rs`](../../src/session/mod.rs#L151-L183), [`src/server/pool.rs`](../../src/server/pool.rs#L354-L470)).

## Owner execution and deferred replies

Ordinary store execution produces a RESP2 reply. The compatibility bridge and owner
router copy borrowed arguments within bounded admission, use a capacity-one request
hop, and return owned replies; a borrowed socket buffer and `Data` do not cross the
boundary ([`src/engine/bridge.rs`](../../src/engine/bridge.rs#L351-L430)). Multi-owner
commands reserve participating owners in order and use bounded scratch execution,
transplanting only written keys ([`src/engine/router.rs`](../../src/engine/router.rs#L1-L28)).

A command may be deferred only when it cannot change connection-local state or disturb
observation and reply order: no transaction, subscription, monitoring, blocking or
pause state, and no latency or commandstats collection. Connection commands are
excluded. A full deferred lane retains the original command for retry, and replies
are inserted at their original pipeline positions so a synchronous tail cannot pass
an earlier deferred command ([`src/session/dispatch.rs`](../../src/session/dispatch.rs#L63-L131), [`src/server/multi.rs`](../../src/server/multi.rs#L321-L548)).

Tokio cold work is explicitly bounded by a semaphore and an mpsc job channel. The
permit is acquired before copying the frame or moving session/output state; the job
runs with owned values and returns them through a oneshot. If the cold worker exits
or a job panics, the server enters stop handling rather than continuing with partially
owned state ([`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L151-L255)).
Deferred completion records slowlog and error information when the owner reply arrives,
so queue and hop time are included; immediate completion uses the common session
epilogue ([`src/session/dispatch.rs`](../../src/session/dispatch.rs#L116-L134), [`src/session/mod.rs`](../../src/session/mod.rs#L300-L347)).

## Blocking, notifications and persistence

Blocking commands (`BLPOP`, `BRPOP`, the blocking list and sorted-set variants, and
blocking stream reads) register session blocking state and return no ordinary reply
until polling finds a value or the timeout expires. A blocked frontend stops normal
command parsing, polls the owner or cold executor, and flushes any resulting reply;
pub/sub notification queues are polled independently. This is why a blocked client
can be woken by another connection's mutation ([`src/session/dispatch.rs`](../../src/session/dispatch.rs#L315-L366), [`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L705-L733), [`tests/network_modes.rs`](../../tests/network_modes.rs#L177-L216)).

For a mutation with journalling enabled, the owner records the pre-turn journal and
flush sequence, captures changed keys (or a full sorted key image after a flush), and
encodes bounded deterministic RESP records. It appends those records before marking
eligible collection versions as journalled and before publishing the captured keyspace
or lifecycle events. A data-borrow or poisoned/missing journal lock replaces the
reply with `-ERR internal journal error`; an append failure replaces it with an
append-only write error and suppresses publication. With notifications but no journal,
there is no append or journal-version mark: notification capture and publication still
run. A successful command reply therefore means the journal append succeeded when
journalling is enabled, but it means durable storage only when the configured fsync
policy has established that guarantee (`always` per append; `everysec` or `no` do not).
Idle eviction is a separate maintenance path: it attempts to append its `DEL` records
but does not replace a client reply when that append fails
([`src/engine/journal.rs`](../../src/engine/journal.rs#L1686-L1870), [`src/engine/journal.rs`](../../src/engine/journal.rs#L203-L285)).

## Reply conversion, suppression and shutdown

The store emits RESP2. For RESP3, the session converts only the current command's
reply, preserving nested bulk payload boundaries; command-aware hash-pair and `EXEC`
replies receive their RESP3 forms ([`src/session/dispatch.rs`](../../src/session/dispatch.rs#L400-L457), [`src/session/reply.rs`](../../src/session/reply.rs#L1-L120)). `CLIENT REPLY OFF` suppresses replies while it remains off; `SKIP` suppresses the selected reply and then returns to `On`. Suppression truncates only the current command's output and does not undo command state or accounting. Deferred replies apply the same session conversion when inserted in pipeline order.

`Action::Close` marks a connection closing, but already queued output is flushed before
normal teardown. Mio shutdown stops accepting, marks clients for read shutdown and
drains them until `CLIENT_DRAIN_TIMEOUT`, then force-closes remaining streams; Tokio
stops reads, applies a bounded reply timeout and joins blocked or subscribed clients.
A connection close unregisters it and releases its admission permit
([`src/server/reactor.rs`](../../src/server/reactor.rs#L424-L510), [`src/server/tokio_io.rs`](../../src/server/tokio_io.rs#L95-L140), [`tests/network_modes.rs`](../../tests/network_modes.rs#L177-L216)).

## Focused tests

- `tests/core_dispatch.rs` checks the session-to-store boundary: authentication and
  ACL precede storage, RESP3 null/binary framing survives conversion, `MULTI`/`EXEC`
  preserves queue order, and RESP2/RESP3 subscriber paths remain distinct
  ([`tests/core_dispatch.rs`](../../tests/core_dispatch.rs#L1-L122)).
- `tests/network_modes.rs` runs fragmented, pipelined, malformed, blocked and pub/sub
  traffic through Mio, Tokio and worker modes, including shutdown completion and live
  client-limit changes ([`tests/network_modes.rs`](../../tests/network_modes.rs#L1-L216)).
- `tests/server.rs` covers default Mio versus explicit Tokio selection, binary-safe
  RESP commands, transactions, large pipelines and shared state
  ([`tests/server.rs`](../../tests/server.rs#L1-L221)).
- `tests/frame_assembly_deadline.rs` covers trickled frames, silent partial-frame
  expiry, admission release, pause handling and complete requests that outlive the
  assembly timeout ([`tests/frame_assembly_deadline.rs`](../../tests/frame_assembly_deadline.rs#L1-L203)).
- `tests/protocol_fuzz.rs` exercises malformed and arbitrary bytes against the bounded
  parser; it is a parser-safety check, not a claim of general Redis compatibility
  ([`tests/protocol_fuzz.rs`](../../tests/protocol_fuzz.rs#L1-L220)).

See [ownership and sharding](ownership-and-sharding.md), [client sessions and discovery](../protocol/client-sessions-and-discovery.md), [transactions, blocking and pub/sub](../features/transactions-blocking-and-pubsub.md) and [persistence and recovery](../storage/persistence-and-recovery.md) for adjacent detail.
