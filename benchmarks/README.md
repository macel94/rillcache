# Current benchmark performance

Generated: 2026-12-16T04:04:50Z · [Benchmark run #40](https://github.com/macel94/rillcache/actions/runs/49712463773) · [Tested source `8128f2f`](https://github.com/macel94/rillcache/commit/8128f2feacc9fdc89c462ea058b81c01c8991bfa)

**Benchmark job: success. Data: validated. Copilot review: completed.**

Benchmark attempt: 1; review attempt: 1. Preferred model: `gpt-6-luna` via **GitHub Copilot**.

[This report's permanent copy](https://github.com/macel94/rillcache/blob/main/benchmarks/reports/49712463773-1.md) · [Report history](https://github.com/macel94/rillcache/tree/main/benchmarks/reports) · [Methodology](https://github.com/macel94/rillcache/blob/main/docs/benchmarks.md)

## AI review

Actual model(s): **gpt-6-luna**. Selection: automatic-fallback. Authentication: workflow-token.

AI interpretation, **not measurements or a performance gate**. Verify claims against the deterministic tables below.

> Bottom line: In this validated cohort, Rillcache led the measured native SET workloads, including
> under an equal one-logical-CPU budget—but these results establish neither a general Redis/Valkey
> victory nor performance across broader functionality.
> 
> Throughput and batch tails: With equal one-CPU budgets, SET throughput was 95,282 commands/s at
> pipeline 1 (+10.3% vs Redis) and 1,090,428 at pipeline 16 (+23.7%). The corresponding whole-batch
> p99s were 98.9 µs vs 120.7 µs, and 136.8 µs vs 216.0 µs. These are batch percentiles, not
> per-request latency; do not divide them by pipeline depth. Default-threading results are separate:
> 95,536 and 1,107,082 commands/s, respectively. They should not be read as equal-CPU comparisons.
> 
> Resource and scheduling observations: In equal-one-CPU pipeline-16 SET, all servers used about 100%
> of one logical CPU; reported CPU was 0.92 µs/command for Rillcache and 1.14 for Redis. Endpoint RSS
> was 7.21 MiB vs 9.45 MiB, an approximate sample, not workload peak or allocator accounting.
> Rillcache recorded more voluntary and involuntary switches per command in this row; those counters
> cover matched thread lifetimes, not guaranteed process totals, and do not establish a cause. Idle
> CPU readings of zero are tick-quantized. In the separate fixed-worker group, the four-worker SET
> bridge measured about 49,195 commands/s versus 905,614 for the one-worker local owner; this is a
> bridge-saturation control, not a competitor or scaling comparison.
> 
> Uncertainty and next investigations: The report validates all 180 native records, but shared-VM
> measurements, three repetitions, and a small command subset limit generalization. First, collect
> per-request latency distributions across pipeline depths and repeat with randomized run order;
> current p99s describe whole batches. Second, profile matched-thread scheduling and CPU behavior
> during pinned pipeline-16 SET, where switch counts differ, to test whether scheduling or another
> factor explains the observed pattern without presuming causation.

## Measurements

**Data quality: complete.** 180/180 records validated across 4/4 complete profiles.


Hardware: AMD EPYC 9V74 80-Core Processor. Rust 1.100.1 (20ddd0171 2026-11-25).

References: Redis 8.12.2 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64 build=d2f246149ea1929e; Valkey 9.2.2 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64 build=f7256f5eca3750ba.

### SET at a glance

Median commands/s and median of the three runs' **whole-batch p99** values (µs). Positive rate delta means Rillcache is faster in this workload only.

| Profile | Rillcache cmd/s | Redis | Valkey | Rillcache vs Redis | Rillcache p99 µs | Redis p99 | Valkey p99 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| pipeline-1 | 95536 | 85849 | 83582 | +11.3% | 98.7 | 120.6 | 126.1 |
| pipeline-16 | 1107082 | 875764 | 755489 | +26.4% | 135.7 | 217.3 | 256.3 |
| single-core-pipeline-1 | 95282 | 86364 | 83862 | +10.3% | 98.9 | 120.7 | 126.3 |
| single-core-pipeline-16 | 1090428 | 881661 | 760683 | +23.7% | 136.8 | 216.0 | 254.7 |

CPU is relative to **one logical CPU**, so parallel servers can exceed 100%. Do not blend default-threading and single-core results or different pipelines. Shared VMs and unequal feature sets do not establish a general performance win or a cross-run regression.

<details>
<summary>pipeline-1: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 100000; clients: 8; pipeline: 1; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: inherited; client CPUs: inherited.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 99749 | 99469–100697 | 94.8 | 99.4 | 10.00 | 95.0 | 7.42 | 0.001990 | 0.000120 | unchanged |
| ping | redis | 89454 | 88992–89489 | 114.1 | 100.2 | 11.20 | 92.0 | 9.54 | 0.000160 | 0.000040 | unchanged |
| ping | valkey | 88160 | 88050–88568 | 116.1 | 100.3 | 11.40 | 90.4 | 8.67 | 0.000050 | 0.000060 | unchanged |
| set | rillcache | 95536 | 93070–96147 | 98.7 | 100.3 | 10.50 | 90.4 | 7.42 | 0.002080 | 0.000120 | unchanged |
| set | redis | 85849 | 85767–86162 | 120.6 | 99.6 | 11.60 | 87.9 | 9.56 | 0.000140 | 0.000040 | unchanged |
| set | valkey | 83582 | 83320–83667 | 126.1 | 100.3 | 12.00 | 86.7 | 8.40 | 0.000220 | 0.000050 | unchanged |
| get | rillcache | 97583 | 97462–97853 | 96.5 | 99.8 | 10.20 | 94.1 | 7.42 | 0.002030 | 0.000070 | unchanged |
| get | redis | 87421 | 85119–87631 | 118.3 | 99.6 | 11.40 | 88.9 | 9.54 | 0.000210 | 0.000040 | unchanged |
| get | valkey | 85099 | 84411–85425 | 122.5 | 99.9 | 11.70 | 88.0 | 8.39 | 0.000090 | 0.000070 | unchanged |
| set-nx-existing | rillcache | 97630 | 96424–98286 | 96.4 | 100.3 | 10.30 | 93.1 | 7.42 | 0.002030 | 0.000090 | unchanged |
| set-nx-existing | redis | 86608 | 86428–88166 | 119.8 | 99.6 | 11.50 | 87.0 | 9.54 | 0.000110 | 0.000050 | unchanged |
| set-nx-existing | valkey | 84920 | 84918–85047 | 122.8 | 100.2 | 11.80 | 88.9 | 8.39 | 0.000040 | 0.000070 | unchanged |
| set-xx-existing | rillcache | 95557 | 94895–96980 | 97.9 | 99.9 | 10.50 | 90.5 | 7.42 | 0.002090 | 0.000090 | unchanged |
| set-xx-existing | redis | 85733 | 85483–86221 | 121.1 | 99.4 | 11.60 | 87.9 | 9.54 | 0.000140 | 0.000050 | unchanged |
| set-xx-existing | valkey | 83402 | 82029–83720 | 126.6 | 100.0 | 12.00 | 87.5 | 8.39 | 0.000070 | 0.000050 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 6.15 | 6.15 | 295.9 | unchanged |
| redis | 1.000 | 0.000 | 9.34 | 9.34 | 10.0 | unchanged |
| valkey | 1.001 | 0.000 | 8.64 | 8.64 | 10.0 | unchanged |

</details>

<details>
<summary>pipeline-16: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 1000000; clients: 8; pipeline: 16; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: inherited; client CPUs: inherited.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 1449105 | 1447930–1455496 | 102.9 | 100.0 | 0.69 | 82.6 | 7.38 | 0.000137 | 0.000001 | unchanged |
| ping | redis | 1162561 | 1154339–1165396 | 152.0 | 99.9 | 0.86 | 73.3 | 9.54 | 0.000002 | 0.000003 | unchanged |
| ping | valkey | 1089092 | 1088387–1095018 | 166.4 | 99.6 | 0.91 | 66.3 | 8.63 | 0.000007 | 0.000004 | unchanged |
| set | rillcache | 1107082 | 1101767–1141542 | 135.7 | 100.2 | 0.90 | 64.8 | 7.38 | 0.000180 | 0.000009 | unchanged |
| set | redis | 875764 | 873022–882376 | 217.3 | 99.5 | 1.13 | 55.8 | 9.56 | 0.000006 | 0.000004 | unchanged |
| set | valkey | 755489 | 752411–757203 | 256.3 | 99.9 | 1.32 | 46.6 | 8.65 | 0.000003 | 0.000005 | unchanged |
| get | rillcache | 1260373 | 1255677–1285310 | 118.4 | 100.2 | 0.79 | 71.8 | 7.38 | 0.000157 | 0.000004 | unchanged |
| get | redis | 963783 | 963696–966831 | 193.3 | 99.5 | 1.03 | 58.3 | 9.57 | 0.000007 | 0.000004 | unchanged |
| get | valkey | 896487 | 850957–899317 | 210.6 | 99.5 | 1.12 | 60.3 | 8.67 | 0.000005 | 0.000005 | unchanged |
| set-nx-existing | rillcache | 1194183 | 1178761–1212068 | 123.7 | 100.2 | 0.83 | 70.6 | 7.38 | 0.000167 | 0.000004 | unchanged |
| set-nx-existing | redis | 895242 | 894413–898330 | 210.8 | 99.7 | 1.11 | 59.5 | 9.58 | 0.000013 | 0.000016 | unchanged |
| set-nx-existing | valkey | 857523 | 854626–858213 | 222.0 | 100.3 | 1.17 | 49.6 | 8.65 | 0.000009 | 0.000003 | unchanged |
| set-xx-existing | rillcache | 1108971 | 1099091–1132383 | 136.1 | 100.8 | 0.91 | 61.8 | 7.38 | 0.000180 | 0.000004 | unchanged |
| set-xx-existing | redis | 846042 | 844021–851668 | 225.9 | 99.8 | 1.18 | 57.6 | 9.55 | 0.000005 | 0.000004 | unchanged |
| set-xx-existing | valkey | 735686 | 734840–737868 | 263.8 | 100.6 | 1.37 | 55.9 | 8.65 | 0.000009 | 0.000006 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 6.05 | 6.05 | 295.9 | unchanged |
| redis | 1.000 | 0.000 | 9.32 | 9.32 | 10.0 | unchanged |
| valkey | 1.001 | 0.000 | 8.45 | 8.45 | 10.0 | unchanged |

</details>

<details>
<summary>single-core-pipeline-1: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 100000; clients: 8; pipeline: 1; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: 0; client CPUs: 1,2,3.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 98915 | 98519–100215 | 95.1 | 100.2 | 10.10 | 95.1 | 7.03 | 0.002000 | 0.002020 | unchanged |
| ping | redis | 89323 | 89128–89561 | 114.3 | 100.0 | 11.20 | 92.0 | 9.47 | 0.000190 | 0.000040 | unchanged |
| ping | valkey | 88109 | 88073–88227 | 116.6 | 100.4 | 11.40 | 90.4 | 8.54 | 0.000090 | 0.000040 | unchanged |
| set | rillcache | 95282 | 94926–95789 | 98.9 | 100.6 | 10.50 | 91.4 | 7.03 | 0.002080 | 0.002110 | unchanged |
| set | redis | 86364 | 86038–86483 | 120.7 | 100.1 | 11.60 | 87.9 | 9.49 | 0.000020 | 0.000020 | unchanged |
| set | valkey | 83862 | 83840–84100 | 126.3 | 100.6 | 12.00 | 85.8 | 8.55 | 0.000060 | 0.000030 | unchanged |
| get | rillcache | 95955 | 95937–97438 | 97.5 | 100.3 | 10.30 | 93.2 | 7.03 | 0.002070 | 0.002100 | unchanged |
| get | redis | 87439 | 87168–87658 | 118.4 | 99.9 | 11.40 | 87.8 | 9.47 | 0.000110 | 0.000030 | unchanged |
| get | valkey | 85306 | 85168–85594 | 121.6 | 100.5 | 11.80 | 89.0 | 8.54 | 0.000240 | 0.000050 | unchanged |
| set-nx-existing | rillcache | 95570 | 95296–96144 | 97.8 | 100.0 | 10.40 | 93.3 | 7.03 | 0.002080 | 0.002100 | unchanged |
| set-nx-existing | redis | 86659 | 86603–86716 | 120.1 | 100.4 | 11.60 | 87.1 | 9.47 | 0.000110 | 0.000020 | unchanged |
| set-nx-existing | valkey | 84900 | 84895–85144 | 122.5 | 99.3 | 11.70 | 89.0 | 8.54 | 0.000100 | 0.000040 | unchanged |
| set-xx-existing | rillcache | 94046 | 93556–95289 | 99.8 | 99.7 | 10.60 | 91.4 | 7.03 | 0.002110 | 0.002140 | unchanged |
| set-xx-existing | redis | 85856 | 85696–86111 | 121.4 | 100.2 | 11.70 | 86.3 | 9.47 | 0.000070 | 0.000040 | unchanged |
| set-xx-existing | valkey | 83761 | 83722–83982 | 126.2 | 99.9 | 11.90 | 86.7 | 8.54 | 0.000060 | 0.000040 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.77 | 5.77 | 295.9 | unchanged |
| redis | 1.000 | 0.000 | 9.27 | 9.27 | 10.0 | unchanged |
| valkey | 1.001 | 0.000 | 8.38 | 8.38 | 10.0 | unchanged |

</details>

<details>
<summary>single-core-pipeline-16: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 1000000; clients: 8; pipeline: 16; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: 0; client CPUs: 1,2,3.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 1444078 | 1417403–1454114 | 103.6 | 100.3 | 0.69 | 84.1 | 7.21 | 0.000138 | 0.000138 | unchanged |
| ping | redis | 1161377 | 1161039–1162439 | 152.6 | 99.8 | 0.86 | 75.6 | 9.43 | 0.000010 | 0.000003 | unchanged |
| ping | valkey | 1089106 | 1088803–1092844 | 166.2 | 100.5 | 0.92 | 67.7 | 8.64 | 0.000008 | 0.000003 | unchanged |
| set | rillcache | 1090428 | 1080729–1119303 | 136.8 | 100.5 | 0.92 | 64.5 | 7.21 | 0.000182 | 0.000185 | unchanged |
| set | redis | 881661 | 879555–882250 | 216.0 | 100.2 | 1.14 | 56.6 | 9.45 | 0.000006 | 0.000003 | unchanged |
| set | valkey | 760683 | 760398–760738 | 254.7 | 100.4 | 1.32 | 46.2 | 8.67 | 0.000011 | 0.000005 | unchanged |
| get | rillcache | 1267565 | 1259301–1277065 | 118.1 | 100.7 | 0.79 | 72.5 | 7.21 | 0.000157 | 0.000158 | unchanged |
| get | redis | 967753 | 966439–970109 | 192.3 | 99.6 | 1.03 | 58.3 | 9.46 | 0.000008 | 0.000003 | unchanged |
| get | valkey | 899347 | 897876–900205 | 209.7 | 99.8 | 1.11 | 59.5 | 8.69 | 0.000005 | 0.000002 | unchanged |
| set-nx-existing | rillcache | 1179608 | 1175907–1180032 | 125.8 | 100.3 | 0.85 | 69.4 | 7.21 | 0.000169 | 0.000171 | unchanged |
| set-nx-existing | redis | 902639 | 898787–904662 | 209.8 | 100.6 | 1.12 | 61.6 | 9.46 | 0.000005 | 0.000003 | unchanged |
| set-nx-existing | valkey | 857948 | 855588–858244 | 222.0 | 100.1 | 1.17 | 52.1 | 8.65 | 0.000004 | 0.000004 | unchanged |
| set-xx-existing | rillcache | 1084351 | 1035716–1092902 | 143.1 | 99.7 | 0.92 | 63.7 | 7.21 | 0.000184 | 0.000196 | unchanged |
| set-xx-existing | redis | 850954 | 849798–853022 | 223.8 | 99.8 | 1.17 | 60.7 | 9.43 | 0.000002 | 0.000003 | unchanged |
| set-xx-existing | valkey | 736553 | 736225–736692 | 263.7 | 99.4 | 1.35 | 55.9 | 8.65 | 0.000004 | 0.000002 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.92 | 5.92 | 295.9 | unchanged |
| redis | 1.000 | 0.000 | 9.21 | 9.21 | 10.0 | unchanged |
| valkey | 1.001 | 0.000 | 8.48 | 8.48 | 10.0 | unchanged |

</details>

### Fixed-worker mode measurements

30/30 separate embedded records validated. 8 clients; 10000 commands/workload/run; pipeline 16; three repetitions. These share the client/server host and inherited CPU affinity; they are **not native competitor comparisons or equal-per-core scaling evidence**. No process CPU/RSS accounting was collected for this group. Fixed lanes have a 1 ms idle polling wait. They actively poll for at most 50 µs after progress before returning to idle parking; this trades active CPU work for fewer premature sleeps, not epoll readiness or free CPU. Multiple lanes also request a cooperative yield after 100 µs of continuous active passes when more than one client is admitted. Progress does not rearm that separate budget; single lanes/lone clients do not periodically yield. This is checked between bounded passes, not a hard deadline or an OS fairness guarantee. The v2 interval restarts after a yield/park returns, excluding that explicit wait; involuntary descheduling can still consume wall time.

**The 1-worker row installs the local data owner. Every >1-worker lane submits through the single-owner compatibility Store bridge, so the 4-worker column is a bridge-saturation control, not a 1-to-4 scaling comparison.** See the [fixed-worker compatibility bound](https://github.com/macel94/rillcache/blob/main/docs/acceptance/fixed-worker-bound-2026-12-10.md) for per-lane wait and context-switch evidence. Do not read these columns as per-core scaling.

| Workload | 1-worker local median cmd/s | 1-worker local min–max | 4-worker bridge median cmd/s | 4-worker bridge min–max | 1-worker local batch p99 µs | 4-worker bridge batch p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| ping | 1252462 | 1235055–1278646 | 1950827 | 1802178–2053135 | 879.6 | 979.9 |
| set | 905614 | 898527–948807 | 49195 | 47301–49424 | 951.1 | 3851.9 |
| get | 1100320 | 1075146–1103684 | 49146 | 47886–49543 | 935.9 | 3744.4 |
| set-nx-existing | 1014938 | 997342–1041684 | 49404 | 49057–49446 | 931.6 | 3651.6 |
| set-xx-existing | 936566 | 907248–940404 | 48689 | 47884–48917 | 933.0 | 3994.0 |

### Interpretation limits

- Batch p99 is **not per-request p99**; never divide it by the pipeline length. Percentiles are not pooled across runs.
- CPU counters are tick-quantized; zero observed idle ticks do not prove zero CPU cost. CPU observation windows bracket, but are not identical to, request timers.
- RSS is an approximate endpoint sample, not allocator accounting or a workload peak; VmHWM includes startup, warmup and previous workloads.
- Context switches cover matched thread lifetimes only. Even unchanged endpoints cannot exclude threads born and destroyed between snapshots. PARTIAL coverage is not a process total.
- NX-existing measures rejected writes; XX-existing measures admitted overwrites. This is a small Redis-compatible subset, not equivalent functionality.
