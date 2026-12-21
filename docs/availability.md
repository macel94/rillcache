# Single-node availability contract

**Status: measured contract for the draft `rillcache-standalone-0.1-draft`
profile; not a service-level objective and not a production-readiness claim.**

This document is the honest availability statement for one Rillcache process and
its owner-local data path. It says what an operator must provide, what the server
guarantees, which bounds were measured on the tested candidate, and what remains
outside this single-process contract. Automatic failover, cluster routing and
fencing are excluded by the [production profile](production-profile.md); an
optional manual single-primary/read-only replica link is supported but is not a
standby or failover mechanism. Recovery is the documented restart or verified
archive restore, never an election.

Related material: the [recovery runbook](runbooks/single-node-recovery.md) is the
procedure this contract promises, the [incident runbook](incident-runbook.md)
covers disk, memory, credential and journal faults, and the
[standalone incident runbook](standalone-incident-runbook.md) covers the
no-promotion boundary during an outage.

## What the operator must provide

The server cannot supply any of these; without them the availability statement
does not hold for a deployment.

| Duty | Requirement |
| --- | --- |
| Durable local volume | The journal directory must be on a local filesystem backed by storage that honours `fsync` (`fsync`/`fdatasync` on the file and directory). Shared or network filesystems, volume snapshots taken while a writer runs, and storage caches that acknowledge before writing are outside the profile. |
| Single writer | Exactly one process may own a data directory. The journal ownership lock enforces this: a second start fails closed, and the offline backup tool refuses a live directory. Never "promote" a second writer to hide a failure. |
| Restart policy | A supervisor (systemd unit, Kubernetes `Deployment` with `strategy: Recreate`, or equivalent) must restart the process after a crash, and must not run two replicas over the same volume. The example manifests in [containers](containers.md) are single-replica by design. |
| Health routing | Route traffic only to an instance whose probe passes. Use `--healthcheck IP:PORT` (read-only PING) for liveness/readiness, add `--healthcheck-require-aof` when the deployment depends on a healthy journal, and remove a failing instance from the load balancer instead of restarting it in place while it still serves. |
| Backup cadence and retention | Keep off-host archives produced by `rillcache-backup` from a quiesced directory, retain at least the newest verified archive, and rehearse a restore on a schedule. The journal is not a backup and a snapshot taken under a live writer is not a supported archive. |
| Disk capacity | The journal grows with mutations between rewrites; `--max-data-bytes` is a payload budget, not a disk quota. Alert on volume usage and journal size, and follow the [disk-full procedure](incident-runbook.md). |
| Time to act | Detection, decision and operator actions are outside the server's control and therefore outside any server-side RTO claim. |

## Recovery point objective (acknowledged writes)

The recovery point is defined per `appendfsync` policy. "Acknowledged" means the
client received the successful reply. `WAITAOF` only acknowledges the local
journal; it is not a replica acknowledgement, and replica links never
acknowledge a write.

| `appendfsync` | RPO for acknowledged writes | Evidence |
| --- | --- | --- |
| `always` | `0`: the record is appended and synced before the reply is written, so only a storage device that acknowledges an fsync before persisting it can lose an acknowledged write. | `crash-always` drill: `200/200` acknowledged keys survived `SIGKILL` and replay under the release binary and under the published digest. `tests/durability_crash.rs` asserts the same property in CI. |
| `everysec` | Up to roughly one second of acknowledged writes can be lost on host or power loss, together with the tail of the last command. Recovery never yields a gap: the replayed keys are a contiguous prefix of the write order. A same-host process crash retains the page cache and therefore usually loses nothing, which is why a `SIGKILL` drill cannot demonstrate the host-loss window. | `crash-prefix-everysec` drill asserts the contiguous-prefix property; the numeric window is the documented policy in [persistence](persistence.md), not a drill result. |
| `no` | Unbounded: records reach the operating system but are never explicitly synced. Only an orderly shutdown or the operating system's writeback provides durability. Use it only for data that is safe to rebuild. | `crash-prefix-no` drill records the observed prefix on this host without claiming a loss bound. |

A torn final transaction is discarded at startup, not replayed: the
`journal-truncation-tail` drill removes the last three journal bytes and observes
`19/20` keys served from the complete prefix, with the process starting normally.
A malformed or checksum-mismatched record in the middle of the journal fails
startup at the byte offset instead of silently skipping data.

Archive recovery has a different RPO: the newest off-host archive that is verified
before use. Writes made after that archive exists are outside its recovery point.
The [recovery runbook](runbooks/single-node-recovery.md) is the only supported way
to move that point forward.

## Recovery time objective

Startup replays the journal before the listener accepts clients, so the
server-side part of the RTO is process initialisation plus sequential replay.
Measure both components on the candidate instead of extrapolating:

```text
RTO ≈ process start + (journal bytes ÷ measured replay rate) + operator actions
```

| Scenario | Measurement on this candidate | Scope |
| --- | --- | --- |
| Ordered restart after a clean stop | `54.4 ms` until the first `PONG` with a `27,941`-byte journal holding 200 keys | Same host, warm page cache, release binary |
| Restart after `SIGKILL`, `appendfsync always` | `53.1 ms`, `200/200` keys recovered | Same host; the page cache hides a host-loss difference |
| Restore of the newest verified archive into an empty directory, then start | `59.3 ms` from restore to the first `PONG`, `200/200` keys | Local archive and local destination |
| Published image digest restarted after `SIGKILL` | `1.8 s` container restart; `1.1 s` from archive restore to a healthy container | Includes container start; excludes image pull and archive transfer |

These numbers are evidence for the tested candidate, host and dataset, not a
promise: replay time scales with journal bytes and storage latency, and the
container numbers include the container runtime. A release candidate that changes
replay, the journal format or the start-up path must re-run the drills.

## Guarantees at restart

- A complete prefix of checksum-verified transactions is replayed; an incomplete
  final transaction is truncated to the last verified boundary.
- A corrupt middle section, a checksum mismatch or a replayed command the binary
  no longer supports is a startup failure with the byte offset, never a silent
  partial load.
- The single-process lock prevents two writers on one directory; a stale lock is
  reclaimed only when the recorded process identity is provably gone.
- `SIGTERM`/`SIGINT` join workers and flush the journal under a 25-second
  deadline; `SHUTDOWN` performs the same flush before stopping admission.
- Clients are not accepted until replay completes, so a slow journal shows up as
  a readiness delay rather than as a partially loaded keyspace.

## What is not guaranteed

- Automatic failover, promotion, fencing, split-brain avoidance or cross-host
  coordination. Restarting a replacement while the original may still run is
  data corruption, not recovery.
- Multi-node RPO/RTO beyond one declared primary/replica pair, measured
  replication lag, cluster migration time, point-in-time recovery, online backup,
  archive retention automation or cross-host transfer time.
- A bound when the storage device lies about `fsync`, when the journal is on a
  network/shared filesystem, or for acknowledged writes during an ENOSPC or fsync
  failure (the reply is replaced with an error and later writes fail, but a crash
  during that state has no acknowledged-loss bound).
- Any service-level objective. The profile remains a draft and the canonical
  remaining work is tracked in the [production readiness gaps](production-readiness-gaps.md).

## Drill matrix and cadence

Every release candidate executes the matrix against its own binary and its own
published digest, records the result in an acceptance record, and keeps failures
visible. A drill that cannot run reports `SKIP` with the missing privilege; a
`SKIP` never counts as a pass.

| Scenario | Drill | Expected bound |
| --- | --- | --- |
| Ordered restart | `restart-rto` | Every acknowledged key replayed; restart time recorded |
| `SIGKILL` under `appendfsync always` | `crash-always` | No acknowledged write lost |
| `SIGKILL` under `appendfsync everysec` | `crash-prefix-everysec` | Contiguous prefix, no gap |
| `SIGKILL` under `appendfsync no` | `crash-prefix-no` | Contiguous prefix, no loss bound claimed |
| Torn final journal transaction | `journal-truncation-tail` | Incomplete tail discarded, complete prefix served, startup succeeds |
| Backup while a writer holds the lock | `backup-live-refusal` | Refused and no archive published |
| Restore into an occupied destination | `restore-occupied` | Refused, destination bytes unchanged |
| Host loss recovered from the newest archive | `host-loss-restore` | Restored keys match, RTO recorded |
| Published digest crash and restart | `published-image-crash-rto` | No acknowledged write lost, container RTO and archive RTO recorded |

```sh
python3 scripts/availability_drills.py \
    --binary target/release/rillcache \
    --backup target/release/rillcache-backup --json
python3 scripts/availability_drills.py --only published-image-crash-rto \
    --image ghcr.io/macel94/rillcache@sha256:<candidate-index-digest> \
    --backup target/release/rillcache-backup --json
python3 scripts/incident_drills.py --binary target/release/rillcache --only disk-full
```

The disk-full scenario stays in the [incident drill set](incident-runbook.md)
because it needs mount privileges for a real ENOSPC image; the availability
matrix references it rather than reimplementing it.

`python3 scripts/check_availability_runbook.py` fails when this contract or the
recovery runbook references a flag, fsync policy, or drill name that the code no
longer provides, and `cargo test` runs that check. The procedure therefore cannot
drift silently away from the binary.

## Evidence

The executed result for the tested candidate is recorded in
[acceptance/single-node-availability-d2f5dca2](acceptance/single-node-availability-d2f5dca2.md)
with the binary checksums, the published index digest and its revision label, and
every observed RTO/RPO value. Re-run it for any changed head; a prior pass is
never reused.
