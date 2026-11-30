# Current benchmark performance

Generated: 2026-11-29T13:55:02Z · [Benchmark run #37](https://github.com/macel94/rillcache/actions/runs/46268668311) · [Tested source `3c2a624`](https://github.com/macel94/rillcache/commit/3c2a624bb8c0202afdc887602b41b3381ca95b2f)

**Benchmark job: success. Data: validated. Copilot review: completed.**

Benchmark attempt: 1; review attempt: 1. Preferred model: `gpt-6-luna` via **GitHub Copilot**.

[This report's permanent copy](https://github.com/macel94/rillcache/blob/main/benchmarks/reports/46268668311-1.md) · [Report history](https://github.com/macel94/rillcache/tree/main/benchmarks/reports) · [Methodology](https://github.com/macel94/rillcache/blob/main/docs/benchmarks.md)

## AI review

Actual model(s): **mai-code-2-flash**. Selection: automatic-fallback. Authentication: workflow-token.

AI interpretation, **not measurements or a performance gate**. Verify claims against the deterministic tables below.

> Bottom line: In the native 180-record cohort, Rillcache led Redis and Valkey in every listed
> workload and pipeline, including equal-one-CPU profiles. This is workload-specific evidence, not a
> general Redis/Valkey or Rust victory.
> 
> Throughthroughput and tails: At default threading with pipeline 16, SET reached 1,370,534 cmd/s,
> versus 1,135,862 Redis and 1,009,596 Valkey; SET p99 was 107.6 µs versus 162.0 and 187.3 µs.
> Pipeline 1 was smaller: 115,017 SET cmd/s versus 108,421 and 105,308, with 81.0 µs batch p99 versus
> 93.6 and 97.2 µs. At one server CPU, the SET gaps were nearly unchanged: 1,380,005 versus 1,132,931
> versus 1,012,064 at pipeline 16, and 115,781 versus 108,625 versus 104,892 at pipeline 1. Batch p99
> is whole-batch latency; it is not per-request latency and must not be divided by pipeline length.
> 
> CPU/RSS/scheduling: Pipeline-16 SET CPU cost was 0.72 µs/cmd for Rillcache, 0.88 Redis, and 0.99
> Valkey. Pipeline-1 values were 8.7, 9.2, and 9.4 µs/cmd. Idle observations showed Rillcache at
> 5.35–5.47 MiB RSS versus roughly 8.57–8.60 Redis and 8.12–8.20 Valkey; these are approximate
> endpoints, not peaks or allocator totals. VmHWM was also lifetime-peak data, so it cannot establish
> workload RSS. Context-switch metrics were sparse—Rillcache often 0.000001–0.000010 voluntary
> switches/cmd versus higher competitor figures—but cover matched thread lifetimes only. Counters do
> not identify a cause.
> 
> Uncertainty: Differences are modest on pipeline 1, and profiles share VM conditions, unlike a
> universal implementation comparison. NX-existing rejects writes, while XX-existing admits
> overwrites. Fixed-worker results are separate: 4-worker SET fell to 56,552 cmd/s with 3,147.7 µs
> batch p99 versus 1,131,860 and 1,007.0 µs for one worker. That group was not process-accounted or
> native-comparable.
> 
> Next investigations:
> 
>  1. Repeat native pipeline 16 across longer warmups, varying key counts and payload sizes,
> correlating tail distributions with CPU ticks and context-switch windows rather than citing
> aggregate counters alone.
>  2. Investigate fixed-worker 4-lane SET/GET degradation: trace lane admission, parking, progress
> passes, and cooperative yields under instrumented 1-, 2-, 4-, and 8-lane profiles.

## Measurements

**Data quality: complete.** 180/180 records validated across 4/4 complete profiles.


Hardware: AMD EPYC 9V45 96-Core Processor. Rust 1.100.0 (0ef1bc386 2026-11-09).

References: Redis 8.10.2 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64 build=bd3690c645ea4fa; Valkey 9.1.2 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64 build=9da6a4c9cfa8b588.

### SET at a glance

Median commands/s and median of the three runs' **whole-batch p99** values (µs). Positive rate delta means Rillcache is faster in this workload only.

| Profile | Rillcache cmd/s | Redis | Valkey | Rillcache vs Redis | Rillcache p99 µs | Redis p99 | Valkey p99 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| pipeline-1 | 115017 | 108421 | 105308 | +6.1% | 81.0 | 93.6 | 97.2 |
| pipeline-16 | 1370534 | 1135862 | 1009596 | +20.7% | 107.6 | 162.0 | 187.3 |
| single-core-pipeline-1 | 115781 | 108625 | 104892 | +6.6% | 79.5 | 92.9 | 97.5 |
| single-core-pipeline-16 | 1380005 | 1132931 | 1012064 | +21.8% | 107.0 | 163.7 | 187.0 |

CPU is relative to **one logical CPU**, so parallel servers can exceed 100%. Do not blend default-threading and single-core results or different pipelines. Shared VMs and unequal feature sets do not establish a general performance win or a cross-run regression.

<details>
<summary>pipeline-1: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 100000; clients: 8; pipeline: 1; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: inherited; client CPUs: inherited.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 119023 | 118463–120279 | 77.5 | 99.5 | 8.40 | 96.4 | 6.91 | 0.000010 | 0.000060 | unchanged |
| ping | redis | 110402 | 109965–111742 | 90.7 | 99.4 | 9.00 | 91.0 | 8.79 | 0.000140 | 0.000030 | unchanged |
| ping | valkey | 108256 | 108005–109781 | 92.8 | 100.4 | 9.30 | 91.4 | 8.27 | 0.000190 | 0.000050 | unchanged |
| set | rillcache | 115017 | 113282–115818 | 81.0 | 100.0 | 8.70 | 92.0 | 6.91 | 0.000010 | 0.000050 | unchanged |
| set | redis | 108421 | 106494–108735 | 93.6 | 100.0 | 9.20 | 88.0 | 8.79 | 0.000170 | 0.000040 | unchanged |
| set | valkey | 105308 | 104840–106324 | 97.2 | 99.6 | 9.40 | 88.3 | 8.30 | 0.000120 | 0.000060 | unchanged |
| get | rillcache | 117193 | 115833–120302 | 79.0 | 99.6 | 8.50 | 94.2 | 6.91 | 0.000010 | 0.000070 | unchanged |
| get | redis | 106210 | 105358–110117 | 97.5 | 100.1 | 9.40 | 90.4 | 8.80 | 0.000420 | 0.000050 | unchanged |
| get | valkey | 106478 | 105590–106991 | 96.0 | 100.0 | 9.40 | 89.4 | 8.31 | 0.000340 | 0.000050 | unchanged |
| set-nx-existing | rillcache | 116777 | 115781–118017 | 79.0 | 100.4 | 8.60 | 93.0 | 6.91 | 0.000020 | 0.000080 | unchanged |
| set-nx-existing | redis | 107161 | 106113–109215 | 94.9 | 100.4 | 9.30 | 90.2 | 8.81 | 0.000070 | 0.000030 | unchanged |
| set-nx-existing | valkey | 105926 | 105038–106192 | 96.5 | 99.5 | 9.40 | 88.2 | 8.31 | 0.000130 | 0.000910 | unchanged |
| set-xx-existing | rillcache | 115990 | 114182–116410 | 79.9 | 99.7 | 8.60 | 93.0 | 6.91 | 0.000010 | 0.000070 | unchanged |
| set-xx-existing | redis | 106293 | 105651–107474 | 95.7 | 99.9 | 9.40 | 89.2 | 8.79 | 0.000190 | 0.000040 | unchanged |
| set-xx-existing | valkey | 103356 | 102862–104424 | 99.4 | 99.2 | 9.60 | 88.5 | 8.28 | 0.000070 | 0.000060 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.35 | 5.35 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.57 | 8.57 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.12 | 8.12 | 10.0 | unchanged |

</details>

<details>
<summary>pipeline-16: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 1000000; clients: 8; pipeline: 16; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: inherited; client CPUs: inherited.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 1718156 | 1717527–1719755 | 85.2 | 99.7 | 0.58 | 86.2 | 7.00 | 0.000001 | 0.000006 | unchanged |
| ping | redis | 1421500 | 1418189–1422776 | 122.7 | 99.5 | 0.70 | 74.3 | 8.85 | 0.000011 | 0.000041 | unchanged |
| ping | valkey | 1386831 | 1381379–1386864 | 126.8 | 99.4 | 0.72 | 70.4 | 8.40 | 0.000006 | 0.000005 | unchanged |
| set | rillcache | 1370534 | 1356326–1387223 | 107.6 | 99.9 | 0.72 | 68.1 | 7.00 | 0.000001 | 0.000004 | unchanged |
| set | redis | 1135862 | 1127514–1140001 | 162.0 | 99.9 | 0.88 | 59.8 | 8.84 | 0.000006 | 0.000003 | unchanged |
| set | valkey | 1009596 | 1005862–1010145 | 187.3 | 99.5 | 0.99 | 54.1 | 8.39 | 0.000008 | 0.000005 | unchanged |
| get | rillcache | 1550440 | 1549824–1562052 | 95.4 | 99.2 | 0.64 | 76.6 | 7.00 | 0.000001 | 0.000038 | unchanged |
| get | redis | 1229286 | 1138929–1246245 | 147.6 | 99.7 | 0.80 | 66.2 | 8.85 | 0.000010 | 0.000004 | unchanged |
| get | valkey | 1162207 | 1152234–1168315 | 158.2 | 99.3 | 0.86 | 56.5 | 8.40 | 0.000004 | 0.000004 | unchanged |
| set-nx-existing | rillcache | 1494786 | 1426537–1501102 | 98.6 | 99.8 | 0.67 | 72.9 | 7.00 | 0.000001 | 0.000004 | unchanged |
| set-nx-existing | redis | 1169020 | 1149211–1171225 | 158.6 | 99.5 | 0.85 | 60.9 | 8.85 | 0.000004 | 0.000003 | unchanged |
| set-nx-existing | valkey | 1147225 | 1146969–1154619 | 160.7 | 100.4 | 0.87 | 59.8 | 8.40 | 0.000003 | 0.000005 | unchanged |
| set-xx-existing | rillcache | 1359509 | 1356265–1381081 | 107.5 | 99.4 | 0.73 | 69.3 | 7.00 | 0.000001 | 0.000007 | unchanged |
| set-xx-existing | redis | 1096540 | 1095216–1112797 | 170.6 | 99.0 | 0.90 | 58.2 | 8.85 | 0.000003 | 0.000003 | unchanged |
| set-xx-existing | valkey | 980927 | 963517–988748 | 193.8 | 100.0 | 1.02 | 52.9 | 8.40 | 0.000003 | 0.000014 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.47 | 5.47 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.60 | 8.60 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.20 | 8.20 | 10.0 | unchanged |

</details>

<details>
<summary>single-core-pipeline-1: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 100000; clients: 8; pipeline: 1; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: 0; client CPUs: 1,2,3.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 119894 | 118363–120473 | 77.4 | 100.6 | 8.40 | 95.1 | 6.93 | 0.000010 | 0.000040 | unchanged |
| ping | redis | 111113 | 111012–111152 | 90.4 | 100.0 | 9.00 | 91.1 | 8.71 | 0.000110 | 0.000040 | unchanged |
| ping | valkey | 108375 | 106716–109561 | 156.2 | 100.3 | 9.30 | 91.4 | 8.28 | 0.000400 | 0.000030 | unchanged |
| set | rillcache | 115781 | 115493–116423 | 79.5 | 99.6 | 8.60 | 93.0 | 6.93 | 0.000010 | 0.000040 | unchanged |
| set | redis | 108625 | 108531–109193 | 92.9 | 99.8 | 9.20 | 89.1 | 8.73 | 0.000090 | 0.000040 | unchanged |
| set | valkey | 104892 | 104448–105352 | 97.5 | 100.0 | 9.50 | 87.4 | 8.29 | 0.000030 | 0.000050 | unchanged |
| get | rillcache | 116741 | 107256–117203 | 79.1 | 100.4 | 8.60 | 93.0 | 6.93 | 0.000010 | 0.000030 | unchanged |
| get | redis | 108853 | 108642–110026 | 93.0 | 100.1 | 9.20 | 91.3 | 8.75 | 0.000040 | 0.000030 | unchanged |
| get | valkey | 106607 | 106569–106792 | 95.1 | 100.2 | 9.40 | 87.2 | 8.30 | 0.000060 | 0.000020 | unchanged |
| set-nx-existing | rillcache | 116421 | 116047–117435 | 79.1 | 100.1 | 8.60 | 93.0 | 6.93 | 0.000010 | 0.000030 | unchanged |
| set-nx-existing | redis | 108549 | 108319–108676 | 93.5 | 99.9 | 9.20 | 88.2 | 8.75 | 0.000120 | 0.000050 | unchanged |
| set-nx-existing | valkey | 105848 | 105835–106452 | 96.5 | 100.0 | 9.40 | 88.3 | 8.30 | 0.000210 | 0.000040 | unchanged |
| set-xx-existing | rillcache | 114201 | 111825–115104 | 80.6 | 100.5 | 8.80 | 93.2 | 6.93 | 0.000010 | 0.000040 | unchanged |
| set-xx-existing | redis | 107379 | 107111–107802 | 94.7 | 99.8 | 9.30 | 89.2 | 8.71 | 0.000150 | 0.000020 | unchanged |
| set-xx-existing | valkey | 104109 | 103877–105048 | 99.1 | 99.7 | 9.60 | 87.5 | 8.28 | 0.000090 | 0.000040 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.42 | 5.42 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.52 | 8.52 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.12 | 8.12 | 10.0 | unchanged |

</details>

<details>
<summary>single-core-pipeline-16: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 1000000; clients: 8; pipeline: 16; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: 0; client CPUs: 1,2,3.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 1684832 | 1651092–1692809 | 89.1 | 99.4 | 0.59 | 86.4 | 6.70 | 0.000001 | 0.000003 | unchanged |
| ping | redis | 1431291 | 1427075–1437815 | 121.7 | 99.2 | 0.69 | 75.4 | 8.82 | 0.000004 | 0.000001 | unchanged |
| ping | valkey | 1390298 | 1365361–1391208 | 126.1 | 100.1 | 0.72 | 75.0 | 8.33 | 0.000015 | 0.000001 | unchanged |
| set | rillcache | 1380005 | 1318483–1390573 | 107.0 | 100.1 | 0.72 | 68.1 | 6.70 | 0.000001 | 0.000003 | unchanged |
| set | redis | 1132931 | 1124319–1141979 | 163.7 | 100.0 | 0.89 | 59.8 | 8.80 | 0.000006 | 0.000002 | unchanged |
| set | valkey | 1012064 | 998248–1013261 | 187.0 | 99.3 | 0.98 | 52.0 | 8.31 | 0.000007 | 0.000002 | unchanged |
| get | rillcache | 1533737 | 1530092–1563572 | 96.2 | 100.0 | 0.65 | 75.0 | 6.70 | 0.000001 | 0.000004 | unchanged |
| get | redis | 1222156 | 1211068–1252464 | 149.8 | 100.2 | 0.82 | 65.9 | 8.81 | 0.000005 | 0.000003 | unchanged |
| get | valkey | 1147985 | 1122143–1152646 | 159.6 | 99.8 | 0.87 | 61.8 | 8.32 | 0.000016 | 0.000002 | unchanged |
| set-nx-existing | rillcache | 1492127 | 1471313–1508405 | 98.9 | 99.5 | 0.67 | 71.6 | 6.70 | 0.000001 | 0.000004 | unchanged |
| set-nx-existing | redis | 1171488 | 1164367–1177695 | 157.8 | 100.1 | 0.85 | 61.2 | 8.82 | 0.000010 | 0.000002 | unchanged |
| set-nx-existing | valkey | 1144553 | 1126352–1154507 | 161.2 | 99.2 | 0.87 | 58.0 | 8.32 | 0.000006 | 0.000001 | unchanged |
| set-xx-existing | rillcache | 1347908 | 1334040–1360803 | 109.1 | 100.0 | 0.74 | 64.9 | 6.70 | 0.000001 | 0.000003 | unchanged |
| set-xx-existing | redis | 1107417 | 1052771–1113909 | 167.5 | 100.0 | 0.90 | 58.9 | 8.82 | 0.000008 | 0.000002 | unchanged |
| set-xx-existing | valkey | 991112 | 987938–993720 | 191.1 | 100.3 | 1.01 | 52.0 | 8.33 | 0.000006 | 0.000002 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.30 | 5.30 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.56 | 8.56 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.13 | 8.13 | 10.0 | unchanged |

</details>

### Fixed-worker mode measurements

30/30 separate embedded records validated. 8 clients; 10000 commands/workload/run; pipeline 16; three repetitions. These share the client/server host and inherited CPU affinity; they are **not native competitor comparisons or equal-per-core scaling evidence**. No process CPU/RSS accounting was collected for this group. Fixed lanes have a 1 ms idle polling wait. They actively poll for at most 50 µs after progress before returning to idle parking; this trades active CPU work for fewer premature sleeps, not epoll readiness or free CPU. Multiple lanes also request a cooperative yield after 100 µs of continuous active passes when more than one client is admitted. Progress does not rearm that separate budget; single lanes/lone clients do not periodically yield. This is checked between bounded passes, not a hard deadline or an OS fairness guarantee. The v2 interval restarts after a yield/park returns, excluding that explicit wait; involuntary descheduling can still consume wall time.

| Workload | 1 worker median cmd/s | 1 worker min–max | 4 workers median cmd/s | 4 workers min–max | 1 worker batch p99 µs | 4 workers batch p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| ping | 1391188 | 1387666–1469359 | 2126192 | 1811486–2350138 | 997.6 | 1010.1 |
| set | 1131860 | 1108570–1152920 | 56552 | 55570–56811 | 1007.0 | 3147.7 |
| get | 1256639 | 1255574–1264951 | 55791 | 55391–55996 | 1016.2 | 3288.8 |
| set-nx-existing | 1241678 | 1219631–1282978 | 56027 | 55868–56191 | 1011.6 | 3192.9 |
| set-xx-existing | 1154586 | 1126184–1277278 | 56104 | 54138–56652 | 1016.3 | 3187.8 |

### Interpretation limits

- Batch p99 is **not per-request p99**; never divide it by the pipeline length. Percentiles are not pooled across runs.
- CPU counters are tick-quantized; zero observed idle ticks do not prove zero CPU cost. CPU observation windows bracket, but are not identical to, request timers.
- RSS is an approximate endpoint sample, not allocator accounting or a workload peak; VmHWM includes startup, warmup and previous workloads.
- Context switches cover matched thread lifetimes only. Even unchanged endpoints cannot exclude threads born and destroyed between snapshots. PARTIAL coverage is not a process total.
- NX-existing measures rejected writes; XX-existing measures admitted overwrites. This is a small Redis-compatible subset, not equivalent functionality.
