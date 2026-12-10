# Current benchmark performance

Generated: 2026-12-08T20:41:56Z · [Benchmark run #39](https://github.com/macel94/rillcache/actions/runs/48153864187) · [Tested source `dd207a2`](https://github.com/macel94/rillcache/commit/dd207a23c2c70a8597f92ff6447f0ce3219d1793)

**Benchmark job: success. Data: validated. Copilot review: completed.**

Benchmark attempt: 1; review attempt: 1. Preferred model: `gpt-6-luna` via **GitHub Copilot**.

[This report's permanent copy](https://github.com/macel94/rillcache/blob/main/benchmarks/reports/48153864187-1.md) · [Report history](https://github.com/macel94/rillcache/tree/main/benchmarks/reports) · [Methodology](https://github.com/macel94/rillcache/blob/main/docs/benchmarks.md)

## AI review

Actual model(s): **gpt-6-luna**. Selection: automatic-fallback. Authentication: workflow-token.

AI interpretation, **not measurements or a performance gate**. Verify claims against the deterministic tables below.

> Bottom line: Across the 180 validated native records, Rillcache leads the tested SET workloads in
> throughput and whole-batch p99. This is evidence about these workloads and this Redis-compatible
> subset—not a general Redis/Valkey victory.
> 
> At equal one-logical-CPU budgets, pipeline 1 SET reached 221,691 commands/s versus Redis’s 185,023
> (+19.8%); whole-batch p99 was 49.5 µs versus 68.4 µs. At pipeline 16, throughput was 1,822,791
> versus 1,323,545 (+37.7%), with batch p99 85.3 versus 151.6 µs. These are batch percentiles, not
> per-request latency, and should not be divided by pipeline length. Default-threading results are
> separate: pipeline 16 SET was 1,830,077 commands/s, not a single-core comparison.
> 
> All measured servers used about one logical CPU during the workloads. Rillcache’s SET CPU was 4.5
> µs/command at pipeline 1 and 0.55 µs at pipeline 16, versus Redis’s 5.4 and 0.75 µs. Single-core
> endpoint RSS was 6.69 MiB versus Redis’s 8.95 MiB; these are approximate samples, not workload
> peaks. Voluntary switches per command were lower for Rillcache in those cases (0.000010 vs 0.000290;
> 0.000001 vs 0.000003), but matched-thread counts do not establish process-wide scheduling behavior
> or explain performance. CPU uses its own observation window; zero idle ticks are quantized, not
> proof of zero cost.
> 
> Uncertainty and next investigations: Three repetitions and whole-batch p99 leave per-request tails
> and run-to-run uncertainty unresolved. First, measure per-request latency distributions with more
> repetitions and a workload design that captures tail behavior. Second, isolate the separate
> fixed-worker anomaly: four workers raised PING to 3.07M commands/s, but SET fell from 1.51M to 99K
> and GET from 1.75M to 95.6K, with batch p99s near 3 ms. Collect CPU/RSS and lane-level evidence
> before interpreting it; this group is not a native competitor or equal-core comparison.

## Measurements

**Data quality: complete.** 180/180 records validated across 4/4 complete profiles.


Hardware: Intel(R) Xeon(R) 6975P-C. Rust 1.100.1 (20ddd0171 2026-11-25).

References: Redis 8.10.2 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64 build=e123408ec4eaccd6; Valkey 9.1.2 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64 build=225bad8089f20187.

### SET at a glance

Median commands/s and median of the three runs' **whole-batch p99** values (µs). Positive rate delta means Rillcache is faster in this workload only.

| Profile | Rillcache cmd/s | Redis | Valkey | Rillcache vs Redis | Rillcache p99 µs | Redis p99 | Valkey p99 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| pipeline-1 | 220713 | 184586 | 174684 | +19.6% | 49.7 | 68.3 | 72.8 |
| pipeline-16 | 1830077 | 1325135 | 1151201 | +38.1% | 84.8 | 151.1 | 173.9 |
| single-core-pipeline-1 | 221691 | 185023 | 175933 | +19.8% | 49.5 | 68.4 | 73.1 |
| single-core-pipeline-16 | 1822791 | 1323545 | 1148446 | +37.7% | 85.3 | 151.6 | 173.8 |

CPU is relative to **one logical CPU**, so parallel servers can exceed 100%. Do not blend default-threading and single-core results or different pipelines. Shared VMs and unequal feature sets do not establish a general performance win or a cross-run regression.

<details>
<summary>pipeline-1: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 100000; clients: 8; pipeline: 1; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: inherited; client CPUs: inherited.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 240267 | 233705–242880 | 45.5 | 98.5 | 4.10 | 92.7 | 6.59 | 0.000010 | 0.000040 | unchanged |
| ping | redis | 198289 | 198200–199337 | 62.7 | 99.1 | 5.00 | 86.0 | 9.05 | 0.000250 | 0.000040 | unchanged |
| ping | valkey | 193281 | 192289–204724 | 64.7 | 100.0 | 5.20 | 84.9 | 8.29 | 0.000840 | 0.000040 | unchanged |
| set | rillcache | 220713 | 220473–222359 | 49.7 | 99.3 | 4.50 | 86.7 | 6.59 | 0.000010 | 0.000030 | unchanged |
| set | redis | 184586 | 183998–184607 | 68.3 | 99.6 | 5.40 | 81.5 | 9.05 | 0.000220 | 0.000070 | unchanged |
| set | valkey | 174684 | 173673–174926 | 72.8 | 99.5 | 5.70 | 80.7 | 8.29 | 0.000340 | 0.000030 | unchanged |
| get | rillcache | 232905 | 231789–234469 | 46.8 | 99.6 | 4.30 | 88.1 | 6.59 | 0.000010 | 0.000060 | unchanged |
| get | redis | 191061 | 169060–191189 | 65.6 | 99.3 | 5.20 | 86.2 | 9.05 | 0.000490 | 0.000050 | unchanged |
| get | valkey | 181710 | 180599–182123 | 69.7 | 99.9 | 5.50 | 81.8 | 8.29 | 0.000380 | 0.000060 | unchanged |
| set-nx-existing | rillcache | 228990 | 227250–231679 | 47.4 | 100.0 | 4.40 | 88.4 | 6.59 | 0.000010 | 0.000040 | unchanged |
| set-nx-existing | redis | 185980 | 153139–186477 | 67.7 | 98.8 | 5.40 | 85.2 | 9.05 | 0.000650 | 0.000040 | unchanged |
| set-nx-existing | valkey | 178476 | 178436–179223 | 70.8 | 100.3 | 5.60 | 80.4 | 8.29 | 0.000570 | 0.000060 | unchanged |
| set-xx-existing | rillcache | 221727 | 219679–222428 | 49.7 | 99.8 | 4.50 | 86.7 | 6.59 | 0.000010 | 0.000030 | unchanged |
| set-xx-existing | redis | 182232 | 182110–182580 | 69.1 | 100.4 | 5.50 | 80.0 | 9.05 | 0.000290 | 0.000060 | unchanged |
| set-xx-existing | valkey | 173626 | 172970–173959 | 73.1 | 99.1 | 5.70 | 78.9 | 8.29 | 0.000560 | 0.000030 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.37 | 5.37 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.80 | 8.80 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.11 | 8.11 | 10.0 | unchanged |

</details>

<details>
<summary>pipeline-16: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 1000000; clients: 8; pipeline: 16; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: inherited; client CPUs: inherited.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 2907820 | 2860432–2921462 | 58.1 | 99.3 | 0.34 | 70.6 | 6.75 | 0.000001 | 0.000003 | unchanged |
| ping | redis | 1966518 | 1959067–1973852 | 100.8 | 99.9 | 0.51 | 56.9 | 9.04 | 0.000022 | 0.000003 | unchanged |
| ping | valkey | 1767775 | 1764661–1783536 | 111.8 | 99.0 | 0.56 | 52.6 | 8.27 | 0.000016 | 0.000005 | unchanged |
| set | rillcache | 1830077 | 1825981–1856163 | 84.8 | 100.4 | 0.55 | 40.0 | 6.75 | 0.000003 | 0.000002 | unchanged |
| set | redis | 1325135 | 1323218–1330033 | 151.1 | 99.4 | 0.75 | 45.9 | 9.04 | 0.000017 | 0.000046 | unchanged |
| set | valkey | 1151201 | 1150734–1153534 | 173.9 | 100.1 | 0.87 | 37.2 | 8.27 | 0.000007 | 0.000004 | unchanged |
| get | rillcache | 2200387 | 2197593–2200937 | 74.6 | 99.0 | 0.45 | 57.8 | 6.75 | 0.000001 | 0.000004 | unchanged |
| get | redis | 1504403 | 1502815–1509766 | 134.1 | 99.3 | 0.66 | 49.3 | 9.05 | 0.000005 | 0.000004 | unchanged |
| get | valkey | 1358090 | 1357537–1363375 | 148.7 | 99.1 | 0.73 | 43.8 | 8.27 | 0.000029 | 0.000004 | unchanged |
| set-nx-existing | rillcache | 2075799 | 2067739–2082536 | 78.0 | 101.7 | 0.49 | 51.0 | 6.75 | 0.000002 | 0.000004 | unchanged |
| set-nx-existing | redis | 1367702 | 1367012–1375558 | 145.4 | 99.8 | 0.73 | 41.1 | 9.05 | 0.000012 | 0.000004 | unchanged |
| set-nx-existing | valkey | 1301242 | 1298085–1303738 | 153.4 | 99.9 | 0.77 | 41.6 | 8.27 | 0.000019 | 0.000004 | unchanged |
| set-xx-existing | rillcache | 1826826 | 1825192–1842800 | 84.4 | 100.5 | 0.55 | 38.2 | 6.75 | 0.000002 | 0.000003 | unchanged |
| set-xx-existing | redis | 1273011 | 1265212–1274753 | 157.6 | 100.5 | 0.79 | 40.5 | 9.05 | 0.000010 | 0.000003 | unchanged |
| set-xx-existing | valkey | 1120353 | 1119921–1121063 | 178.6 | 99.7 | 0.89 | 36.0 | 8.27 | 0.000008 | 0.000004 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.47 | 5.47 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.79 | 8.79 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.07 | 8.07 | 10.0 | unchanged |

</details>

<details>
<summary>single-core-pipeline-1: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 100000; clients: 8; pipeline: 1; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: 0; client CPUs: 1,2,3.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 241391 | 238672–241676 | 44.7 | 101.5 | 4.20 | 90.7 | 6.69 | 0.000010 | 0.000010 | unchanged |
| ping | redis | 198368 | 197645–198983 | 63.2 | 99.2 | 5.00 | 88.0 | 8.95 | 0.000200 | 0.000020 | unchanged |
| ping | valkey | 193575 | 193508–194706 | 64.8 | 100.6 | 5.20 | 84.3 | 8.36 | 0.000280 | 0.000030 | unchanged |
| set | rillcache | 221691 | 219610–225801 | 49.5 | 98.8 | 4.50 | 88.4 | 6.69 | 0.000010 | 0.000010 | unchanged |
| set | redis | 185023 | 184729–186922 | 68.4 | 99.9 | 5.40 | 81.8 | 8.95 | 0.000290 | 0.000020 | unchanged |
| set | valkey | 175933 | 175624–175995 | 73.1 | 98.5 | 5.60 | 76.8 | 8.36 | 0.000230 | 0.000010 | unchanged |
| get | rillcache | 230767 | 229096–231923 | 47.7 | 101.5 | 4.40 | 88.6 | 6.69 | 0.000010 | 0.000010 | unchanged |
| get | redis | 192674 | 192559–193346 | 64.6 | 100.2 | 5.20 | 82.7 | 8.95 | 0.000320 | 0.000020 | unchanged |
| get | valkey | 182494 | 182005–183139 | 69.5 | 100.3 | 5.50 | 80.0 | 8.36 | 0.000180 | 0.000010 | unchanged |
| set-nx-existing | rillcache | 225476 | 224360–225781 | 49.5 | 99.3 | 4.40 | 88.6 | 6.69 | 0.000010 | 0.000010 | unchanged |
| set-nx-existing | redis | 187223 | 186636–187393 | 67.0 | 101.2 | 5.40 | 83.6 | 8.95 | 0.000500 | 0.000010 | unchanged |
| set-nx-existing | valkey | 180050 | 179456–180271 | 70.8 | 100.5 | 5.60 | 78.2 | 8.36 | 0.000410 | 0.000020 | unchanged |
| set-xx-existing | rillcache | 219627 | 200247–222364 | 49.9 | 100.1 | 4.60 | 86.0 | 6.69 | 0.000010 | 0.000010 | unchanged |
| set-xx-existing | redis | 183369 | 183300–184130 | 68.7 | 100.8 | 5.50 | 80.0 | 8.95 | 0.000210 | 0.000030 | unchanged |
| set-xx-existing | valkey | 173502 | 173099–174316 | 73.6 | 100.4 | 5.80 | 77.6 | 8.36 | 0.000330 | 0.000020 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.46 | 5.46 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.71 | 8.71 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.16 | 8.16 | 10.0 | unchanged |

</details>

<details>
<summary>single-core-pipeline-16: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 1000000; clients: 8; pipeline: 16; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: 0; client CPUs: 1,2,3.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 2881864 | 2879214–2892103 | 59.1 | 100.7 | 0.35 | 73.5 | 6.73 | 0.000001 | 0.000001 | unchanged |
| ping | redis | 1958914 | 1955342–1963470 | 101.1 | 100.1 | 0.51 | 57.7 | 9.05 | 0.000015 | 0.000002 | unchanged |
| ping | valkey | 1767612 | 1766787–1769974 | 111.8 | 99.0 | 0.56 | 51.8 | 8.20 | 0.000009 | 0.000000 | unchanged |
| set | rillcache | 1822791 | 1816588–1830983 | 85.3 | 99.9 | 0.55 | 40.7 | 6.73 | 0.000001 | 0.000002 | unchanged |
| set | redis | 1323545 | 1323050–1324381 | 151.6 | 99.2 | 0.75 | 41.9 | 9.05 | 0.000003 | 0.000001 | unchanged |
| set | valkey | 1148446 | 1148122–1149126 | 173.8 | 99.9 | 0.87 | 37.9 | 8.20 | 0.000011 | 0.000004 | unchanged |
| get | rillcache | 2182189 | 2169105–2192154 | 75.0 | 100.8 | 0.46 | 58.7 | 6.73 | 0.000002 | 0.000001 | unchanged |
| get | redis | 1507532 | 1501514–1510098 | 133.6 | 100.6 | 0.67 | 48.5 | 9.06 | 0.000008 | 0.000002 | unchanged |
| get | valkey | 1354598 | 1346489–1360629 | 149.1 | 101.0 | 0.75 | 44.0 | 8.20 | 0.000008 | 0.000001 | unchanged |
| set-nx-existing | rillcache | 2053684 | 2049989–2059528 | 77.5 | 100.6 | 0.49 | 51.0 | 6.73 | 0.000001 | 0.000000 | unchanged |
| set-nx-existing | redis | 1363535 | 1362860–1365676 | 146.5 | 99.7 | 0.73 | 43.2 | 9.06 | 0.000013 | 0.000002 | unchanged |
| set-nx-existing | valkey | 1289340 | 1288956–1293837 | 154.4 | 99.6 | 0.77 | 40.3 | 8.20 | 0.000007 | 0.000001 | unchanged |
| set-xx-existing | rillcache | 1795267 | 1790909–1800394 | 85.9 | 100.5 | 0.56 | 41.1 | 6.73 | 0.000001 | 0.000001 | unchanged |
| set-xx-existing | redis | 1265448 | 1265174–1267064 | 158.2 | 99.9 | 0.79 | 36.7 | 9.05 | 0.000021 | 0.000002 | unchanged |
| set-xx-existing | valkey | 1116962 | 1113466–1118895 | 178.2 | 99.4 | 0.89 | 34.8 | 8.20 | 0.000009 | 0.000002 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.45 | 5.45 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.80 | 8.80 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.01 | 8.01 | 10.0 | unchanged |

</details>

### Fixed-worker mode measurements

30/30 separate embedded records validated. 8 clients; 10000 commands/workload/run; pipeline 16; three repetitions. These share the client/server host and inherited CPU affinity; they are **not native competitor comparisons or equal-per-core scaling evidence**. No process CPU/RSS accounting was collected for this group. Fixed lanes have a 1 ms idle polling wait. They actively poll for at most 50 µs after progress before returning to idle parking; this trades active CPU work for fewer premature sleeps, not epoll readiness or free CPU. Multiple lanes also request a cooperative yield after 100 µs of continuous active passes when more than one client is admitted. Progress does not rearm that separate budget; single lanes/lone clients do not periodically yield. This is checked between bounded passes, not a hard deadline or an OS fairness guarantee. The v2 interval restarts after a yield/park returns, excluding that explicit wait; involuntary descheduling can still consume wall time.

**The 1-worker row installs the local data owner. Every >1-worker lane submits through the single-owner compatibility Store bridge, so the 4-worker column is a bridge-saturation control, not a 1-to-4 scaling comparison.** See the [fixed-worker compatibility bound](https://github.com/macel94/rillcache/blob/main/docs/acceptance/fixed-worker-bound-2026-12-10.md) for per-lane wait and context-switch evidence. Do not read these columns as per-core scaling.

| Workload | 1-worker local median cmd/s | 1-worker local min–max | 4-worker bridge median cmd/s | 4-worker bridge min–max | 1-worker local batch p99 µs | 4-worker bridge batch p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| ping | 2176953 | 1740050–2186672 | 3069501 | 2896407–3261750 | 1015.2 | 992.8 |
| set | 1511435 | 1393404–1514969 | 98951 | 95490–107582 | 1018.1 | 3019.4 |
| get | 1749313 | 1747157–1749746 | 95586 | 95545–101292 | 1014.9 | 3086.0 |
| set-nx-existing | 1653499 | 1630741–1668011 | 104874 | 103449–111912 | 1015.9 | 2841.1 |
| set-xx-existing | 1479615 | 1476932–1499737 | 100690 | 100588–104084 | 1026.0 | 3161.8 |

### Interpretation limits

- Batch p99 is **not per-request p99**; never divide it by the pipeline length. Percentiles are not pooled across runs.
- CPU counters are tick-quantized; zero observed idle ticks do not prove zero CPU cost. CPU observation windows bracket, but are not identical to, request timers.
- RSS is an approximate endpoint sample, not allocator accounting or a workload peak; VmHWM includes startup, warmup and previous workloads.
- Context switches cover matched thread lifetimes only. Even unchanged endpoints cannot exclude threads born and destroyed between snapshots. PARTIAL coverage is not a process total.
- NX-existing measures rejected writes; XX-existing measures admitted overwrites. This is a small Redis-compatible subset, not equivalent functionality.
