# Acceptance record: single-node availability and recovery drill (issue #867)

**Candidate:** `main` at `d2f5dca20a2e44fa0d2477b628e2489f9cccc5fe`.
**Executed:** 2026-12-01 on the development host (Linux x86_64, kernel
6.12.118, Python 3.13.5) with `podman` for the published-image drill.
**Scope:** the draft `rillcache-standalone-0.1-draft` profile only. This record is
evidence for [the single-node availability contract](../availability.md) and
[its recovery runbook](../runbooks/single-node-recovery.md); it is not a
service-level objective and it does not close any other production-readiness item.

## Artifacts under test

| Artifact | Identity |
| --- | --- |
| Source revision | `d2f5dca20a2e44fa0d2477b628e2489f9cccc5fe` (`main`) |
| Published image (index digest) | `ghcr.io/macel94/rillcache@sha256:f882bae57542a6feb7069200fe99e30a7bcced64f6b71baf2cfc71ae92d9fac9` |
| Image revision label | `org.opencontainers.image.revision=d2f5dca20a2e44fa0d2477b628e2489f9cccc5fe` |
| `rillcache` release binary | `sha256:b1bff82f79e45bfebca378c8f0697a18d7673acd49772a8fc3dadebba1e1428d` |
| `rillcache-backup` release binary | `sha256:e429ff9a65adf7e268d34a07e270678a2bcdc378846ef8e096e39468ffbb8e39` |

The image digest's revision label matches the source revision, so the container
and binary drills exercised the same candidate.

## Reproduction

```sh
cargo build --locked --offline --release --bin rillcache --bin rillcache-backup
python3 scripts/availability_drills.py \
    --binary target/release/rillcache \
    --backup target/release/rillcache-backup --json
python3 scripts/availability_drills.py --only published-image-crash-rto \
    --image ghcr.io/macel94/rillcache@sha256:f882bae57542a6feb7069200fe99e30a7bcced64f6b71baf2cfc71ae92d9fac9 \
    --backup target/release/rillcache-backup --json
python3 scripts/incident_drills.py --binary target/release/rillcache --only disk-full --json
python3 scripts/check_availability_runbook.py
```

## Measured results

| Drill | Fault injected | Observed result |
| --- | --- | --- |
| `restart-rto` | Ordered stop, then start again on the same journal | `200/200` keys replayed, `0` acknowledged writes lost, `54.4 ms` from process start to the first `PONG`, `27,941`-byte journal |
| `crash-always` | `SIGKILL` during the write stream, `appendfsync always` | `200/200` keys replayed, `0` acknowledged writes lost, `53.1 ms` restart |
| `crash-prefix-everysec` | `SIGKILL`, `appendfsync everysec` | `200/200` keys replayed as a contiguous prefix, `0` lost on this same-host kill; the one-second host-loss window is a policy statement, not this observation |
| `crash-prefix-no` | `SIGKILL`, `appendfsync no` | `200/200` keys replayed as a contiguous prefix; no loss bound is claimed |
| `journal-truncation-tail` | Last three journal bytes removed (torn final transaction) | Startup succeeded, `19/20` keys served from the complete prefix, the discarded key absent, journal truncated to the verified boundary |
| `backup-live-refusal` | Offline archive attempted while a writer holds the lock | Refused: `rillcache-backup: create: append-only journal ... is already owned by process ...; stop it or use a different --dir`; no archive published |
| `restore-occupied` | Restore into a directory that already holds a journal | Refused: `rillcache-backup: restore: destination journal or ownership lock already exists; refusing to overwrite`; destination bytes unchanged |
| `host-loss-restore` | Source host assumed lost; recover from the newest verified archive | Archive created and verified, restored into an empty directory, `200/200` keys served, `59.3 ms` from restore to the first `PONG` |
| `published-image-crash-rto` | `SIGKILL` of the published digest, then restart on the same volume, then archive/verify/restore onto a clean volume | `200/200` acknowledged writes recovered by restart, `1.84 s` container restart, `1.12 s` from archive restore to a healthy container serving `200/200` keys |
| `disk-full` (incident drill) | 2 MiB ext4 loop filesystem filled under `appendfsync always` | `-ERR append-only write failed: No space left on device (os error 28)` after `104` acknowledged writes; the process stayed up and earlier values stayed readable |

No drill reported `SKIP`; the only skipped entry in the incident set is
`certificate-rotation`, which is covered by `tests/native_tls.rs` instead.

## Limits of this record

- The `SIGKILL` drills run on the same host as the server, so the page cache
  survives them. They demonstrate the contiguous-prefix recovery property and the
  `appendfsync always` guarantee; they do not reproduce host or power loss, so the
  `everysec`/`no` loss windows remain policy statements that require host-loss
  evidence for a production claim.
- RTO values are for a warm `27,941`-byte journal holding 200 keys on this host;
  replay time scales with journal bytes and storage latency. The container values
  include container start-up and exclude image pull and cross-host archive
  transfer.
- Disk-full recovery was exercised with a loop-mounted ext4 image; fsync latency
  on a nearly full filesystem and kernel writeback failure modes are not measured.
- No service-level objective, failover, promotion, fencing, online backup or
  point-in-time recovery is claimed. The [production readiness gaps](../production-readiness-gaps.md)
  list remains authoritative for what is still missing.
