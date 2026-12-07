# Dedicated .NET TLS pilot matrix — issue #872

Generated from the retained matrix JSON by `scripts/pilot_matrix_report.py`;
the report contains every cohort median and run, not a selected sample.

## Identity and scope

| Field | Value |
| --- | --- |
| Reported source commit | `90324082ce7792b8e452fb82ad460bacec634ace` (see [source record](https://github.com/macel94/rillcache/issues/897#issuecomment-7490644072)) |
| Candidate source worktree dirty | `false` |
| Candidate binary SHA-256 | `72c5b52467f28922ca7c1a7ff71d1186c512af92492ed6596bb27915af2c3dfe` |
| Dedicated host | Hetzner ccx33 (8 dedicated AMD EPYC-Milan vCPU), `hel1` |
| Matrix JSON SHA-256 | `a372db48d08bc4ea7c6da7712ab9c9ee8cf320bfc6a9a4b7fc8bb8378c48907f` |
| Managed / smoke | `true` / `false` |
| Client SDK | .NET 10.0.404 |
| Client assembly SHA-256 | `346dd906d04393d02bb5d0fdb5ad2b933a039fcb53b6a851a17cb0fca7b3f602` |
| Client packages | StackExchange.Redis 3.4.35; Microsoft.Extensions.Caching.StackExchangeRedis 10.0.15 |
| Reference servers | Redis 8.10.2 and Valkey 9.1.2 (as recorded in the source issue update) |
| TLS certificate fingerprint | `7255ba1e3c515d78619fc8fed4fd991f141a0472131d8d87c81be01770423e0e` |
| Declared workload | 32 connections; 10,000 keys; 80/20 reads/writes; 300 s TTL; 1 KiB and 16 KiB values; P1/P16; 300 s warmup; 3 × 900 s |

This matrix records candidate binary SHA-256 `72c5b52467f28922ca7c1a7ff71d1186c512af92492ed6596bb27915af2c3dfe` from source `90324082ce7792b8e452fb82ad460bacec634ace` (worktree dirty: `false`). This improves matrix traceability but does not bind the candidate to a separate soak unless both artifact hashes are compared.

## Cohort results

All 12 cohorts completed with three approximately 900-second runs, clean server exits,
zero warmup/client errors and a 100% hit rate. Values below are medians
across the three retained runs. This records measurements; it does not
declare a qualification pass.

| Value bytes | In flight | Server | Median ops/s | Median p99 µs | Run ops/s | Run p99 µs | RSS range bytes | Cgroup range bytes |
| ---: | ---: | --- | ---: | ---: | --- | --- | --- | --- |
| 1024 | 1 | rillcache | 43402 | 2048 | 43252 / 43402 / 43549 | 2048 / 2048 / 2048 | 37777408–37781504 | 155213824–155451392 |
| 1024 | 1 | redis | 46183 | 2048 | 46016 / 46183 / 46212 | 2048 / 2048 / 2048 | 33005568–33009664 | 147980288–149303296 |
| 1024 | 1 | valkey | 45462 | 2048 | 45384 / 45462 / 45666 | 2048 / 2048 / 2048 | 32399360–32407552 | 146939904–151511040 |
| 1024 | 16 | rillcache | 134800 | 16384 | 128318 / 134800 / 135388 | 16384 / 16384 / 16384 | 40275968–40308736 | 173121536–176549888 |
| 1024 | 16 | redis | 49405 | 16384 | 49574 / 48666 / 49405 | 16384 / 16384 / 16384 | 33456128–33505280 | 160772096–163581952 |
| 1024 | 16 | valkey | 48867 | 16384 | 48867 / 48877 / 48781 | 16384 / 16384 / 16384 | 33230848–33259520 | 165171200–167354368 |
| 16384 | 1 | rillcache | 17899 | 4096 | 17900 / 17899 / 17865 | 4096 / 4096 / 4096 | 194056192–194056192 | 328704000–329682944 |
| 16384 | 1 | redis | 21181 | 4096 | 21171 / 21294 / 21181 | 4096 / 4096 / 4096 | 228687872–228986880 | 353644544–356896768 |
| 16384 | 1 | valkey | 20782 | 4096 | 20788 / 20782 / 20745 | 4096 / 4096 / 4096 | 228257792–228376576 | 358846464–361897984 |
| 16384 | 16 | rillcache | 22392 | 32768 | 22515 / 22392 / 22270 | 32768 / 32768 / 32768 | 196608000–196608000 | 338182144–342990848 |
| 16384 | 16 | redis | 21840 | 32768 | 21840 / 21843 / 21684 | 32768 / 32768 / 32768 | 230146048–230232064 | 370917376–377020416 |
| 16384 | 16 | valkey | 21550 | 65536 | 21550 / 21554 / 21256 | 32768 / 65536 / 65536 | 229507072–229761024 | 378757120–383803392 |

## Acceptance interpretation

- This matrix tests 32 connections only; it does not assess whether the
  original 8-to-32 throughput cliff persists. At 32 connections, Rillcache's
  median throughput was below both TLS references in
  2/4 size/in-flight cohorts: 1024 bytes/P1, 16384 bytes/P1
- P16 median p99 by payload size: 1024 bytes: Rillcache 16.384 ms, Redis 16.384 ms, Valkey 16.384 ms; 16384 bytes: Rillcache 32.768 ms, Redis 32.768 ms, Valkey 65.536 ms.
- The separate 8/16/32 sweep reports p99 about 4× mixed-process plaintext.
  No tail-overhead threshold was agreed before those measurements.
- Therefore this is complete measurement evidence, **not an acceptance pass**.
  The pilot remains unqualified pending a candidate-bound matrix/soak
  identity, the tail-latency decision/remediation, and the remaining review,
  support, release-identity and go/no-go records.
