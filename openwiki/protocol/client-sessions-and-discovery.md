---
type: protocol concept
title: Client sessions and discovery
description: RESP2 and bounded RESP3 negotiation, request and reply limits, connection-local client state, lifecycle controls, and truthful COMMAND discovery in Rillcache.
tags: [protocol, resp, sessions, client, discovery, compatibility]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T10:44:47.088Z
sources:
  - id: openwiki-source-b043a13fb5b305282e0ccf86
    resource: repo://docs/client-sessions.md
  - id: openwiki-source-f3199f27307a4e7c22584f59
    resource: repo://docs/discovery.md
  - id: openwiki-source-48c84a451bc541a1bb256a33
    resource: repo://src/engine/discovery/mod.rs
  - id: openwiki-source-b138603b71267515f1605cc6
    resource: repo://src/protocol.rs
  - id: openwiki-source-97481e3068f82b8807e4a145
    resource: repo://src/session/client.rs
  - id: openwiki-source-bf6cda76234f60dd7eecaa7f
    resource: repo://src/session/mod.rs
  - id: openwiki-source-cf4980b5015623603aeae602
    resource: repo://src/session/reply.rs
  - id: openwiki-source-e7df2c90b7ec740840811e6f
    resource: repo://tests/resp3_client_subset.rs
  - id: openwiki-source-fdf89b772c3fe634921300db
    resource: repo://tests/sessions.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T10:44:47.088Z" }
---

# Client sessions and discovery

Rillcache accepts binary-safe RESP arrays and Redis-style inline commands over a
byte stream. Each connection starts in RESP2; `HELLO` can select RESP2 or RESP3,
and the session value travels with the connection when ownership moves between
workers. The implementation deliberately exposes a bounded RESP3 surface rather
than presenting itself as a complete Redis-compatible RESP3 server.

## Request framing and reply limits

`dispatch_request` waits for a complete frame before invoking the executor. RESP
arrays must be non-empty arrays of non-null bulk strings; their argument slices
borrow the input buffer. Inline commands are tokenised with whitespace, quoting,
escapes and `\xHH` bytes, and their decoded tokens are owned only during the
callback. Partial input returns `Ok(None)` and does not execute; malformed input
returns a protocol error.

The default request limits are:

| Limit | Default | Behaviour |
| --- | ---: | --- |
| Complete request frame | 2 MiB | Checked before accepting the frame |
| One RESP bulk argument | 1 MiB | Checked before using the payload |
| Arguments | derived from the frame, 1,024 minimum and capped at 1 Mi | Bounded vector growth |

The bulk limit must fit within the frame limit. Checked arithmetic prevents
length overflow. Empty arrays, null request arguments, invalid CRLF, malformed
inline quoting and over-sized frames are rejected; a frame-limit protocol error
closes the connection at the transport boundary. The canonical complete
one-argument `PING` frame has a fast path, but fragmented and non-canonical input
uses the same bounded parser.

Request limits do not promise that every command can return a response of the
same size. Data commands can impose stricter reply bounds; for example, the
`MGET` and `HGETEX` reply paths have their own 2 MiB caps.

## Negotiation and the RESP3 profile

A connection begins in RESP2. `HELLO` with no version reports the current mode;
`HELLO 2` and `HELLO 3` select the corresponding mode. Other versions return
`NOPROTO unsupported protocol version`. The HELLO identity fields are truthful:
`server` is `rillcache`, `version` is the Cargo package version, `proto` is an
integer, `id` is the connection ID, and `mode` is `standalone`. RESP2 encodes
these five pairs as a ten-element array; RESP3 encodes them as a five-pair map.
No Redis version, module list or replication capability is claimed.

`HELLO` validates all `AUTH` and `SETNAME` options before committing protocol,
metadata or authentication changes. Authentication is performed before the
protocol and name are committed, so bad syntax, invalid metadata or rejected
credentials cannot leave a partially negotiated session. `AUTH` itself and
`HELLO ... AUTH ...` support the configured default or ACL user; authentication
throttling and ACL policy remain server-side concerns.

RESP3 conversion parses reply frame boundaries recursively. RESP2 null bulk and
null array frames become the RESP3 null (`_`), while binary bulk payloads are
copied unchanged even when their bytes resemble a RESP frame. Supported Pub/Sub
notifications use RESP3 push frames. Ordinary data replies currently retain the
RESP2-compatible simple-string, error, integer, bulk-string and array profile;
for example, `HGETALL` remains an array rather than becoming a map, including in
transactions. The implementation does not provide the full RESP3 type,
attribute, streaming or client-tracking surface: booleans, maps and sets for
general data replies, invalidation/redirection, `CLIENT TRACKING`, multiple
logical databases and arbitrary push types are not available.

## Session ownership and lifecycle

`Session` is the connection-local state owner. It contains protocol and
monotonically assigned ID, client name and library metadata, authentication and
failure state, reply suppression, transaction and watch state, blocking and pause
state, Pub/Sub and monitor subscriptions, and deferred-command ownership state.
The session has no socket handle and is moved with the per-client lease or worker
handoff; it is not reconstructed from or shared with another client.

```mermaid
stateDiagram-v2
    [*] --> Resp2: accept connection
    Resp2 --> Resp2: AUTH or CLIENT metadata
    Resp2 --> Resp3: HELLO 3
    Resp3 --> Resp2: HELLO 2
    Resp2 --> Transaction: MULTI
    Resp3 --> Transaction: MULTI
    Transaction --> Resp2: RESET
    Transaction --> Resp3: RESET then HELLO 3
    Resp2 --> Blocked: blocking command
    Resp3 --> Blocked: blocking command
    Blocked --> Resp2: wake or timeout
    Blocked --> Resp3: wake or timeout
    Resp2 --> Subscribed: SUBSCRIBE
    Resp3 --> Subscribed: SUBSCRIBE
    Subscribed --> Resp2: RESET
    Subscribed --> Resp3: RESET then HELLO 3
    Resp2 --> [*]: disconnect
    Resp3 --> [*]: disconnect
```

The diagram shows the protocol and connection-local lifecycle; `RESET` is a
state reset, not a new connection.

Names are limited to 256 bytes and each library field to 128 bytes. Metadata
must be printable non-space ASCII; an empty `CLIENT SETNAME` clears the name.
`CLIENT INFO` and `CLIENT LIST` expose measured connection metadata such as ID,
addresses, age/idle values, flags, database zero, subscription counts, RESP
version, user and library fields. They omit unmeasured Redis statistics instead
of fabricating them. `CLIENT LIST` filters intersect, and `CLIENT KILL` protects
the caller by default with `SKIPME yes`; master/replica filters match nothing in
standalone mode.

The supported connection controls are `CLIENT ID`, `SETNAME`, `GETNAME`,
`SETINFO`, `INFO`, `LIST`, `KILL`, `PAUSE`, `UNPAUSE`, `UNBLOCK`, `REPLY`,
`NO-EVICT`, `GETREDIR`, `TRACKINGINFO`, `CACHING` and `TRACKING`, plus `SELECT`,
`AUTH`, `HELLO` and `RESET`. `CLIENT PAUSE` gates new commands: `WRITE` permits
read-only commands while writes and `EXEC` wait, whereas `ALL` also waits for
reads. A paused connection executes at most one deferred command and stops
parsing its pipeline until the pause ends. Existing blocking commands, expiry,
eviction and journal syncing are not paused. `CLIENT UNBLOCK` is process-local,
consumed once, and wakes only a currently blocked connection.

Only database 0 exists. `SELECT 0` succeeds; other indices fail and never alias
zero. `RESET` discards `MULTI` and `WATCH`, clears blocked state and monitoring,
unsubscribes channel, pattern and sharded-channel subscriptions, restores reply
mode to `ON`, returns to RESP2 and database zero, and replies `+RESET`. It
retains client name and library metadata. It clears ordinary authentication;
when identity came from a verified TLS certificate, the implementation restores
that TLS identity instead. `RESET` is available without authentication and from
RESP2 subscriber mode. It does not create another logical database or imply a
new socket.

## Command discovery

`COMMAND` is a bounded view of the commands actually registered and dispatched,
not a promise of the Redis command catalogue. Feature-family metadata is
flattened into one registry and sorted strictly by command name once; lookups,
indices, enumeration and filters all use that registry. The current registry
count is tested rather than hard-coded in this page because it changes as command
families evolve.

The supported forms are:

- `COMMAND` and `COMMAND INFO` expose the legacy six-field record: lower-case
  name, arity, flags, first key, last key and key step. `INFO` name matching is
  case-insensitive and an unknown name yields null metadata.
- `COMMAND COUNT` returns the registered count; `COMMAND LIST` returns sorted
  lower-case names.
- `COMMAND LIST FILTERBY PATTERN`, `ACLCAT` and `MODULE` filter the same
  registry. Module results are empty because modules are not loadable; unknown
  ACL categories are empty and malformed or duplicate filters fail.
- `COMMAND GETKEYS` and `GETKEYSANDFLAGS` validate the command and arity, then
  use declared key extraction. The latter returns one primary `RO` or `RW`
  access class per key in extraction order. Extraction covers counted key lists,
  `STORE` destinations, bitmap/set/zset algebra, stream `STREAMS` blocks and
  legacy geo store forms. Dynamic `SORT BY`/`GET` keys are not statically
  extractable and therefore require all-key access for ACL enforcement.

The discovery schema intentionally omits Redis's extended key-spec metadata,
subcommand records and granular `OW`, `RM`, `access`, `update`, `insert` and
`delete` flags. Unsupported commands remain unadvertised and malformed discovery
requests return bounded errors without reflecting arbitrary input bytes.

```mermaid
flowchart TD
    Bytes[Client bytes] --> Frame{Complete valid frame}
    Frame -- no --> Wait[Wait for more bytes]
    Frame -- invalid --> Close[Protocol error and close]
    Frame -- yes --> Session[Apply session policy]
    Session --> Known{Registered command}
    Known -- no --> Error[Bounded error]
    Known -- yes --> Run[Execute queue block or reply]
    Run --> Resp2[RESP2 reply frame]
    Resp2 --> Mode{Session is RESP3}
    Mode -- no --> Wire[Write to socket]
    Mode -- yes --> Convert[Frame-aware conversion]
    Convert --> Wire
```

The flow shows why parsing, connection-local policy, command registration and
RESP3 conversion are separate boundaries.

## Tests and compatibility boundary

`tests/clients.rs` exercises names, library metadata, HELLO, client listing,
subscription counts, filtering and kill behaviour. `tests/discovery.rs` pins
sorted truthful metadata, count/list/info behaviour and key extraction across
managed and fixed worker modes. `tests/resp3_client_subset.rs` fragments the
HELLO request and pins the supported RESP3 wire types, Pub/Sub push frames,
transactions and explicit errors for excluded tracking features.

The practical compatibility contract is therefore RESP2 plus a deliberately
limited RESP3 subset, bounded requests and truthful discovery. It is not full
Redis RESP3, tracking or command-schema compatibility. See [compatibility and
production gaps](../boundaries/compatibility-and-production-gaps.md) for the
remaining boundary, [request lifecycle](../architecture/request-lifecycle.md)
for execution ownership, and [security and audit](../operations/security-and-audit.md)
for authentication and operator controls.
