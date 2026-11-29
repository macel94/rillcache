---
type: storage
title: Persistence and recovery
description: How the append-only journal captures mutations, acknowledges fsync policies, authenticates startup, rewrites and supports offline recovery, including tested failure and release-acceptance boundaries.
tags: [persistence, journal, aof, recovery, fsync, rewrite, checksum, hmac, backup]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T16:32:45.362Z
sources:
  - id: openwiki-source-22a3c0b93000f81a593a9bcb
    resource: repo://docs/durability-benchmarks.md
  - id: openwiki-source-0117ac68a72ed7ce495ae997
    resource: repo://docs/persistence.md
  - id: openwiki-source-1f6f7a7ec2db791c07d6d0cd
    resource: repo://docs/recovery-matrix.md
  - id: openwiki-source-42a59452d704ac0058be5dab
    resource: repo://scripts/durability_measure.py
  - id: openwiki-source-a5f3190cc60ab94a8c1b8e8d
    resource: repo://scripts/test_durability_measure.py
  - id: openwiki-source-06147ad000681154d8484755
    resource: repo://src/bin/rillcache-backup.rs
  - id: openwiki-source-48c84a451bc541a1bb256a33
    resource: repo://src/engine/discovery/mod.rs
  - id: openwiki-source-350cb0ce838ab0c30fe785a9
    resource: repo://src/engine/journal.rs
  - id: openwiki-source-b1be8acd2f4b97e423f508b8
    resource: repo://tests/aof_anchor.rs
  - id: openwiki-source-6be4dd06ef77ae421ad852ae
    resource: repo://tests/aof_backup.rs
  - id: openwiki-source-2f9c767bcfca953553c05d19
    resource: repo://tests/durability_crash.rs
  - id: openwiki-source-e1b9a63022b9e84ddc8bdf84
    resource: repo://tests/durability_faults.rs
  - id: openwiki-source-2fff72c1c0d14bf29553fcc9
    resource: repo://tests/recovery_matrix_contract.rs
  - id: openwiki-source-ffeb9f2d8f9cde98f744eef4
    resource: repo://tests/xadd_journal_delta.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T16:32:45.362Z" }
---

# Persistence and recovery

Rillcache's optional append-only journal is a recovery mechanism for supported
keyspace mutations, not an RDB format or a complete Redis durability
implementation. It stores RESP2 commands that rebuild final key state, verifies
framing before replay, and refuses to acknowledge an append or sync failure.
There is no replication, fork/COW rewrite, native RDB, journal encryption or
point-in-time recovery.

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

The startup file accepts these journal directives as well as command-line options;
it is a bounded Rillcache configuration format, not full `redis.conf` support.
`appendonly` and `appendfilename` are startup-only. `appendfsync` is the live
setting changed by `CONFIG SET`; changing from `no` first synchronises records
previously handed to the OS, and a failed sync leaves the old policy in place.

The journal and `<appendfilename>.lock` are owner-only on Unix. The lock records
PID and Linux kernel start time: a live second owner is rejected, while a stale
lock can be reclaimed only after the owner is gone or its PID has been reused.
This is a local advisory lock, not a shared-volume lease; network/shared
filesystems are unsupported.

## Capture and journal format

The file is a plain sequence of RESP2 command arrays, not Redis multipart AOF.
For changed keys the journal normally emits `DEL` followed by a deterministic
rebuild using `SET`, `RPUSH`, `SADD`, `HSET`, `ZADD` and `XADD`. A plain `XADD`
uses a journal delta for the appended entry rather than re-encoding the whole
stream, while other state-changing stream operations can still require a full
rebuild. The journal records absolute `PEXPIREAT`/`HPEXPIREAT` deadlines, stream
IDs, group cursors, consumer objects and PEL ownership/delivery metadata.
Namespaced `ECHO` records restore consumer activity timestamps without changing
ordinary data semantics.

```mermaid
sequenceDiagram
    participant Client
    participant Executor
    participant Store
    participant Journal
    Client->>Executor: mutating command
    Executor->>Store: execute and record mutation sequence
    Executor->>Store: collect changed keys and final state
    Executor->>Journal: append RESP rebuild and integrity markers
    alt append and required sync succeed
        Journal-->>Executor: durable boundary available
        Executor-->>Client: original success reply
    else append or sync fails
        Journal-->>Executor: error and failed latch
        Executor-->>Client: append-only error
    end
```
Caption: A mutating command is captured and appended before its successful reply is returned.

With persistence enabled, mutation, state capture and append run in the exclusive
transaction order. A bounded ordered mutation history (65,536 entries) supplies
changed keys; overflow falls back to `FLUSHALL` plus a complete deterministic
snapshot. Failed or non-mutating commands append nothing, and `MULTI`/`EXEC`
records the final batch state. A mutation may already be in memory when its
append fails, but the error is not acknowledged as durable and the journal
latches failed so later writes cannot be mistaken for durable writes.

TTL state is persisted as an absolute Unix-epoch-millisecond deadline. Replay
uses the host wall clock, with no persisted clock high-water mark: a backward
clock step can make an unobserved expired key live again. Keep clocks
synchronised when relying on expiry.

## Integrity, authentication and anchors

Each newly written transaction is followed by a RESP `ECHO` CRC32 marker carrying
its byte length and digest. A checksum header identifies the segment; legacy
RESP-only journals remain readable and begin a checksummed segment on the next
append. A complete checksum mismatch is corruption, not a recoverable tail.
CRC32 detects accidental corruption, not a malicious editor that recomputes it.

With `--aof-hmac-key-file`, an anchor and HMAC-SHA256 chain authenticate
transaction content and order. The key is loaded once, is not exposed through
`CONFIG GET` or `INFO`, and does not encrypt the plain RESP file. Enabling it on
an existing journal requires explicit `--aof-hmac-migrate`, which validates the
existing checksummed prefix and seals it before serving clients. Authentication
without a trusted anchor fails closed rather than silently authenticating an
untrusted prefix.

`rillcache-backup anchor` records a verified byte length and chain tag in a
separately MACed, owner-only file. Starting with `--aof-anchor-file` rejects a
journal shorter than the pinned boundary or with a different chain tag; growth
beyond it is normal. The server never rewrites the anchor. A rewrite therefore
requires an explicit new anchor. Anchors detect rollback of the authenticated
prefix only when kept outside the data volume; they provide neither
confidentiality nor protection when the attacker can replace both journal and
anchor. There is no live keyring or key rotation protocol.

## Acknowledgement and shutdown semantics

| Policy | Meaning of a successful mutation reply |
| --- | --- |
| `always` | Journal append and `sync_data` complete before the reply. |
| `everysec` | The record is written immediately; maintenance syncs about once per second, so a crash can lose the recent unsynced window. |
| `no` | The record is handed to the OS without explicit fsync; orderly shutdown or the OS provides durability. |

An append or fsync failure changes the reply to an append-only error and latches
the journal failed. `SHUTDOWN` and orderly process shutdown flush the journal;
signal handling stops listener admission, joins workers and flushes under a
25-second deadline, but does not guarantee draining idle/incomplete clients,
blocked commands or replies exceeding the deadline. Forced termination can lose
the unsynced tail. `WAITAOF` supports one local acknowledgement and reports zero
replicas; it is an error when AOF is disabled.

## Startup replay and torn tails

Replay runs into a fresh store before the listener accepts clients.

```mermaid
flowchart TD
    Open[Open journal and ownership lock] --> Checks[Verify checksum groups]
    Checks --> Auth[Verify HMAC chain when configured]
    Auth --> Record{Complete valid record?}
    Record -->|yes| Execute[Execute ordinary command implementation]
    Execute --> Error{Command returned an error?}
    Error -->|yes| Fail[Fail startup with byte offset]
    Error -->|no| Record
    Record -->|torn final group only| Trim[Truncate to previous verified boundary]
    Trim --> Append[Position file for append]
    Record -->|end of file| Append
    Record -->|malformed or complete mismatch| Fail
```
Caption: Startup validates integrity before replaying complete journal commands.

The loader reads bounded chunks, restores namespaced consumer activity and rejects
unknown or failing commands. It truncates only a torn final transaction or
checksum/authentication tail. Malformed RESP, a complete checksum mismatch, a
bad authentication marker, a command error or replay budget exhaustion fails
startup; a corrupt middle section is never skipped.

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
    Snapshot --> Gate[Short gate appends residual changes]
    Gate --> Publish[Sync, rename and reopen replacement]
    Temp -->|write or sync failure| Keep[Remove temporary file and keep live journal]
```
Caption: Rewrite slices snapshot work and preserves the live journal when temporary output fails.

Maintenance encodes at most 512 keys or 1 MiB per slice. Snapshot sync occurs
outside the exclusive gate; the final residual append, sync, rename and reopen
are short. A crash before rename leaves the old journal. Automatic rewrite is
checked about every 100 ms and requires both `auto-aof-rewrite-min-size`
(default 64 MiB) and growth percentage (default 100%; zero disables it). Start
pause scales with key count, and total rewrite time scales with the dataset.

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
replays and syncs the source, and refuses a live writer. The versioned archive
stores the AOF in 1 MiB chunks with an outer length and CRC32, has a 16 GiB
limit, and uses a mode-0600 temporary file. `verify` replays it; `restore`
validates in a temporary directory and publishes only when the destination
journal and lock do not already exist. It never overwrites an existing output.
HMAC authentication of the inner journal is optional but requires
`--aof-hmac-key-file`. This is not online backup, retention, replication-based
snapshotting or point-in-time recovery; CRC32 alone is not anti-tamper protection.

## Fault evidence and release boundaries

The focused storage-fault tests use a real size-bounded Linux tmpfs, not injected
return values. They cover filesystem `ENOSPC` on append and rewrite, a kernel
short write that is discarded on restart, failed-state latching and startup
failure for an unwritable directory. The crash tests run the real binary and
`SIGKILL` it across host-directory and ext4-loop filesystems, CRC32 and HMAC
framing, and `always` and `everysec`. They assert that `always` recovers every
acknowledged write, while `everysec` recovers a contiguous acknowledged prefix;
`WAITAOF` acknowledgements are also recovered on the same host. The published
matrix records zero lost acknowledged writes for its tested cells and reached
`PING` in 21.3–30.2 ms on that development host.

These results observe the kernel page cache and are not power-cut evidence. The
tests do not establish device-level `EIO`, power loss, block-device rotation,
filesystem corruption or a crash during fsync; those need hardware or block-level
fault injection. There is no distributed filesystem lease, replication, RDB
compatibility, journal encryption, fork rewrite, online/PITR backup or encryption
key rotation/keyring.

The durability harness measures matched `set` workloads for AOF-off, `no`,
`everysec` and `always`, including throughput, batch p99 and `PING` during
rewrite. The post-#762 hosted cohort measured contention ratios of 0.624, 0.623
and 0.043 respectively, with `always` batch p99 972.167 µs; accepted regression
floors are 0.40, 0.40 and 0.03. These are regression floors for that workload and
host, not capacity promises or absolute SLOs. Stream-heavy journal cost is not
covered by those measurements; plain `XADD` uses a linear per-entry delta, but
other stream mutations may still require a full stream snapshot.

For collection and key-expiry semantics, see [data model and expiry](data-model-and-expiry.md).
For startup configuration, see [configuration and startup](../operations/configuration-and-startup.md).
For deployment gaps, see [compatibility and production gaps](../boundaries/compatibility-and-production-gaps.md).
