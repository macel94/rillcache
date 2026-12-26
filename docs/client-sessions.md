# Client sessions and protocol negotiation

Rillcache starts each socket in RESP2 mode. `HELLO` supports no-argument
capability discovery and `HELLO 2` / `HELLO 3`; a valid negotiation returns the
usual key/value capability fields as a RESP2 array or RESP3 map, respectively.
Identity is reported truthfully as `server=rillcache` and the Cargo package
version. `proto` and `id` use RESP integer values, matching the HELLO contract;
`server`, `version`, and `mode` are bulk strings. The response intentionally
omits claims about modules, replication, Redis version, or features not
represented by the server.

A session retains its protocol, monotonically assigned connection ID, optional
name, and optional client-library name/version. State follows the connection
when a fixed worker owns it or when the managed per-client socket lease is
handed to another worker. Metadata is limited to 256 bytes for names and 128
bytes per library field; values must be printable non-space ASCII. Empty names
clear the name. `CLIENT INFO` exposes the retained ID, database zero, set
metadata, `age` (seconds since the connection was accepted), `idle` (seconds
since this client's last accepted command), the server-side socket descriptor
`fd` (`-1` where the platform cannot report one), the `b`/`P`/`N`/`T` flags
(`T` while `CLIENT NO-TOUCH ON`),
separate `sub` (channel), `psub` (pattern), and `ssub` (shard-channel) counts,
and the WATCH count. `idle` is sampled once per accepted command, so it has
one-second granularity and does not advance while a client is blocked inside a
command. It remains a bounded subset of Redis's connection statistics:
input/output buffer bytes, allocator bytes, network-byte totals, the last
command name and cross-process fields are not fabricated.

Supported connection commands are `CLIENT ID`, `CLIENT SETNAME`, `CLIENT
GETNAME`, `CLIENT SETINFO LIB-NAME|LIB-VER`, `CLIENT INFO`, `CLIENT LIST`,
`CLIENT KILL`, `CLIENT PAUSE`, `CLIENT UNPAUSE`, `CLIENT UNBLOCK`,
`CLIENT NO-TOUCH`, `SELECT 0` and `RESET`.
Other database indices are rejected and never alias database zero. `AUTH` and
`HELLO ... AUTH ...` authenticate either the `default` user or an ACL user when
credentials are configured. `ACL WHOAMI`, `ACL GETUSER` and the other supported
ACL subcommands expose and enforce the current policy. See
[security](security.md) for the actual boundary and remaining gaps.

`CLIENT LIST [TYPE normal|pubsub|master|replica|slave] [ID id ...]` returns one newline-delimited
key=value record per registered connection with `id`, peer `addr`, local
`laddr`, `name`, `age`, `idle`, `fd`, `flags` (N/P plus `b` while blocked and `T` while no-touch), `db=0`, live
`sub` (channel), `psub` (pattern) and `ssub` (shard-channel) counts, negotiated
`resp`, `user`, `lib-name` and `lib-ver`. Shard-only subscribers have the
`pubsub` type and `P` flag. It
intentionally omits fields this server does not measure (last command,
input/output buffer bytes, allocator/memory, redirection, network totals) rather
than inventing values. `factories` and other Redis implementation-version
fields stay absent.
A Unix-domain-socket peer (`--unixsocket`) reports `addr=<socket-path>:0` and
`laddr=<socket-path>:0`; its `ADDR`/`LADDR` filters compare those exact strings
and `CLIENT KILL ID` closes it through the same registry as a TCP peer.
`CLIENT KILL` uses intersecting filters: `ID <id>`, `ADDR <ip:port>`,
`LADDR <ip:port>`, `TYPE normal|pubsub|master|replica|slave`, `USER <name>` and
`MAXAGE <milliseconds>` (matching connections at least that old), with
`SKIPME yes` (default) or `SKIPME no`. A server has no `master`/`replica` client
class: replica links are internal streams, so those types match nothing. `SKIPME yes` always skips the caller;
`SKIPME no` may kill the caller, in which case its socket closes and the reply
can race with the close. The legacy single-address form returns `+OK`/`No such
client`, while filtered forms return the killed count. A killed socket is shut
down immediately. `INFO clients` reports `connected_clients`,
`cluster_connections:0`, configured `maxclients`, and `blocked_clients` (the
current number of connections waiting in a blocking command).

`CONFIG GET maxclients` reports the live connection limit and `CONFIG SET
maxclients <positive-integer>` changes it at runtime in both thread-per-client
and fixed-worker modes. Lowering the limit below the current admitted count does
not close existing clients; new sockets receive `ERR max number of clients
reached` and increment `rejected_connections` until capacity is available.
Raising the limit admits new connections without a restart. Zero, negative,
empty and non-integer values are rejected without changing the limit. The value
is a connection count, not a file-descriptor, memory or cross-process capacity
guarantee.

`CLIENT PAUSE timeout [WRITE|ALL]` temporarily defers new client commands for
`timeout` milliseconds; the default mode is `ALL`. Under `WRITE`, read-only
commands continue while commands carrying the write flag (and `EXEC`) wait.
`timeout` must be a non-negative integer; `0` is a no-op. A later deadline wins
and an active `ALL` pause is not downgraded by a subsequent `WRITE` pause.
`CLIENT UNPAUSE` ends the pause immediately. Both management commands are exempt
from the pause so an operator can always inspect or end it; the command is
otherwise subject to the normal `CLIENT` permission.

`CLIENT UNBLOCK <client-id> [TIMEOUT|ERROR]` wakes only a currently blocked
connection and returns `:1`, or `:0` for an unknown/non-blocked ID. TIMEOUT (the
default) completes the blocked command as a null; ERROR returns
`UNBLOCKED client unblocked via CLIENT UNBLOCK`. The request is process-local,
consumed once, discarded on completion/disconnect and subject to the normal
`CLIENT` permission; RESP3 timeout wake-ups use the protocol null frame.

A paused connection executes at most one deferred command, stops parsing
pipelined commands until the pause ends, and polls with the same bounded model as
blocking commands without holding the store lock. Replies preserve wire order,
and a disconnect or shutdown drops the deferred command and the connection.
Commands that started before the pause, already-blocked commands, background
expiry and eviction, and journal syncing are not paused. For example, expiry
maintenance can emit an `expired` event while `SET NX` is deferred. The write
checks whether the key exists when it resumes, not when it was queued.
This is deliberately a client-command gate, not Redis's full pause surface (which also pauses expiry,
eviction and replica traffic); a replication link is not paused here.

`CLIENT HELP` returns the supported subcommand list and argument hints.

`CLIENT LIST`/`KILL` expose addresses, names, users and live connections; they
require the normal `CLIENT` command permission and are only appropriate for trusted
administrators. The registry is process-local, bounded by `max_clients`, and does
not survive restart.

`RESET` implements a disconnect-equivalent server-side reset: it discards an
active `MULTI`, clears `WATCH`, unsubscribes channel/pattern subscriptions, returns
the protocol to RESP2, selects database zero (the only database), clears the
authenticated user so a password-protected deployment requires `AUTH` again,
restores `CLIENT REPLY` to `ON`, and clears `CLIENT NO-TOUCH` back to `OFF`.
The client name and library metadata are retained (pinned Redis clears the name,
so that is an explicit Rillcache dialect difference); there is no `MONITOR` or
tracking state to clear. `RESET` is allowed without authentication and from
RESP2 subscriber mode and replies `+RESET`.

`CLIENT REPLY ON|OFF|SKIP` controls reply suppression. `OFF` suppresses every
subsequent command reply until `ON` (whose `+OK` is delivered); `SKIP`
suppresses exactly the next reply. The arming command itself never replies for
`OFF`/`SKIP`. Suppression covers immediate, paused and blocked-completion
replies, and disabling replies also disables multi-owner deferral for that
session so a suppressed reply cannot be written from the owner path. Pub/Sub
push frames and `MONITOR` feeds are separate from command replies.

`CLIENT NO-TOUCH ON|OFF` controls per-connection implicit read-side eviction
metadata updates and replies `+OK`. With `ON`, ordinary data reads (including
`GET`, `MGET`, collection reads, pipelined and optimized commands, transactional
reads in `MULTI`/`EXEC` and multi-owner deferred commands) do not refresh LFU
access-frequency counters for this connection; explicit `TOUCH` still refreshes
them, matching Redis/Valkey's `TOUCH` exception. Writes still reset counters as
documented, and expiry, hit/miss statistics and all other connections are
unchanged. `OFF` restores normal access updates. An invalid mode returns
`-ERR syntax error`; the wrong arity returns the `client|no-touch` arity error.
The `T` flag appears in `CLIENT INFO`/`CLIENT LIST`, and `CLIENT NO-TOUCH` is
listed by `CLIENT HELP` and the `COMMAND`/ACL discovery surface. `RESET` clears
the flag, and a new connection (including reconnect) starts `OFF`. Under
non-LFU policies Rillcache accepts the flag the same way, but `allkeys-lru` is
mutation-order, not read-recency, so this server does not claim Redis's exact
read-LRU behavior; the observable contract here is LFU read suppression plus the
same reply/flag/reset semantics. Reference behavior was verified from the pinned Redis 8.12.2 and Valkey 9.2.2
source trees (command metadata plus the key-lookup/reset paths): both accept
`CLIENT NO-TOUCH ON|OFF`, return `OK`, return `syntax error` for an invalid mode,
clear the flag on `RESET`, exempt `TOUCH` from the suppression and include `T`
in `CLIENT INFO`/`LIST` flags. Rillcache keeps its documented RESET dialect
difference that the connection name/library metadata are retained, and its
`allkeys-lru` is mutation-order rather than read-recency; this change does not
claim Redis's exact read-LRU behavior.

`CLIENT NO-EVICT ON|OFF` is accepted and replies `+OK`. Established clients are
never evicted—`max_clients` rejects new connections—so both modes have the same
enforced behavior. The flag is not separately reported because no eviction path
exists to suppress. `CONFIG SET maxclients` also applies to the opt-in Tokio
transport: raising it lets newly admitted connections start without waiting
for a startup cap; lowering it refuses new excess connections without closing
or withholding service from connections already admitted.

Client-side caching is not implemented, so its introspection reports the disabled
state: `CLIENT GETREDIR` returns `-1`, `CLIENT TRACKINGINFO` reports flags
`["off"]`, redirect `-1` and no prefixes, and `CLIENT CACHING YES|NO` returns
Redis's "only in tracking mode with OPTIN or OPTOUT" error. `CLIENT TRACKING
ON` remains an explicit unsupported-capability error.

RESP3 conversion is per reply and framing-aware. Current data commands produce
simple strings, errors, integers, and bulk strings; RESP2 null bulk replies
become the genuine RESP3 null (`_\r\n`), including RESP2 null arrays
(`*-1\r\n`) and null children. Conversion is by frame boundaries. Binary bulk payload bytes—including bytes that resemble a
RESP null frame—are preserved. `HRANDFIELD ... WITHVALUES` returns an array of
two-element field/value arrays in RESP3, including deferred replies and
inside `EXEC`. RESP2 and `Store::execute` retain the flat array shape.

## Session module layout

`src/session/mod.rs` owns the `Session` value, protocol mode, connection ID and
the `execute` entry point. Command routing and authorization ordering live in
`dispatch.rs`; `transaction.rs` owns MULTI/EXEC/WATCH queue state; `auth.rs`
owns AUTH/ACL; `pubsub.rs` owns channel, pattern, shard and `MONITOR`
subscriptions plus delivery; `blocking.rs` owns blocked-command state and
wakeup polling; `pause.rs` owns `CLIENT PAUSE` deferral; `client.rs` owns
`HELLO`, `CLIENT` metadata/list/kill and metadata sync; `reply.rs` owns
RESP2-to-RESP3 conversion; and `command.rs` holds shared command
classification and arity replies. This is an internal split only: the public
`Session` API and wire behavior are unchanged.

This is not full RESP3 or Redis compatibility. Pushes, tracking, pub/sub,
streaming types, RESP3 booleans/maps/sets for data commands, AUTH/ACL, TLS, and
multiple logical databases are unsupported. Redis-style inline request lines are
supported in addition to RESP arrays; see [requirements](requirements.md) for the
bounded quoting, escape and line semantics. The server does
not emit asynchronous push frames. A pinned `redis-cli` RESP2/RESP3, AUTH and
client-metadata interop test is implemented (S103); Python/Node/Go client-library
handshake/interoperability validation remains a separate gate. Passing local wire
tests is not evidence of production readiness.
