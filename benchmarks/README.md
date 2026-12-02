# Current benchmark performance

Generated: 2026-12-02T06:02:59Z · [Benchmark run #38](https://github.com/macel94/rillcache/actions/runs/46819714901) · [Tested source `da2e1d2`](https://github.com/macel94/rillcache/commit/da2e1d21d8c476819b6c97c75f6837affd9e3f75)

**Benchmark job: success. Data: validated. Copilot review: completed.**

Benchmark attempt: 1; review attempt: 1. Preferred model: `gpt-6-luna` via **GitHub Copilot**.

[This report's permanent copy](https://github.com/macel94/rillcache/blob/main/benchmarks/reports/46819714901-1.md) · [Report history](https://github.com/macel94/rillcache/tree/main/benchmarks/reports) · [Methodology](https://github.com/macel94/rillcache/blob/main/docs/benchmarks.md)

## AI review

Actual model(s): **gpt-6-luna**. Selection: automatic-fallback. Authentication: workflow-token.

AI interpretation, **not measurements or a performance gate**. Verify claims against the deterministic tables below.

> Bottom line: In these workloads, Rillcache’s SET results are favorable against both references,
> including under an equal one-logical-CPU budget. This is not evidence of a general Redis or Valkey
> performance win: the benchmark covers a narrow Redis-compatible subset, with 64-byte values and
> 1,024 cyclic keys.
> 
> Throughput and tail latency: With the server pinned to one logical CPU, SET throughput was 119,822
> commands/s at pipeline 1 (+11.6% vs Redis) and 1,330,969 at pipeline 16 (+19.1%). The corresponding
> median whole-batch p99s were 76.9 µs vs Redis’s 94.5 µs, and 108.7 µs vs 165.4 µs. Do not interpret
> these as per-request p99s or divide by pipeline size. Under inherited CPU affinity, SET was 114,889
> commands/s (+5.1%) at pipeline 1 and 1,391,210 (+28.5%) at pipeline 16; these are separate from the
> equal-CPU results.
> 
> Resource and scheduling observations: In single-core SET, reported CPU was about 100% for all
> servers; CPU time was 8.4 µs/command for Rillcache versus Redis’s 9.3 µs at pipeline 1, and 0.75 vs
> 0.90 µs at pipeline 16. Sampled active RSS was about 6.8 MiB for Rillcache and 8.8 MiB for Redis,
> but these approximate endpoints are not workload peaks. Matched-thread context-switch counts were
> very low, and thread endpoints were unchanged; neither establishes process-wide scheduling behavior
> or explains throughput. Zero idle CPU ticks are quantized observations, not proof of zero cost.
> 
> Uncertainty and next investigations: Results are medians of three runs on a shared VM; CPU windows
> differ from request timers, RSS and lifetime peak have different meanings, and counters do not
> establish causation. First, investigate the separate fixed-worker results: four workers sustained
> about 54–57k SET/GET commands/s versus roughly 1.1–1.1m with one worker, with batch p99s around 3.3
> ms versus 1.0 ms. Measure lane-level contention and wait behavior before attributing the gap.
> Second, repeat native equal-CPU tests with longer runs, more key cardinalities, and larger values to
> test whether these narrow-workload results generalize.

## Measurements

**Data quality: complete.** 180/180 records validated across 4/4 complete profiles.


Hardware: AMD EPYC 9V45 96-Core Processor. Rust 1.100.0 (0ef1bc386 2026-11-09).

References: Redis 8.10.2 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64 build=315b583529aa083a; Valkey 9.1.2 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64 build=ace25b1e80deed98.

### SET at a glance

Median commands/s and median of the three runs' **whole-batch p99** values (µs). Positive rate delta means Rillcache is faster in this workload only.

| Profile | Rillcache cmd/s | Redis | Valkey | Rillcache vs Redis | Rillcache p99 µs | Redis p99 | Valkey p99 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| pipeline-1 | 114889 | 109351 | 106432 | +5.1% | 80.8 | 92.9 | 96.5 |
| pipeline-16 | 1391210 | 1082558 | 974116 | +28.5% | 107.4 | 170.3 | 194.5 |
| single-core-pipeline-1 | 119822 | 107330 | 106662 | +11.6% | 76.9 | 94.5 | 95.9 |
| single-core-pipeline-16 | 1330969 | 1117172 | 1003101 | +19.1% | 108.7 | 165.4 | 188.4 |

CPU is relative to **one logical CPU**, so parallel servers can exceed 100%. Do not blend default-threading and single-core results or different pipelines. Shared VMs and unequal feature sets do not establish a general performance win or a cross-run regression.

<details>
<summary>pipeline-1: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 100000; clients: 8; pipeline: 1; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: inherited; client CPUs: inherited.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 117462 | 116637–119264 | 78.7 | 99.1 | 8.40 | 95.3 | 6.94 | 0.000010 | 0.000030 | unchanged |
| ping | redis | 114299 | 105278–114368 | 87.4 | 99.5 | 8.80 | 90.9 | 8.80 | 0.000160 | 0.000100 | unchanged |
| ping | valkey | 112394 | 109611–112435 | 89.7 | 100.0 | 8.90 | 89.9 | 8.31 | 0.000380 | 0.000050 | unchanged |
| set | rillcache | 114889 | 113255–115575 | 80.8 | 99.9 | 8.70 | 93.1 | 6.94 | 0.000020 | 0.000060 | unchanged |
| set | redis | 109351 | 103599–110824 | 92.9 | 99.5 | 9.10 | 87.9 | 8.81 | 0.000090 | 0.000030 | unchanged |
| set | valkey | 106432 | 103964–109169 | 96.5 | 99.3 | 9.30 | 87.9 | 8.33 | 0.000130 | 0.000060 | unchanged |
| get | rillcache | 114433 | 113652–117194 | 80.4 | 99.6 | 8.70 | 94.1 | 6.94 | 0.000010 | 0.000070 | unchanged |
| get | redis | 110958 | 106926–111043 | 91.0 | 99.8 | 9.00 | 91.5 | 8.83 | 0.000280 | 0.000060 | unchanged |
| get | valkey | 107987 | 107305–110333 | 93.9 | 100.4 | 9.30 | 86.0 | 8.34 | 0.000050 | 0.000040 | unchanged |
| set-nx-existing | rillcache | 115489 | 113792–115511 | 81.0 | 99.3 | 8.60 | 94.3 | 6.94 | 0.000010 | 0.000060 | unchanged |
| set-nx-existing | redis | 109511 | 107046–111095 | 94.4 | 100.0 | 9.10 | 89.4 | 8.83 | 0.000100 | 0.000040 | unchanged |
| set-nx-existing | valkey | 108292 | 106433–109671 | 95.0 | 99.8 | 9.20 | 87.9 | 8.34 | 0.000060 | 0.000070 | unchanged |
| set-xx-existing | rillcache | 113937 | 113794–115850 | 81.3 | 100.2 | 8.70 | 92.0 | 6.94 | 0.000010 | 0.000090 | unchanged |
| set-xx-existing | redis | 110254 | 108199–110383 | 92.2 | 100.3 | 9.10 | 87.9 | 8.80 | 0.000130 | 0.000050 | unchanged |
| set-xx-existing | valkey | 105267 | 104267–105999 | 97.4 | 100.1 | 9.50 | 86.2 | 8.33 | 0.000240 | 0.000050 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.48 | 5.48 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.60 | 8.60 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.16 | 8.16 | 10.0 | unchanged |

</details>

<details>
<summary>pipeline-16: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 1000000; clients: 8; pipeline: 16; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: inherited; client CPUs: inherited.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 1706398 | 1689943–1743961 | 86.7 | 98.0 | 0.58 | 86.2 | 6.55 | 0.000001 | 0.000008 | unchanged |
| ping | redis | 1364253 | 1362283–1380168 | 127.6 | 100.7 | 0.73 | 72.6 | 9.07 | 0.000016 | 0.000004 | unchanged |
| ping | valkey | 1324807 | 1309334–1329718 | 133.2 | 99.5 | 0.75 | 72.0 | 8.30 | 0.000006 | 0.000005 | unchanged |
| set | rillcache | 1391210 | 1329356–1410816 | 107.4 | 99.7 | 0.71 | 69.0 | 6.55 | 0.000001 | 0.000003 | unchanged |
| set | redis | 1082558 | 1079365–1091271 | 170.3 | 99.6 | 0.92 | 58.7 | 9.07 | 0.000008 | 0.000006 | unchanged |
| set | valkey | 974116 | 973140–977747 | 194.5 | 99.7 | 1.02 | 52.4 | 8.34 | 0.000006 | 0.000005 | unchanged |
| get | rillcache | 1491201 | 1468407–1542076 | 100.2 | 99.9 | 0.67 | 74.6 | 6.55 | 0.000001 | 0.000006 | unchanged |
| get | redis | 1176941 | 1173918–1207398 | 153.4 | 100.0 | 0.85 | 63.5 | 9.08 | 0.000021 | 0.000004 | unchanged |
| get | valkey | 1104866 | 1099213–1106269 | 166.4 | 100.5 | 0.91 | 60.0 | 8.35 | 0.000004 | 0.000005 | unchanged |
| set-nx-existing | rillcache | 1430038 | 1404273–1449677 | 102.2 | 101.1 | 0.70 | 71.0 | 6.55 | 0.000001 | 0.000005 | unchanged |
| set-nx-existing | redis | 1126132 | 1117925–1161942 | 161.5 | 99.5 | 0.89 | 60.7 | 9.08 | 0.000007 | 0.000005 | unchanged |
| set-nx-existing | valkey | 1099243 | 1095376–1118066 | 167.7 | 100.0 | 0.91 | 61.1 | 8.35 | 0.000003 | 0.000005 | unchanged |
| set-xx-existing | rillcache | 1344532 | 1278530–1383307 | 111.6 | 99.7 | 0.75 | 65.3 | 6.55 | 0.000001 | 0.000007 | unchanged |
| set-xx-existing | redis | 1058396 | 1056499–1079932 | 174.9 | 99.5 | 0.94 | 58.7 | 9.08 | 0.000010 | 0.000004 | unchanged |
| set-xx-existing | valkey | 940692 | 935262–951622 | 202.1 | 99.7 | 1.06 | 50.9 | 8.35 | 0.000003 | 0.000005 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.29 | 5.29 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.83 | 8.83 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.16 | 8.16 | 10.0 | unchanged |

</details>

<details>
<summary>single-core-pipeline-1: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 100000; clients: 8; pipeline: 1; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: 0; client CPUs: 1,2,3.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 124112 | 123579–124203 | 74.6 | 99.3 | 8.00 | 95.1 | 6.79 | 0.000010 | 0.000020 | unchanged |
| ping | redis | 108197 | 107933–110422 | 92.5 | 100.4 | 9.30 | 92.3 | 8.85 | 0.000040 | 0.000040 | unchanged |
| ping | valkey | 110777 | 110261–111252 | 90.9 | 100.3 | 9.10 | 91.1 | 8.20 | 0.000100 | 0.000050 | unchanged |
| set | rillcache | 119822 | 119406–120847 | 76.9 | 100.3 | 8.40 | 91.7 | 6.79 | 0.000010 | 0.000020 | unchanged |
| set | redis | 107330 | 104005–108282 | 94.5 | 99.8 | 9.30 | 89.2 | 8.86 | 0.000160 | 0.000030 | unchanged |
| set | valkey | 106662 | 106060–107123 | 95.9 | 99.6 | 9.30 | 87.4 | 8.20 | 0.000110 | 0.000030 | unchanged |
| get | rillcache | 121876 | 121154–123172 | 75.6 | 99.8 | 8.10 | 94.0 | 6.79 | 0.000020 | 0.000020 | unchanged |
| get | redis | 109638 | 105728–111789 | 91.8 | 100.6 | 9.10 | 90.0 | 8.88 | 0.000040 | 0.000040 | unchanged |
| get | valkey | 108918 | 106962–109457 | 93.2 | 100.2 | 9.20 | 88.3 | 8.21 | 0.000160 | 0.000030 | unchanged |
| set-nx-existing | rillcache | 120526 | 120077–121366 | 76.4 | 100.0 | 8.30 | 94.0 | 6.79 | 0.000010 | 0.000020 | unchanged |
| set-nx-existing | redis | 106749 | 104950–107190 | 95.0 | 99.7 | 9.30 | 89.2 | 8.85 | 0.000060 | 0.000020 | unchanged |
| set-nx-existing | valkey | 107549 | 105948–109190 | 96.4 | 99.3 | 9.20 | 87.2 | 8.21 | 0.000100 | 0.000040 | unchanged |
| set-xx-existing | rillcache | 118677 | 118356–119193 | 78.1 | 99.7 | 8.40 | 92.9 | 6.79 | 0.000010 | 0.000030 | unchanged |
| set-xx-existing | redis | 106847 | 103556–106863 | 95.5 | 100.4 | 9.40 | 88.5 | 8.85 | 0.000130 | 0.000030 | unchanged |
| set-xx-existing | valkey | 105922 | 104459–106034 | 99.4 | 99.5 | 9.40 | 86.3 | 8.20 | 0.000290 | 0.000040 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.54 | 5.54 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.65 | 8.65 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.02 | 8.02 | 10.0 | unchanged |

</details>

<details>
<summary>single-core-pipeline-16: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 1000000; clients: 8; pipeline: 16; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: 0; client CPUs: 1,2,3.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 1703566 | 1693300–1703630 | 86.1 | 100.5 | 0.59 | 84.7 | 6.86 | 0.000001 | 0.000004 | unchanged |
| ping | redis | 1408761 | 1402518–1420203 | 124.2 | 99.5 | 0.71 | 71.8 | 8.83 | 0.000013 | 0.000003 | unchanged |
| ping | valkey | 1397073 | 1370535–1405899 | 126.0 | 99.1 | 0.71 | 69.4 | 8.23 | 0.000014 | 0.000003 | unchanged |
| set | rillcache | 1330969 | 1327514–1339113 | 108.7 | 99.8 | 0.75 | 65.8 | 6.86 | 0.000001 | 0.000003 | unchanged |
| set | redis | 1117172 | 1068032–1122521 | 165.4 | 100.4 | 0.90 | 61.7 | 8.81 | 0.000013 | 0.000003 | unchanged |
| set | valkey | 1003101 | 1000444–1036420 | 188.4 | 100.0 | 0.99 | 54.0 | 8.21 | 0.000006 | 0.000004 | unchanged |
| get | rillcache | 1499958 | 1473790–1519091 | 98.9 | 100.2 | 0.67 | 75.8 | 6.86 | 0.000001 | 0.000004 | unchanged |
| get | redis | 1229699 | 1219318–1244376 | 147.2 | 99.6 | 0.81 | 64.2 | 8.82 | 0.000006 | 0.000005 | unchanged |
| get | valkey | 1144500 | 1137892–1170214 | 160.2 | 99.5 | 0.87 | 59.1 | 8.22 | 0.000004 | 0.000006 | unchanged |
| set-nx-existing | rillcache | 1478426 | 1441249–1508161 | 98.9 | 100.5 | 0.68 | 72.7 | 6.86 | 0.000001 | 0.000003 | unchanged |
| set-nx-existing | redis | 1157055 | 1155706–1159489 | 158.4 | 99.5 | 0.86 | 60.5 | 8.82 | 0.000011 | 0.000002 | unchanged |
| set-nx-existing | valkey | 1124955 | 1053367–1159362 | 162.8 | 100.1 | 0.89 | 60.0 | 8.22 | 0.000005 | 0.000003 | unchanged |
| set-xx-existing | rillcache | 1333184 | 1328969–1353112 | 110.0 | 98.8 | 0.74 | 64.9 | 6.86 | 0.000001 | 0.000005 | unchanged |
| set-xx-existing | redis | 1089890 | 1080015–1097789 | 171.8 | 99.3 | 0.91 | 54.9 | 8.82 | 0.000009 | 0.000006 | unchanged |
| set-xx-existing | valkey | 968165 | 961640–978232 | 194.9 | 99.7 | 1.03 | 50.5 | 8.23 | 0.000010 | 0.000006 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.61 | 5.61 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.58 | 8.58 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.03 | 8.03 | 10.0 | unchanged |

</details>

### Fixed-worker mode measurements

30/30 separate embedded records validated. 8 clients; 10000 commands/workload/run; pipeline 16; three repetitions. These share the client/server host and inherited CPU affinity; they are **not native competitor comparisons or equal-per-core scaling evidence**. No process CPU/RSS accounting was collected for this group. Fixed lanes have a 1 ms idle polling wait. They actively poll for at most 50 µs after progress before returning to idle parking; this trades active CPU work for fewer premature sleeps, not epoll readiness or free CPU. Multiple lanes also request a cooperative yield after 100 µs of continuous active passes when more than one client is admitted. Progress does not rearm that separate budget; single lanes/lone clients do not periodically yield. This is checked between bounded passes, not a hard deadline or an OS fairness guarantee. The v2 interval restarts after a yield/park returns, excluding that explicit wait; involuntary descheduling can still consume wall time.

| Workload | 1 worker median cmd/s | 1 worker min–max | 4 workers median cmd/s | 4 workers min–max | 1 worker batch p99 µs | 4 workers batch p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| ping | 1429926 | 1382431–1448243 | 1817951 | 1613163–2022192 | 1000.8 | 1068.0 |
| set | 1145404 | 1067821–1201250 | 54110 | 52829–55907 | 1017.2 | 3296.8 |
| get | 1277933 | 1276611–1310291 | 56510 | 54403–56622 | 1010.0 | 3295.6 |
| set-nx-existing | 1242657 | 1239296–1320733 | 55279 | 53107–57947 | 1009.8 | 3265.1 |
| set-xx-existing | 1155605 | 1144851–1175201 | 53809 | 52884–55515 | 1017.9 | 3268.6 |

### Interpretation limits

- Batch p99 is **not per-request p99**; never divide it by the pipeline length. Percentiles are not pooled across runs.
- CPU counters are tick-quantized; zero observed idle ticks do not prove zero CPU cost. CPU observation windows bracket, but are not identical to, request timers.
- RSS is an approximate endpoint sample, not allocator accounting or a workload peak; VmHWM includes startup, warmup and previous workloads.
- Context switches cover matched thread lifetimes only. Even unchanged endpoints cannot exclude threads born and destroyed between snapshots. PARTIAL coverage is not a process total.
- NX-existing measures rejected writes; XX-existing measures admitted overwrites. This is a small Redis-compatible subset, not equivalent functionality.
