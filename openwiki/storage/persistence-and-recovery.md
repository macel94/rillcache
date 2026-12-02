---
type: storage
title: Persistence and recovery
description: How Rillcache’s append-only journal records and authenticates mutations, acknowledges fsync policies, rewrites cooperatively, and supports tested offline recovery with explicit durability exclusions.
tags: [persistence, journal, aof, recovery, fsync, rewrite, checksum, hmac, backup]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T21:01:29.744Z
sources:
  - id: openwiki-source-00dcc6b01295d2c14ac718cc
    resource: repo://ci/upgrade-pins.json
  - id: openwiki-source-305ffd806180900c66f1a2a1
    resource: repo://docs/availability.md
  - id: openwiki-source-22a3c0b93000f81a593a9bcb
    resource: repo://docs/durability-benchmarks.md
  - id: openwiki-source-333ab6197d938918b7da1534
    resource: repo://docs/migration.md
  - id: openwiki-source-0117ac68a72ed7ce495ae997
    resource: repo://docs/persistence.md
  - id: openwiki-source-1f6f7a7ec2db791c07d6d0cd
    resource: repo://docs/recovery-matrix.md
  - id: openwiki-source-fa043690383fe9ca182e8cdf
    resource: repo://docs/runbooks/single-node-recovery.md
  - id: openwiki-source-a8bebf0f03c812b0d5f9466c
    resource: repo://scripts/availability_drills.py
  - id: openwiki-source-42a59452d704ac0058be5dab
    resource: repo://scripts/durability_measure.py
  - id: openwiki-source-a5f3190cc60ab94a8c1b8e8d
    resource: repo://scripts/test_durability_measure.py
  - id: openwiki-source-6c57ef3ba5b213ea200e8af5
    resource: repo://scripts/test_upgrade_drill.py
  - id: openwiki-source-904e055a27343805e2d1f496
    resource: repo://scripts/upgrade_drill.py
  - id: openwiki-source-06147ad000681154d8484755
    resource: repo://src/bin/rillcache-backup.rs
  - id: openwiki-source-0aecc4968a71a15f9a33c246
    resource: repo://src/bin/rillcache-migrate.rs
  - id: openwiki-source-39b0609b5d3153459fb6d632
    resource: repo://src/engine/bridge.rs
  - id: openwiki-source-48c84a451bc541a1bb256a33
    resource: repo://src/engine/discovery/mod.rs
  - id: openwiki-source-350cb0ce838ab0c30fe785a9
    resource: repo://src/engine/journal.rs
  - id: openwiki-source-b55a21a31ede1b56cd31a6a6
    resource: repo://src/main.rs
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-b1be8acd2f4b97e423f508b8
    resource: repo://tests/aof_anchor.rs
  - id: openwiki-source-6be4dd06ef77ae421ad852ae
    resource: repo://tests/aof_backup.rs
  - id: openwiki-source-2f9c767bcfca953553c05d19
    resource: repo://tests/durability_crash.rs
  - id: openwiki-source-e1b9a63022b9e84ddc8bdf84
    resource: repo://tests/durability_faults.rs
  - id: openwiki-source-f5087e9b0873aef8436f7104
    resource: repo://tests/journal_ownership.rs
  - id: openwiki-source-d4b4ad215d050ffc0500a833
    resource: repo://tests/journal_rewrite_pause.rs
  - id: openwiki-source-4a20a701ca5a8f135e07d2be
    resource: repo://tests/migration.rs
  - id: openwiki-source-e7135c9351944d256035411e
    resource: repo://tests/persistence.rs
  - id: openwiki-source-2fff72c1c0d14bf29553fcc9
    resource: repo://tests/recovery_matrix_contract.rs
  - id: openwiki-source-c128690f9a8a3704b0b700fb
    resource: repo://tests/waitaof.rs
  - id: openwiki-source-ffeb9f2d8f9cde98f744eef4
    resource: repo://tests/xadd_journal_delta.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T21:01:29.744Z" }
---

# Persistence and recovery

Rillcache’s optional append-only journal is a recovery mechanism for supported
keyspace mutations, not an RDB format or a complete Redis durability
implementation. It stores RESP2 command arrays that rebuild final state, verifies
framing before replay, and refuses to acknowledge an append or sync failure. It
has no replication, failover, native RDB, interoperable multipart AOF or
point-in-time recovery. The journal is therefore a single-process recovery log,
not the database’s authoritative write transaction: the in-memory mutation can
exist before its journal record is accepted, and only the command reply’s
configured append/fsync result tells the caller whether persistence was
acknowledged. If that result fails, the current process keeps the mutation but
returns an append-only error and latches later journal writes; a restart recovers
only the verified journal prefix.

## Configuration and ownership

```sh
rillcache \
  --appendonly yes \
  --dir /data \
  --appendfilename appendonly.aof \
  --appendfsync everysec
```

| Option | Values | Default |
| --- | --- | --- |
| `--appendonly` | `yes`, `no` | `no` |
| `--dir` | Existing directory | `.` |
| `--appendfilename` | Basename without path separators | `appendonly.aof` |
| `--appendfsync` | `always`, `everysec`, `no` | `everysec` |
| `--aof-hmac-key-file` | 16–1024-byte key file | Off |
| `--aof-hmac-migrate` | Seal an existing journal once | Off |
| `--aof-anchor-file` | External authenticated rollback anchor | Off |

`appendonly` and `appendfilename` are startup-only. `appendfsync` is the live
setting changed by `CONFIG SET`; leaving `no` first synchronises records already
handed to the OS, and a failed update keeps the old policy. The journal and
`<appendfilename>.lock` are owner-only on Unix. The lock records the PID and
Linux kernel start time, rejects a live second owner, and reclaims a stale lock
only after the owner has gone or its PID has been reused. On platforms without
that process-identity source, an existing lock fails closed. It is a local
advisory lock, not a shared-filesystem lease; network and shared filesystems are
unsupported. This is a **single-process, single-writer** boundary: one server owns
the journal, and backup or restore tools must acquire or respect that ownership
before reading or publishing it. There is no distributed lease, replica writer,
quorum or failover path. A stale or unreadable lock is not guessed away; the
server fails closed so an operator can verify that the previous process is gone.

The journal follows the storage-owner boundary rather than bypassing it. External
work is admitted through the bounded bridge, while each owner keeps its data on
its executor; replayed entries are moved into the owners before listeners serve
clients. A mutating command executes and captures its changed keys on that owner,
then appends the resulting RESP rebuild while the mutation turn is still ordered.
If the append fails, the command's in-memory effect is not rolled back: its reply
becomes an append-only error and the journal's failed latch rejects later journal
writes. This prevents a caller from mistaking an in-memory success for a durable
one, but it does not provide a transaction across multiple storage owners.

## Capture and journal format

The journal is a plain sequence of RESP2 command arrays. For changed keys it
normally emits `DEL` followed by a deterministic rebuild with `SET`, `RPUSH`,
`SADD`, `HSET`, `ZADD` and `XADD`; surviving TTLs use absolute `PEXPIREAT`
deadlines. A plain `XADD` can use a per-entry journal delta, while other stream
mutations may require a complete stream rebuild. Stream IDs, group cursors,
consumer objects, pending-entry ownership, delivery counts and delivery times are
rebuilt. Namespaced `ECHO` records restore consumer activity timestamps without
changing ordinary data semantics.

```mermaid
sequenceDiagram
    participant Client
    participant Executor
    participant Store
    participant Journal
    Client->>Executor: mutating command
    Executor->>Store: execute and capture final state in order
    Executor->>Journal: append RESP rebuild and integrity markers
    alt always: append and sync succeed
        Journal-->>Executor: fsync acknowledgement
        Executor-->>Client: success reply
    else everysec or no: append succeeds
        Journal-->>Executor: OS write accepted
        Executor-->>Client: success reply
    else append or required sync fails
        Journal-->>Executor: error and failed latch
        Executor-->>Client: append-only error
    end
```
Caption: Publication of a successful mutation reply follows the configured append and fsync acknowledgement; a failure latches the journal.

Mutation, state capture and append run in exclusive transaction order. A bounded
ordered mutation history of 65,536 entries supplies changed keys; overflow falls
back to `FLUSHALL` plus a complete deterministic snapshot. Failed or
non-mutating commands append nothing, and `MULTI`/`EXEC` captures final batch
state. A mutation can already be present in memory when its append fails, but the
journal latches failed so later writes cannot be mistaken for durable writes.

TTL state is stored as an absolute Unix-epoch-millisecond deadline and replay
uses the host wall clock. A backward clock step can therefore make an unobserved
expired key live again; keep clocks synchronised when relying on expiry.

## Integrity, authentication and rollback anchors

Each newly written transaction is followed by a RESP `ECHO` CRC32 marker carrying
its byte length and digest. A checksum header identifies the segment. Legacy
RESP-only journals remain readable and begin checksummed framing on the next
append; rewriting compacts them into a checksummed snapshot. CRC32 detects
accidental corruption, not an editor that recomputes the checksum.

With `--aof-hmac-key-file`, an HMAC-SHA256 chain authenticates transaction content
and order. The key is loaded once, accepts 16–1024 bytes after one final LF/CRLF
is stripped, is not exposed through `CONFIG GET` or `INFO`, and does not encrypt
the plain RESP file. Enabling it on an existing journal requires
`--aof-hmac-migrate`, which validates the existing checksummed prefix, seals it,
and syncs it before serving clients. Without a trusted authentication anchor,
startup fails closed rather than silently sealing an untrusted prefix.

`rillcache-backup anchor` records a verified byte length and chain tag in a
separately MACed, owner-only file. Starting with `--aof-anchor-file` rejects a
journal shorter than the pinned boundary or with a different chain tag; growth
beyond it is normal. The server never rewrites the anchor, so a rewrite requires
an explicit new anchor. Keep it outside the data volume: replacing both journal
and anchor defeats rollback detection. HMAC and anchors provide no
confidentiality, live keyring or online key rotation.

```mermaid
flowchart LR
    Key[HMAC key] --> Chain[Authenticated journal chain]
    Chain --> Boundary[Verified byte boundary and chain tag]
    Boundary --> Anchor[External MACed rollback anchor]
    Anchor --> Check[Startup rejects rollback or tag mismatch]
    Boundary --> Growth[Journal may grow beyond anchor]
    Growth --> Chain
```
Caption: The anchor pins one authenticated prefix while allowing the journal to grow; replacing or shortening that prefix fails closed.

## Acknowledgement and shutdown

| Policy | Meaning of a successful mutation reply |
| --- | --- |
| `always` | Append and `sync_data` complete before the reply. |
| `everysec` | The record is written immediately; maintenance syncs about once per second, so a crash can lose the recent unsynced window. |
| `no` | The record is handed to the OS without explicit fsync; orderly shutdown or the OS provides durability. |

An append or fsync failure changes the reply to an append-only error and latches
the journal failed. `SHUTDOWN` and orderly process shutdown flush the journal.
Signal handling stops listener admission, joins workers and flushes under the
configured 25-second default deadline (bounded by the startup option), but does
not guarantee draining idle or incomplete clients, blocked commands, or replies
exceeding that deadline. Forced termination can lose the unsynced tail.
`WAITAOF numlocal numreplicas timeout` accepts at most one local acknowledgement:
with AOF enabled, `numlocal=1` synchronously flushes and returns `(1, 0)`; replica
acknowledgements are always zero because this standalone server has no replicas.
A positive replica wait therefore returns zero after its timeout, while requesting
a local acknowledgement with AOF disabled is an error. `tests/waitaof.rs` covers
these results in the local, one-worker and four-worker modes.

## Startup replay and torn tails

Replay runs into a fresh store before the listener accepts clients. Validation and
replay are sequential; unknown or failing commands, malformed RESP, a complete
checksum mismatch, a malformed authentication marker, allocation/payload-limit
exhaustion or a rollback-anchor violation fails startup with an offset or error.
A corrupt middle section is never skipped. Only a torn final transaction or
integrity tail is truncated to the previous verified boundary.

```mermaid
flowchart TD
    Open[Open journal and ownership lock] --> Checks[Verify checksum groups]
    Checks --> Auth[Verify HMAC chain when configured]
    Auth --> Record{Complete valid record?}
    Record -->|yes| Execute[Execute command implementation]
    Execute --> Error{Command returned an error?}
    Error -->|yes| Fail[Fail startup with byte offset]
    Error -->|no| Record
    Record -->|torn final group only| Trim[Truncate to previous verified boundary]
    Trim --> Append[Position file for append]
    Record -->|end of file| Append
    Record -->|malformed or complete mismatch| Fail
```
Caption: Startup validates integrity before replaying complete journal commands.

## Cooperative rewrite

`BGREWRITEAOF` and automatic rewrite create a compact full-state snapshot without
fork or copy-on-write:

```mermaid
flowchart TD
    Trigger[BGREWRITEAOF or rewrite threshold] --> Keys[Materialise live key names]
    Keys --> Temp[Create mode-0600 temporary journal]
    Temp --> Slice[Encode bounded key slice]
    Slice --> More{All keys encoded?}
    More -->|no| Slice
    More -->|yes| Snapshot[Sync snapshot outside exclusive gate]
    Snapshot --> Reconcile[Encode residual changes]
    Reconcile --> Gate[Short gate appends and commits]
    Gate --> Publish[Sync, rename and reopen replacement]
    Temp -->|write or sync failure| Keep[Remove temporary file and keep live journal]
```
Caption: Rewrite slices snapshot work, reconciles concurrent changes, then atomically publishes it.

The maintenance loop encodes at most 512 keys or 1 MiB per slice and serves
commands between slices. The final round re-encodes keys changed during the
snapshot as whole values; the short commit gate appends residual state, syncs,
renames and reopens the replacement. A crash before rename leaves the old
journal. A rewrite failure removes the temporary file and leaves the live journal
serving reads and writes. Automatic rewrite requires both
`auto-aof-rewrite-min-size` (default 64 MiB) and growth percentage (default 100%;
zero disables it); the maintenance loop checks about every 100 ms. Start pause
and total completion time scale with key count. The accepted pause tests are
workload and host bounds, not capacity promises.

## Offline backup and restore

`rillcache-backup` supports `create`, `verify`, `restore` and `anchor`:

```text
rillcache-backup create --dir /data --output /backups/rillcache.rcb
rillcache-backup verify --input /backups/rillcache.rcb
rillcache-backup restore --input /backups/rillcache.rcb --dir /restore
rillcache-backup anchor --dir /data --filename appendonly.aof \
  --aof-hmac-key-file /run/secrets/rillcache-aof.key --output /run/anchors/aof.anchor
```

This is a quiescent offline copy. `create` takes the normal ownership lock,
validates and replays the source, forces a journal sync, and refuses a live
writer. Unlike normal server startup, the backup-source open path does not repair
a torn source tail: a partial final integrity group fails the backup rather than
silently producing a shorter archive. The versioned archive stores the AOF as one
RESP byte stream with an outer length and CRC32; the implementation copies it in
1 MiB buffers, enforces a 16 GiB limit, and uses a mode-0600 temporary file.
`verify` and `restore` validate the archive and replay a staged journal; they
reject a torn archive that would be shortened by recovery. `restore` publishes
only when the destination journal and lock do not already exist, never overwrites
an existing output, and uses an atomic same-filesystem publication.
Authenticated journals require the matching key for HMAC validation. This is not
online backup, retention automation, replication-based snapshotting or
point-in-time recovery.

## Upgrade, rollback and restore-drill boundaries

The operational procedure is the [single-node recovery runbook](../../docs/runbooks/single-node-recovery.md): it covers process restart, host loss, torn tails, disk-full handling and occupied restore destinations. Those scenarios are deliberately single-node boundaries: there is no replica promotion, quorum, fencing or reconciliation, and a lost host is recovered only from a verified archive.

The repository also contains an isolated exact-binary upgrade drill, but it is
evidence for one pinned pair rather than a compatibility promise. The current
pin compares the immutable `v0.1.0` commit
`87752f3424730c7794191b964191f65c4c3a1198` with `HEAD`; its declared expectation
is that the baseline binary serves the upgraded journal and that a failed upgrade
leaves the preserved baseline journal and archive restorable by the baseline
binary. The drill records binary digests, state including absolute TTLs and
accounting, upgrade and downgrade outcomes, and rollback timings. It preserves
the baseline journal before the upgrade, kills the new binary after a write to
exercise interruption, and rolls back by restoring the preserved archive into a
new isolated directory. It does not establish support for arbitrary version
skew, nor does it overwrite the preserved recovery artefacts.

```mermaid
flowchart TD
    Pin[Read immutable old commit and current binary pin] --> Baseline[Write and validate baseline state]
    Baseline --> Preserve[Preserve journal and verified archive]
    Preserve --> Upgrade[Open with new binary and compare state]
    Upgrade --> Downgrade[Reopen upgraded journal with pinned baseline]
    Upgrade --> Failure[Kill interrupted upgrade]
    Failure --> Check[Verify preserved baseline artefacts remain usable]
    Preserve --> Rollback[Restore archive into new empty directory]
    Rollback --> Validate[Start isolated instance and validate state and TTLs]
```
Caption: The pinned upgrade drill separates upgrade evidence from the traffic-cutover rollback path.

For an operational rollback, remove the endpoint from health routing, stop or
quiesce the writer, and keep the newer journal, configuration and credentials.
Verify the selected archive, restore it into a new empty directory, and start the
matching binary with the matching journal basename, HMAC settings and resource
limits. On an isolated endpoint, validate key values, key count, absolute expiry
deadlines and logical payload accounting before traffic cutover; confirm that a
post-checkpoint write is absent. A restored archive represents its quiescent
checkpoint, so later acknowledged writes are outside its recovery point.

The repository's single-node availability contract records measured drill results
for one candidate, host and dataset: restart replay, `SIGKILL` recovery and local
archive restore are examples of server-side timing observations, not guaranteed
RTOs. Its availability drills distinguish `always` zero-loss process-kill evidence
from the policy-described `everysec` loss window and the unbounded `no` policy;
`SIGKILL` retains the page cache and therefore does not model host or power loss.
`SKIP` means the required privilege was unavailable and never counts as a pass.
Archive recovery is offline, single-node recovery from the newest verified archive;
it is not replication, online backup, failover or point-in-time recovery. The
restore and upgrade drills therefore do not establish deployment RPO, RTO,
power-loss behaviour or production readiness.

## Offline migration from a standard AOF

`rillcache-migrate import` is the supported path for bringing a standard
Redis/Valkey single-file AOF into Rillcache. It is an **offline importer**, not
replication, online backup or point-in-time recovery: it requires the destination
journal's ownership boundary and must not share the directory with a live server.
The output is Rillcache's private journal; a Rillcache journal, RDB file or
multipart/module AOF is not an accepted input format.

```sh
rillcache-migrate import \
  --input /backup/redis-appendonly.aof \
  --dir /var/lib/rillcache
```

The bounded RESP stream accepts database-0 writes, binary values, supported
collections, streams, TTL commands and `SELECT 0`. `MULTI`, `EXEC` and `DISCARD`
are flattened and their writes are applied in input order without transaction
atomicity. Read-only, administrative, scripting and database-wide destructive
commands (`FLUSHALL`, `FLUSHDB`, `SWAPDB`, `MOVE` and `SORT`) are rejected at the
input offset. Other databases, module values, functions, ACLs, configuration and
runtime events are not migrated. Relative TTL commands retain normal replay-time
semantics; absolute `PEXPIREAT` deadlines remain absolute.

```mermaid
flowchart TD
    Input[Open standard RESP AOF] --> Lock[Claim destination journal ownership]
    Lock --> Check[Verify checkpoint prefix CRC]
    Check --> Parse[Parse bounded command frame]
    Parse --> Allowed{Supported DB0 write?}
    Allowed -->|no| Reject[Fail at input offset]
    Allowed -->|yes| Apply[Execute through normal engine]
    Apply --> Sync{Checkpoint threshold or end?}
    Sync -->|no| Parse
    Sync -->|yes| JournalSync[Sync journal and record checkpoint]
    JournalSync --> Parse
    Parse -->|end of input| Finish[Flush journal and publish final checkpoint]
```
Caption: Offline migration validates a resumable input prefix while rebuilding the private destination journal.

A CRC32 checkpoint records the verified input byte prefix, command count, key
count and destination journal length. The importer syncs and atomically replaces
that checkpoint at least every 4,096 applied commands or 4 MiB, truncates an
uncheckpointed destination suffix before resuming, and verifies that the input
prefix still has the recorded CRC. A changed prefix, truncated frame, unsupported
command, replay error or limit exhaustion fails without treating the unverified
suffix as imported. The input is capped at 64 GiB and parser/data limits can be
set with `--max-data-bytes`, `--max-frame-bytes`, `--max-bulk-bytes` and
`--max-arguments`. Validate `DBSIZE` and representative values, expiries and
collection state after import before traffic cutover.

## Focused verification and release boundaries

The persistence tests cover the contracts at their boundaries rather than treating
an append as a transaction rollback. `tests/persistence.rs` exercises replay,
automatic rewrite, append-after-rewrite, collections, expiry and stream state;
`tests/journal_rewrite_pause.rs` checks that `BGREWRITEAOF` reports progress,
serves concurrent writes and preserves those writes in the replacement journal.
`tests/waitaof.rs` verifies that a local AOF acknowledgement forces a sync and
returns `(1, 0)`, while the standalone server always reports zero replica
acknowledgements. `tests/aof_anchor.rs` covers anchor creation, growth beyond a
pinned boundary, rejection of truncation and wrong-key authentication.

The focused fault tests use real filesystem conditions: `ENOSPC` on append and
rewrite, a kernel short write, failed-state latching and an unwritable startup
directory. The mount-backed fault drill is gated by `RILLCACHE_MOUNT_FAULTS=1`
and requires mount privileges; it is a real-storage test, not a simulated error.
Crash tests run the real binary through `SIGKILL` on host-directory and ext4-loop
filesystems, with CRC32 and HMAC framing and `always` and `everysec`. They assert
that `always` recovers every acknowledged write and `everysec` recovers a
contiguous acknowledged prefix. The published 32-cell matrix observed zero lost
acknowledged writes and first `PING` recovery between 21.3 and 30.2 ms on one
development host.

These tests do not turn process-kill evidence into a power-loss guarantee. They do
not establish device-level `EIO`, power loss, block-device rotation, filesystem
corruption, or a crash during fsync. There is no distributed lease, RDB
compatibility, interoperable Redis AOF contract, journal encryption, fork-based
rewrite, online/PITR backup or automatic key rotation/keyring.

The durability harness compares matched `set` workloads for AOF-off, `no`,
`everysec` and `always`, including throughput, batch p99 and `PING` during
rewrite. Its figures are regression evidence for that workload and host, not
capacity promises or absolute SLOs; stream-heavy journal cost is outside those
measurements.

For expiry and collection semantics, see [data model and expiry](data-model-and-expiry.md).
For startup configuration, see [configuration and startup](../operations/configuration-and-startup.md).
For deployment gaps, see [compatibility and production gaps](../boundaries/compatibility-and-production-gaps.md).
