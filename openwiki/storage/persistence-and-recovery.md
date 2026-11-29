---
type: storage
title: Persistence and recovery
description: Append-only journal encoding, authenticated recovery, fsync acknowledgement windows, cooperative rewriting, offline backup and the tested boundaries of filesystem fault handling.
tags: [persistence, journal, aof, recovery, fsync, rewrite, checksum, hmac]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T10:44:47.088Z
sources:
  - id: openwiki-source-0117ac68a72ed7ce495ae997
    resource: repo://docs/persistence.md
  - id: openwiki-source-1f6f7a7ec2db791c07d6d0cd
    resource: repo://docs/recovery-matrix.md
  - id: openwiki-source-06147ad000681154d8484755
    resource: repo://src/bin/rillcache-backup.rs
  - id: openwiki-source-48c84a451bc541a1bb256a33
    resource: repo://src/engine/discovery/mod.rs
  - id: openwiki-source-350cb0ce838ab0c30fe785a9
    resource: repo://src/engine/journal.rs
  - id: openwiki-source-6be4dd06ef77ae421ad852ae
    resource: repo://tests/aof_backup.rs
  - id: openwiki-source-e1b9a63022b9e84ddc8bdf84
    resource: repo://tests/durability_faults.rs
  - id: openwiki-source-2fff72c1c0d14bf29553fcc9
    resource: repo://tests/recovery_matrix_contract.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T10:44:47.088Z" }
---

# Persistence and recovery

Rillcache's optional append-only journal is a recovery mechanism for supported
keyspace mutations, not an RDB format or a complete Redis durability
implementation. It stores RESP2 commands that rebuild final key state, verifies
framing before replay, and exposes failures rather than acknowledging writes that
could not be appended.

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

The journal and its lock are created with owner-only permissions on Unix. A
single-process ownership lock records the PID and Linux kernel start time; a
second live owner is rejected, while a stale lock can be reclaimed only after
its owner is gone or its PID has been reused. This is an advisory local
filesystem lock, not a shared-volume lease. `appendonly` and `appendfilename`
are startup-only; `appendfsync` is the live setting changed by `CONFIG SET`.

## Journal format and mutation capture

The file is a sequence of RESP2 command arrays, rather than Redis multipart AOF.
For each changed key, the journal normally emits `DEL` followed by a deterministic
rebuild using `SET`, `RPUSH`, `SADD`, `HSET`, `ZADD` and `XADD`. It also records
absolute `PEXPIREAT`/`HPEXPIREAT` deadlines, stream IDs and group cursors,
consumer objects and PEL ownership/delivery metadata. Namespaced `ECHO` records
restore consumer seen/active timestamps without affecting compatible readers.

```mermaid
sequenceDiagram
    participant Client
    participant Executor
    participant Data
    participant Journal
    Client->>Executor: mutating command
    Executor->>Data: mark sequence and execute
    Executor->>Data: collect changed keys and final state
    Executor->>Journal: append RESP rebuild plus integrity markers
    alt append succeeds
        Journal-->>Executor: optional fsync complete
        Executor-->>Client: original success reply
    else append or sync fails
        Journal-->>Executor: error and failed latch
        Executor-->>Client: append-only error
    end
```
Caption: A mutation is captured and appended before its success reply is returned.

The executor records a bounded ordered mutation history. After a command it asks
`Data` for keys changed since the command's starting sequence and encodes their
current state while in the owner turn. Failed/non-mutating commands append
nothing; `MULTI`/`EXEC` records the final batch state. If the history overflows,
the next journal transaction is `FLUSHALL` followed by a complete deterministic
snapshot. A mutation may already be present in memory when its append fails, but
that error is not acknowledged as durable and the journal refuses later writes.

## Checksums, authentication and anchors

Each new transaction is followed by a RESP `ECHO` CRC32 marker containing the
transaction byte length and digest. A checksum header identifies the segment;
legacy RESP-only journals remain readable and begin a checksummed segment on the
next append. A complete checksum mismatch is corruption, not a recoverable tail.

With `--aof-hmac-key-file`, an anchor and HMAC-SHA256 chain authenticate
transaction content and order. Enabling authentication on an existing journal
requires the explicit `--aof-hmac-migrate` startup operation, which validates the
existing checksum prefix and synchronises its authentication anchor. The key is
loaded once, is not reported by `CONFIG GET` or `INFO`, and does not encrypt the
plain RESP file.

The external `rillcache-backup anchor` command commits to a verified byte length
and chain tag in a separately MACed, owner-only file. Starting with
`--aof-anchor-file` fails closed if the journal is shorter than, or differs from,
that committed boundary; growth beyond it is normal. The server never rewrites
the anchor. A successful rewrite therefore requires an explicit new anchor.

## Fsync and acknowledgement windows

| Policy | Meaning of a successful mutation reply |
| --- | --- |
| `always` | Journal append and `sync_data` complete before the reply. |
| `everysec` | The record is written immediately; maintenance syncs about once per second, so a crash can lose the recent unsynced window. |
| `no` | The record is handed to the OS without explicit fsync; orderly shutdown or the OS provides durability. |

Leaving `no` for a stronger policy first synchronises previously handed-off
records. A sync or append error latches the journal failed. Orderly shutdown and
`SHUTDOWN` flush the journal; standalone signal handling performs a bounded
worker join and flush, but it is not a full drain of idle clients, blocked
commands or replies that exceed the deadline. `WAITAOF` supports at most one
local acknowledgement and reports zero replicas; it is an error when AOF is
disabled.

## Replay and torn-tail recovery

Replay occurs before the listener accepts clients, into a fresh store:

```mermaid
flowchart TD
    A[Open journal and ownership lock] --> B[Verify checksum groups]
    B --> C[Verify HMAC chain when configured]
    C --> D{Complete and valid record?}
    D -->|yes| E[Execute ordinary command implementation]
    E --> F{Command returned an error?}
    F -->|yes| X[Fail startup with byte offset]
    F -->|no| D
    D -->|torn final group only| G[Truncate to previous verified boundary]
    D -->|malformed or complete mismatch| X
    G --> H[Position file for append]
    D -->|end of file| H
```
Caption: Startup validates integrity before replaying complete journal commands.

The loader reads bounded chunks, restores namespaced consumer activity, and
rejects unknown or failing commands. It truncates only a torn final transaction
or checksum/authentication tail; malformed RESP, a complete checksum mismatch,
a bad authentication marker or a command error fails startup with an offset.
A corrupt middle section is never skipped. Replay limits are applied during
loading, so an over-budget journal fails rather than producing partial data.
Absolute expiry deadlines remain dependent on the host wall clock; there is no
persisted clock high-water mark.

## Cooperative rewrite

`BGREWRITEAOF` and automatic rewrite produce a compact full-state snapshot without
fork or copy-on-write:

<!-- openwiki: mermaid parse failed and this diagram was converted to a text fence so it does not break rendering. Fix the diagram source and restore the mermaid fence. Parser error: Heuristic: a semicolon inside a label breaks rendering; rephrase the label. -->
```text
flowchart TD
    A[BGREWRITEAOF or automatic threshold] --> B[Materialise live key names]
    B --> C[Create mode-0600 temporary journal]
    C --> D[Encode bounded key slices between commands]
    D --> E{All keys encoded?}
    E -->|no| D
    E -->|yes| F[Sync snapshot outside exclusive gate]
    F --> G[Short gate appends residual changes]
    G --> H[Sync, rename and reopen replacement]
    C -->|write or sync failure| I[Remove temporary file; keep live journal]
```
Caption: Rewrite bounds individual maintenance slices while preserving the live journal on failure.

The command materialises the key list, then maintenance encodes at most 512 keys
or 1 MiB per slice. Revisited keys are rebuilt as whole values, avoiding duplicate
collection members. Snapshot sync is outside the exclusive gate; the final
residual append, sync, rename and reopen are short. A crash before rename leaves
the old journal. Automatic rewrite checks about every 100 ms and requires both
`auto-aof-rewrite-min-size` (default 64 MiB) and the growth percentage (default
100%; zero disables it). Start pause scales with key count and total rewrite time
scales with the dataset.

## Offline backup, restore and rollback anchors

The separate `rillcache-backup` binary supports `create`, `verify`, `restore` and
`anchor`:

```text
rillcache-backup create --dir /data --output /backups/rillcache.rcb
rillcache-backup verify --input /backups/rillcache.rcb
rillcache-backup restore --input /backups/rillcache.rcb --dir /restore
rillcache-backup anchor --dir /data --filename appendonly.aof \
  --aof-hmac-key-file /run/secrets/rillcache-aof.key --output /run/anchors/aof.anchor
```

The versioned archive copies the quiescent AOF in 1 MiB chunks with an outer
length and CRC32, a 16 GiB limit, and a mode-0600 temporary file. `create` takes
the normal ownership lock, replays and syncs the source, and refuses a live
writer. `verify` replays it; `restore` validates in a temporary directory and
publishes only when the destination journal and lock do not already exist. The
publish operation refuses to overwrite an existing output. HMAC authentication
of the inner journal is optional but requires `--aof-hmac-key-file`. This is not
online backup, retention, or point-in-time recovery; CRC32 alone is not an
anti-tamper mechanism.

## Observability and tested boundaries

`INFO persistence` reports `aof_enabled`, rewrite progress/phase and counters,
last rewrite and write status, rewrite bytes/timestamps where available, and
current size. RDB, fork, backlog and bio fields are omitted because those
mechanisms are not implemented.

The storage-fault tests use a real size-bounded tmpfs, not injected return values.
They demonstrate filesystem `ENOSPC` on append and rewrite, a kernel short write
that is discarded on restart, failed-state latching, and startup failure for an
unwritable directory. The crash matrix runs the real binary with `SIGKILL` across
host-directory and ext4-loop filesystems, CRC32 and HMAC framing, and `always`
and `everysec`; its published 32 cells lost zero acknowledged writes and reached
`PING` in 21.3–30.2 ms on that development host.

These tests do **not** demonstrate power-loss safety, device-level `EIO`, block
device rotation, filesystem corruption, or a crash during fsync: those require
hardware or block-level fault injection. The SIGKILL result observes the kernel
page cache and must not be presented as a power-cut result. There is no RDB
compatibility, journal encryption, fork rewrite, distributed filesystem lease,
replication, online/PITR backup or encryption key rotation/keyring. HMAC proves
integrity and ordering for the key holder but does not provide confidentiality or
anti-rollback without an externally pinned anchor.

For key expiry and collection semantics, see [data model and expiry](data-model-and-expiry.md).
For deployment gaps, see [compatibility and production gaps](../boundaries/compatibility-and-production-gaps.md).
