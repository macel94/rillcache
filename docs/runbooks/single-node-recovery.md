# Single-node recovery runbook

**Scope:** one Rillcache process on one host with a local journal directory, under
the [single-node availability contract](../availability.md). There is no replica
to promote, no quorum and no reconciliation: a lost host is recovered from a
verified archive, and a crashed process is restarted on the same volume.

Every step below is executable as written. The
[availability drills](../../scripts/availability_drills.py) run the same command
sequence against a release binary and a published digest, and
`scripts/check_availability_runbook.py` fails when this page references a flag,
fsync policy or drill that the code no longer provides.

## Prerequisites and pinning

| Item | How to obtain it |
| --- | --- |
| Exact candidate image | A digest reference, never a tag: `ghcr.io/macel94/rillcache@sha256:<index-digest>`. Record the digest and the `org.opencontainers.image.revision` label with the incident. |
| Matching backup tool | `rillcache-backup` built from the same revision as the running image; the archive format is versioned, but a mixed-revision restore is not a supported drill. |
| Data directory | A local filesystem that honours `fsync`. Never a network or shared filesystem. |
| Archive destination | Off-host storage that already holds the newest verified archive, or a verified copy of it. |
| Runtime user | The published image runs as `65532:65532`; restored files must be readable and writable by that user. |
| Health routing | The load balancer or service must remove the endpoint before a restart and add it back only after a probe passes. |

```sh
image='ghcr.io/macel94/rillcache@sha256:<index-digest>'
podman image inspect "$image" --format '{{.Digest}} {{index .Labels "org.opencontainers.image.revision"}}'
```

Record both values before touching data. A digest that does not resolve, or a
revision label that does not match the intended candidate, aborts the recovery: do
not continue with a different artifact.

## Scenario 1: process crash or unexpected stop

Use when the host and the volume are healthy and the journal is intact or ends in
a torn transaction. Expected server-side recovery is the complete prefix of
acknowledged writes, plus up to one second of loss for `appendfsync everysec` if
the host itself restarted, or nothing extra for `appendfsync always`.

1. Remove the endpoint from health routing so clients stop retrying a dead socket.
2. Confirm exactly one process may start: no other Rillcache process and no
   `rillcache-backup` process is using the directory.
3. Start the pinned digest on the same volume and record the time.

```sh
started=$(date +%s%3N)
podman run --detach --name rc-node --publish 127.0.0.1:6379:6379 \
    --volume /var/lib/rillcache:/data "$image" \
    --appendonly yes --appendfsync always --dir /data
until podman exec rc-node /rillcache --healthcheck 127.0.0.1:6379; do sleep 0.1; done
echo "server-side RTO: $(( $(date +%s%3N) - started )) ms"
```

4. Validate before routing traffic: `DBSIZE` must match or exceed the last known
   acknowledged count minus the documented loss window, and a sampled key written
   before the failure must return its value.
5. If startup fails closed with a byte offset, stop: that is a corruption
   incident, not a restart. Preserve the directory and follow scenario 2.

Abort if the probe never passes, if the process exits, or if `DBSIZE` is lower
than the documented `everysec` window can explain. Keep the process output and the
journal directory for the incident record.

## Scenario 2: host loss

Use when the host or its storage is gone. The recovery point is the newest
**verified** archive, and the recovery time is restore plus start-up plus operator
actions.

1. Confirm the original host cannot still be running: a second writer on a
   restored copy is data corruption.
2. Stop every process that could touch the source directory, then take or fetch
   the newest archive. Take a fresh archive only from a stopped source.

```sh
rillcache-backup create --dir /var/lib/rillcache --output /backups/rillcache-recovery.rcb
rillcache-backup verify --input /backups/rillcache-recovery.rcb
```

3. Restore into an empty directory on the replacement host. The tool refuses an
   occupied destination, which is the intended protection against overwriting the
   only copy.

```sh
mkdir -p /var/lib/rillcache
rillcache-backup restore --input /backups/rillcache-recovery.rcb --dir /var/lib/rillcache
chown -R 65532:65532 /var/lib/rillcache
```

4. Start the pinned digest on the restored directory and measure the restore RTO
   from the restore command to the first passing probe, as in scenario 1.
5. Validate the restored keyspace, then re-add the endpoint to health routing.
6. Record the recovery point explicitly: writes made after the archive was
   created are lost. If that loss is unacceptable, the deployment was misconfigured
   (archive cadence or `appendfsync always`), not unlucky.

Abort if the archive does not verify, if restore reports an existing journal or
lock, or if the restored instance cannot start. Never delete the original
artifact to make a step pass.

## Scenario 3: torn journal tail

Use when startup discards an incomplete final transaction. This is the documented
behaviour, and the discarded tail is exactly the unacknowledged or unsynced tail.

1. Start the instance as in scenario 1 and read the startup log line reporting the
   truncation offset.
2. Confirm the served keyspace is a contiguous prefix of the write order; a
   missing key followed by a present later key is a defect, not a torn tail.
3. If the discarded data matters, treat the archive as the recovery point and
   follow scenario 2 instead of editing the journal by hand.

Never truncate, append to or repair a journal by hand, and never replay an
uncertain file "to see what happens". The drill `journal-truncation-tail`
reproduces the supported behaviour; it removed the last three journal bytes and
the restart served `19/20` keys with no corruption.

## Scenario 4: disk full

Follow the [disk-full procedure](../incident-runbook.md): the write is rejected
with `-ERR append-only write failed: No space left on device (os error 28)`, the
server stays up, earlier values stay readable, and writes resume once space is
freed. Do not restart during ENOSPC expecting a different result, and do not
delete the journal to make space. The drill is
`python3 scripts/incident_drills.py --binary target/release/rillcache --only disk-full`,
which reports `SKIP` when mount privileges are unavailable.

## Scenario 5: restore into an occupied destination

`rillcache-backup restore` must refuse a directory that already holds a journal or
the ownership lock, leaving both untouched. The drill `restore-occupied` asserts
the refusal and the unchanged bytes.

If the refusal happens during a real recovery, choose another empty directory and
restore again. Do not delete the existing journal to reuse the path: it may be the
only copy of the data you are trying to recover.

## Recording the drill result

Run the whole matrix before a release candidate is called recoverable, and commit
one record per candidate:

```sh
python3 scripts/availability_drills.py --binary target/release/rillcache \
    --backup target/release/rillcache-backup --json > target/availability-drills/result.json
python3 scripts/availability_drills.py --only published-image-crash-rto \
    --image "$image" --backup target/release/rillcache-backup --json \
    >> target/availability-drills/result.json
python3 scripts/check_availability_runbook.py
```

The record must contain the candidate revision, the image digest and its revision
label, the binary checksums, every observed RTO/RPO value, and each `SKIP` with
its missing privilege. The executed example is
[acceptance/single-node-availability-d2f5dca2](../acceptance/single-node-availability-d2f5dca2.md).

## What this runbook does not do

- No promotion, election, fencing or state reconciliation: a second writer is
  always wrong.
- No point-in-time recovery, online backup or automatic retention; the newest
  verified archive is the only recovery point.
- No cross-host archive transfer timing, image pull timing or service-level
  objective. Those belong to the deployment, not to the server.
