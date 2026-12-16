# Append-only persistence and recovery

> **Current scope:** durability completeness is explicitly deferred. The journal
> remains implemented and tested as best-effort, and `SAVE`/`BGSAVE` now write a
> standard RDB snapshot for external backup/loading. Rillcache never loads RDB at
> startup; an explicit offline `rillcache-migrate import-rdb` converts its own
> writer's version 9 export without claiming general Redis RDB compatibility, and
> there are no authenticated journal records, background fork/COW rewrite,
> ENOSPC/soak validation, backup drill, point-in-time recovery or signal-driven
> drain. Do not treat it as a durable system of record.

Rillcache can persist supported keyspace mutations to an append-only command log
and export a standard RDB snapshot on demand. The journal is a real recovery path
with explicit failure semantics. Neither mechanism is a complete Redis durability
implementation: there is no automatic RDB startup loading or general Redis RDB
import (only the explicit offline `import-rdb` writer-subset conversion), no
background/forked AOF rewrite, no
shared-filesystem ownership, no redis.conf integration, and stream consumer
activity is restored only for keyspaces where the server tracks wall-clock activity.

## Configuration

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
| `--appendfilename` | Basename without `/` or `\` | `appendonly.aof` |
| `--appendfsync` | `always`, `everysec`, `no` | `everysec` |
| `--dbfilename` | RDB basename without `/` or `\` | `dump.rdb` |

The log is created with mode `0600` on Unix. The process must be able to read,
write and truncate it at startup. Pointing two server processes at the same file
is protected by a local ownership lock; shared/network filesystem coordination
is unsupported.
`--dir` is also the RDB destination. The scratch container's root filesystem is
read-only, so mount a writable volume at `/data` and add `--dir /data` when
persistence or snapshots are required.

## Runtime configuration visibility

`CONFIG GET appendonly appendfilename appendfsync` (and `CONFIG GET *`) reports
the configured append-only mode, journal basename and live fsync policy:

```text
CONFIG GET append*
1) "appendfilename"
2) "appendonly.aof"
3) "appendfsync"
4) "everysec"
5) "appendonly"
6) "no"
```

`appendfsync` is the only journal setting that can change at runtime:

```text
CONFIG SET appendfsync always
CONFIG SET appendfsync everysec
CONFIG SET appendfsync no
```

The update applies to the open journal immediately and affects subsequent
appends. Switching away from `no` first syncs records that were previously only
written to the operating system, so the stronger policy covers acknowledged
writes already in the file. If that sync fails, the journal is marked failed,
but retains the old policy and does not apply any other settings in the same
`CONFIG SET` command or evict keys under a proposed smaller memory budget.
`appendonly` and `appendfilename` are startup-only and reject
`CONFIG SET` with a visible error. There is no `redis.conf` reload and no
runtime `appendonly yes`/`no` toggle: restart with the desired flags to open,
close or rename the journal. When append-only persistence is disabled the
reported policy is still updated, but it has no effect because no journal exists.

## Standard RDB snapshot export

`SAVE` writes one synchronous snapshot of the live database 0. `BGSAVE` captures
the same point-in-time state, replies `+Background saving started`, and encodes it
on a joined `rillcache-rdb` thread while clients continue to read and write.
`BGSAVE SCHEDULE` may queue one additional snapshot captured by that command and
replies `+Background saving scheduled`; a plain `SAVE` or `BGSAVE` while a
background save is active returns `-ERR Background save already in progress`.
`LASTSAVE` reports the Unix epoch seconds of the last completed save. It starts at
the process start epoch, matching Redis, and is published only after a successful
file replacement.

The destination is `--dir`/`--dbfilename` (`dump.rdb` by default):

```sh
rillcache --dir /data --dbfilename dump.rdb
SAVE
CONFIG GET dir
CONFIG GET dbfilename
```

`CONFIG GET` reports both settings. `CONFIG SET dir|dbfilename` is rejected as
startup-only, and a basename containing `/`, `\`, or equal to `.`/`..` fails
startup validation. The configured directory may be any directory the service
account can write; Rillcache does not create it. `--dir` is shared with the
append-only journal.

### Format and fidelity

The writer declares RDB version **9** (`REDIS0009`, nine header bytes, no newline)
and deliberately uses the long-lived load paths accepted by the pinned Redis
`8.12.2` and Valkey `9.2.2` binaries in `benchmarks/targets.mk`:

| Record | Encoding | Preserved |
| --- | --- | --- |
| Header/data | `SELECTDB 0`, type/opcode bytes, RDB 6/14/32-bit lengths | Database 0 only |
| Strings | `RDB_TYPE_STRING` (0), raw bytes | Binary keys/values, empty strings, integer-looking bytes; no integer- or LZF-encoded rewriting |
| Lists | `RDB_TYPE_LIST` (1), element strings in order | Exact order and empty elements |
| Sets | `RDB_TYPE_SET` (2), members sorted by bytes | Exact members; integer set members are written as their canonical decimal bytes |
| Hashes | `RDB_TYPE_HASH` (4), field/value strings sorted by field | Exact field/value bytes |
| Sorted sets | `RDB_TYPE_ZSET` (3), member plus ASCII score (`254`/`255` for ±infinity) | Members, finite scores round-tripped through shortest decimal text, and infinities |
| Expiry | `EXPIRETIME_MS` (`0xFC`) plus 8-byte little-endian absolute milliseconds | Absolute deadline; keys already expired at capture are omitted |
| Footer | `EOF` (`0xFF`) plus CRC64/Jones of every preceding byte | Fixed-size checksum; no trailing bytes |

The encoder sorts keys and collection members deterministically, so the same live
state produces the same bytes. It does **not** encode streams, stream groups or
pending entries, hash field expiration, modules, functions, ACLs, configuration,
cluster metadata, multiple databases, idle/frequency metadata, LZF compression or
a Redis AOF preamble. When a live value needs an unsupported capability, the whole
command fails closed with a named error and does not publish a lossy file:

```text
-ERR SAVE failed: RDB export does not support stream values; no snapshot was written
-ERR SAVE failed: RDB export does not support hash field expiration; no snapshot was written
-ERR SAVE failed: RDB export does not support NaN sorted-set scores; no snapshot was written
```

This is an export/backup claim only. Rillcache does not load an RDB at startup, so
an RDB file cannot be a second recovery source inside the server. The private
append-only journal remains the server's restart path; a restart replays the
journal independently and may contain a newer value than an earlier external RDB
file. `DUMP`, `RESTORE` and `MIGRATE` remain unsupported and do not reuse this
format.

### Publication and failure behavior

A save never encodes directly over the previous dump:

1. All live entries and absolute expiries are captured under one data borrow.
2. The encoder streams to a mode-`0600` sibling file named
   `dbfilename.tmp.<pid>.<counter>` in the configured directory. The writer
   rejects a snapshot above **4 GiB**, uses checked byte accounting, and never
   allocates from an on-disk length.
3. The file is flushed and `sync_all`-ed, then re-opened and verified for the
   nine-byte header, `EOF` byte, CRC64 and absence of trailing bytes.
4. `rename` publishes the verified file; on Unix a best-effort directory sync
   follows. Only then is `rdb_last_save_time` advanced and
   `rdb_last_bgsave_status` set to `ok`.

If encoding, validation, file creation, write, sync, verification or rename fails,
the temporary file is removed where the filesystem permits, the previous dump is
left untouched, `rdb_last_bgsave_status` becomes `err` for a background attempt,
and the command returns a bounded error. A stale partial temporary file from a
killed process is never loaded or replayed. Concurrent snapshots are serialized
behind one writer lock; only one `SAVE` and at most one scheduled `BGSAVE` writer
may be active. Background writers are tracked and joined during server shutdown.

`BGSAVE` does not fork and does not use copy-on-write. The capture clones live
entries into the writer request, so peak memory is bounded by the live dataset
(which is already bounded by the configured payload budget) plus one snapshot
copy. Duration and throughput scale with that copy and the storage device; the
server serves other clients between those steps, not during the capture borrow.

### INFO persistence

`INFO persistence` reports the RDB state in every mode:

```text
rdb_bgsave_in_progress:0
rdb_last_save_time:1797225600
rdb_last_bgsave_status:ok
rdb_last_bgsave_time_sec:0
rdb_current_bgsave_time_sec:-1
```

`rdb_last_bgsave_status` describes the last background attempt (`ok` by default
before any attempt). `rdb_last_bgsave_time_sec` is omitted before a completed
background attempt; `rdb_current_bgsave_time_sec` is `-1` while idle. These
fields are process-local, use the same wall clock as `LASTSAVE`, and do not claim
a filesystem-to-media durability guarantee.

### Acknowledgment, AOF interaction and multi-owner mode

`SAVE` is synchronous: `+OK` means the temporary file was written, synced,
verified and renamed, but not that the storage device or controller honored its
caches. `BGSAVE` acknowledges only that a background writer started; completion is
visible through `LASTSAVE` and `INFO persistence`. A file is a valid backup only
after a completed status and an independent restore check.

With `appendonly yes`, the snapshot is captured while the same command path holds
the data borrow used for journal capture, so a snapshot cannot contain a
half-applied mutation. The journal remains authoritative for restart and continues
to append after the snapshot; the RDB file is a point-in-time external artifact.
There is no manifest, generation pointer or guarantee that the RDB and AOF end at
the same logical write.

`SHUTDOWN SAVE` performs one synchronous snapshot before flushing the journal and
requesting shutdown on a single-owner deployment. With `--storage-owners` greater
than one, `SAVE`/`BGSAVE` fan out under one fence and gather every owner's live
entries before writing, while `SHUTDOWN SAVE` fails closed with
`-ERR SHUTDOWN SAVE requires one storage owner; run SAVE then SHUTDOWN NOSAVE`
because a per-owner executor cannot safely gather all owners. `BGSAVE` is allowed
inside `MULTI` and runs at `EXEC`; `SAVE` is rejected at queue time with
`-ERR SAVE is not allowed in transactions`.

### Native interoperability

`tests/rdb.rs` writes a snapshot using the server itself, starts the checksum-pinned
Redis and Valkey servers from `benchmarks/targets.mk` with that file as their
dataset, compares `DBSIZE`, sampled `TYPE`/`GET`/`LRANGE`/`HGET`/`ZSCORE` and
`PTTL`, asks the reference to `SAVE`, restarts it from its own dump and compares
again. Hosted `Tests and offline CI` skips the native test when the pinned servers
are absent; the `Build pinned TCP compatibility tools` job in
`upstream-compatibility.yml` builds them and runs the same test with
`RILLCACHE_RDB_INTEROP=require`. A local run can select prebuilt binaries:

```sh
RILLCACHE_RDB_INTEROP=require \
RILLCACHE_REDIS_SERVER=target/competitors/redis-8.12.2/src/redis-server \
RILLCACHE_VALKEY_SERVER=target/competitors/valkey-9.2.2/src/valkey-server \
cargo test --locked --offline --test rdb pinned_reference_servers
```

This evidence covers the declared types and versions. It is not a claim that
arbitrary Redis RDB files, newer type encodings, modules/functions, streams or
multiple databases are accepted. Real `ENOSPC`, a read-only mount, storage-device
`EIO`, power loss and crash injection during rename are not exercised here; the
tested failure paths are a missing directory, a destination that cannot be
replaced, and unsupported-value refusals that leave the previous dump intact.

## Format

The file is a plain sequence of RESP2 command arrays. Each mutating command is
translated into the final state of the keys it changed:

- `DEL key` first, so a type change or deletion is unambiguous;
- `SET key value` for strings;
- chunked `RPUSH`, `SADD`, `HSET`, `ZADD` and per-entry `XADD` for collections
  and streams, in deterministic order;
- `XGROUP CREATE key group id` for stream group IDs;
- an absolute `PEXPIREAT key deadline` for surviving TTLs;
- `FLUSHALL` when the database was cleared or the bounded mutation log overflowed.

This is a Redis-compatible command subset, not a byte-format claim. A real Redis
AOF containing commands this server does not implement fails startup visibly
rather than being silently skipped. Our log has no embedded checksums; corruption
is detected by RESP parsing and command failure. Without an explicit rewrite the
file grows with every write and old records remain as history.

No file is created when `--appendonly no`. ACL users are separate and live in the
ACL file; data persistence never writes passwords.

## Mutation capture

The store records a bounded ordered event log of key mutations (65,536 entries).
After each command, the key's current value is captured while holding the data
lock, and the assembled records are appended in order. With persistence enabled,
commands execute through the exclusive transaction gate, so mutation, capture and
append keep a single global order. This trades throughput for deterministic
replay; persistence mode is not a performance claim.

A command that does not mutate data (for example a failed `SET NX`, an overflowed
`INCR`, or a rejected argument) appends nothing. `MULTI`/`EXEC` captures the final
state after the whole queued batch, not each intermediate command. If the bounded
event log overflows, the server writes `FLUSHALL` followed by a complete snapshot
of every current key, which is expensive but cannot miss a key.

Expiration is persisted as an absolute Unix-epoch-millisecond deadline and
compared with the operating system wall clock. Replay applies the same deadline,
independent of load time. Once an expired key is observed and removed, its `DEL`
is persisted; however, if the clock moves backward before that removal is observed
and recorded, the key can become live again, including after restart. There is no
persisted clock high-water mark or anti-rollback state. Operators should keep the
system clock synchronized and avoid backward steps while using TTLs. Time-zone and
daylight-saving changes do not alter Unix-epoch time and therefore do not affect
TTL deadlines; manual or time-sync-induced system-clock steps can.

## Acknowledgment and fsync policy

- `always`: append and `sync_data` complete before the command's reply is written.
  A successful reply means the records reached the filesystem.
- `everysec`: records are written immediately and fsynced by the maintenance loop
  about once per second. A crash can lose up to roughly one second of acknowledged
  writes and can lose the tail of the last command.
- `no`: records are written to the OS but never explicitly fsynced. Only an orderly
  shutdown (or the OS) provides durability.

The policy can be changed with `CONFIG SET appendfsync` as described above. A
policy change is not a durability guarantee for writes made before the change:
the strongest statement is that records acknowledged under `always` were synced
before their replies, while `everysec` and `no` retain their documented windows.

On orderly shutdown, joined workers drop the store and the journal's `Drop`
performs a final sync/flush. The `SHUTDOWN [NOSAVE|SAVE] [NOW] [FORCE]` command
forces that flush before stopping the accept loop and joining workers, so clients
can request a durable stop over the protocol. `NOSAVE` and `SAVE` are accepted
for client compatibility but neither writes an RDB file; both flush the journal
when append-only persistence is enabled. `NOW`/`FORCE` are no-ops because shutdown
is already immediate, and `ABORT` returns `No shutdown in progress.` because no
delayed shutdown state exists. The standalone binary handles SIGINT/SIGTERM with
worker joins and an explicit journal flush under a 25-second deadline. Signal
shutdown stops listener admission and drains replies for commands already
dispatched, but it is not a full client drain: idle/incomplete clients,
subscriptions, blocked commands and replies that exceed the deadline may be
abandoned. Forced termination can still lose the unsynced tail. `always` is the
only policy that does not depend on a clean process exit for recent acknowledged
writes unless a client sends `SHUTDOWN`.

If an append or fsync fails, the command reply is replaced with
`ERR append-only write failed: ...`, the journal enters a failed state and later
writes fail. The in-memory mutation may already be applied; a restart replays only
complete, checksum-verified transactions. Disk-full, quota and permission errors
are visible rather than silently converted into success.

## Storage faults and acknowledgment

`tests/durability_faults.rs` runs the real binary with its journal directory on
a kernel-enforced, size-bounded tmpfs. Every failure in this section is produced
by the filesystem, not by a fault-injection hook: `write(2)` returns `ENOSPC`, a
large write is truncated by the kernel mid-record, and a rewrite temporary file
runs out of space. The required `Tests and offline CI` graph includes the
`Real storage-fault drill` job (`make test-storage-faults`), so a regression
fails the protected check rather than an optional one.

| Boundary | Fault | Proven contract |
| --- | --- | --- |
| `appendfsync always` append | real `ENOSPC` on the record write | the command replies `-ERR append-only write failed: No space left on device`; `INFO persistence` reports `aof_last_write_status:err`; later mutations are refused with a failed-state error; every previously acknowledged write is recovered after a `SIGKILL` restart and the unacknowledged mutation is absent |
| append, large record | real short write (kernel truncates mid-record) | the multi-key write replies with the `ENOSPC` error; restart truncates the partial record to the last verified boundary, keeps the acknowledged prefix, drops both keys of the torn write, and accepts new writes |
| `BGREWRITEAOF` | real `ENOSPC` while creating/writing the rewrite snapshot | `aof_last_bgrewrite_status:err`, the live journal is byte-identical and keeps serving reads, restart recovers every acknowledged write; a retry after freeing space compacts successfully |
| startup | unwritable data directory (`EACCES`) | startup fails closed with a permission error instead of serving without durability |

Loss-window bounds: with `appendfsync always`, an acknowledged reply is present
after a crash at every boundary above — the harness asserts the recovered
keyspace equals the acknowledged prefix exactly. With `everysec`, the crash
drills in `tests/durability_crash.rs` assert the recovered keys are a contiguous
prefix with no holes; the bound is one fsync interval, and an `ENOSPC` write
failure is never acknowledged. A failed append does leave the mutation in memory
for the current process (the reply is an error and the value is lost on restart);
that applied-but-unacknowledged state is documented, not hidden, and the failed
journal latches so later mutations cannot be mistaken for durable ones.

The fault matrix covers write, short-write, rewrite and startup boundaries. It
does **not** cover device-level `EIO`, power loss, block-device rotation or
filesystem corruption: those need hardware, `dm-error`, or a reviewed FUSE
harness, and no simulated error is presented as device testing. `fsync` failure
shares the latching path with the write failures above but is not separately
injected. Those gaps stay open in the canonical checklist.

## Transaction checksums

Each newly written transaction is followed by a standard RESP `ECHO` checksum
record (CRC32 plus byte length). A format marker identifies the checksummed
segment. Legacy RESP-only journals remain readable and switch to a checksummed
segment on their first new append; rewriting compacts the legacy prefix into one
checksummed snapshot.

At startup, Rillcache verifies each complete checksum group before replaying any
command. Valid-RESP byte corruption in a complete group, including the last
one, fails startup with a checksum mismatch and leaves the journal unchanged.
A torn final transaction/checksum is truncated to the previous verified boundary, so
commands from an incomplete group are never replayed. The `ECHO` markers have no
database effect if the RESP journal is inspected or replayed by another
Redis-compatible server.

CRC32 detects accidental corruption, not a malicious editor that recomputes the
checksum. Optional record authentication, the external rollback anchor and the
encryption-at-rest/key-management contract are described in the next sections.

## Journal authentication

Set `--aof-hmac-key-file PATH` (16..=1024 bytes after stripping one final LF or
CRLF) to authenticate journal transactions with HMAC-SHA256. The server and
backup utility read at most 1027 bytes and reject oversize files rather than
accepting a prefix. The byte limit is not an I/O deadline. The in-repo SHA-256 and HMAC
construction is the same dependency-free code used for audit-line authentication;
the key is loaded once at startup and is not exposed in `CONFIG GET`, `INFO` or
process arguments.

With a key configured on an empty journal, the first append writes an anchor
record and then a keyed hash chain over every following checksum group. On
restart, the complete chain is verified before any command is replayed: a
modified value, a reordered transaction, or a transaction inserted before the
final marker, a malformed marker, or a wrong key fails startup. A crash-torn final unauthenticated group is discarded to the last
verified marker, matching the checksum recovery rule. The marker records are
ordinary RESP `ECHO` commands, so a journal can still be inspected or replayed by
a Redis-compatible tool; without the key they are inert and only CRC32 validation
applies.

Enabling a key on an existing journal requires an explicit one-time startup flag:

```text
rillcache --appendonly yes --dir /data \
  --aof-hmac-key-file /run/secrets/rillcache-aof.key --aof-hmac-migrate
```

`--aof-hmac-migrate` validates the existing checksum groups, seals the entire
current prefix with an anchor, and syncs it before serving clients. Start it only
with the server stopped and the existing file trusted: anything already in the
prefix is authenticated as-is. On every later start, omit the flag; without an
anchor the server fails closed rather than silently sealing an attacker-supplied
file. `--aof-hmac-migrate` without a key, or authentication without
`--appendonly yes`, is rejected.

Authentication covers transaction content, order and the migrated prefix. It does
not provide encryption, key rotation/keyrings, protection from someone who can
replace both the key and the whole journal, or detection of an externally replayed
older complete journal. Bytes after the last durable marker can be removed
exactly like a crash-torn tail, so an attacker can cause suffix data loss;
truncating an older durable transaction is indistinguishable from rollback
without external state.
Keep the key file readable only by the service account with filesystem and
secret-store controls, back it up separately from the journal, and do not remove
the key from a running deployment and then append: those later unauthenticated
writes are discarded by the next authenticated start. `BGREWRITEAOF` writes a
fresh authenticated snapshot when a key is configured.

The offline `rillcache-backup` tool accepts the same `--aof-hmac-key-file` for
`create`, `verify` and `restore`; supply it to authenticate the inner AOF during
archive validation. Without it, backup verification still checks the outer CRC and
checksums but cannot detect keyed modification. `create` refuses a nonempty
journal that has no anchor when a key is supplied; run the server once with
`--aof-hmac-migrate` after stopping it, then stop the server and take the backup.

## Rollback and truncation anchor

The keyed chain proves that the transactions it covers were written by the key
holder and were not edited or reordered. It cannot, by itself, distinguish a
valid journal from an older complete journal that was copied back over it, or
from a durable suffix that was removed before the next start. Detection needs
state outside the journal, so the profile supports an explicit external anchor.

1. Stop the server and verify the journal with the offline tool, which replays
   the authenticated journal under the exclusive ownership lock:

   ```text
   rillcache-backup anchor --dir /data --filename appendonly.aof \
     --aof-hmac-key-file /run/secrets/rillcache-aof.key --output /run/anchors/aof.anchor
   ```

   The tool refuses to overwrite an existing anchor, writes the new file with
   owner-only permissions, and prints the verified byte length and chain tag.
   The anchor commits to the exact authenticated boundary (verified length plus
   the keyed chain tag at that boundary) and is itself MACed under the journal
   key, so it cannot be minted or edited without that key.

2. Pin the anchor outside the data volume: read-only operator storage, a
   configuration management record, or an append-only/WORM bucket. Anyone who can
   rewrite both the journal and the anchor defeats the protection, so treat the
   anchor like a signed release artifact.

3. Start the server with `--aof-anchor-file PATH` (requires
   `--aof-hmac-key-file` and `--appendonly yes`). Startup verification scans the
   authenticated chain as before and additionally requires:

   - an authenticated boundary at exactly the anchored length; a shorter journal
     (rollback, restored older copy, or removed durable suffix) fails closed;
   - the chain tag at that boundary equals the anchored tag; a replaced or
     rewritten journal fails closed;
   - an empty journal with an anchor fails closed.

   Growth beyond the anchored boundary is normal and allowed. A crash-torn tail
   after the anchored boundary is still discarded to the last verified marker.

The anchor is read-only server input: the server never rewrites it, so a clean
shutdown cannot silently bless a rolled-back state. After an approved
`BGREWRITEAOF` (which replaces the chain and therefore invalidates the old
anchor), review the rewrite, remove the old anchor explicitly, and run
`rillcache-backup anchor` again. Every documented rollback drill must supply the
pinned anchor when it restarts the server.

Limits: the anchor protects the authenticated prefix only, does not add
timestamps or replay counters beyond the chain tag, and cannot detect a rollback
that also replaces the pinned anchor. It is not encryption and does not hide
journal content.

## Encryption at rest and key management

Application-level journal encryption is an **explicit exclusion** for this
profile. The journal is plain RESP and stays readable by a Redis-compatible tool
with the key material's cooperation; encryption at rest is delegated to the
platform:

- run the data directory on full-disk or volume encryption (LUKS/dm-crypt,
  cloud volume encryption) whose key is held by the platform, not beside the
  journal; a stolen disk or snapshot then contains ciphertext;
- keep the directory and journal owner-only (`--secure-secret-files` enforces
  this for configured secret files on Unix), and never place the journal, the
  HMAC key and the rollback anchor in one archive or one bucket policy;
- share or network filesystems remain unsupported: there is no distributed
  lease, so a second writer could bypass single-process ownership.

Key custody and rotation:

- the HMAC key is an operator-managed 16..=1024-byte file loaded once at
  startup, readable at most 1027 bytes, never reported by `CONFIG GET`/`INFO`
  and never accepted from a process argument by the documented deployment;
- custody belongs to a secret store or orchestrator that mounts the file
  read-only for the service account; back it up separately from the journal and
  never commit it;
- the server has no keyring, live rotation or key-version negotiation. Rotation
  is an offline procedure: stop the server, take a verified backup, start with
  `BGREWRITEAOF` under the new key after the documented migration review, and
  re-create the rollback anchor; keep the old key until the previous archives
  and anchors are retired. Any rotation without the offline rewrite is refused
  by the chain check rather than silently re-keying.

These controls do not constitute an independent security review, a KMS
integration, key revocation, or confidentiality against a host-level attacker;
those remain open in the readiness checklist.

## Single-process ownership

A journal is owned by exactly one process. Startup claims `<journal>.lock`
(`appendonly.aof.lock`) with an exclusive create containing the owner's PID and
kernel start time; a second server pointed at the same `--dir` fails with
`append-only journal ... is already owned by process N` instead of interleaving
appends. A lock left by a crash is reclaimed only when the recorded process is
gone or its PID has been reused (the start time no longer matches), so a live owner
is never displaced. Clean shutdown removes the lock; the lock is absent when
`--appendonly no`.

This is an **advisory local-filesystem lock**. On Linux the PID plus `/proc`
start-time lets startup reclaim a stale lock after a crash. On platforms without
that process identity source, startup fails closed on any existing lock; after
confirming the old process is gone, an operator removes the stale `.lock` file.
The lock does not coordinate writers on a shared/network filesystem; such a volume
is unsupported and is explicitly excluded by the
[standalone production profile](production-profile.md). Keep journals on local
storage or guarantee single-process access externally.

## Isolated restore drill, RPO/RTO and retention

`scripts/restore_drill.py` is the repeatable D5 drill. `make restore-drill`
builds the server and the offline tool, then runs it; the required `Tests and
offline CI` graph depends on the `Isolated backup/restore drill` job, so a
regression in the procedure fails a protected check. Artifacts retain
`result.json` and `summary.md` for the exact tested head.

The drill performs this sequence with the real binaries:

1. start an isolated source instance (`appendonly yes`, `appendfsync always`) and
   load a deterministic mixed dataset — binary strings, lists, hashes, sets,
   sorted sets, streams with a consumer group, counters and absolute
   `PEXPIREAT` deadlines;
2. snapshot the source exactly: key set, per-key `TYPE`/value bytes,
   `PEXPIRETIME`, `DBSIZE`-equivalent keyspace line and `MEMORY STATS`
   (`keys.count`, `dataset.bytes`);
3. attempt an **online** copy while the source serves and assert that `create`
   is refused and publishes no archive (the exclusion below is enforced, not
   only documented);
4. stop the source cleanly, `create` a quiescent archive, `verify` it, then
   `restore` it into a separate directory and confirm that only the restored
   journal exists (no staging residue) and that the source journal is unchanged;
5. start a second instance **from the restored journal** and compare the exact
   state captured in step 2 — per-key absolute expirations must be identical,
   so TTLs cannot silently reset or drift; `db0:keys`/`expires`/`subexpiry` and
   the payload accounting must match exactly, while the clock-derived `avg_ttl`
   aggregate is accepted only inside a bounded elapsed-time window;
6. repeat for a second and third recovery point (mutations after the previous
   archive) so archives represent distinct points in time;
7. apply the retention rule (keep the newest `--retain` verified archives, delete
   the rest), verify every retained archive, and restore each retained archive
   into its own isolated instance and re-compare the state for that point.

Measured bounds are recorded per run. On the drill job's host and the default
2000-key dataset the components are tens to low hundreds of milliseconds
(`create`, `verify`, `restore`, isolated startup, restore-to-serving); the
artifact contains the exact numbers for the tested head and is the evidence — no
fixed latency promise is implied. Capacity, disk speed and archive size scale
them.

**Recovery point objective (RPO).** The supported procedure is quiescent: stop
the writer, then copy. An acknowledged write is in the journal before its reply
(`appendfsync always`), so a quiescent copy loses **zero acknowledged writes**;
the drill asserts exact equality of the restored state. There is no supported
online copy and no point-in-time recovery: `create` refuses a live writer, the
archive contains only the journal, and there is no history replay from which to
choose an earlier instant. A deployment that needs a smaller window must
schedule a freeze or accept the last archive it took.

**Recovery time objective (RTO).** The measured restore path is
`restore` + isolated startup + validation; validation is mandatory before
traffic because it is what proves the data, TTLs and accounting survived. Treat
the drill's measured restore-to-serving time for the archive size in use as the
planning input, and re-run the drill on the deployment's own hardware and dataset
size before setting an SLO.

**Retention.** Default rule: keep the newest two verified archives per dataset
and delete older ones; the drill proves that the pruned archive is gone, that
every retained archive verifies, and that each retained archive still restores
its own recovery point. Operators must copy retained archives (and the matching
rollback anchors) to storage outside the data volume and its backup domain;
`verify` before every restore, and never treat an unverified archive as a
backup. There is no automatic scheduler, no online rotation and no archive
integrity beyond CRC32 plus the authenticated-journal checks described above.

**Explicit exclusion for online backup and PITR.** The production profile does
not support online copies, incremental backups, replication-based snapshots or
point-in-time recovery. The operational contract is: schedule a bounded freeze,
stop the process cleanly, verify the archive, restore and validate in isolation
before switching traffic, and retain verified archives per the rule above. The
drill asserts the refusal of an online copy so the exclusion cannot silently
regress into an unsafe partial feature.

## Import a standard AOF, the writer's RDB v9 export or a bounded string journal

`rillcache-migrate import` is the supported offline path for a standard
Redis/Valkey single-file AOF. It replays supported database-0 write commands
(strings, hashes, lists, sets, sorted sets, streams, deletes and TTL commands)
through the normal engine, records a CRC-checked resume checkpoint and rejects
read-only, administrative, scripting and `FLUSHALL`/`FLUSHDB`/`SWAPDB`/`MOVE`/
`SORT` commands. The destination journal keeps its exclusive ownership lock, so
a live server cannot share it. The complete procedure, fidelity matrix and
resume semantics are in [offline migration](migration.md).

```sh
rillcache-migrate import --input /backup/appendonly.aof --dir /isolated
rillcache-backup create --dir /isolated --output /checkpoints/import.rcb
rillcache-backup verify --input /checkpoints/import.rcb
```

For a native Rillcache RDB v9 `SAVE`/`BGSAVE` file, the explicit offline
`rillcache-migrate import-rdb --input dump.rdb --dir /isolated` converts only the
writer's DB 0 subset (raw strings, lists, sets, hashes, sorted sets and absolute
millisecond key expiries), skips expired keys, validates header/types/lengths/
duplicates/EOF/CRC64/trailing data, stages a fresh journal and publishes it only
after full validation. It is not an automatic startup path and makes no general
Redis RDB compatibility claim; see
[offline migration](migration.md#convert-a-native-rillcache-rdb-v9-export).

For a deliberately exported DB 0 string dataset only, the legacy
`scripts/import_string_journal.py` converts RESP arrays of bulk strings to a
legacy Rillcache journal. Supply one `SET key value` or
`SET key value PXAT unix-ms` record per exported value; an initial `SELECT 0` is
optional. Use binary bulk strings and absolute expirations. This script does not
extract a snapshot from a running server or read a native multipart AOF, RDB
preamble, other database, transaction, or non-string records. The tool accepts
at most 16 MiB total, 2 MiB per frame and 1 MiB per bulk argument, stages the
complete output beside the target and never overwrites an existing journal.

For either path, use a stopped, empty, trusted staging directory and a local
filesystem that supports the required operations. Keep the source and verified
checkpoint, compare exact keys, values, expirations and counts with the source,
and test recovery before allowing traffic. The destination must not be started
until validation succeeds. Automatic RDB startup loading, general Redis RDB
conversion, live cutover and power-loss durability of publication are not
established by these tools.

## Offline backup and restore

The `rillcache-backup` binary supports a versioned, bounded-memory archive of a
quiescent AOF. Stop the source server first; `create` opens the journal through
the normal exclusive ownership lock, replays it, and forces a journal sync before
copying. A running writer therefore causes backup to fail without publishing an
archive. The archive stores the AOF bytes with their length and CRC32, streams in
1 MiB chunks, and is limited to 16 GiB. The temporary archive is mode 0600 on Unix,
synced, then hard-linked into place without replacing an existing output. If
reusing a filename is refused, choose a new one so the previous checkpoint
remains available for rollback. Pass
`--aof-hmac-key-file` for an authenticated journal; see the authentication section
above. The archive and destination must be on a local filesystem that supports same-directory
hard links and directory fsync; shared/network filesystems are unsupported.

```text
rillcache-backup create --dir /data --output /backups/rillcache-2026-11-07.rcb
rillcache-backup verify --input /backups/rillcache-2026-11-07.rcb --temp-dir /verify-scratch
rillcache-backup restore --input /backups/rillcache-2026-11-07.rcb --dir /restore
```

`--filename` selects the source AOF basename for `create` and the destination
basename for `restore`. They need not match. Set the recovering server's
`appendfilename` to the restored name before starting it; otherwise it may open
or create a different journal. If the source uses non-default `max-data-bytes`,
protocol frame/bulk or argument limits, pass matching
`--max-data-bytes`, `--max-frame-bytes`, `--max-bulk-bytes`, and
`--max-arguments` values to create/verify/restore. If replay exceeds the logical
payload budget, verification and restore fail without publishing a partial
journal. Retry with the source's configured budget if appropriate; this limit
is not an RSS bound. Destination directories must
already exist and the restored AOF and its ownership lock must both be absent.
Restore refuses a lock even if the AOF is missing, without removing the lock.
Use a separate empty directory rather than deleting a lock whose owner has not
been verified. Restore verifies archive
length/CRC and replays a temporary journal before atomically publishing it; it
never overwrites an existing journal. A complete legacy RESP archive restores
byte-for-byte; subsequent appends add CRC-framed records without changing its
legacy prefix. That does not retroactively checksum the prefix or establish
compatibility with older binaries. Use a dedicated offline directory per
restore. If two restore commands target the same empty directory, only one can
publish its journal; inspect the command results before starting a server and
use a new empty directory to inspect the other archive. If source validation
would require truncating an incomplete tail, `create` fails without modifying the source or
publishing an archive. Preserve the original and investigate before choosing
whether to recover a copy with server startup. Both `verify` and `restore` reject an
archive if replay truncates the staged journal, even when the archive's outer
length and CRC match. This is stricter than server startup recovery, which can
retain a valid prefix after a torn write. Start a separate Rillcache instance on the
restored directory to perform the operational restore drill. For authenticated
archives, a wrong-key restore is an error, not a partial restore. The hosted
integration test checks that normal failure in a fresh local destination leaves
no staged journal or lock, then retries with the matching key in the same
directory and reads back the restored value. The archive remains unchanged.
This does not imply cleanup after interruption or filesystem failure.

For regular files, `verify` and `restore` check that the archive file size
matches the header and declared payload before creating a staging file. They
still validate the streamed length, CRC, end of file and journal replay.
Verification stages a temporary copy of the journal payload. Use `verify --temp-dir DIR`
with an existing, trusted writable local directory to select a volume with space
for the payload (up to 16 GiB). Without the option, verify uses the platform
temporary directory. The staged file is created exclusively with mode 0600 on
Unix and is removed on normal success or error when the filesystem permits;
interrupted verification can leave a partial file. The option is not accepted
by `create` or `restore` and does not change restore's publication path.

This is offline copy, not online backup, point-in-time recovery, rotation or
retention. The archive contains only the AOF—not ACL files or server configuration.
The single-node RPO/RTO bound for this path is stated and measured in the
[availability contract](availability.md) and executed by the
[recovery runbook](runbooks/single-node-recovery.md); it is not a service-level
objective. CRC32 detects accidental
corruption but does not authenticate an archive or protect against malicious
modification. Keep archives on trusted storage with separate access controls.

### Drill a rollback to an offline checkpoint

1. On an isolated standalone deployment, quiesce application writes. Before
   stopping the server, record expected binary values, key count, absolute
   expiry deadlines (`PEXPIRETIME`), and logical payload bytes (`INFO memory`,
   `rillcache_payload_bytes`) for the drill's test data. Record the candidate
   digest, shutdown time, and checkpoint boundary. After the server stops, use
   `rillcache-backup create` and `verify` as above; retain the verified archive
   separately from the working journal.
2. Restart the working instance and make a distinct post-checkpoint write.
   Simulate a rollback decision, stop that instance, and retain its journal,
   configuration and credentials. Do not overwrite the newer journal: any
   acknowledged writes made after the checkpoint are absent from the rollback.
3. Restore the checkpoint into a **new, empty** directory. Start the same
   binary with that directory and the matching limits, AOF basename and HMAC
   settings, on an isolated loopback endpoint with no application traffic.
   Check the recorded values, key count, absolute expiry deadlines and logical
   payload bytes, and confirm the post-checkpoint write is absent. If keys
   expired during the drill, check their expected absence instead. Stop and
   investigate on a mismatch; do not switch traffic to an unverified restore.
4. Record the interval of acknowledged writes that the checkpoint cannot
   recover and the time from the rollback decision to verified readiness.
   Preserve both journal generations, the archive and test output per the
   deployment's retention policy, even on failure.

`tests/aof_backup.rs` exercises the same-binary scenario, including refusal to
restore over the newer journal and byte-for-byte preservation of that journal
and the checkpoint archive. It does not measure a deployment's RPO/RTO or
validate a downgrade across binary versions.

## Compaction with BGREWRITEAOF

`BGREWRITEAOF` replaces the log with a compact snapshot of the current keyspace:
`FLUSHALL` followed by every live key's rebuild records. Since the cooperative
rewrite change it is **not** a single blocking pass:

1. The command materialises the key list, creates a mode-0600 temporary file and
   checksum-format header in the journal directory, then replies
   `+Background append only file rewriting started`. No keyspace values are
   encoded under this first pause; it is bounded by the number of key names.
2. The maintenance loop advances one bounded slice per tick (at most 512 keys or
   1 MiB of encoded state). Between slices the server keeps serving commands.
   Every key changed since the previous round is re-encoded as a **whole value**
   (`DEL` plus rebuild), never as the original incremental command, so a key
   visited twice cannot duplicate collection members. An expiry observed and
   removed after a key's snapshot slice is reconciled as a deletion. This does
   not provide a general persisted clock high-water mark.
3. The snapshot is fsynced outside the exclusive gate. A final round re-encodes
   the keys written during that fsync, then a short gate appends the residual,
   fsyncs, renames the temporary file over the journal and reopens it at the
   snapshot end.

`INFO persistence` reports `aof_rewrite_in_progress` while a rewrite is running,
the current `aof_rewrite_phase` (`snapshot`, `reconcile`, `sync`, `commit`, or
`none` when idle), and stable snapshot progress as
`aof_rewrite_keys_done`/`aof_rewrite_keys_total`. Reconciliation keys may be
visited more than once, so the done count deliberately stops at the snapshot
total and does not invent duplicate progress. `aof_rewrite_bytes_written` counts
bytes written to the temporary file, including framing and reconciliation. It
resets to zero when the rewrite finishes or aborts, and is omitted if AOF is
disabled or journal status is unavailable. It does not represent durable bytes
or a completion percentage. `aof_last_rewrite_start_usec` measures the latest
successful rewrite setup in whole microseconds, from starting snapshot key
collection through writing the staging header and initial record. It is omitted
before the first successful setup and excludes later rewrite work and time spent
waiting for the request to reach the owner. `aof_last_rewrite_finish_usec`
measures the latest successful finalization under exclusive data access, from
acquiring that access through encoding remaining changes, syncing and replacing
the journal, and resetting rewrite bookkeeping. It excludes earlier work and
client-observed delays, and is not a pause limit or a standalone fsync measure.
It is omitted before the first success and retained across failed attempts.
`aof_last_bgrewrite_status:ok|err` describes the last completed attempt,
including failure to initialize the staging file. A staging setup failure does
not latch the live append status. A failed final rename before replacement
also leaves the existing journal writable and reports a rewrite error. The
Unix regression tests this with a missing staging filename while its file
handle is still open; it is not evidence of recovery from a storage-device
fault or failure after rename. The final snapshot checksum is written and
synced before the atomic rename. A crash before
the rename leaves the previous journal intact; the temporary file is removed on the
next start and never replayed. Killing the server mid-rewrite keeps every
acknowledged write (covered by `tests/durability_crash.rs`).

Measured on the development host with 64-byte values while a second client kept
writing: the old synchronous pass blocked command service for **130 ms** at 20,000
keys. Across runs, the cooperative rewrite replies in **3.9–5.6 ms** at 5,000
keys and **25.3–32.2 ms** at 40,000 keys (key-list materialisation), keeps the
worst concurrent command stall to **12–48 ms** and **64–130 ms** respectively on
a shared host, encodes **1.6–2.4 ms** per 512-key slice, and completes while
clients are served between slices. The same run
reported `aof_rewrite_keys_done` reaching both snapshot totals and
`aof_rewrite_bytes_written` growing to 708,000 and 5,738,000 bytes across the
`snapshot`, `reconcile`, `sync` and `commit` phases.

**Accepted start-pause SLO:** the start pause materialises one key name per live
key, so it is linear in key count; the accepted bound is **at most 1 s start
pause and at most 1 s worst concurrent command stall for keyspaces up to
1,000,000 keys**, with larger keyspaces explicitly unmeasured.
`tests/journal_rewrite_pause.rs` starts a journaling server, writes 5,000 and then
40,000 keys, issues `BGREWRITEAOF`, keeps a second client writing during the
snapshot and a third measuring `PING` latency, and fails when the start pause, the
worst concurrent stall or either progress counter breaks that budget. Completion
time still scales with the dataset: there is no fork, copy-on-write page sharing,
or incremental generation beyond this. A write storm during the rewrite makes the
reconciliation rounds longer; the slice size bounds each round, not the total.

Automatic rewrite thresholds are configurable at runtime:

```text
CONFIG SET auto-aof-rewrite-percentage 100 auto-aof-rewrite-min-size 67108864
```

`auto-aof-rewrite-percentage` defaults to `100` and `0` disables automatic
rewrites. `auto-aof-rewrite-min-size` defaults to 64 MiB. The maintenance loop
checks the open journal about every 100 ms and starts the same cooperative rewrite
once the file is at least the minimum size and has grown by the configured
percentage over the size recorded at the last rewrite. A successful rewrite resets
that baseline. Rewrites no longer hold the exclusive gate for the whole snapshot;
transaction gate; there is no fork, background progress or incremental rewrite
claim.

## Recovery

At startup the journal is replayed into a fresh, authenticated store before the
listener starts accepting clients:

- a complete prefix of valid commands is executed;
- an incomplete final command (a crash during append) is ignored and the file is
  truncated back to the last complete command;
- malformed RESP, a command that returns an error, or a complete transaction with
  a checksum mismatch fails startup with the byte offset; startup never silently
  skips a corrupt middle section;
- allocation/payload limits apply during replay, so an OOM while loading is a
  startup failure rather than partial data;
- a replayed command may be rejected if it was produced by a newer/unknown command
  set; that is visible corruption for this binary.

Replay is sequential and single-threaded. After replay, the file is positioned for
new appends. Shutdown/reopen is the only supported way to pick up external edits;
do not edit a live file.

For an existing list or hash whose exact prior version is already in the journal,
a successful single-key `LPUSH`, `RPUSH`, `LTRIM`, or `HSET` with no key or field
expiry can append the command rather than the entire collection. A missing or
uncertain prior version, expiry, a command that also evicts another key, or an
unreplayable frame falls back to final-state encoding. The records use existing
RESP commands and the existing integrity framing; rewrite still publishes a
final-state snapshot. This bounds the append amplification of those operations,
not total journal size or rewrite duration under continuous writes.

## Streams limitation

Stream entries, last IDs, consumer-group cursors, **consumer objects and their
pending-entry lists** are rebuilt. The encoder emits `XGROUP CREATECONSUMER` for
every consumer and `XCLAIM ... TIME <delivered-at> RETRYCOUNT <deliveries> JUSTID
FORCE` for every pending id, so PEL owners, delivery counts and delivery
timestamps survive restart.

A pending id can outlive its stream entry after `XDEL` or trimming. During a
snapshot/rewrite the encoder adds a minimal placeholder `XADD` for each such id in
ascending order, claims it into every group that references it, and then `XDEL`s
the placeholder. The stream key and its PEL tombstone remain, so `XPENDING` still
reports the original owner/count/time and `XACK` can remove it; `XLEN`/`XRANGE`
never expose the synthetic payload. This uses ordinary RESP commands, so a
Redis-compatible replay sees the same create/claim/delete sequence.

Consumer last-activity (`seen_at`) is also rebuilt. After the group/consumer/PEL
records the encoder writes one namespaced RESP `ECHO` record per consumer with a
binary length-prefixed key/group/consumer and the absolute millisecond timestamp.
The record is inert for other Redis-compatible readers; Rillcache's replay
intercepts it and sets the existing consumer's `seen_at`. `XINFO CONSUMERS`
`idle`/`inactive` therefore keep counting from the original activity time,
including downtime, instead of resetting at replay. The record is covered by the
same CRC32 and optional HMAC chain as every other transaction byte.

Limits of this subset: the server's existing clock shortcut records activity as
zero when the keyspace has no expirations or field TTLs, so `idle`/`inactive` stay
zero before and after restart there; adding a TTL later makes the stored value
meaningful. `XCLAIM` of a tombstone removes it from the PEL (matching the command's
missing-entry behavior) rather than returning a payload, and full historical
activity (for consumers that were deleted or renamed) is not retained.

## Deliberate gaps

- No automatic RDB import/loading or general Redis RDB compatibility,
  manifest/multi-part AOF, application-level encryption at rest, live key
  rotation/keyring or replication of the log. RDB **export** exists with the
  fidelity table above and no fork/COW; only the explicit offline
  `rillcache-migrate import-rdb` converts the writer's own v9 export into a fresh
  journal, and RDB is never selected automatically at startup. New RESP transactions
  have CRC32 checksums, an optional HMAC-SHA256 chain authenticates transaction
  content/order when a key is configured, and an optional key-authenticated
  external rollback anchor detects a whole-journal rollback or a removed durable
  suffix. Encryption at rest is delegated to platform disk/volume encryption and
  key rotation remains an offline rewrite procedure; HMAC and the anchor do not
  provide confidentiality, and an attacker who can also replace the pinned anchor
  defeats rollback detection.
  `BGREWRITEAOF` is cooperative and incremental, but it is not Redis's fork-based
  rewrite: the key list is materialised in memory and the
  rewrite runs on the owner thread between maintenance ticks.
- No full client-draining signal shutdown; the standalone signal path joins
  workers and flushes the journal but may lose in-flight replies. See
  [container delivery](containers.md).
- No shared-filesystem coordination: ownership is a local advisory lock
  (`<journal>.lock`), not a distributed lease. Crash-consistency of append and
  rewrite is covered by `tests/durability_crash.rs`; real `ENOSPC`, short-write,
  rewrite-fault and startup-permission boundaries are covered by
  `tests/durability_faults.rs`. Device-level `EIO`, power loss, block rotation
  and filesystem corruption are not covered.
- `rillcache-backup` implements offline, quiescent AOF backup/verify/restore.
  There is no online backup, point-in-time recovery, retention policy or log
  rotation. Operators must size/rotate archives and test restores.
- Per-command acknowledgment is not a transaction commit in the distributed sense;
  `MULTI` atomicity is process-local, and replica/failover semantics do not exist.

These gaps keep the production durability gate open even though ordinary restart
recovery is implemented and tested.

## Evidence

Unit tests cover strings, binary data, lists, sets, hashes, sorted sets, streams,
groups, absolute TTL restoration, rejected non-mutating commands, transactions,
concurrent writers, flush records, partial-tail truncation, mid-file corruption and
rewrite compaction. Automatic rewrite tests cross configured growth thresholds,
verify compaction and that the baseline resets, and replay the compacted file.
Wire tests restart real servers in all worker modes, verify data and TTLs survive,
compact a live log with `BGREWRITEAOF`, exercise maintenance-triggered automatic
rewrite, recover legacy and checksummed truncated tails, upgrade legacy logs,
detect valid-RESP byte corruption, persist stream consumers/PEL, and reject corrupt
logs at bind time.

RDB tests cover header/footer/CRC64, 6/14/32-bit length boundaries, binary and
empty values, all exported collection types and order, absolute expiry,
expired-at-capture omission, checksum/truncation/trailing-byte rejection, named
stream/hash-field-expiration refusals, failed rename preserving the previous
output, `SAVE`/`BGSAVE`/`SCHEDULE` state and replies, `SAVE` rejection in `MULTI`,
`SHUTDOWN SAVE` on one owner, multi-owner fan-out, and pinned Redis/Valkey
load/restart comparison. The unverified items are listed in the interop section
above rather than implied by those tests.
