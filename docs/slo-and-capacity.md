# Stated SLOs and capacity plan (single-node profile)

**Status: stated target, not validated on controlled hardware, and not independently accepted.** These are the service objectives and capacity envelope for the declared
profile only (`docs/production-profile.md`: one standalone process, plain TCP,
optional journal, one owner-local data path, Linux x86_64). `scripts/controlled_run.py`
checks them against `ci/slo-v1.json`, but a **validation requires an isolated host**
and the only cohort measured after this issue was recorded on a shared k3s node
(1-minute load average 24.3, 6 vCPU) that produced a 2.5× spread on identical
workloads — [report](benchmark-reports/slo-baseline-2026-12-01.md). The objectives
are therefore **unvalidated targets**: they are not a capacity promise until the
procedure below is run on isolated hardware and its records are committed.

They are **not** a production acceptance: independent review (`S1`, `V3`) and the
remaining P0 gaps still decide whether the project may be called production ready.

## Measured conditions (repeatable)

| Field | Value |
| --- | --- |
| Host | the 2026-12-01 cohort: shared k3s node, 6 vCPU `AMD EPYC Processor (with IBPB)`, **load average 24.3**, other tenants' workloads active |
| Isolation | server pinned with `taskset` to one CPU, generator pinned to another; **not** isolated from other processes — this is what invalidates the cohort |
| Transport | plain TCP, loopback, RESP2, no TLS |
| Workload | the mixed keyspace/collection/stream workload from `scripts/mixed_workload.py` (GET/SET/hash/list/set/zset/stream, TTL churn, 8 clients, pipeline 1, 256-byte values) |
| Repetitions | 3 rounds, reported per round and as a median |

Reproduce (on isolated hardware; the script records the host, kernel, compiler,
load average and per-round spread so a contended run is visible in its own output):

```sh
python3 scripts/controlled_run.py --binary target/release/rillcache --json > cohort.json
```

Requirements for a validating run: no other workload on the machine
(`/proc/loadavg` below 1.0 for the pinned CPUs), fixed CPU affinity via `taskset`,
the same binary and toolchain recorded in `cohort.json`, and at least three rounds.
Commit `cohort.json` and its rendered companion under `docs/benchmark-reports/`.

## Stated SLOs (v1)

| Objective (`ci/slo-v1.json`) | Target | Measured 2026-12-01 cohort | Status |
| --- | --- | --- | --- |
| `throughput_ops_per_second_min` | ≥ **800 ops/s** median over 3 rounds | 530.7 ops/s median (499.7 / 530.7 / 1 268.8) | **unvalidated** (contended host) |
| `p99_ms_max` | ≤ **150 ms** p99 per round | 221.899 ms | **unvalidated** (contended host) |
| `p50_ms_max` | ≤ **5 ms** p50 per round | 3.533 ms | **unvalidated** (contended host) |
| `errors_max` | **0** protocol errors | 0 | unvalidated, but no errors observed |
| `restart_seconds_max` | ≤ **2 s** after a clean restart | 0.026 s | unvalidated (restart is host-local) |
| `rss_bytes_max` (Resident memory) | ≤ **268 435 456 B** after a bounded run | 5 001 216 B | unvalidated (bounded run) |

These numbers are deliberately loose: the point is that they are **stated,
measured and checked** rather than implied. A stricter objective needs quiet
hardware and a longer run, not a different sentence in this table.

## Earlier cohort (2026-11-28, same shared host, not isolated)

| Round | ops/s | p50 ms | p99 ms | Errors |
|---:|---:|---:|---:|---:|
| 1 | 3 699 | 1.065 | 16.0 | 0 |
| 2 | 1 609 | 3.203 | 32.8 | 0 |
| 3 | 1 131 | 4.643 | 46.3 | 0 |

Medians: 1 608.8 ops/s, p50 3.203 ms, p99 32.8 ms, 0 errors, restart 0.022 s,
RSS 5 332 992 bytes. These numbers were produced on the same shared host and are
**not** a validation: the later 2026-12-01 cohort of the identical workload on the
same host produced 530.7 ops/s median with a 2.5× spread, which shows the host
contention dominates. The earlier run is retained as history, not as evidence for
the objectives.

**Observed and not explained:** throughput falls across rounds (3 699 → 1 609 →
1 131) while the workload keeps appending to 8 unbounded streams. The keyspace is
bounded but stream length is not, so this is consistent with per-append cost
growing with stream length — the same shape as the journal defect fixed in #710,
but on the in-memory/notification path. It is **not attributed**: host noise and
the Python generator are also candidates, and the run did not isolate them. The
stated SLOs use the median of three rounds precisely so a single drifting round
cannot fail them, and a stable long run needs a stream-length-bounded workload.

## Capacity plan

| Resource | Declared limit | Where it comes from |
| --- | --- | --- |
| Command execution | **one** owner thread | `R1`: single-owner data path is the supported mode; multi-owner is an experiment |
| Clients | 128 admitted by default, explicit `max number of clients reached` beyond that | `R1`/`R5` measured envelope |
| Payload | 64 MiB logical key/value budget by default, refused without partial application | `O1` payload accounting |
| Frames | 1 MiB argument / 2 MiB frame bounds, explicit errors | protocol limits |
| Queue growth | bounded output backpressure; subscribers dropped at the documented queue bound | `O6` |
| Connections per second | **~10 000 reconnects/s** sustained on the measured host with 0 failures (see report) | mixed-workload reconnect phase |
| Journal | appended per command; stream appends journal the entry, not the stream (post-#710); rewrite compacts | `D1`/`#710` |

The envelope is what one owner thread and the documented limits allow; it is not a
scaling claim and it says nothing about a second hardware generation.

## Retained limits

- One dedicated host, one CPU model, no second generation: not a hardware lab, no
  NUMA isolation, no frequency control (`P2` closes on *stated* SLOs and a
  controlled, non-shared host, not on commercial attestation).
- No independent acceptance: these objectives are stated by the project and
  checked mechanically; `S1`/`V3` remain open.
- Load-soak, multi-hour trends and tail distributions under coordinated omission
  remain tracked by `O9`, `P6` and `P3`.
