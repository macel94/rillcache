---
type: protocol concept
title: Client sessions and discovery
description: RESP2 and bounded RESP3 negotiation, binary-safe request framing and reply conversion, connection-local client state, authentication, discovery metadata, error dialects, and database restrictions in Rillcache.
tags: [protocol, resp, sessions, client, discovery, compatibility]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T21:01:29.744Z
sources:
  - id: openwiki-source-b043a13fb5b305282e0ccf86
    resource: repo://docs/client-sessions.md
  - id: openwiki-source-491734283c0612f21b1858f0
    resource: repo://docs/compatibility.md
  - id: openwiki-source-f3199f27307a4e7c22584f59
    resource: repo://docs/discovery.md
  - id: openwiki-source-39b0609b5d3153459fb6d632
    resource: repo://src/engine/bridge.rs
  - id: openwiki-source-12ab7a91ef7f9dab50faaff1
    resource: repo://src/engine/collection_commands.rs
  - id: openwiki-source-a2e0fa8cf10aa5bb38d8c447
    resource: repo://src/engine/collection_config.rs
  - id: openwiki-source-48c84a451bc541a1bb256a33
    resource: repo://src/engine/discovery/mod.rs
  - id: openwiki-source-a31a862f052d8cfcb4be2916
    resource: repo://src/engine/error_dialect.rs
  - id: openwiki-source-261649597bd07c1ba14caff6
    resource: repo://src/engine/multikey.rs
  - id: openwiki-source-b55a21a31ede1b56cd31a6a6
    resource: repo://src/main.rs
  - id: openwiki-source-b138603b71267515f1605cc6
    resource: repo://src/protocol.rs
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-826a4ccc1ae5223deb619db9
    resource: repo://src/server/pool.rs
  - id: openwiki-source-c2ebcdb8436eca5e8dd3652a
    resource: repo://src/server/reactor.rs
  - id: openwiki-source-4b50bebca60a7d5b99fbfd7d
    resource: repo://src/session/auth.rs
  - id: openwiki-source-97481e3068f82b8807e4a145
    resource: repo://src/session/client.rs
  - id: openwiki-source-24a66ac673c5f61cbcd03906
    resource: repo://src/session/dispatch.rs
  - id: openwiki-source-bf6cda76234f60dd7eecaa7f
    resource: repo://src/session/mod.rs
  - id: openwiki-source-85abdb7e634c38848967718d
    resource: repo://src/session/pause.rs
  - id: openwiki-source-cf4980b5015623603aeae602
    resource: repo://src/session/reply.rs
  - id: openwiki-source-8297867b23c0b9c87e0af3b6
    resource: repo://src/session/tests.rs
  - id: openwiki-source-c70ddd1cc4a17418b8fc2bf1
    resource: repo://tests/discovery.rs
  - id: openwiki-source-e49a657af539053c276a344e
    resource: repo://tests/error_dialect.rs
  - id: openwiki-source-b02c1992776a5de81c5a8eb9
    resource: repo://tests/frame_assembly_deadline.rs
  - id: openwiki-source-0bc71f0932833b3c08525798
    resource: repo://tests/protocol_fuzz.rs
  - id: openwiki-source-4eb47f72d938bbcb9929760d
    resource: repo://tests/protocol_resp3_hash.rs
  - id: openwiki-source-26f7552c4be3cb3adc2d2112
    resource: repo://tests/redis_cli_interop.rs
  - id: openwiki-source-e7df2c90b7ec740840811e6f
    resource: repo://tests/resp3_client_subset.rs
  - id: openwiki-source-fdf89b772c3fe634921300db
    resource: repo://tests/sessions.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T21:01:29.744Z" }
---

# Client sessions and discovery

Rillcache accepts binary-safe RESP arrays and Redis-style inline commands on a
byte stream. A connection begins in RESP2; `HELLO 2` or `HELLO 3` changes the
connection's protocol profile. This is a bounded interoperability surface, not a
claim to be a drop-in Redis replacement. The parser and dispatch contract is
implemented in [`src/protocol.rs`](../../src/protocol.rs#L2-L119).

## Framing and exact limits

The parser accepts non-empty arrays of non-null bulk strings. It borrows RESP
arguments from the input buffer, while inline command tokens are owned only for
the callback. Inline lines accept LF or CRLF and Redis-style whitespace, quotes,
escapes, and `\\xHH`; RESP payload lengths require CRLF. An incomplete frame
returns `Ok(None)` and does not execute. A complete frame consumes exactly one
request, leaving pipelined bytes for the next parse. Malformed arrays, lengths,
terminators, inline syntax, excessive arguments, bulks, or frames return a
protocol error; an empty parsed command reaches dispatch and returns
`-ERR empty command` without invoking a data operation. Inline commands have no
separate line-size setting: their LF/CRLF-terminated line is bounded by the
same 2 MiB frame limit, each decoded token by the 1 MiB bulk limit, and the
command by the same argument cap. The canonical `*1\r\n$4\r\nPING\r\n` frame has a
fast path; it has the same limits and dispatch semantics as the general parser
([`protocol.rs`](../../src/protocol.rs#L74-L135), [`protocol.rs`](../../src/protocol.rs#L126-L221)).

Default request limits are exact:

| Limit | Default | Meaning |
| --- | ---: | --- |
| Complete request frame | 2 MiB | Maximum accepted RESP or inline frame |
| One bulk argument | 1 MiB | Maximum argument payload |
| Arguments | 349,525 | `floor(max_frame_bytes / 6)`, clamped to at least 1,024 and at most 1 Mi |

The six-byte minimum is `$0\r\n\r\n`; checked arithmetic prevents length
overflow. These are request limits, not a universal reply limit. `MGET` and
`HGETEX` independently cap their buffered replies at 2 MiB
([`protocol.rs`](../../src/protocol.rs#L7-L35), [`multikey.rs`](../../src/engine/multikey.rs#L7-L12), [`collection_commands.rs`](../../src/engine/collection_commands.rs#L17-L25)).

The network loop applies `frame_assembly_timeout` only while a frame is
incomplete; it is disabled when unset and a configured zero disables it. A
complete buffered command can wait behind `CLIENT PAUSE` without becoming a
trickle-frame timeout. Socket idle policy, write-stall policy, and TLS handshake
timeout are separate controls ([`server.rs`](../../src/server.rs#L1690-L1795)).

```mermaid
flowchart TD
    Bytes[Client bytes] --> Frame{"Complete valid frame"}
    Frame -- no --> Wait[Wait for more bytes]
    Frame -- invalid --> Error[Return protocol error]
    Frame -- yes --> Dispatch[Dispatch exactly one command]
    Dispatch --> Pipeline[Leave pipelined bytes for next parse]
```

This flow shows the parser invariant: partial input is inert and a complete
request is dispatched once.

## Negotiation, authentication, and RESP3

`HELLO` without a version reports the current mode; versions `2` and `3` are
supported, and every other version returns `NOPROTO unsupported protocol
version`. The reply contains exactly five pairs: `server=rillcache`, the Cargo
package `version`, integer `proto`, connection `id`, and `mode=standalone`.
RESP2 encodes ten array elements; RESP3 encodes a five-pair map. The server does
not claim Redis version, modules, or replication capability
([`client.rs`](../../src/session/client.rs#L12-L143)).

```mermaid
sequenceDiagram
    participant C as Client
    participant P as Parser
    participant S as Session
    participant A as Auth store
    C->>P: Fragmented HELLO bytes
    P-->>S: One complete command
    S->>A: Validate optional AUTH
    A-->>S: Auth result
    S-->>C: HELLO reply in requested mode
    C->>P: CLIENT REPLY OFF
    P-->>S: Complete command
    S-->>C: No command reply
    C->>P: GET key
    P-->>S: Complete command
    S-->>C: Suppressed reply
    C->>P: CLIENT REPLY ON
    P-->>S: Complete command
    S-->>C: OK in current protocol
```

This sequence shows that parsing remains one-command-at-a-time while HELLO
changes the session's protocol profile and `CLIENT REPLY` changes whether
command replies are emitted; it does not suppress subscription or monitor
delivery.

`HELLO` validates all `AUTH` and `SETNAME` options before changing protocol,
metadata, or credentials. `AUTH` accepts password-only authentication for the
default user or username plus password. Wrong credentials return `WRONGPASS`;
missing password configuration, per-user connection limits, internal failures,
source throttling, and the configured repeated-failure close request have
separate paths ([`auth.rs`](../../src/session/auth.rs#L11-L76),
[`client.rs`](../../src/session/client.rs#L36-L111)). After negotiation, authentication and ACL authorisation are enforced before
protected command execution (except connection-management commands such as
`RESET`); unauthenticated requests receive `NOAUTH` and restricted authenticated
requests can receive `NOPERM`. A failed `HELLO` is atomic: option syntax and
`AUTH` are validated before protocol, name, or credentials change. See [security
and audit](../operations/security-and-audit.md) for the credential and audit
boundary.

The RESP3 profile supports only the reply types the command set emits: simple
strings, errors, integers, bulk strings, arrays, nulls, and Pub/Sub push frames.
Normal data replies retain RESP2-compatible shapes. RESP2 null bulk and null
array frames become RESP3 `_`; conversion parses frame boundaries recursively,
so binary payload bytes are never mistaken for protocol markers. `HGETALL`
remains an array rather than a map. `HRANDFIELD ... WITHVALUES` is the one
command-specific nested-pair conversion, including inside `EXEC`
([`reply.rs`](../../src/session/reply.rs#L1-L128)). The profile does not emit
general maps, sets, booleans, attributes, streamed strings, redirections,
tracking invalidations, or arbitrary push types. `CLIENT TRACKING` is rejected;
`GETREDIR` reports `-1`, and `TRACKINGINFO` reports tracking off
([`resp3_client_subset.rs`](../../tests/resp3_client_subset.rs#L94-L143)).

## Connection-local session lifecycle

`Session` owns protocol and monotonically assigned ID, reply mode, client name and
library metadata, authentication and failure state, transaction/watch state,
blocking and pause state, Pub/Sub and monitor subscriptions, and deferred-command
ownership. It has no socket handle and is moved with the client lease; it is not
reconstructed from or shared with another client
([`mod.rs`](../../src/session/mod.rs#L29-L105)). Stateful connection commands stay
local. Eligible ordinary data commands may be deferred to the owner executor;
the session later converts the owner's RESP2 reply for its negotiated protocol.
Deferral is disabled for transactions, subscriptions, monitoring, blocking,
paused clients, and reply-suppressed sessions; it is also bypassed when latency
or command-stat collection is enabled, so those observers retain execution
context ([`dispatch.rs`](../../src/session/dispatch.rs#L388-L440)).

```mermaid
stateDiagram-v2
    [*] --> Resp2: accept connection
    Resp2 --> Resp2: AUTH or CLIENT metadata
    Resp2 --> Resp3: HELLO 3
    Resp3 --> Resp2: HELLO 2
    Resp2 --> Transaction: MULTI
    Resp3 --> Transaction: MULTI
    Transaction --> Resp2: RESET
    Resp2 --> Subscribed: SUBSCRIBE
    Resp3 --> Subscribed: SUBSCRIBE
    Subscribed --> Resp2: RESET
    Subscribed --> Resp3: HELLO 3
    Resp2 --> Blocked: blocking command
    Resp3 --> Blocked: blocking command
    Blocked --> Resp2: wake or timeout
    Blocked --> Resp3: wake or timeout
    Resp2 --> [*]: disconnect
    Resp3 --> [*]: disconnect
```

The diagram is a connection lifecycle, not a promise that every command is
legal in every state. `RESET` is available without authentication and restores
RESP2, reply mode `ON`, and database zero; it returns `+RESET`, discards `MULTI`,
`WATCH`, blocking, monitoring, and all regular, pattern, and sharded
subscriptions. It clears ordinary authentication and failure state, but retains
client name and library metadata and restores the verified TLS identity when
present ([`dispatch.rs`](../../src/session/mod.rs#L367-L412)).

Names are limited to 256 bytes and library fields to 128 bytes. Metadata must be
printable non-space ASCII; an empty `CLIENT SETNAME` clears the name. `CLIENT
INFO` and `CLIENT LIST` expose measured ID, addresses, age/idle, flags, database,
subscription counts, RESP version, user, and library fields. `CLIENT REPLY
ON|OFF|SKIP` suppresses subsequent, or exactly one, command reply respectively;
Pub/Sub pushes and `MONITOR` feeds are not suppressed. `CLIENT PAUSE WRITE`
allows read-only work while writes and `EXEC` wait; `ALL` also waits for reads.
`CLIENT UNBLOCK` is process-local and wakes one currently blocked connection.

Only database zero exists: `SELECT 0` (including strings of zeroes) succeeds,
non-numeric indices return `-ERR invalid DB index`, and numeric non-zero indices
return `-ERR DB index is out of range` ([`client.rs`](../../src/session/client.rs#L661-L672), [`tests/sessions.rs`](../../tests/sessions.rs#L182-L209)).

## Connection administration and operational limits

The connection registry is process-local and bounded by `max_clients`. `CONFIG
GET maxclients` reports the live limit and `CONFIG SET maxclients` accepts a
positive integer at runtime in both worker modes. Lowering the value does not
close admitted sessions; excess new sockets are rejected with `ERR max number of
clients reached` and counted as rejected connections, while raising it admits
new sockets without restart. This is a connection-count limit, not a file
descriptor, memory, or cross-process capacity guarantee ([`client-sessions.md`](../../docs/client-sessions.md#L42-L60), [`server.rs`](../../src/server.rs#L1690-L1795)).

`CLIENT LIST` supports type and ID filters and reports one record per registered
connection with peer/local addresses, name, age, sampled idle time, descriptor
(or `-1` when unavailable), flags, database, channel/pattern/shard-subscription
counts, negotiated RESP version, user, and library metadata. `CLIENT KILL`
combines ID, address, local-address, type, user, and minimum-age filters;
`SKIPME` defaults to yes. Killing a socket shuts it down immediately, and
killing the caller can race its reply. These are privileged, live process-local
observations, not durable session records. `CLIENT INFO` deliberately omits
unmeasured Redis fields rather than fabricating them ([`client-sessions.md`](../../docs/client-sessions.md#L19-L41), [`client-sessions.md`](../../docs/client-sessions.md#L61-L76)).

`CLIENT PAUSE timeout [WRITE|ALL]` defers new commands until its deadline;
`ALL` is the default, while `WRITE` lets read-only commands proceed. A later
deadline wins and a later `WRITE` cannot weaken an active `ALL` pause. Management
commands can end or inspect the pause, and a paused connection processes at most
one deferred command before stopping further pipelined parsing. Commands already
running, blocked commands, expiry/eviction maintenance, and journal syncing are
outside this client-command gate ([`client-sessions.md`](../../docs/client-sessions.md#L78-L101), [`pause.rs`](../../src/session/pause.rs#L1-L180)).

`CLIENT UNBLOCK` wakes one currently blocked connection in this process and is
consumed once: the default `TIMEOUT` completes it with a protocol null, while
`ERROR` returns an explicit unblock error; unknown or non-blocked IDs return
zero. `CLIENT REPLY OFF|ON|SKIP` suppresses subsequent, restores, or skips one
command reply, including deferred and blocked completions; Pub/Sub delivery and
`MONITOR` feeds are separate. Reply suppression also disables multi-owner
deferral for that session so a suppressed reply cannot be written through the
owner path ([`client-sessions.md`](../../docs/client-sessions.md#L103-L125), [`dispatch.rs`](../../src/session/dispatch.rs#L388-L440)).

## Discovery metadata

`COMMAND` describes the commands registered and dispatched by this worktree; it
is a bounded discovery view, not a promise of the Redis catalogue. Feature-family
tables are flattened and strictly name-sorted once, and the same registry drives
lookup, enumeration, counts, metadata, ACL-category filtering, and key extraction
([`discovery/mod.rs`](../../src/engine/discovery/mod.rs#L26-L112)). The count is
an implementation value and may change as commands are added.

- `COMMAND` and `COMMAND INFO` return the six-field legacy record: lower-case
  name, arity, flags, first key, last key, and key step. `INFO` matching is
  case-insensitive and unknown commands return null metadata.
- `COMMAND COUNT` returns the current registry count. `COMMAND LIST` returns
  sorted names. `FILTERBY PATTERN`, `ACLCAT`, and `MODULE` filter that registry;
  module results are empty because modules are not loadable. Malformed or
  duplicate filter forms fail and unknown ACL categories are empty.
- `COMMAND GETKEYS` and `GETKEYSANDFLAGS` validate command and arity and use the
  declared key extraction. The latter reports only `RO` or `RW`; it omits
  granular Redis key-spec flags. `COMMAND DOCS` is explicitly unsupported.
- `ROLE` reports a standalone master with zero replicas. `INFO` exposes only the
  implemented server, memory, keyspace, stats, clients, and error-stat sections.

These semantics and error boundaries are implemented at
[`discovery/mod.rs`](../../src/engine/discovery/mod.rs#L1039-L1079) and
[`discovery/mod.rs`](../../src/engine/discovery/mod.rs#L1318-L1498). Discovery
metadata therefore helps clients adapt to this implementation; it is not a
support promise for unadvertised Redis commands or schemas.

## Compatibility boundaries

This endpoint is a standalone, single-database service. Only database zero
exists: `SELECT 0`, `SELECT 00`, and other all-zero spellings succeed; a
non-numeric index returns `-ERR invalid DB index`, and a numeric non-zero index
returns `-ERR DB index is out of range`. There is no database selection state to
route, isolate, or report beyond `db0` ([`client.rs`](../../src/session/client.rs#L653-L672), [`tests/sessions.rs`](../../tests/sessions.rs#L182-L209)).

There is no cluster routing or topology-redirection protocol. `ROLE` describes a
standalone master with zero replicas, replication commands do not establish a
replication stream, and cluster topology probes such as `CLUSTER SHARDS`,
`SLOTS`, and `NODES` return `ERR This instance has cluster support disabled`.
Sharded Pub/Sub is a local channel namespace, not distributed routing
([`discovery/mod.rs`](../../src/engine/discovery/mod.rs#L1028-L1045), [`tests/discovery.rs`](../../tests/discovery.rs#L154-L205), [`docs/compatibility.md`](../../docs/compatibility.md#L42-L60)).

There is no scripting or loadable-module execution surface. Lua entry points such
as `EVAL` and `EVALSHA` are not advertised, while the supported `SCRIPT` and
`FUNCTION` administrative forms explicitly reject unsupported subcommands or
only acknowledge an empty flush; `COMMAND LIST FILTERBY MODULE` is empty.
Discovery metadata therefore describes this worktree's registered command
surface, not the full Redis catalogue or a promise that every advertised
family's options are implemented ([`discovery.rs`](../../tests/discovery.rs#L1010-L1022), [`discovery/mod.rs`](../../src/engine/discovery/mod.rs#L1320-L1409), [`docs/compatibility.md`](../../docs/compatibility.md#L61-L76)).

These boundaries mean a client must use standalone setup, DB 0, and the
implemented RESP subset; it must not expect `MOVED`/`ASK` redirects, cluster
slot refresh, Lua/functions, or module loading.

## Error dialects

`ErrorDialect` defaults to `valkey`; configuration and `--error-dialect` accept
only exact lower-case `valkey` or `redis`. It changes pinned wording divergences
(MSETEX pair counts, HGETDEL field/count errors, and GEOSEARCH shape errors),
not command validation, mutation, server identity, or general semantics
([`error_dialect.rs`](../../src/engine/error_dialect.rs#L5-L76)). Ordinary
protocol and authentication errors retain their own fixed messages.

## Focused interoperability tests

- [`protocol_fuzz.rs`](../../tests/protocol_fuzz.rs#L35-L155) checks binary round
  trips, every fragmentation boundary, random bytes, tight limits, and the
  one-request dispatch invariant.
- [`resp3_client_subset.rs`](../../tests/resp3_client_subset.rs#L94-L174) pins
  fragmented `HELLO 3`, supported wire types, array-shaped hash replies,
  explicit excluded-feature errors, and Pub/Sub push frames;
  [`protocol_resp3_hash.rs`](../../tests/protocol_resp3_hash.rs#L1-L80) covers
  `HRANDFIELD WITHVALUES`, including transaction results.
- [`sessions.rs`](../../tests/sessions.rs#L118-L221) covers protocol switching,
  binary payloads, isolated metadata, honest `SELECT`, and atomic handshake
  failures. [`clients.rs`](../../tests/clients.rs#L90-L180) covers metadata,
  RESP3 client listing, Pub/Sub counts, and client filtering/killing.
- [`discovery.rs`](../../tests/discovery.rs#L1-L174) exercises discovery across
  worker modes; [`error_dialect.rs`](../../tests/error_dialect.rs#L10-L108)
  pins defaulting, exact divergence, live-state preservation, fragmentation,
  RESP3, and `EXEC` behavior. [`redis_cli_interop.rs`](../../tests/redis_cli_interop.rs#L1-L181)
  optionally validates real `redis-cli` negotiation, connection-local metadata,
  RESP3 data commands, and authentication; it skips unless the CLI is available
  (or `RILLCACHE_REQUIRE_REDIS_CLI=1` makes absence a failure).

The practical contract is bounded RESP2 plus this deliberately limited RESP3
subset, connection-local state, explicit assembly/write deadlines, truthful
discovery, and supported Pub/Sub or monitor delivery. It is not full RESP3,
client-tracking support, arbitrary asynchronous push types, or command-schema
compatibility. See [compatibility and production gaps](../boundaries/compatibility-and-production-gaps.md)
and [request lifecycle](../architecture/request-lifecycle.md) for the wider
boundary and execution ownership.
