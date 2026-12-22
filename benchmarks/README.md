# Current benchmark performance

Generated: 2026-12-22T16:14:46Z · [Benchmark run #41](https://github.com/macel94/rillcache/actions/runs/51101546782) · [Tested source `814589a`](https://github.com/macel94/rillcache/commit/814589a265dc089f99615a7dd82891a0678c9d84)

**Benchmark job: success. Data: validated. Copilot review: completed.**

Benchmark attempt: 1; review attempt: 1. Preferred model: `gpt-6-luna` via **GitHub Copilot**.

[This report's permanent copy](https://github.com/macel94/rillcache/blob/main/benchmarks/reports/51101546782-1.md) · [Report history](https://github.com/macel94/rillcache/tree/main/benchmarks/reports) · [Methodology](https://github.com/macel94/rillcache/blob/main/docs/benchmarks.md)

## AI review

Actual model(s): **gpt-6-luna**. Selection: automatic-fallback. Authentication: workflow-token.

AI interpretation, **not measurements or a performance gate**. Verify claims against the deterministic tables below.

> Bottom line: In this validated cohort, Rillcache leads the measured SET workloads at both default
> threading and an equal one-logical-CPU budget. These are workload-specific results, not a general
> Redis/Valkey victory.
> 
> At equal one-CPU, SET throughput was 66,199 commands/s at pipeline 1 and 754,200 at pipeline 16,
> versus Redis’s 59,560 and 603,135. The corresponding whole-batch p99s were 155.3 and 210.0 µs,
> versus 183.1 and 314.5 µs. Do not interpret these as per-request latency or divide by pipeline size.
> Default-threading results show a similar pattern: 66,003 and 770,195 commands/s, with batch p99s of
> 151.4 and 206.4 µs. These are separate budgets, not interchangeable comparisons.
> 
> CPU, memory, scheduling: Servers used about one logical CPU during active runs; SET CPU cost was
> 15.1–15.2 µs/command at pipeline 1 and 1.30–1.32 µs at pipeline 16. Rillcache’s reported system
> share was higher in these cases (about 90% and 61–64%) than Redis’s (84% and 56–61%). Rillcache’s
> voluntary switches/command were also higher: 0.00303 vs Redis 0.00012 at default pipeline 1, and
> 0.000258 vs 0.000007 at pipeline 16. These counters do not establish cause. Approximate active RSS
> endpoints were 7.09 MiB vs Redis 9.48 MiB at pipeline 16; these are not workload peaks. Idle CPU
> reads of 0.000% are tick-quantized; idle voluntary switches were about 296/s vs 10/s.
> 
> The separate fixed-worker group is not a native competitor or equal-per-core comparison. Its
> 4-worker SET bridge result (37,489 commands/s; batch p99 6,011 µs) is explicitly a bridge-saturation
> control, not scaling evidence.
> 
> Uncertainty and next investigations: Results are three-run medians on a shared VM; batch p99s and
> CPU observation windows have the stated limits, and RSS is an approximate endpoint sample. First,
> trace CPU/syscall and scheduler behavior to investigate the higher system share and voluntary-switch
> counts. Second, repeat pipeline-1 and pipeline-16 latency measurements with more runs and
> request-level latency distributions to determine how stable the observed batch-tail differences are.

## Measurements

**Data quality: complete.** 180/180 records validated across 4/4 complete profiles.


Hardware: AMD EPYC 7763 64-Core Processor. Rust 1.100.1 (20ddd0171 2026-11-25).

References: Redis 8.12.2 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64 build=5cce7121332ff34b; Valkey 9.2.2 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64 build=ffdcb058fa40feaa.

### SET at a glance

Median commands/s and median of the three runs' **whole-batch p99** values (µs). Positive rate delta means Rillcache is faster in this workload only.

| Profile | Rillcache cmd/s | Redis | Valkey | Rillcache vs Redis | Rillcache p99 µs | Redis p99 | Valkey p99 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| pipeline-1 | 66003 | 58908 | 57623 | +12.0% | 151.4 | 187.6 | 189.7 |
| pipeline-16 | 770195 | 600906 | 524945 | +28.2% | 206.4 | 315.2 | 369.9 |
| single-core-pipeline-1 | 66199 | 59560 | 58607 | +11.1% | 155.3 | 183.1 | 185.5 |
| single-core-pipeline-16 | 754200 | 603135 | 524786 | +25.0% | 210.0 | 314.5 | 368.9 |

CPU is relative to **one logical CPU**, so parallel servers can exceed 100%. Do not blend default-threading and single-core results or different pipelines. Shared VMs and unequal feature sets do not establish a general performance win or a cross-run regression.

<details>
<summary>pipeline-1: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 100000; clients: 8; pipeline: 1; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: inherited; client CPUs: inherited.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 70222 | 69198–70635 | 143.6 | 99.7 | 14.20 | 94.4 | 7.29 | 0.002870 | 0.000110 | unchanged |
| ping | redis | 60977 | 60861–61337 | 173.8 | 100.0 | 16.40 | 89.0 | 9.42 | 0.000080 | 0.000110 | unchanged |
| ping | valkey | 61083 | 60840–62015 | 175.4 | 99.5 | 16.30 | 87.2 | 8.68 | 0.000600 | 0.000070 | unchanged |
| set | rillcache | 66003 | 64531–66807 | 151.4 | 100.0 | 15.20 | 90.1 | 7.29 | 0.003030 | 0.000040 | unchanged |
| set | redis | 58908 | 58184–60160 | 187.6 | 100.1 | 17.00 | 83.7 | 9.42 | 0.000120 | 0.000080 | unchanged |
| set | valkey | 57623 | 57514–58011 | 189.7 | 100.0 | 17.40 | 84.3 | 8.68 | 0.000040 | 0.000050 | unchanged |
| get | rillcache | 66164 | 65757–66806 | 152.2 | 99.9 | 15.10 | 91.4 | 7.29 | 0.003000 | 0.000040 | unchanged |
| get | redis | 59335 | 59224–59992 | 182.1 | 100.2 | 16.90 | 86.2 | 9.42 | 0.000070 | 0.000050 | unchanged |
| get | valkey | 59175 | 59088–59495 | 183.1 | 99.9 | 16.90 | 82.8 | 8.68 | 0.000040 | 0.000070 | unchanged |
| set-nx-existing | rillcache | 66223 | 65441–66633 | 150.1 | 100.1 | 15.20 | 90.7 | 7.29 | 0.003010 | 0.000080 | unchanged |
| set-nx-existing | redis | 59567 | 58784–59629 | 183.3 | 100.2 | 16.80 | 83.3 | 9.42 | 0.000040 | 0.000040 | unchanged |
| set-nx-existing | valkey | 59386 | 59086–59393 | 182.9 | 99.8 | 16.90 | 83.3 | 8.68 | 0.000140 | 0.000060 | unchanged |
| set-xx-existing | rillcache | 65623 | 64479–66192 | 151.9 | 100.6 | 15.30 | 88.8 | 7.29 | 0.003020 | 0.000060 | unchanged |
| set-xx-existing | redis | 58309 | 58222–58478 | 185.9 | 100.0 | 17.10 | 85.5 | 9.42 | 0.000070 | 0.000050 | unchanged |
| set-xx-existing | valkey | 57484 | 57089–57590 | 192.7 | 100.0 | 17.40 | 83.9 | 8.68 | 0.000190 | 0.000060 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.90 | 5.90 | 295.9 | unchanged |
| redis | 1.001 | 0.000 | 9.22 | 9.22 | 10.0 | unchanged |
| valkey | 1.001 | 0.000 | 8.54 | 8.54 | 10.0 | unchanged |

</details>

<details>
<summary>pipeline-16: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 1000000; clients: 8; pipeline: 16; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: inherited; client CPUs: inherited.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 1034915 | 1032289–1048079 | 151.4 | 100.4 | 0.97 | 85.6 | 7.09 | 0.000191 | 0.000004 | unchanged |
| ping | redis | 817463 | 813304–821538 | 220.6 | 100.0 | 1.22 | 75.4 | 9.48 | 0.000009 | 0.000003 | unchanged |
| ping | valkey | 755796 | 753804–760379 | 242.6 | 99.6 | 1.32 | 61.8 | 8.80 | 0.000007 | 0.000007 | unchanged |
| set | rillcache | 770195 | 767114–770629 | 206.4 | 99.7 | 1.30 | 60.8 | 7.09 | 0.000258 | 0.000005 | unchanged |
| set | redis | 600906 | 600704–610066 | 315.2 | 100.3 | 1.67 | 58.7 | 9.48 | 0.000007 | 0.000006 | unchanged |
| set | valkey | 524945 | 521749–526716 | 369.9 | 100.2 | 1.91 | 52.6 | 8.78 | 0.000005 | 0.000008 | unchanged |
| get | rillcache | 878365 | 874635–881539 | 175.4 | 99.7 | 1.14 | 73.0 | 7.09 | 0.000226 | 0.000009 | unchanged |
| get | redis | 673760 | 673275–674459 | 276.8 | 99.7 | 1.48 | 61.9 | 9.48 | 0.000007 | 0.000007 | unchanged |
| get | valkey | 629031 | 628325–631131 | 299.3 | 99.9 | 1.59 | 61.0 | 8.79 | 0.000004 | 0.000007 | unchanged |
| set-nx-existing | rillcache | 847385 | 841132–858512 | 190.6 | 100.1 | 1.19 | 68.1 | 7.09 | 0.000235 | 0.000009 | unchanged |
| set-nx-existing | redis | 630285 | 630078–640157 | 297.1 | 100.2 | 1.59 | 64.8 | 9.48 | 0.000005 | 0.000006 | unchanged |
| set-nx-existing | valkey | 600867 | 600628–604057 | 315.1 | 100.3 | 1.67 | 59.9 | 8.79 | 0.000008 | 0.000005 | unchanged |
| set-xx-existing | rillcache | 775032 | 752192–776080 | 204.4 | 100.1 | 1.30 | 63.6 | 7.09 | 0.000255 | 0.000011 | unchanged |
| set-xx-existing | redis | 583117 | 581054–583919 | 327.7 | 100.4 | 1.72 | 55.8 | 9.49 | 0.000006 | 0.000006 | unchanged |
| set-xx-existing | valkey | 513052 | 511031–514319 | 378.3 | 99.8 | 1.94 | 55.7 | 8.79 | 0.000013 | 0.000007 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.65 | 5.65 | 295.9 | unchanged |
| redis | 1.001 | 0.000 | 9.26 | 9.26 | 10.0 | unchanged |
| valkey | 1.001 | 0.000 | 8.59 | 8.59 | 10.0 | unchanged |

</details>

<details>
<summary>single-core-pipeline-1: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 100000; clients: 8; pipeline: 1; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: 0; client CPUs: 1,2,3.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 70141 | 69389–70843 | 144.7 | 99.9 | 14.20 | 94.3 | 7.13 | 0.002830 | 0.002890 | unchanged |
| ping | redis | 62530 | 62447–62921 | 170.2 | 99.9 | 16.00 | 90.0 | 9.28 | 0.000070 | 0.000050 | unchanged |
| ping | valkey | 61750 | 61642–61935 | 173.1 | 100.0 | 16.20 | 87.7 | 8.58 | 0.000060 | 0.000060 | unchanged |
| set | rillcache | 66199 | 65433–66928 | 155.3 | 99.7 | 15.10 | 90.1 | 7.13 | 0.002990 | 0.003010 | unchanged |
| set | redis | 59560 | 59538–59608 | 183.1 | 100.6 | 16.90 | 83.8 | 9.28 | 0.000050 | 0.000050 | unchanged |
| set | valkey | 58607 | 58370–58727 | 185.5 | 99.8 | 17.00 | 84.8 | 8.58 | 0.000050 | 0.000050 | unchanged |
| get | rillcache | 68309 | 68307–68512 | 148.0 | 100.0 | 14.60 | 91.8 | 7.13 | 0.002900 | 0.002940 | unchanged |
| get | redis | 60844 | 60761–60879 | 176.9 | 99.8 | 16.40 | 86.6 | 9.28 | 0.000150 | 0.000030 | unchanged |
| get | valkey | 60078 | 59776–60208 | 180.8 | 99.9 | 16.70 | 84.3 | 8.58 | 0.000200 | 0.000110 | unchanged |
| set-nx-existing | rillcache | 66893 | 66777–67634 | 149.7 | 100.1 | 14.90 | 90.6 | 7.13 | 0.002970 | 0.003000 | unchanged |
| set-nx-existing | redis | 60290 | 60233–60360 | 179.2 | 99.6 | 16.50 | 86.1 | 9.28 | 0.000070 | 0.000040 | unchanged |
| set-nx-existing | valkey | 59991 | 59975–60017 | 181.2 | 100.2 | 16.70 | 83.8 | 8.58 | 0.000140 | 0.000050 | unchanged |
| set-xx-existing | rillcache | 66129 | 65427–66386 | 153.0 | 100.1 | 15.10 | 88.7 | 7.13 | 0.002990 | 0.003030 | unchanged |
| set-xx-existing | redis | 59433 | 59415–59490 | 183.6 | 99.8 | 16.80 | 82.6 | 9.28 | 0.000030 | 0.000050 | unchanged |
| set-xx-existing | valkey | 58319 | 58286–58335 | 187.8 | 99.7 | 17.10 | 84.3 | 8.58 | 0.000170 | 0.000050 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.68 | 5.68 | 296.9 | unchanged |
| redis | 1.000 | 0.000 | 9.08 | 9.08 | 10.0 | unchanged |
| valkey | 1.001 | 0.000 | 8.44 | 8.44 | 10.0 | unchanged |

</details>

<details>
<summary>single-core-pipeline-16: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 1000000; clients: 8; pipeline: 16; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: 0; client CPUs: 1,2,3.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 1021154 | 1014077–1035008 | 158.6 | 99.3 | 0.98 | 84.7 | 7.12 | 0.000194 | 0.000198 | unchanged |
| ping | redis | 819202 | 809852–829158 | 223.9 | 99.9 | 1.22 | 77.0 | 9.36 | 0.000009 | 0.000005 | unchanged |
| ping | valkey | 756436 | 756348–767834 | 245.3 | 99.8 | 1.32 | 64.3 | 8.59 | 0.000010 | 0.000006 | unchanged |
| set | rillcache | 754200 | 752334–756388 | 210.0 | 99.8 | 1.32 | 61.4 | 7.12 | 0.000263 | 0.000267 | unchanged |
| set | redis | 603135 | 594627–605363 | 314.5 | 99.9 | 1.66 | 60.8 | 9.36 | 0.000008 | 0.000006 | unchanged |
| set | valkey | 524786 | 524016–524923 | 368.9 | 100.2 | 1.91 | 51.8 | 8.58 | 0.000010 | 0.000006 | unchanged |
| get | rillcache | 860379 | 856361–880388 | 180.6 | 100.3 | 1.17 | 70.2 | 7.12 | 0.000232 | 0.000234 | unchanged |
| get | redis | 674135 | 672045–681777 | 277.3 | 99.5 | 1.48 | 63.1 | 9.36 | 0.000003 | 0.000006 | unchanged |
| get | valkey | 622710 | 618921–622902 | 307.9 | 100.2 | 1.61 | 62.1 | 8.58 | 0.000009 | 0.000006 | unchanged |
| set-nx-existing | rillcache | 839348 | 827766–865965 | 188.3 | 100.1 | 1.19 | 66.4 | 7.12 | 0.000236 | 0.000240 | unchanged |
| set-nx-existing | redis | 627105 | 625827–629773 | 305.6 | 99.7 | 1.59 | 61.6 | 9.36 | 0.000002 | 0.000005 | unchanged |
| set-nx-existing | valkey | 598988 | 597654–602533 | 319.6 | 99.8 | 1.67 | 60.5 | 8.58 | 0.000008 | 0.000007 | unchanged |
| set-xx-existing | rillcache | 749373 | 749179–771432 | 208.6 | 99.6 | 1.33 | 63.1 | 7.12 | 0.000265 | 0.000269 | unchanged |
| set-xx-existing | redis | 577720 | 577422–579627 | 332.7 | 99.9 | 1.73 | 56.1 | 9.36 | 0.000008 | 0.000007 | unchanged |
| set-xx-existing | valkey | 509872 | 508519–513002 | 383.5 | 99.6 | 1.96 | 54.6 | 8.59 | 0.000004 | 0.000007 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.63 | 5.63 | 296.9 | unchanged |
| redis | 1.000 | 0.000 | 9.14 | 9.14 | 10.0 | unchanged |
| valkey | 1.001 | 0.000 | 8.39 | 8.39 | 10.0 | unchanged |

</details>

### Fixed-worker mode measurements

30/30 separate embedded records validated. 8 clients; 10000 commands/workload/run; pipeline 16; three repetitions. These share the client/server host and inherited CPU affinity; they are **not native competitor comparisons or equal-per-core scaling evidence**. No process CPU/RSS accounting was collected for this group. Fixed lanes have a 1 ms idle polling wait. They actively poll for at most 50 µs after progress before returning to idle parking; this trades active CPU work for fewer premature sleeps, not epoll readiness or free CPU. Multiple lanes also request a cooperative yield after 100 µs of continuous active passes when more than one client is admitted. Progress does not rearm that separate budget; single lanes/lone clients do not periodically yield. This is checked between bounded passes, not a hard deadline or an OS fairness guarantee. The v2 interval restarts after a yield/park returns, excluding that explicit wait; involuntary descheduling can still consume wall time.

**The 1-worker row installs the local data owner. Every >1-worker lane submits through the single-owner compatibility Store bridge, so the 4-worker column is a bridge-saturation control, not a 1-to-4 scaling comparison.** See the [fixed-worker compatibility bound](https://github.com/macel94/rillcache/blob/main/docs/acceptance/fixed-worker-bound-2026-12-10.md) for per-lane wait and context-switch evidence. Do not read these columns as per-core scaling.

| Workload | 1-worker local median cmd/s | 1-worker local min–max | 4-worker bridge median cmd/s | 4-worker bridge min–max | 1-worker local batch p99 µs | 4-worker bridge batch p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| ping | 931253 | 923084–947591 | 1385164 | 1367511–1728759 | 895.8 | 1041.9 |
| set | 694042 | 668040–699031 | 37489 | 36876–38472 | 924.4 | 6011.0 |
| get | 792500 | 778373–813836 | 37695 | 37634–38022 | 906.8 | 6089.4 |
| set-nx-existing | 756714 | 718434–769570 | 37594 | 37324–38235 | 922.5 | 6657.2 |
| set-xx-existing | 691930 | 673778–702142 | 37286 | 36490–37308 | 919.2 | 6267.2 |

### Interpretation limits

- Batch p99 is **not per-request p99**; never divide it by the pipeline length. Percentiles are not pooled across runs.
- CPU counters are tick-quantized; zero observed idle ticks do not prove zero CPU cost. CPU observation windows bracket, but are not identical to, request timers.
- RSS is an approximate endpoint sample, not allocator accounting or a workload peak; VmHWM includes startup, warmup and previous workloads.
- Context switches cover matched thread lifetimes only. Even unchanged endpoints cannot exclude threads born and destroyed between snapshots. PARTIAL coverage is not a process total.
- NX-existing measures rejected writes; XX-existing measures admitted overwrites. This is a small Redis-compatible subset, not equivalent functionality.
