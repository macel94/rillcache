# Offline migration from a standard AOF or Rillcache RDB v9 export

`rillcache-migrate import` converts a standard Redis/Valkey append-only file
into Rillcache's private journal, and `rillcache-migrate import-rdb` converts
Rillcache's own RDB version 9 export into a fresh private journal. Both are
**offline** migrations: the destination journal's exclusive ownership lock
rejects a live server, and the tools are not replication, automatic failover,
online backup or point-in-time recovery.

```sh
rillcache-migrate import \
  --input /backup/redis-appendonly.aof \
  --dir /var/lib/rillcache
```

The default journal basename is `appendonly.aof`; pass `--filename` to change it.
The resume checkpoint is written next to the journal as
`appendonly.import.checkpoint` by default; pass `--checkpoint` to place it
elsewhere. Limits default to the server defaults and can be lowered or raised
with `--max-data-bytes`, `--max-frame-bytes`, `--max-bulk-bytes` and
`--max-arguments`.

## Accepted input

The input is a bounded RESP command stream made of arrays of bulk strings,
including binary values. The importer accepts:

- registered data-writing commands (`SET`, `HSET`, `RPUSH`, `SADD`, `ZADD`,
  `XADD`, `DEL`, `PEXPIREAT`, `RENAME`, and the rest of the write surface);
- `SELECT 0`;
- `MULTI`, `EXEC` and `DISCARD`, which are flattened: the enclosed writes are
  applied in input order without transaction atomicity.

It rejects read-only commands, administrative/connection commands (for example
`CONFIG`, `ACL`, `CLIENT`, `COMMAND`, `INFO`), scripting, and the database-wide
destructive commands `FLUSHALL`, `FLUSHDB`, `SWAPDB`, `MOVE` and `SORT`. The
first rejected command aborts the import with its byte offset; the destination
is left at the last checkpoint so the operator can correct the input.

`import` does not accept RDB files or Rillcache's own private journal framing;
use `import-rdb` below for a native Rillcache RDB v9 export. AOF files generated
with Redis modules, functions, multiple logical databases or unsupported
commands need an upstream export to database 0 and the supported command subset
first.

## Convert a native Rillcache RDB v9 export

`rillcache-migrate import-rdb` is an explicit offline conversion for the files
produced by Rillcache's own `SAVE`/`BGSAVE` writer (RDB version 9). It restores
the writer's database-0 subset: raw strings, lists, sets, hashes, sorted sets
and absolute millisecond key expiries. It is not automatic startup loading and
does not claim general Redis RDB compatibility.

```sh
rillcache-migrate import-rdb \
  --input /backup/dump.rdb \
  --dir /isolated \
  --filename appendonly.aof
```

The destination must be fresh: an existing journal (even an empty file) is
refused and never overwritten. Conversion stages a uniquely named hidden
temporary journal beside the destination, flushes and replays it to verify the
key count, and publishes it atomically to the requested filename only after the
whole input validates. A validation failure or interrupted process leaves the
destination filename absent, so a server started on it cannot expose a partial
restore. `--checkpoint` is not supported for this one-shot action. The same
`--max-data-bytes`, `--max-frame-bytes`, `--max-bulk-bytes` and
`--max-arguments` limits bound the staged commands.

Validation and bounds:

- The 9-byte `REDIS0009` header, DB 0 `SELECTDB` only, `EXPIRETIME_MS` (absolute
  milliseconds), the five legacy writer types, `EOF`, the exact CRC64 and the
  absence of trailing bytes are checked. Duplicate keys, empty collections,
  other databases, unsupported opcodes/types (including streams, listpacks,
  quicklists, zipmaps, ziplists, intsets and ZSET2) and unsupported length/string
  encodings (integer or LZF encoded values) are rejected explicitly rather than
  skipped.
- Input is capped at 4 GiB (the writer's bound). Every string length is checked
  against `--max-bulk-bytes` and the remaining input before allocation; every
  collection count is checked against a 16,777,216 element cap and the remaining
  input before iteration; generated command frames are split within
  `--max-frame-bytes`/`--max-arguments` and a single value that cannot fit is
  rejected. Collection elements are streamed in bounded chunks, not materialised
  as one allocation.
- Keys whose stored expiry is already in the past at conversion time are skipped
  after their record is validated; their TTL is never extended. Live keys are
  written with `PEXPIREAT` using the exact original absolute millisecond deadline,
  so conversion and server restart do not shorten or reset the TTL.

Offline drill: `SAVE` or `BGSAVE` a populated server, stop it, run
`rillcache-migrate import-rdb --input dump.rdb --dir /isolated`, verify with
`rillcache-backup create`/`verify` if desired, then start Rillcache with
`--appendonly yes --dir /isolated` and compare binary values, collection
contents/order, sorted-set scores, absolute `PEXPIRETIME` deadlines and key
counts. `tests/migration.rs` performs that drill for both `SAVE` and `BGSAVE`,
including a restart of the converted server, and covers expired-key skipping,
corruption, truncation, trailing bytes, oversized lengths/counts, unsupported
types/encodings, duplicate keys, existing targets and an interrupted conversion
that leaves no usable destination.

Not in this subset: RDB versions other than the writer's version 9, native
Redis/Valkey RDB variants or encodings, databases other than 0, streams and
consumer groups, hash field expiration, module/function data, RDB startup
selection, online cutover or conversion from Rillcache's private journal.

## Fidelity matrix

| Input concept | Imported result | Limits |
| --- | --- | --- |
| Native Rillcache RDB v9 export (`import-rdb`) | Database 0 raw strings, lists, sets, hashes, sorted sets and absolute key expiries staged as a private journal | Writer subset only; expired keys skipped; see bounds above |
| Strings, binary values and empty values | Exact byte-for-byte value | Command arity/option limits still apply |
| Hashes, lists, sets, sorted sets | Native Rillcache encodings | Same element and payload limits as normal writes |
| Streams and consumer groups | Replayed through the normal stream commands | Only commands present in the AOF |
| Key and field TTLs | Applied from `PEXPIREAT`/`PEXPIRE`/`EXPIREAT` as they appear | Relative TTL commands are relative to replay time, as in standard AOF replay |
| Database selection | `SELECT 0` accepted; other databases rejected | Rillcache serves database 0 only |
| Transactions | Writes inside `MULTI`/`EXEC` applied in order | No atomicity during offline replay |
| Pub/Sub, keyspace notifications | Not persisted or replayed | These are runtime events, not data |
| Module values, functions, RDB metadata | Rejected/unsupported | Export to supported commands first |
| ACLs, users, configuration | Not migrated | Configure Rillcache separately |
| Eviction policy, maxmemory, notify flags | Not migrated | Startup/CONFIG configuration |

The destination journal uses `appendfsync everysec`, with an explicit
`journal_sync` before each checkpoint. The final import flushes the journal and
records the resulting `DBSIZE`.

## Resume and verification

The checkpoint records the verified input prefix length, its CRC32, the number
of applied commands, the destination key count and the destination journal
length. On every run the importer:

1. requires the destination journal lock, refusing a live server;
2. re-reads the checkpointed input prefix and verifies its CRC32;
3. truncates any un-checkpointed journal suffix back to the recorded length, so
   a crash cannot make the next run re-apply a partially written tail;
4. resumes at the verified byte offset, applying commands in order;
5. syncs the journal and atomically replaces the checkpoint at least every 4,096
   commands or 4 MiB, and at the end.

Re-running with the same input is a verified no-op that refreshes the recorded
key count. Extending the input file after a completed import resumes from the old
offset, so an operator can move a captured AOF in stages without replaying the
whole prefix. A changed prefix fails closed with a CRC mismatch.

The CRC32 detects accidental corruption and mixed inputs; it is not a
cryptographic signature. Verify the source artifact and destination with your
normal backup integrity process, then start a server on the imported directory
and check `DBSIZE` and representative keys before switching traffic.

## Limits and scope

- The input is capped at 64 GiB, request frames at the configured
  `--max-frame-bytes`, and parser buffers stay bounded by the frame limit.
- Import is single-process and offline; it does not coordinate with a running
  server, replication link or backup.
- Checkpoints are atomic per file, but the destination directory must be on a
  local filesystem; shared/network filesystems are unsupported, consistent with
  the journal contract.
- The tool does not verify command-level semantic equivalence beyond the
  engine's own replay result: a command that Rillcache rejects aborts the import
  and leaves the last verified checkpoint in place.

Evidence: `tests/migration.rs` imports binary values, hashes, lists, sets,
sorted sets, TTLs and transaction wrappers, restarts the server on the imported
journal, resumes from a shorter verified prefix, rejects admin/read-only/
database-wide commands and rejects a changed input prefix. It also round-trips
real `SAVE` and `BGSAVE` output through `import-rdb`, restarts the converted
server, compares binary values, collections, scores and absolute deadlines, and
covers expired-key skipping, corrupt/truncated/trailing/oversized/unsupported
input, duplicate keys, existing targets and interrupted conversion. The
destination is also exercised by the normal journal replay tests.
