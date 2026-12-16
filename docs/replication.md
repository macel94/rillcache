# Replication: single primary, one-level read-only replica

Rillcache implements one deliberately bounded replication topology: a **single
primary** with **one level of read-only replicas**, all running Rillcache. A
replica attaches with `REPLICAOF <host> <port>`, performs one full
resynchronisation, then applies the live write stream in commit order. It serves
reads and rejects client writes.

This is **not** Redis `PSYNC`. There is no RDB transfer, no partial
resynchronisation, no backlog, no replica acknowledgement stream, and no
failover. Mixed-version replication with Redis or Valkey, Sentinel, Cluster,
chained replicas, `WAIT` acknowledgement blocking and automatic promotion remain
explicitly excluded and still fail closed.

## Supported topology

| Aspect | Declared behaviour |
| --- | --- |
| Direction | One primary, replicas read only; no chained replicas (a replica refuses `RREPLSYNC`) |
| Attach | `REPLICAOF <host> <port>` / `SLAVEOF <host> <port>` on the replica |
| Detach | `REPLICAOF NO ONE` / `SLAVEOF NO ONE`; keeps the current data, becomes writable again |
| Resync | One full snapshot per attempt, then the live stream; automatic retry after a link failure |
| Data model | Same single database 0, same commands, same expiration and accounting rules |
| Durability | Primary journal applies unchanged; replicated writes are not appended to a replica's own journal |
| Promotion | Manual only; no election, fencing or automatic promotion |
| Transport | Plaintext RESP2 on the primary's `--bind` listener by default, or opt-in TLS 1.3 to the primary's `--tls-bind` listener with explicit trust roots and verified identity; optional `AUTH` |

## Handshake and stream

The wire protocol between two Rillcache processes is private and versioned:

1. The replica opens one outbound TCP connection to the primary. With
   `--replica-tls-ca-file PATH`, it first completes a TLS 1.3 handshake using
   those explicit PEM trust roots and verifies the server identity
   (`--replica-tls-server-name`, defaulting to the `REPLICAOF` host). Plaintext
   remains the default when no CA file is configured; a TLS failure never falls
   back to plaintext or sends credentials.
2. After transport verification, if the primary requires authentication, the
   replica sends `AUTH [user] password` using `--masterauth`/`--masterauth-file`
   and `--masteruser`.
3. The replica sends `RREPLSYNC <its-listen-port>`. The command is registered in
   the command table, so normal `NOAUTH`/ACL authorization applies before any
   data is exposed.
4. The primary registers a bounded sink for this connection and replies
   `+FULLRESYNC <replid> <offset>`.
5. The primary streams a consistent, state-based snapshot of its dataset as
   ordinary RESP commands: whole-key `DEL` plus the recorded value form
   (`SET`/`RPUSH`/`SADD`/`HSET`/`ZADD`/`XADD`/`XSETID`/...) and absolute
   `PEXPIREAT`/`HPEXPIREAT` deadlines, in bounded slices.
6. `RREPLEND` terminates the snapshot. Every command after it is the live stream.
7. The live stream is produced from the same changed-key capture the append-only
   journal uses, so each acknowledged mutation is forwarded once, in commit
   order, as its resulting state.

State-based propagation makes replay idempotent: a key may appear in both the
snapshot and the stream, and the last record for that key is still the primary's
current value or deletion. A replica installs the snapshot into a staging dataset
that is swapped in with one owner turn, so reads keep serving the previous
consistent dataset until the new one is fully validated.

`RREPLSYNC` and `RREPLEND` are internal Rillcache commands. They are listed by
`COMMAND` so ACL authors can grant or deny them, but they are not part of the
Redis/Valkey command surface and no native replica ever sends them.

## Reported fields

`INFO replication` is included in `INFO all`. A master reports:

```text
# Replication
role:master
connected_slaves:<n>
slave0:ip=<peer-ip>,port=<announced-port>,state=online,offset=<stream-bytes-sent>,lag=0
master_failover_state:no-failover
master_replid:<40 hex characters>
master_repl_offset:<stream bytes since this process started>
repl_backlog_active:0
repl_backlog_size:0
repl_backlog_first_byte_offset:0
repl_backlog_histlen:0
```

A configured replica reports:

```text
# Replication
role:slave
master_host:<host>
master_port:<port>
master_link_status:up|down
master_last_io_seconds_ago:<seconds>
master_sync_in_progress:0|1
slave_read_only:1
slave_priority:100
slave_repl_offset:<last applied stream offset>
master_replid:<primary replid, empty before the first sync>
master_repl_offset:<last applied stream offset>
master_sync_last_error:<one-line reason>   # only while the last attempt failed
```

`ROLE` returns `["master", offset, [[ip, port, offset], ...]]` for a primary and
`["slave", host, port, state, offset]` for a replica. The replica state is
`connected`, `connecting`, `sync` or `down`.

The offset is the number of live-stream bytes this process has published or
applied. It is **not** a Redis replication offset: snapshot bytes are not
counted, there is no backlog to seek into, and an offset is only meaningful
within one primary/replica pair. `lag` is always `0` because no replica
acknowledgement is tracked: `slaveN:offset` is the number of stream bytes already
queued to that replica, which is an upper bound on what it has applied. `WAIT`
returns `min(requested, connected replicas)` without blocking because there is no
acknowledgement; it is a connected-replica lower bound, not a durability claim.

## Read-only enforcement

Once an upstream is configured, client writes are rejected before dispatch with
the standard error:

```text
-READONLY You can't write against a read only replica.
```

The rejection covers every write command, including writes queued inside
`MULTI`/`EXEC`. Keyspace-neutral session commands (`PING`, `AUTH`, `HELLO`,
`CLIENT`, `SUBSCRIBE`, `INFO`, `ROLE`, `REPLICAOF NO ONE`, ...) continue to work.
The replication applier itself bypasses the gate; no client can.

A replica never forks, starts a second data owner, or opens the primary's journal.

## Failure behaviour

- **Link drops:** the replica reports `master_link_status:down`, keeps the last
  consistent dataset readable, grows a bounded exponential backoff (100 ms up to
  2 s) and retries a **fresh full resynchronisation**. There is no partial resync.
- **Snapshot failure or rejection:** the staging dataset is discarded, the
  previous dataset stays published, the reason is reported in
  `master_sync_last_error`, and the replica retries with backoff.
- **Replica restarts:** `REPLICAOF` is a runtime command; it is not persisted, so
  a restarted replica starts as a standalone master over whatever its own local
  journal contains. Re-attach it explicitly.
- **Primary restart:** the new primary has a new `master_replid` and offset
  origin. A replica that re-attaches receives a fresh full snapshot; if the
  primary recovered from its own journal the snapshot reflects that journal.
- **No silent promotion.** If the primary disappears, a replica stays a read-only
  replica serving the last consistent data. Promotion is the explicit
  `REPLICAOF NO ONE` operator decision; there is no election, no fencing and no
  split-brain protection beyond the single-writer rule.

## Replica readiness probe

A disconnecting or restarting replica keeps answering `PING` and keeps serving
its last dataset to clients that are still connected; after a restart it starts
as a standalone primary until `REPLICAOF` is reissued. A PING-only probe
therefore cannot distinguish a writable standalone master, a replica still
loading its first snapshot and a replica whose link dropped from a healthy
replica-only read pool.

`--healthcheck HOST:PORT` (or `--healthcheck-unixsocket PATH` on Unix) with
`--healthcheck-require-replica` performs the ordinary PING probe and then
queries `INFO replication` under the same one-second deadline and 16 KiB / 32
byte RESP2 bulk bounds. It succeeds only when the reply reports exactly one
each of `role:slave`, `master_sync_in_progress:0` and
`master_link_status:up`. Missing, duplicate, conflicting, malformed, truncated,
oversized or ACL-denied status fails closed with a fixed diagnostic that never
echoes peer text or credentials. The default PING-only probe is unchanged.

The minimum ACL for a named probe user is:

```text
user probe on >PASSWORD -@all +ping +info|replication
```

```sh
rillcache --healthcheck 127.0.0.1:6379 --healthcheck-user probe \
  --healthcheck-password-file /run/secrets/probe-password \
  --healthcheck-require-replica
```

With `--healthcheck-require-aof` as well, the probe user also needs
`+info|persistence` (or `+info`). `up` reports an established stream, not zero
replication lag, read-your-writes or promotion readiness: use this probe to
route a replica-only read pool, never as a restart trigger or a failover
mechanism. See the single-node availability statement below.

## Bounds

- **Snapshot limit:** encoding a full snapshot stops when it exceeds the declared
  limit, `--replica-snapshot-max-bytes` (default: 4 × the payload budget plus
  16 MiB, capped at 1 GiB). The replica re-validates the announced stream against
  the same limit while it stages. Exceeding it aborts that resync without
  publishing a partial dataset.
- **Bounded snapshot work:** the key list is materialised once in the owner turn
  that accepts the handshake (like a journal-rewrite start), then at most 64 keys
  are encoded per owner turn and at most 1 MiB per socket poll, so a large
  snapshot never holds the data owner across socket I/O or for an unbounded
  encode.
- **Replica budget:** the replica must have a payload budget
  (`--max-data-bytes`) at least as large as the primary's dataset. A snapshot
  that would exceed it is refused rather than installed, so local eviction can
  never drop replicated keys and quietly diverge from the primary.
- **Expiry:** absolute deadlines travel in the stream, so each side expires the
  same keys independently; the primary's active reaper does not need to send a
  separate `DEL` for a key whose deadline has passed.
- **Per-replica sink:** 1024 queued stream chunks of at most 16 KiB (16 MiB) plus
  one 64 KiB output chunk. A replica that cannot keep up loses its sink and is
  disconnected; it then full-resynchronises instead of silently missing writes.
- **Write stall:** an existing connection-level write-stall deadline
  (`--write-stall-timeout-ms`) also applies to a replica that stops reading.
- **Joined shutdown:** one joined replication worker thread owns the outbound
  link. Shutdown closes it within one read-slice (20 ms) and joins the thread
  before the process exits; a stalled owner turns into a bounded 5 s bridge
  timeout instead of an unbounded wait.
- **Staging memory:** a resync builds the new dataset in a staging copy while
  still serving the previous one, so a replica can hold up to twice its payload
  budget plus the bounded stream buffers during that window. Size
  `--memory-bound-bytes`/headroom for that peak on a replica.
- **Outbound TLS handshake:** a 2-second bound covers connect and the TLS 1.3
  handshake, which must complete before `AUTH` or `RREPLSYNC`. The handshake is
  polled in 20 ms slices so shutdown or `REPLICAOF NO ONE` interrupts it. A
  configured trust-root file is a bounded PEM bundle (at most 1 MiB and 128
  certificates); invalid or unreadable files fail startup and `--check-config`.
  TLS 1.2, client certificates, SNI selection beyond the verified upstream name
  and plaintext fallback are excluded.
- **Cost when unused:** no write-path capture, sink bookkeeping or thread work is
  performed until a replica attaches or an upstream is configured.

## Security notes

- **Outbound credentials:** `--masterauth`/`--masterauth-file` are only used for
  the outbound `AUTH`, are redacted from `Debug`/startup output, and are never
  logged. Prefer `--masterauth-file` so the password is not in the process args.
- **Inbound snapshot exposure:** `RREPLSYNC` is a normal ACL-gated command. A
  primary that requires authentication will never serve a snapshot to an
  unauthenticated connection; the replica reports the `NOAUTH` failure and keeps
  retrying with backoff.
- **Transport verification:** `--replica-tls-ca-file PATH` enables TLS 1.3 with
  explicit PEM trust roots; `--replica-tls-server-name NAME` overrides the
  verified identity, otherwise the `REPLICAOF` host is used. Verification
  completes before `AUTH`/`RREPLSYNC`, errors and reconnects never downgrade to
  plaintext, and diagnostics never include credentials. The primary must expose
  its TLS listener (`--tls-bind`); the plaintext listener, if any, is never used
  by a TLS-configured replica. Client-certificate (mTLS) authentication to the
  primary and TLS 1.2 remain excluded.
- **Replica read-only:** the replica rejects client writes, so an operator cannot
  accidentally create a diverging second writer through a normal client.
- **Staleness:** a replica can serve stale data after a link failure. Clients that
  need read-your-writes must read from the primary.
- **No acknowledgement or quorum:** an acknowledged write on the primary is not
  acknowledged by any replica. A primary crash can lose writes that the replica
  had already received, and a replica crash loses nothing that the primary's
  journal holds.
- **Chained replicas are refused** to keep fan-out and acknowledgement-free
  staleness bounded.

## Command boundary

| Probe | Result |
| --- | --- |
| `REPLICAOF <host> <port>`, `SLAVEOF <host> <port>` | `+OK`; the link attempt starts, writes become read-only immediately |
| `REPLICAOF NO ONE`, `SLAVEOF NO ONE` | `+OK`; detach, writable master with the current dataset |
| `REPLICAOF` invalid port / arity | `-ERR Invalid master port` / normal arity error |
| `REPLICAOF` with multi-owner storage | explicit replication-unavailable error |
| `RREPLSYNC <port>` | private handshake; refused when a resync is already in progress or this process is itself a replica |
| `PSYNC replid offset`, `SYNC`, `REPLCONF ...`, `FAILOVER` | replication-unsupported error (RDB transfer, partial resync, acknowledgements and failover remain excluded) |
| `ROLE`, `INFO replication` | documented fields above |
| `WAIT numreplicas timeout` | `min(numreplicas, connected replicas)`; never blocks |
| `WAITAOF` | local journal state only; replicas are not AOF-acknowledged |

## Evidence

`tests/replication.rs` runs two real server instances in all three execution
modes and covers: full snapshot of every supported type, live stream ordering,
`READONLY` for direct and `MULTI`/`EXEC` writes, `ROLE`/`INFO` transitions,
detach/re-attach, reconnect and full resync after a primary restart, an
append-only primary restarted from its journal, an oversized snapshot that must
not publish a half-loaded dataset, a replica that stops reading and is
disconnected, authenticated handshakes, joined shutdown, authenticated full sync
and reconnect over a TLS-only primary listener, wrong-name and untrusted-CA
failures that keep the previous dataset, a stalled handshake bound, no premature
credentials or plaintext retry, and startup/`--check-config` validation.

`tests/replication_boundary.rs` keeps the excluded mixed-version surface closed
and proves an unconfigured server has no replication state.
`tests/failover_boundary.rs` proves a dead primary is not promoted automatically
and only Sentinel/`FAILOVER` exclusion remains. `scripts/upstream/replication_exclusion.py`
runs pinned Redis and Valkey replicas against a Rillcache primary and records
that they cannot attach: `PSYNC`/`SYNC` are still refused, so no RDB snapshot is
ever produced for a native replica.

## A1 profile decision: bounded replication, no failover

**Decision (post-1.0, issue #962):** the reviewed profile now includes the
single-primary/one-level read-only replica topology described above. The earlier
exclusion decision (2026-11-27) is superseded only for that topology. The
reasons it was excluded — a second writer's consistency problem, a partial
resynchronisation and backlog model, mixed-version interoperability and
acknowledged-write semantics — are addressed by scoping the increment: state-based
full resync, no partial resync, no backlog, no mixed-version peers, no
acknowledgement and no promotion. Failover (A2), Sentinel, Cluster and automatic
promotion remain excluded and are not implied by a working replica link.

Alternatives considered and rejected for this increment: Redis-compatible
`PSYNC`+RDB (mixed-version interop that cannot be verified inside the profile and
would require an RDB writer); a partial-resynchronisation backlog (an unbounded
acknowledgement/offset contract without `REPLCONF ACK`); and a fork-based
snapshot (explicitly forbidden: no second data owner).

Revisit partial resync, backlog, `WAIT` acknowledgement and chained replicas when
a deployment requires them, with a reviewed design and pinned two-end evidence.
Outbound verified TLS 1.3 for the replica link was added separately (issue #984)
without changing the replication protocol.

## Single-node availability and data-loss statement

The primary remains **single-node**: availability is the availability of one
process on one host and disk. A replica provides a warm copy for read scaling and
operator-driven recovery, not automatic high availability.

- **Outage on primary loss:** the service is unavailable for writes until an
  operator restores it or explicitly promotes a replica with `REPLICAOF NO ONE`.
  Promotion is manual; there is no election or fencing. Promoting a replica
  creates a new primary with its own dataset; re-point former readers at it.
- **Recovery point:** with an attached replica the warm copy trails the primary
  by the stream in flight and by whatever the bounded sink had not yet delivered;
  that gap is not tracked as an acknowledgement. The journal archive remains the
  verified recovery point for acknowledged writes (`appendfsync always`).
- **In-flight and client-visible effects:** connections drop, unacknowledged
  commands may or may not be present after restart, and clients must reconnect
  and retry according to their own contract. A replica may serve stale reads
  until it re-synchronises.
- **Prohibited deployments:** two independent instances behind one address,
  proxy or load balancer are not replication and will serve divergent data; a
  replica is not a load-balanced primary. A shared or network filesystem is
  unsupported (no distributed lease).

Operational requirements that follow: liveness/readiness probes
(`--healthcheck`; use `--healthcheck-require-replica` for a replica-only read
pool), monitoring of `master_link_status`/`slave_repl_offset` and
`aof_last_write_status`/`aof_last_bgrewrite_status`, off-host retention of
verified archives and their rollback anchors, and a tested restore or promotion
on the deployment's own hardware.
