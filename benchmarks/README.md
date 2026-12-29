# Current benchmark performance

Generated: 2026-12-29T16:48:35Z · [Benchmark run #42](https://github.com/macel94/rillcache/actions/runs/52564574747) · [Tested source `d046cce`](https://github.com/macel94/rillcache/commit/d046cce817b9c4bbb2d5bf2337bd7a12af422268)

**Benchmark job: success. Data: validated. Copilot review: completed.**

Benchmark attempt: 1; review attempt: 1. Preferred model: `gpt-6-luna` via **GitHub Copilot**.

[This report's permanent copy](https://github.com/macel94/rillcache/blob/main/benchmarks/reports/52564574747-1.md) · [Report history](https://github.com/macel94/rillcache/tree/main/benchmarks/reports) · [Methodology](https://github.com/macel94/rillcache/blob/main/docs/benchmarks.md)

## AI review

Actual model(s): **gpt-6-luna**. Selection: automatic-fallback. Authentication: workflow-token.

AI interpretation, **not measurements or a performance gate**. Verify claims against the deterministic tables below.

> Bottom line: In this validated native cohort (180 records), Rillcache leads the measured workloads
> at both default threading and an equal one-logical-CPU budget. Treat that as a result for these
> specific commands and configurations—not a general Redis or Valkey performance victory.
> 
> Equal-CPU and tail tradeoffs: With one logical CPU and pipeline 1, SET throughput was 213,772
> commands/s for Rillcache, versus 179,524 for Redis and 169,156 for Valkey; whole-batch p99 was 52.5
> µs versus 70.6 and 76.2 µs. At pipeline 16, throughput was 1.811m versus 1.300m and 1.093m
> commands/s, with whole-batch p99 of 87.4 versus 154.9 and 183.0 µs. These are batch percentiles, not
> per-request latency; do not divide by pipeline size. Default-threading results show a similar SET
> pattern, but are a separate comparison. NX-existing rejects writes, while XX-existing admits
> overwrites.
> 
> CPU, memory, scheduling: Servers used about one logical CPU in these runs; for single-core SET,
> reported CPU was 100.4%, 99.5%, and 98.9%, respectively. At pipeline 16, SET CPU per command was
> 0.56 µs for Rillcache, 0.77 for Redis, and 0.92 for Valkey. Rillcache’s sampled active RSS was 7.16
> MiB versus 9.61 and 8.55 MiB in single-core pipeline 1; RSS is an approximate endpoint, while VmHWM
> is a lifetime peak. Scheduling counters show more Rillcache voluntary switches per command in some
> rows; single-core pipeline-1 SET also reports 0.00097 involuntary switches/command for Rillcache
> versus 0.00004 for Redis. Matched-thread counters do not explain why or guarantee process totals.
> Idle CPU reads of zero are tick-quantized, not proof of zero cost.
> 
> The fixed-worker measurements are a separate group: the 4-worker SET bridge result (97,548
> commands/s median) is a saturation control, not native competition or equal-per-core scaling
> evidence; that group has no process CPU/RSS accounting.
> 
> Uncertainty and next investigations: Three repetitions on a shared VM and a narrow command/key/value
> mix limit generalization; CPU windows differ from request timers, and percentiles are not pooled
> across runs. Next, measure per-request latency distributions alongside batch latency under varied
> pipelines, clients, and payload/key sizes; then repeat native comparisons on isolated CPUs over
> longer runs to test whether throughput and tail ordering persist.

## Measurements

**Data quality: complete.** 180/180 records validated across 4/4 complete profiles.


Hardware: Intel(R) Xeon(R) 6975P-C. Rust 1.100.1 (20ddd0171 2026-11-25).

References: Redis 8.12.2 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64 build=bd8ff2952d0c4153; Valkey 9.2.2 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64 build=121c31b4bf30356b.

### SET at a glance

Median commands/s and median of the three runs' **whole-batch p99** values (µs). Positive rate delta means Rillcache is faster in this workload only.

| Profile | Rillcache cmd/s | Redis | Valkey | Rillcache vs Redis | Rillcache p99 µs | Redis p99 | Valkey p99 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| pipeline-1 | 212525 | 179191 | 169889 | +18.6% | 52.2 | 70.1 | 76.8 |
| pipeline-16 | 1795617 | 1294939 | 1093913 | +38.7% | 88.2 | 155.3 | 183.1 |
| single-core-pipeline-1 | 213772 | 179524 | 169156 | +19.1% | 52.5 | 70.6 | 76.2 |
| single-core-pipeline-16 | 1811363 | 1299889 | 1093151 | +39.3% | 87.4 | 154.9 | 183.0 |

CPU is relative to **one logical CPU**, so parallel servers can exceed 100%. Do not blend default-threading and single-core results or different pipelines. Shared VMs and unequal feature sets do not establish a general performance win or a cross-run regression.

<details>
<summary>pipeline-1: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 100000; clients: 8; pipeline: 1; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: inherited; client CPUs: inherited.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 232664 | 228710–233522 | 47.2 | 100.6 | 4.40 | 90.9 | 7.31 | 0.000880 | 0.000110 | unchanged |
| ping | redis | 193425 | 192065–194257 | 64.6 | 99.8 | 5.20 | 86.5 | 9.34 | 0.000220 | 0.000060 | unchanged |
| ping | valkey | 187878 | 187488–189736 | 66.1 | 99.3 | 5.30 | 82.7 | 8.75 | 0.000490 | 0.000100 | unchanged |
| set | rillcache | 212525 | 209649–213497 | 52.2 | 102.0 | 4.80 | 87.5 | 7.31 | 0.000940 | 0.000030 | unchanged |
| set | redis | 179191 | 179053–180916 | 70.1 | 100.2 | 5.60 | 82.1 | 9.34 | 0.000190 | 0.000050 | unchanged |
| set | valkey | 169889 | 162285–171075 | 76.8 | 99.0 | 5.80 | 77.6 | 8.75 | 0.000700 | 0.000100 | unchanged |
| get | rillcache | 221197 | 219975–224015 | 50.4 | 99.5 | 4.50 | 88.6 | 7.31 | 0.000900 | 0.000050 | unchanged |
| get | redis | 185888 | 183774–185981 | 67.8 | 100.3 | 5.40 | 83.3 | 9.34 | 0.000250 | 0.000060 | unchanged |
| get | valkey | 178394 | 178071–178540 | 71.6 | 99.9 | 5.60 | 80.4 | 8.75 | 0.000350 | 0.000050 | unchanged |
| set-nx-existing | rillcache | 217527 | 216479–218893 | 51.1 | 99.5 | 4.60 | 88.9 | 7.31 | 0.000920 | 0.000030 | unchanged |
| set-nx-existing | redis | 182167 | 154259–182509 | 68.8 | 100.2 | 5.50 | 84.4 | 9.34 | 0.000490 | 0.000150 | unchanged |
| set-nx-existing | valkey | 175836 | 175783–175933 | 72.9 | 100.2 | 5.70 | 80.7 | 8.75 | 0.000280 | 0.000040 | unchanged |
| set-xx-existing | rillcache | 213309 | 211491–213853 | 51.9 | 100.2 | 4.70 | 87.2 | 7.31 | 0.000940 | 0.000020 | unchanged |
| set-xx-existing | redis | 178163 | 177875–178824 | 71.0 | 98.3 | 5.50 | 82.1 | 9.34 | 0.000140 | 0.000040 | unchanged |
| set-xx-existing | valkey | 169058 | 168509–170101 | 75.6 | 99.7 | 5.90 | 79.7 | 8.75 | 0.000310 | 0.000050 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.96 | 5.96 | 294.9 | unchanged |
| redis | 1.000 | 0.000 | 9.10 | 9.10 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.57 | 8.57 | 10.0 | unchanged |

</details>

<details>
<summary>pipeline-16: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 1000000; clients: 8; pipeline: 16; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: inherited; client CPUs: inherited.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 2771408 | 2735934–2830077 | 61.7 | 101.2 | 0.36 | 69.4 | 7.34 | 0.000073 | 0.000004 | unchanged |
| ping | redis | 1958299 | 1953960–1966865 | 101.8 | 99.6 | 0.51 | 58.0 | 9.61 | 0.000017 | 0.000010 | unchanged |
| ping | valkey | 1708184 | 1696639–1722868 | 116.5 | 100.1 | 0.59 | 50.8 | 8.62 | 0.000013 | 0.000002 | unchanged |
| set | rillcache | 1795617 | 1773237–1803475 | 88.2 | 99.3 | 0.56 | 40.0 | 7.34 | 0.000111 | 0.000005 | unchanged |
| set | redis | 1294939 | 1291354–1296283 | 155.3 | 99.7 | 0.77 | 40.3 | 9.61 | 0.000014 | 0.000004 | unchanged |
| set | valkey | 1093913 | 1091167–1103092 | 183.1 | 100.4 | 0.91 | 34.1 | 8.62 | 0.000014 | 0.000005 | unchanged |
| get | rillcache | 2142184 | 2108719–2143353 | 76.2 | 100.7 | 0.47 | 59.6 | 7.34 | 0.000095 | 0.000003 | unchanged |
| get | redis | 1472336 | 1467296–1472485 | 137.4 | 100.1 | 0.68 | 47.1 | 9.62 | 0.000001 | 0.000004 | unchanged |
| get | valkey | 1313918 | 1307310–1317962 | 154.8 | 98.8 | 0.75 | 41.6 | 8.62 | 0.000017 | 0.000007 | unchanged |
| set-nx-existing | rillcache | 2001189 | 1994559–2018566 | 79.7 | 100.9 | 0.50 | 52.0 | 7.34 | 0.000100 | 0.000003 | unchanged |
| set-nx-existing | redis | 1348164 | 1341113–1351390 | 149.1 | 99.2 | 0.74 | 41.9 | 9.61 | 0.000018 | 0.000010 | unchanged |
| set-nx-existing | valkey | 1254764 | 1249451–1257532 | 160.5 | 100.4 | 0.80 | 38.8 | 8.62 | 0.000013 | 0.000002 | unchanged |
| set-xx-existing | rillcache | 1755991 | 1736363–1765042 | 89.7 | 100.6 | 0.57 | 40.4 | 7.34 | 0.000114 | 0.000003 | unchanged |
| set-xx-existing | redis | 1234489 | 1230622–1240540 | 162.3 | 99.7 | 0.81 | 40.0 | 9.61 | 0.000008 | 0.000003 | unchanged |
| set-xx-existing | valkey | 1060340 | 1055189–1062063 | 188.7 | 99.7 | 0.94 | 34.7 | 8.62 | 0.000031 | 0.000005 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.95 | 5.95 | 295.0 | unchanged |
| redis | 1.000 | 0.000 | 9.36 | 9.36 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.40 | 8.40 | 10.0 | unchanged |

</details>

<details>
<summary>single-core-pipeline-1: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 100000; clients: 8; pipeline: 1; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: 0; client CPUs: 1,2,3.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 230495 | 229035–231560 | 47.9 | 99.1 | 4.30 | 90.7 | 7.16 | 0.000870 | 0.000880 | unchanged |
| ping | redis | 194921 | 191511–195464 | 64.3 | 99.5 | 5.10 | 86.3 | 9.61 | 0.000300 | 0.000020 | unchanged |
| ping | valkey | 190181 | 189896–191003 | 65.8 | 99.3 | 5.20 | 84.6 | 8.55 | 0.000140 | 0.000040 | unchanged |
| set | rillcache | 213772 | 213720–218423 | 52.5 | 100.4 | 4.70 | 85.1 | 7.16 | 0.000940 | 0.000970 | unchanged |
| set | redis | 179524 | 177689–181386 | 70.6 | 99.5 | 5.60 | 82.1 | 9.61 | 0.000190 | 0.000040 | unchanged |
| set | valkey | 169156 | 167637–169716 | 76.2 | 98.9 | 5.90 | 79.7 | 8.55 | 0.000300 | 0.000020 | unchanged |
| get | rillcache | 220214 | 218138–225201 | 50.9 | 99.1 | 4.50 | 86.7 | 7.16 | 0.000910 | 0.000920 | unchanged |
| get | redis | 187092 | 185672–187581 | 66.5 | 99.1 | 5.30 | 84.9 | 9.61 | 0.000420 | 0.000010 | unchanged |
| get | valkey | 176979 | 175283–177108 | 72.8 | 99.1 | 5.60 | 80.4 | 8.55 | 0.000300 | 0.000040 | unchanged |
| set-nx-existing | rillcache | 218896 | 212454–219503 | 51.1 | 99.8 | 4.60 | 86.7 | 7.16 | 0.000920 | 0.000920 | unchanged |
| set-nx-existing | redis | 183184 | 182476–184249 | 68.5 | 100.3 | 5.50 | 83.6 | 9.60 | 0.000490 | 0.000030 | unchanged |
| set-nx-existing | valkey | 175085 | 172601–175165 | 73.7 | 99.8 | 5.70 | 78.9 | 8.55 | 0.000330 | 0.000060 | unchanged |
| set-xx-existing | rillcache | 213241 | 211558–215412 | 52.0 | 99.4 | 4.70 | 87.2 | 7.16 | 0.000940 | 0.000950 | unchanged |
| set-xx-existing | redis | 179042 | 178740–179259 | 70.8 | 100.1 | 5.60 | 82.1 | 9.61 | 0.000540 | 0.000030 | unchanged |
| set-xx-existing | valkey | 168015 | 167731–168230 | 76.1 | 100.8 | 6.00 | 78.7 | 8.55 | 0.000150 | 0.000020 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.94 | 5.94 | 295.9 | unchanged |
| redis | 1.000 | 0.000 | 9.36 | 9.36 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.38 | 8.38 | 10.0 | unchanged |

</details>

<details>
<summary>single-core-pipeline-16: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 1000000; clients: 8; pipeline: 16; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: 0; client CPUs: 1,2,3.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 2821711 | 2803861–2836398 | 61.1 | 100.9 | 0.36 | 72.2 | 7.21 | 0.000071 | 0.000071 | unchanged |
| ping | redis | 1958110 | 1944433–1959848 | 102.1 | 99.9 | 0.51 | 58.8 | 9.55 | 0.000038 | 0.000003 | unchanged |
| ping | valkey | 1719130 | 1716707–1723781 | 115.7 | 99.9 | 0.58 | 53.4 | 8.72 | 0.000013 | 0.000002 | unchanged |
| set | rillcache | 1811363 | 1790995–1816840 | 87.4 | 101.4 | 0.56 | 40.0 | 7.21 | 0.000111 | 0.000112 | unchanged |
| set | redis | 1299889 | 1298262–1301354 | 154.9 | 99.9 | 0.77 | 40.3 | 9.55 | 0.000017 | 0.000003 | unchanged |
| set | valkey | 1093151 | 1090575–1100675 | 183.0 | 100.3 | 0.92 | 32.6 | 8.72 | 0.000005 | 0.000002 | unchanged |
| get | rillcache | 2133382 | 2129040–2143197 | 76.8 | 100.2 | 0.47 | 59.6 | 7.21 | 0.000093 | 0.000094 | unchanged |
| get | redis | 1476745 | 1474676–1479671 | 137.2 | 100.2 | 0.68 | 44.1 | 9.56 | 0.000006 | 0.000003 | unchanged |
| get | valkey | 1315680 | 1303632–1319563 | 154.1 | 99.0 | 0.76 | 44.7 | 8.72 | 0.000008 | 0.000005 | unchanged |
| set-nx-existing | rillcache | 2015755 | 2013580–2023375 | 79.7 | 99.1 | 0.49 | 51.0 | 7.21 | 0.000099 | 0.000102 | unchanged |
| set-nx-existing | redis | 1351310 | 1346407–1358278 | 148.7 | 100.5 | 0.74 | 45.3 | 9.55 | 0.000008 | 0.000004 | unchanged |
| set-nx-existing | valkey | 1252944 | 1246078–1253997 | 160.3 | 100.3 | 0.80 | 40.7 | 8.72 | 0.000010 | 0.000002 | unchanged |
| set-xx-existing | rillcache | 1776078 | 1758667–1783186 | 88.3 | 100.2 | 0.57 | 36.8 | 7.21 | 0.000115 | 0.000115 | unchanged |
| set-xx-existing | redis | 1242282 | 1238420–1242617 | 162.2 | 100.3 | 0.81 | 40.7 | 9.55 | 0.000009 | 0.000002 | unchanged |
| set-xx-existing | valkey | 1057097 | 1053115–1058939 | 189.0 | 99.5 | 0.94 | 34.0 | 8.72 | 0.000027 | 0.000006 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.89 | 5.89 | 295.9 | unchanged |
| redis | 1.000 | 0.000 | 9.30 | 9.30 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.51 | 8.51 | 10.0 | unchanged |

</details>

### Fixed-worker mode measurements

30/30 separate embedded records validated. 8 clients; 10000 commands/workload/run; pipeline 16; three repetitions. These share the client/server host and inherited CPU affinity; they are **not native competitor comparisons or equal-per-core scaling evidence**. No process CPU/RSS accounting was collected for this group. Fixed lanes have a 1 ms idle polling wait. They actively poll for at most 50 µs after progress before returning to idle parking; this trades active CPU work for fewer premature sleeps, not epoll readiness or free CPU. Multiple lanes also request a cooperative yield after 100 µs of continuous active passes when more than one client is admitted. Progress does not rearm that separate budget; single lanes/lone clients do not periodically yield. This is checked between bounded passes, not a hard deadline or an OS fairness guarantee. The v2 interval restarts after a yield/park returns, excluding that explicit wait; involuntary descheduling can still consume wall time.

**The 1-worker row installs the local data owner. Every >1-worker lane submits through the single-owner compatibility Store bridge, so the 4-worker column is a bridge-saturation control, not a 1-to-4 scaling comparison.** See the [fixed-worker compatibility bound](https://github.com/macel94/rillcache/blob/main/docs/acceptance/fixed-worker-bound-2026-12-10.md) for per-lane wait and context-switch evidence. Do not read these columns as per-core scaling.

| Workload | 1-worker local median cmd/s | 1-worker local min–max | 4-worker bridge median cmd/s | 4-worker bridge min–max | 1-worker local batch p99 µs | 4-worker bridge batch p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| ping | 2165917 | 2118109–2177586 | 2481465 | 2159446–2600706 | 969.8 | 901.8 |
| set | 1428176 | 1314557–1500325 | 97548 | 96613–103101 | 1005.9 | 3475.7 |
| get | 1715376 | 1713815–1726626 | 94182 | 93813–97515 | 1008.4 | 3397.8 |
| set-nx-existing | 1629034 | 1624010–1642962 | 106131 | 104456–109915 | 996.5 | 3232.4 |
| set-xx-existing | 1443001 | 1397475–1468937 | 100696 | 98596–105444 | 993.2 | 3303.8 |

### Interpretation limits

- Batch p99 is **not per-request p99**; never divide it by the pipeline length. Percentiles are not pooled across runs.
- CPU counters are tick-quantized; zero observed idle ticks do not prove zero CPU cost. CPU observation windows bracket, but are not identical to, request timers.
- RSS is an approximate endpoint sample, not allocator accounting or a workload peak; VmHWM includes startup, warmup and previous workloads.
- Context switches cover matched thread lifetimes only. Even unchanged endpoints cannot exclude threads born and destroyed between snapshots. PARTIAL coverage is not a process total.
- NX-existing measures rejected writes; XX-existing measures admitted overwrites. This is a small Redis-compatible subset, not equivalent functionality.
