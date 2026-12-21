# Cluster, module and replication boundaries

Rillcache is a single-primary server. It implements one bounded
Rillcache-to-Rillcache replication topology (full resynchronisation to read-only,
one-level replicas; see [replication](replication.md)). It does **not** implement
Redis `PSYNC`/RDB transfer, partial resynchronisation, replica acknowledgements,
mixed-version replication, failover, Redis Cluster routing or loadable modules,
and it does not pretend those features exist.

## CLUSTER

`CLUSTER <subcommand>` returns:

```text
-ERR This instance has cluster support disabled
```

This applies to `INFO`, `MYID`, `SLOTS`, `SHARDS`, `NODES`, `KEYSLOT` and the
other cluster subcommands. `CLUSTER HELP` returns one bounded explanatory row and
a bare `CLUSTER` returns the normal arity error. No slot table, node identity or
migration state is fabricated, and keys are never redirected with `MOVED`/`ASK`.

## MODULE

- `MODULE LIST` returns an empty array: this server has no loadable modules.
- `MODULE HELP` returns one bounded explanatory row.
- `MODULE LOAD`, `MODULE LOADEX` and `MODULE UNLOAD` return an explicit
  unsupported error; module code is never executed.
- Unknown subcommands return a bounded `unknown MODULE subcommand` error.

## WAIT and cluster connection commands

`WAIT numreplicas timeout` validates both integer arguments and returns
`min(numreplicas, connected replicas)` without waiting, because no replica
acknowledgement is tracked; a negative timeout returns the Redis timeout error. `READONLY`, `READWRITE` and `ASKING` return the same
cluster-disabled error as `CLUSTER`, since this server has no cluster read path.

These replies are explicit capability boundaries, not silent no-ops. Enabling
mixed-version replication transfer, partial resynchronisation, failover, cluster
routing or module loading requires separate implementation, configuration and
validation work and is not implied by this surface.

## Multi-node topology and its failure modes

Automatic multi-node operation is **excluded**, not "unsupported but operable".
One Rillcache process owns the write path; a replica is a read-only warm copy with
no promotion, no quorum, no election and no cross-node reconciliation. A manual
`REPLICAOF NO ONE` is an operator decision, not a failover protocol. Consequently
the following operator scenarios are outside the profile and have no runbook,
drill or readiness claim:

| Excluded scenario | Why it cannot be supported in this profile |
| --- | --- |
| Node loss with automatic promotion/failover | No election, quorum or fencing exists; promotion is the manual `REPLICAOF NO ONE` operator step. |
| Network partition and rejoin | There is no quorum and no rejoin/partial-resync protocol; a partition isolates clients and stalls the replica stream. |
| Split-brain detection and fencing tokens | Only the operator-driven single-writer rule prevents a second writer; there is no fencing token or lease. |
| Cross-node data reconciliation | There is no conflict detection or merge; a replica replaces its dataset with the primary snapshot. |
| Multi-node deployment guide | The Kubernetes example is deliberately one instance with no cross-node topology. |

The supported substitute for a *single host* is the
[standalone incident runbook](standalone-incident-runbook.md) and the executed
[incident drills](incident-runbook.md) (`scripts/incident_drills.py`), plus
independently maintained backups: after host loss, recovery is a restore of that
host's data or an operator-driven promotion, never an election. Evidence that the
boundary is real: `tests/failover_boundary.rs`
(`sentinel_and_promotion_entry_points_fail_closed`,
`a_dead_primary_is_not_promoted_and_its_address_stays_gone`),
`tests/replication_boundary.rs`
(`replication_entry_points_keep_the_exclusion_boundary`,
`a_second_rillcache_instance_attaches_full_resyncs_and_rejects_writes`) and
`tests/unsupported_surface.rs` for the cluster/module surface.

## Unix-domain socket exclusions

`--unixsocket PATH` (Unix only) is the single supported local-socket transport.
The following remain excluded and have no option: abstract sockets (no
filesystem path), systemd socket activation, TLS over a Unix socket, multiple
socket paths, and Windows. `--unixsocket` with `--storage-owners` greater than 1
fails startup with a clear error because multi-owner storage keeps its data in
the router owners rather than the compatibility bridge a Unix peer would reach.
`--healthcheck-tls-ca-file`, `--healthcheck-server-name`,
`--healthcheck-tls-cert-file` and `--healthcheck-tls-key-file` are rejected with
`--healthcheck-unixsocket`.

## Serialization, migration and admin exclusions

The following surfaces return a named capability error instead of pretending to
work or falling through to an unqualified unknown-command reply:

- `DUMP`, `RESTORE` and `MIGRATE` report that there is no per-key serialization
  payload or migration stream. Whole-database backup is available through
  `SAVE`/`BGSAVE` and the offline `rillcache-backup` AOF archive; neither makes
  `DUMP`/`RESTORE` compatible.
- `SAVE`/`BGSAVE` write a standard RDB snapshot, but the export is database 0,
  legacy-type only, and refuses stream values and hash field expiration. Rillcache
  never loads RDB at startup or claims general Redis RDB compatibility (only the
  explicit offline `rillcache-migrate import-rdb` writer-v9 subset conversion),
  and `SHUTDOWN SAVE` with multiple storage owners fails closed.
- `COMMAND DOCS` points at `COMMAND INFO`/`COMMAND LIST`; the full documentation
  payload is not implemented.
- `CONFIG REWRITE` reports that startup configuration is read-only; there is no
  generated `redis.conf`.
- `RREPLSYNC` is a private Rillcache-only replication handshake, not a Redis
  command. It is advertised by `COMMAND` only so ACL rules can grant or deny it,
  is authorized like any other command and returns the normal arity error for a
  bare call. No pinned Redis or Valkey reference reports it, and no native
  replica ever sends it. See [replication](replication.md).

Arity is validated before each capability error. These exclusions are part of
the compatibility profile boundary; they are not implementations and do not
close the corresponding production-readiness items.

## Command inventory and absent names

[The command matrix](production-readiness/command-matrix.md) enumerates every
command and subcommand name reported by the pinned Redis and Valkey references
and records what this server does with it. A command name that is not returned
by `COMMAND` is absent from the profile; the head answers it with the standard
`ERR unknown command` (for example `DEBUG`, `LOLWUT`, the Redis 8 vector-set and
array commands, and the Valkey 9 `BACKUP`, `COMMANDLOG`, `HOTKEYS`, `HIMPORT`
and `TRIMSLOTS` extensions) or with one of the named capability errors above.
It never accepts an absent top-level command silently. `tests/command_matrix.rs`
fails if the committed matrix and the tested head disagree, if an absent command
answers successfully, or if a named capability error is not recorded here or in
the [production profile](production-profile.md).

The same matrix lists the subcommands of containers that do exist. Those rows
record the container's bounded answer or its rejection; they are not a claim that
every option is implemented, and the area documents linked from the
[documentation index](README.md) remain authoritative for option-level support.
