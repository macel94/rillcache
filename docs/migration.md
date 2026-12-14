# Offline migration from a standard AOF

`rillcache-migrate import` converts a standard Redis/Valkey append-only file
into Rillcache's private journal. It is an **offline** migration: the destination
journal's exclusive ownership lock rejects a live server, and the tool is not
replication, automatic failover, online backup or point-in-time recovery.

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

RDB files and Rillcache's own private journal framing are not accepted. AOF
files generated with Redis modules, functions, multiple logical databases or
unsupported commands need an upstream export to database 0 and the supported
command subset first.

## Fidelity matrix

| Input concept | Imported result | Limits |
| --- | --- | --- |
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
sorted sets, TTLs and transaction wrappers, restarts
the server on the imported journal, resumes from a shorter verified prefix,
rejects admin/read-only/database-wide commands and rejects a changed input
prefix. The destination is also exercised by the normal journal replay tests.
