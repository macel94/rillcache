---
type: protocol concept
title: Client sessions and discovery
description: RESP2 and bounded RESP3 negotiation, binary-safe request framing, connection-local client state, authentication entry points, discovery replies, error dialects, deadlines, and protocol limits in Rillcache.
tags: [protocol, resp, sessions, client, discovery, compatibility]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-01T20:41:26.228Z
sources:
  - id: openwiki-source-b043a13fb5b305282e0ccf86
    resource: repo://docs/client-sessions.md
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
  - id: openwiki-source-cf4980b5015623603aeae602
    resource: repo://src/session/reply.rs
  - id: openwiki-source-e49a657af539053c276a344e
    resource: repo://tests/error_dialect.rs
  - id: openwiki-source-b02c1992776a5de81c5a8eb9
    resource: repo://tests/frame_assembly_deadline.rs
  - id: openwiki-source-4eb47f72d938bbcb9929760d
    resource: repo://tests/protocol_resp3_hash.rs
  - id: openwiki-source-26f7552c4be3cb3adc2d2112
    resource: repo://tests/redis_cli_interop.rs
  - id: openwiki-source-e7df2c90b7ec740840811e6f
    resource: repo://tests/resp3_client_subset.rs
  - id: openwiki-source-fdf89b772c3fe634921300db
    resource: repo://tests/sessions.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-01T20:41:26.228Z" }
---

# Client sessions and discovery

Rillcache accepts binary-safe RESP arrays and Redis-style inline commands over a
byte stream. A connection starts in RESP2; `HELLO` selects RESP2 or the bounded
RESP3 profile. Session state travels with the connection when ownership moves
between workers. This is a deliberately limited protocol surface, not a claim to
be a drop-in Redis replacement.

## Request framing, limits, and deadlines

`dispatch_request` waits for a complete frame before calling the executor. RESP
requests must be non-empty arrays of non-null bulk strings; argument slices borrow
the input buffer. Inline commands are tokenised with whitespace, single or double
quotes, escapes, and `\\xHH` bytes; decoded inline tokens are owned only for the
callback. Inline lines may end in LF or CRLF, whereas RESP lengths and payloads
require RESP CRLF framing. A partial frame returns `Ok(None)` and never executes,
while malformed input returns a protocol error. Pipelined input consumes exactly
one request at a time.

Default parser limits are:

| Limit | Default | Enforcement |
| --- | ---: | --- |
| Complete request frame | 2 MiB | Checked before accepting the frame |
| One RESP bulk argument | 1 MiB | Checked before using the payload |
| Arguments | `max_frame_bytes / 6`, clamped to 1,024 minimum and 1 Mi maximum | Bounds vector growth |

The bulk limit must fit within the frame limit, and checked arithmetic protects
length calculations. Empty arrays, null request arguments, invalid lengths or
CRLF, malformed inline quoting, over-sized bulks, too many arguments and over-sized
frames are rejected. The canonical complete one-argument `PING` frame has a fast
path; fragmented and non-canonical requests use the same bounded parser. These
request limits do not guarantee an equally sized reply: commands such as `MGET`
and `HGETEX` have separate 2 MiB response caps.

The network loop adds deadlines around the parser rather than changing parser
semantics. `frame_assembly_timeout` is a monotonic deadline for an incomplete
plaintext frame; it is disabled when unset (and the command-line setting `0`
disables
it). Each newly received fragment keeps the frame alive only until that assembly
deadline. A complete buffered command can wait behind `CLIENT PAUSE` without being
mistaken for an incomplete frame. `idle_timeout` remains a separate socket
inactivity policy. A pending reply has its own optional `write_stall_timeout`. The connection
records when a non-blocking write first stops making progress; the reactor's
maintenance pass queues that client when the independent stall deadline (or the
idle policy) is reached, and the poll then sheds it. TLS handshakes have a
separate startup timeout and are not the plaintext frame assembly timer.

```mermaid
flowchart TD
    Bytes[Client bytes] --> Frame{"Complete valid frame"}
    Frame -- no --> Wait[Wait for more bytes]
    Frame -- invalid --> Error[Return protocol error]
    Frame -- yes --> Session[Apply session policy]
    Session --> Dispatch[Dispatch one command]
    Dispatch --> Next[Leave pipelined bytes for the next parse]
```

This flow shows the parser invariant: incomplete input is inert, and a complete
request is dispatched once. The deadline is enforced by the socket loop while
assembly is incomplete, not by executing a partial request.

## Negotiation and the RESP3 profile

A new session is RESP2. `HELLO` with no version reports the current mode; `HELLO
2` and `HELLO 3` select the mode. Other versions return
`NOPROTO unsupported protocol version`. The reply truthfully reports five pairs:
`server` `rillcache`, the Cargo package `version`, integer `proto`, connection
`id`, and standalone `mode`. RESP2 encodes them as a ten-element array; RESP3
encodes them as a five-pair map. It does not claim a Redis version, modules or
replication capability.

`HELLO` parses and validates every `AUTH` and `SETNAME` option before committing
protocol, metadata or credentials. Authentication therefore cannot leave a
partially negotiated session. Standalone `AUTH` accepts either a password for
the default user or username plus password; `HELLO ... AUTH` supplies username
and password through the same server authentication and source-throttling path.
Wrong credentials return `WRONGPASS`; missing configured password, connection
limits, internal failures and throttling have distinct errors. Repeated failures
can request connection closure according to the configured failure limit. The
credential, ACL, TLS identity and throttling boundary is described in [security
and audit](../operations/security-and-audit.md); this page only defines how that
state is carried by a connection.

After the handshake, dispatch treats `RESET` as an escape hatch and then gates
all other non-exempt commands through authentication and ACL authorization. An
unauthenticated protected session gets `NOAUTH`; an authenticated but restricted
session can instead get `NOPERM` for the command, key, keyspace or channel. The
denial is recorded in the ACL audit path, and a denied command queued inside
`MULTI` marks the transaction dirty. `AUTH`, `HELLO` and `QUIT` remain handshake
exempt, while `RESET` is handled before the gate.

```mermaid
sequenceDiagram
    participant C as Client
    participant S as Session
    participant A as Auth and ACL
    participant E as Store executor
    C->>S: AUTH or HELLO AUTH
    S->>A: authenticate and apply source limits
    A-->>S: identity or WRONGPASS
    C->>S: ordinary command
    S->>A: authenticate and authorize
    alt allowed
        A-->>S: Allowed
        S->>E: execute or defer
        E-->>S: RESP2 reply
        S-->>C: reply in negotiated mode
    else denied
        A-->>S: NOAUTH or NOPERM
        S-->>C: error reply
    end
```

This sequence shows the client-visible boundary: negotiation and credentials are
committed atomically, authorization precedes store execution, and only the
session converts the resulting reply for RESP3.

RESP3 conversion is frame-aware and recursive: RESP2 null bulk and null array
frames become `_`, while binary bulk payloads are copied unchanged even if their
bytes look like RESP. Supported Pub/Sub notifications are RESP3 push frames.
Ordinary data replies retain the RESP2-compatible simple-string, error, integer,
bulk-string and array profile. `HGETALL` remains an array rather than a map,
including inside transactions. One command-specific conversion nests
`HRANDFIELD ... WITHVALUES` pairs as arrays in RESP3, including `EXEC` results.

The profile does not emit general-purpose RESP3 booleans, maps or sets, nor
attributes, streamed strings, invalidation/redirection frames or arbitrary push
types. `CLIENT TRACKING` is not implemented; `CLIENT GETREDIR` reports the
disabled state (`-1`), `CLIENT TRACKINGINFO` reports `flags=["off"]`, redirect
`-1` and no prefixes, and `CLIENT CACHING` returns the tracking-mode error.

## Session state and lifecycle

`Session` owns connection-local protocol and monotonically assigned ID, client
name and library metadata, authentication and failure state, reply suppression,
transaction and watch state, blocking and pause state, Pub/Sub and monitor
subscriptions, and deferred-command ownership state. It has no socket handle and
is moved with the client lease or worker hand-off; it is not reconstructed from or
shared with another client. Connection commands and stateful operations stay on
the session path, while eligible ordinary data commands may be deferred to the
owner executor; the session appends the owner's reply in its original pipeline
position and applies that session's RESP3 conversion. Deferral is disabled for
transactions, subscriptions, monitoring, blocking or paused clients, and when
observation features would make the hand-off unsafe.

```mermaid
stateDiagram-v2
    [*] --> Resp2: accept connection
    Resp2 --> Resp2: AUTH or CLIENT metadata
    Resp2 --> Resp3: HELLO 3
    Resp3 --> Resp2: HELLO 2
    Resp2 --> Transaction: MULTI
    Resp3 --> Transaction: MULTI
    Transaction --> Resp2: RESET
    Resp3 --> Resp2: RESET
    Resp2 --> Blocked: blocking command
    Resp3 --> Blocked: blocking command
    Blocked --> Resp2: wake or timeout
    Blocked --> Resp3: wake or timeout
    Resp2 --> Subscribed: SUBSCRIBE
    Resp3 --> Subscribed: SUBSCRIBE
    Subscribed --> Resp2: RESET
    Subscribed --> Resp3: RESET
    Resp2 --> [*]: disconnect
    Resp3 --> [*]: disconnect
```

The lifecycle is connection-local: `RESET` resets state without creating a new
socket. It discards `MULTI` and `WATCH`, clears blocking and monitoring, removes
regular, pattern and sharded subscriptions, restores reply mode `ON`, returns to
RESP2 and database zero, and replies `+RESET`. It retains the client name and
library metadata. It clears ordinary authentication; a verified TLS certificate
identity is restored instead. `RESET` is available without authentication and in
subscriber mode.

Names are limited to 256 bytes and each library field to 128 bytes. Metadata must
be printable non-space ASCII; an empty `CLIENT SETNAME` clears the name.
`CLIENT INFO` and `CLIENT LIST` expose measured values such as ID, addresses,
age/idle, flags, database zero, subscription counts, RESP version, user and
library fields; they omit unmeasured Redis statistics. `idle` is sampled when a
command is accepted, so it has one-second granularity and does not advance while
the client is blocked inside a command. `CLIENT LIST` filters are intersected.
`CLIENT KILL` protects the caller by default with `SKIPME yes`; standalone
master/replica filters match nothing. Client metadata is synchronised to the
execution owner when protocol, name, library or user state changes.

The session command surface includes `CLIENT ID`, `SETNAME`, `GETNAME`,
`SETINFO`, `INFO`, `LIST`, `KILL`, `PAUSE`, `UNPAUSE`, `UNBLOCK`, `REPLY`,
`NO-EVICT`, `GETREDIR`, `TRACKINGINFO`, `CACHING` and the explicitly disabled
`TRACKING` entry point, together with `SELECT`, `AUTH`, `HELLO` and `RESET`.
`CLIENT PAUSE WRITE` permits read-only commands while writes and `EXEC` wait;
`ALL` also waits for reads. A paused connection executes at most one deferred
command and stops parsing its pipeline until the pause ends. Existing blocking
commands, expiry, eviction and journal syncing are not paused. `CLIENT UNBLOCK`
is process-local, consumed once, and wakes only a currently blocked connection.

`CLIENT REPLY ON|OFF|SKIP` controls command-reply suppression. `OFF` suppresses
subsequent replies until `ON` (whose acknowledgement is delivered), while `SKIP`
suppresses exactly the next reply. Suppression also covers paused and blocked
completion replies; it does not suppress Pub/Sub push frames or `MONITOR` feeds.
When replies are suppressed, owner deferral is disabled for that session so a
reply cannot be written from the owner path after the session has moved on.

Only database 0 exists: `SELECT 0` succeeds, other indices fail, and none alias
zero.

Admission is bounded by the live `maxclients` connection limit. `CONFIG GET/SET
maxclients` reports or changes that positive connection-count limit at runtime;
lowering it does not evict admitted clients, while new excess sockets are
rejected until capacity is available. `INFO clients` reports the current admitted
count, configured limit, rejected-connection counter and blocked-client count.
`CLIENT NO-EVICT ON|OFF` is accepted for command compatibility but has no
observable distinction because established clients are never evicted.

## Command discovery

`COMMAND` is a bounded view of commands registered and dispatched by this
worktree, not a promise of the Redis catalogue. Feature-family tables are
flattened into one registry, sorted strictly by command name once, and used for
lookup, enumeration, counts, metadata and filters. The registry count is an
implementation value tested in the repository, not a stable compatibility
number.

Supported forms are:

- `COMMAND` and `COMMAND INFO` return the legacy six-field record: lower-case
  name, arity, flags, first key, last key and key step. `INFO` matching is
  case-insensitive and an unknown command returns null metadata.
- `COMMAND COUNT` returns the registry count; `COMMAND LIST` returns sorted
  lower-case names.
- `COMMAND LIST FILTERBY PATTERN`, `ACLCAT` and `MODULE` filter the same
  registry. Pattern matching is byte-oriented; ACL categories accept `@`-prefixed
  or bare names and can include bounded subcommand entries. Module results are
  empty because modules are not loadable. Unknown ACL categories are empty;
  malformed or duplicate filter forms fail.
- `COMMAND GETKEYS` and `GETKEYSANDFLAGS` validate command and arity, then use
  declared key extraction. `GETKEYSANDFLAGS` returns one `RO` or `RW` access
  class per extracted key. Extraction includes counted key lists, `STORE`
  destinations, bitmap/set/zset algebra, stream `STREAMS` blocks and legacy geo
  store forms. Dynamic `SORT BY`/`GET` keys are not statically extractable and
  therefore require all-key access for ACL enforcement.
- `COMMAND DOCS` is explicitly unsupported. `ROLE` reports a standalone master
  with zero replicas, and `INFO` exposes the implemented server, memory,
  keyspace, stats, clients and error-stat sections rather than fabricated
  replication state.

The discovery schema omits extended Redis key-spec metadata, subcommand records
and granular `OW`, `RM`, `access`, `update`, `insert` and `delete` flags.
Unsupported commands remain unadvertised, and malformed discovery requests return
bounded errors without reflecting arbitrary input bytes.

## Error dialects

Error wording has an explicit `ErrorDialect`: `valkey` is the default and
`redis` is the alternate. It is selected through configuration (and the startup
`--error-dialect` option), accepts only the exact lower-case values `valkey` and
`redis`, and is not a general server-identity or command-semantics mode. The
selected dialect changes only pinned divergences, including MSETEX pair-count
errors, HGETDEL argument/count errors, and GEOSEARCH shape errors; ordinary
protocol and authentication errors retain their own fixed paths.

## Focused tests and compatibility boundary

`tests/protocol_fuzz.rs` checks random bytes, tight limits, fragmentation,
inline parsing and exact one-request pipeline consumption. `tests/frame_assembly_deadline.rs`
pins trickle-frame expiry, inactivity versus assembly deadlines, buffered
commands behind `CLIENT PAUSE`, and continued operation after a complete frame.
`tests/resp3_client_subset.rs` pins fragmented `HELLO 3`, supported wire types,
array-shaped hash replies, transactions, Pub/Sub push frames and explicit
excluded-feature errors; `tests/protocol_resp3_hash.rs` covers the
`HRANDFIELD WITHVALUES` conversion, including `EXEC`. Session tests in
`src/session/tests.rs`, `tests/reset.rs` and `tests/sessions.rs` exercise reset,
metadata, listing, Pub/Sub counts, filters, kill behaviour, authentication,
worker hand-off and database selection. `tests/discovery.rs` pins sorted truthful
metadata, count/list/info behaviour and key extraction across worker modes.
`tests/error_dialect.rs` pins exact Redis/Valkey divergence and defaulting, while
`tests/redis_cli_interop.rs` is an optional pinned real-client check for the
supported negotiation and command surface; it skips unless `redis-cli` is
available (or required by its environment setting).

The practical contract is RESP2 plus a deliberately limited RESP3 subset,
bounded requests, connection-local state, explicit assembly/write deadlines,
and truthful discovery. Supported Pub/Sub notifications are the defined
asynchronous push case; there are no arbitrary server push types or client-
tracking invalidation frames. It is not full Redis RESP3, full tracking support,
or command-schema compatibility. See [compatibility and production gaps](../boundaries/compatibility-and-production-gaps.md)
for the wider boundary and [request lifecycle](../architecture/request-lifecycle.md)
for execution ownership.
