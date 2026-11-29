**Latest attempt is incomplete or failed. [Last successful numeric report](https://github.com/macel94/rillcache/blob/main/benchmarks/reports/46241485728-1.md).**

# Current benchmark performance

Generated: 2026-11-29T12:52:46Z · [Benchmark run #36](https://github.com/macel94/rillcache/actions/runs/46262784222) · [Tested source `e8a082e`](https://github.com/macel94/rillcache/commit/e8a082e72c36c7f4fcfc8effe8fa7eefd5012ee5)

**Benchmark job: cancelled. Data: INCOMPLETE / INVALID. Copilot review: not run: benchmark failed or evidence is incomplete/invalid.**

Benchmark attempt: 1; review attempt: 1. Preferred model: `gpt-6-luna` via **GitHub Copilot**.

[This report's permanent copy](https://github.com/macel94/rillcache/blob/main/benchmarks/reports/46262784222-1.md) · [Report history](https://github.com/macel94/rillcache/tree/main/benchmarks/reports) · [Methodology](https://github.com/macel94/rillcache/blob/main/docs/benchmarks.md)

## AI review

Actual model(s): **none recorded**. Selection: not-run. Authentication: not-run.

**No AI assessment was accepted.** not run: benchmark failed or evidence is incomplete/invalid. The numeric tables remain independently generated. An unavailable preferred model may use Copilot automatic selection, but an unverified assessment is never presented as complete.


## Measurements

**Data quality: INCOMPLETE / INVALID.** 135/180 records validated across 3/4 complete profiles.

- single-core-pipeline-16: file unavailable

Hardware: AMD EPYC 7763 64-Core Processor. Rust 1.100.0 (0ef1bc386 2026-11-09).

References: Redis 8.10.2 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64 build=60cb0f4793ed4868; Valkey 9.1.2 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64 build=fd720c6c3a99adca.

### SET at a glance

Median commands/s and median of the three runs' **whole-batch p99** values (µs). Positive rate delta means Rillcache is faster in this workload only.

| Profile | Rillcache cmd/s | Redis | Valkey | Rillcache vs Redis | Rillcache p99 µs | Redis p99 | Valkey p99 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| pipeline-1 | 68742 | 62336 | 60698 | +10.3% | 141.9 | 174.1 | 179.8 |
| pipeline-16 | 791552 | 621429 | 557972 | +27.4% | 192.1 | 305.4 | 344.8 |
| single-core-pipeline-1 | 69383 | 61915 | 60857 | +12.1% | 140.4 | 175.3 | 179.8 |

CPU is relative to **one logical CPU**, so parallel servers can exceed 100%. Do not blend default-threading and single-core results or different pipelines. Shared VMs and unequal feature sets do not establish a general performance win or a cross-run regression.

<details>
<summary>pipeline-1: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 100000; clients: 8; pipeline: 1; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: inherited; client CPUs: inherited.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 72865 | 72491–74724 | 135.6 | 100.0 | 13.70 | 94.2 | 6.61 | 0.000020 | 0.000090 | unchanged |
| ping | redis | 65339 | 65205–65804 | 162.6 | 99.3 | 15.20 | 89.0 | 8.95 | 0.000290 | 0.000080 | unchanged |
| ping | valkey | 64320 | 64059–64461 | 165.9 | 99.9 | 15.50 | 87.3 | 8.26 | 0.000240 | 0.000050 | unchanged |
| set | rillcache | 68742 | 67865–69429 | 141.9 | 100.0 | 14.60 | 89.1 | 6.61 | 0.000020 | 0.000030 | unchanged |
| set | redis | 62336 | 61797–62402 | 174.1 | 100.3 | 16.10 | 85.1 | 8.95 | 0.000040 | 0.000050 | unchanged |
| set | valkey | 60698 | 60565–60960 | 179.8 | 100.5 | 16.50 | 81.2 | 8.27 | 0.000040 | 0.000040 | unchanged |
| get | rillcache | 70558 | 70168–70662 | 138.0 | 99.6 | 14.10 | 90.9 | 6.61 | 0.000010 | 0.000040 | unchanged |
| get | redis | 63424 | 63401–65084 | 170.2 | 99.6 | 15.70 | 86.9 | 8.95 | 0.000060 | 0.000080 | unchanged |
| get | valkey | 62273 | 62168–64619 | 173.9 | 99.5 | 16.00 | 85.1 | 8.27 | 0.000440 | 0.000460 | unchanged |
| set-nx-existing | rillcache | 69103 | 69021–70637 | 140.5 | 100.1 | 14.50 | 91.7 | 6.61 | 0.000010 | 0.000020 | unchanged |
| set-nx-existing | redis | 62790 | 62540–62995 | 172.4 | 100.0 | 16.00 | 85.0 | 8.95 | 0.000240 | 0.000100 | unchanged |
| set-nx-existing | valkey | 62172 | 62166–62248 | 173.4 | 100.1 | 16.10 | 85.7 | 8.27 | 0.000130 | 0.000060 | unchanged |
| set-xx-existing | rillcache | 68143 | 67770–68610 | 143.0 | 100.2 | 14.70 | 89.1 | 6.61 | 0.000010 | 0.000030 | unchanged |
| set-xx-existing | redis | 61603 | 61413–61725 | 176.2 | 99.8 | 16.20 | 85.2 | 8.95 | 0.000040 | 0.000060 | unchanged |
| set-xx-existing | valkey | 60565 | 60402–60927 | 179.9 | 99.9 | 16.50 | 79.4 | 8.27 | 0.000070 | 0.000060 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.33 | 5.33 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.75 | 8.75 | 10.0 | unchanged |
| valkey | 1.001 | 0.000 | 8.12 | 8.12 | 10.0 | unchanged |

</details>

<details>
<summary>pipeline-16: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 1000000; clients: 8; pipeline: 16; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: inherited; client CPUs: inherited.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 1081192 | 1051813–1082645 | 144.2 | 99.6 | 0.93 | 84.9 | 6.71 | 0.000003 | 0.000007 | unchanged |
| ping | redis | 833711 | 830697–841534 | 215.9 | 100.1 | 1.20 | 74.8 | 8.84 | 0.000003 | 0.000006 | unchanged |
| ping | valkey | 777312 | 776536–784990 | 235.9 | 100.1 | 1.28 | 65.6 | 8.17 | 0.000006 | 0.000007 | unchanged |
| set | rillcache | 791552 | 791193–807302 | 192.1 | 100.5 | 1.27 | 64.6 | 6.71 | 0.000002 | 0.000006 | unchanged |
| set | redis | 621429 | 620241–621789 | 305.4 | 100.5 | 1.62 | 65.4 | 8.84 | 0.000003 | 0.000009 | unchanged |
| set | valkey | 557972 | 556160–558590 | 344.8 | 99.5 | 1.79 | 48.9 | 8.17 | 0.000002 | 0.000006 | unchanged |
| get | rillcache | 931669 | 924747–937541 | 166.9 | 99.7 | 1.07 | 73.6 | 6.71 | 0.000001 | 0.000006 | unchanged |
| get | redis | 695606 | 695489–695936 | 268.2 | 100.1 | 1.44 | 63.9 | 8.85 | 0.000010 | 0.000007 | unchanged |
| get | valkey | 638081 | 634893–642853 | 296.3 | 100.3 | 1.58 | 49.4 | 8.17 | 0.000006 | 0.000006 | unchanged |
| set-nx-existing | rillcache | 894583 | 882169–906400 | 173.4 | 100.5 | 1.12 | 67.0 | 6.71 | 0.000001 | 0.000004 | unchanged |
| set-nx-existing | redis | 648491 | 647177–649292 | 291.4 | 99.8 | 1.54 | 52.6 | 8.84 | 0.000005 | 0.000006 | unchanged |
| set-nx-existing | valkey | 614970 | 614853–615850 | 308.8 | 100.4 | 1.63 | 62.3 | 8.17 | 0.000004 | 0.000009 | unchanged |
| set-xx-existing | rillcache | 796114 | 776924–799015 | 193.9 | 100.2 | 1.26 | 60.3 | 6.71 | 0.000003 | 0.000006 | unchanged |
| set-xx-existing | redis | 600341 | 599237–600706 | 317.5 | 100.0 | 1.67 | 57.5 | 8.85 | 0.000010 | 0.000012 | unchanged |
| set-xx-existing | valkey | 539759 | 538599–540406 | 357.1 | 100.0 | 1.85 | 41.4 | 8.17 | 0.000007 | 0.000008 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.36 | 5.36 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.62 | 8.62 | 10.0 | unchanged |
| valkey | 1.001 | 0.000 | 7.98 | 7.98 | 10.0 | unchanged |

</details>

<details>
<summary>single-core-pipeline-1: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 100000; clients: 8; pipeline: 1; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: 0; client CPUs: 1,2,3.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 72920 | 72704–72961 | 133.6 | 99.9 | 13.70 | 94.2 | 6.77 | 0.000020 | 0.000080 | unchanged |
| ping | redis | 65205 | 64868–65265 | 163.3 | 99.7 | 15.30 | 89.5 | 8.81 | 0.000190 | 0.000080 | unchanged |
| ping | valkey | 64028 | 63998–64113 | 167.2 | 99.9 | 15.60 | 87.2 | 8.11 | 0.000110 | 0.000090 | unchanged |
| set | rillcache | 69383 | 68502–70024 | 140.4 | 100.1 | 14.40 | 89.5 | 6.77 | 0.000010 | 0.000070 | unchanged |
| set | redis | 61915 | 61791–61982 | 175.3 | 99.7 | 16.10 | 85.1 | 8.82 | 0.000020 | 0.000070 | unchanged |
| set | valkey | 60857 | 60680–60911 | 179.8 | 100.1 | 16.50 | 81.2 | 8.12 | 0.000060 | 0.000050 | unchanged |
| get | rillcache | 70874 | 70585–70919 | 137.9 | 99.5 | 14.10 | 92.9 | 6.77 | 0.000020 | 0.000070 | unchanged |
| get | redis | 63277 | 63266–63356 | 170.1 | 100.6 | 15.90 | 86.2 | 8.82 | 0.000140 | 0.000060 | unchanged |
| get | valkey | 62278 | 62246–62394 | 173.4 | 100.2 | 16.10 | 85.7 | 8.12 | 0.000060 | 0.000070 | unchanged |
| set-nx-existing | rillcache | 70326 | 70324–70657 | 138.6 | 100.3 | 14.20 | 90.8 | 6.77 | 0.000010 | 0.000070 | unchanged |
| set-nx-existing | redis | 62406 | 62384–62567 | 172.8 | 100.4 | 16.10 | 85.1 | 8.82 | 0.000010 | 0.000060 | unchanged |
| set-nx-existing | valkey | 61962 | 61911–62152 | 174.2 | 100.3 | 16.20 | 84.6 | 8.12 | 0.000080 | 0.000050 | unchanged |
| set-xx-existing | rillcache | 69374 | 68556–69621 | 140.7 | 100.1 | 14.40 | 91.0 | 6.77 | 0.000020 | 0.000060 | unchanged |
| set-xx-existing | redis | 61429 | 61247–61561 | 176.6 | 100.3 | 16.30 | 82.9 | 8.82 | 0.000040 | 0.000070 | unchanged |
| set-xx-existing | valkey | 60734 | 60667–60745 | 179.2 | 99.6 | 16.40 | 81.1 | 8.12 | 0.000060 | 0.000060 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.23 | 5.23 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.62 | 8.62 | 10.0 | unchanged |
| valkey | 1.001 | 0.000 | 7.96 | 7.96 | 10.0 | unchanged |

</details>

### Fixed-worker mode measurements

30/30 separate embedded records validated. 8 clients; 10000 commands/workload/run; pipeline 16; three repetitions. These share the client/server host and inherited CPU affinity; they are **not native competitor comparisons or equal-per-core scaling evidence**. No process CPU/RSS accounting was collected for this group. Fixed lanes have a 1 ms idle polling wait. They actively poll for at most 50 µs after progress before returning to idle parking; this trades active CPU work for fewer premature sleeps, not epoll readiness or free CPU. Multiple lanes also request a cooperative yield after 100 µs of continuous active passes when more than one client is admitted. Progress does not rearm that separate budget; single lanes/lone clients do not periodically yield. This is checked between bounded passes, not a hard deadline or an OS fairness guarantee. The v2 interval restarts after a yield/park returns, excluding that explicit wait; involuntary descheduling can still consume wall time.

| Workload | 1 worker median cmd/s | 1 worker min–max | 4 workers median cmd/s | 4 workers min–max | 1 worker batch p99 µs | 4 workers batch p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| ping | 937225 | 889658–959624 | 1532364 | 1393371–1547632 | 923.1 | 863.0 |
| set | 725351 | 710149–742905 | 37058 | 36882–37925 | 958.2 | 5526.5 |
| get | 796230 | 783657–840099 | 37675 | 37552–37693 | 940.4 | 6098.9 |
| set-nx-existing | 811563 | 784785–815348 | 38016 | 37722–38213 | 942.9 | 5517.9 |
| set-xx-existing | 738907 | 726694–741353 | 37322 | 37053–37606 | 928.8 | 5933.3 |

### Interpretation limits

- Batch p99 is **not per-request p99**; never divide it by the pipeline length. Percentiles are not pooled across runs.
- CPU counters are tick-quantized; zero observed idle ticks do not prove zero CPU cost. CPU observation windows bracket, but are not identical to, request timers.
- RSS is an approximate endpoint sample, not allocator accounting or a workload peak; VmHWM includes startup, warmup and previous workloads.
- Context switches cover matched thread lifetimes only. Even unchanged endpoints cannot exclude threads born and destroyed between snapshots. PARTIAL coverage is not a process total.
- NX-existing measures rejected writes; XX-existing measures admitted overwrites. This is a small Redis-compatible subset, not equivalent functionality.
