# Controlled-host SLO cohort (2026-12-01)

**Not an SLO validation.** The measurement host is a shared k3s node; its
1-minute load average during the run was recorded below and makes the cohort
unusable as a capacity claim. The records are published so the harness and
procedure can be reviewed and re-run on isolated hardware.

## Environment

| Field | Value |
| --- | --- |
| `cpu_model` | AMD EPYC Processor (with IBPB) |
| `pinned_cpus` | [0, 1] |
| `kernel` | Linux 6.12.113+deb13-cloud-amd64 |
| `binary_version` | rillcache 1.0.0 |
| `rustc` | rustc 1.100.0 (0ef1bc386 2026-11-09) |
| `loadavg_1min` | 24.34 |
| `nproc` | 6 |

## Cohorts

### default

| Round | o/s | p50 ms | p99 ms | Errors |
|---:|---:|---:|---:|---:|
| 1 | 1268.8 | 1.523 | 90.236 | 0 |
| 2 | 530.7 | 3.533 | 221.899 | 0 |
| 3 | 499.7 | 3.705 | 259.178 | 0 |

Medians: `{"ops_per_second": 530.7, "p50_ms": 3.533, "p99_ms": 221.899, "errors": 0, "restart_seconds": 0.026, "rss_bytes": 5001216}`

Spread (ops/s): min 499.7, median 530.7, max 1268.8 (max/min ratio 2.539)

### durability-everysec

| Round | o/s | p50 ms | p99 ms | Errors |
|---:|---:|---:|---:|---:|
| 1 | 1377.0 | 1.246 | 92.325 | 0 |

Medians: `{"ops_per_second": 1377.0, "p50_ms": 1.246, "p99_ms": 92.325, "errors": 0}`

Spread (ops/s): min 1377.0, median 1377.0, max 1377.0 (max/min ratio 1.0)

### memory-bound

| Round | o/s | p50 ms | p99 ms | Errors |
|---:|---:|---:|---:|---:|
| 1 | 1196.6 | 1.294 | 103.449 | 0 |

Medians: `{"ops_per_second": 1196.6, "p50_ms": 1.294, "p99_ms": 103.449, "errors": 0}`

Spread (ops/s): min 1196.6, median 1196.6, max 1196.6 (max/min ratio 1.0)

## Stated-objective checks (default cohort)

| Check | Result |
| --- | --- |
| `throughput_ops_per_second_min` | **fail** |
| `p50_ms_max` | pass |
| `p99_ms_max` | **fail** |
| `errors_max` | pass |
| `restart_seconds_max` | pass |
| `rss_bytes_max` | pass |

## Why this is not a validation

The same workload produced 499.7, 530.7 and 1268.8 ops/s in three consecutive
default rounds (max/min 2.54) while single-round durability and memory-bound
cohorts of the identical workload measured 1377 and 1197 ops/s. Run-to-run
spread of that size is host contention, not server behaviour, so the stated
objectives cannot be accepted or rejected from this cohort.

## What it covers and does not cover

- mixed GET/SET/HSET/XADD traffic, 512-key space, 256-byte values, 8 pipelined-free clients
- default profile, durability everysec and a 128 MiB payload bound
- does not cover TLS, ACL-heavy traffic, large payloads, replication or WAN latency
- does not establish absolute capacity; see `docs/slo-and-capacity.md` for the unvalidated target status
