# Current benchmark performance

Generated: 2026-11-29T01:36:07Z · [Benchmark run #34](https://github.com/macel94/rillcache/actions/runs/46210862895) · [Tested source `6b0728f`](https://github.com/macel94/rillcache/commit/6b0728f9f3f3e658b064e877572a5705437fa40d)

**Benchmark job: success. Data: validated. Copilot review: completed.**

Benchmark attempt: 1; review attempt: 1. Preferred model: `gpt-6-luna` via **GitHub Copilot**.

[This report's permanent copy](https://github.com/macel94/rillcache/blob/main/benchmarks/reports/46210862895-1.md) · [Report history](https://github.com/macel94/rillcache/tree/main/benchmarks/reports) · [Methodology](https://github.com/macel94/rillcache/blob/main/docs/benchmarks.md)

## AI review

Actual model(s): **gpt-6-luna**. Selection: automatic-fallback. Authentication: workflow-token.

AI interpretation, **not measurements or a performance gate**. Verify claims against the deterministic tables below.

> Bottom line: In this validated, narrow Redis-compatible workload set, Rillcache shows higher
> throughput and lower whole-batch p99 than Redis and Valkey at both tested pipeline sizes. This is
> workload-specific evidence, not a general server or feature-set victory.
> 
> Equal one-logical-CPU budget: For SET, Rillcache reaches 225k commands/s at pipeline 1 versus
> Redis’s 187k and Valkey’s 178k; at pipeline 16 it reaches 1.82M versus 1.32M and 1.15M.
> Corresponding median whole-batch p99s are 49.6 µs versus 67.7/71.4 µs, and 88.1 µs versus
> 152.2/174.7 µs. These are batch percentiles—not per-request latency, and not to be divided by
> pipeline length. Default-threading results are a separate profile; they should not be read as
> equal-CPU scaling evidence.
> 
> Resource and scheduling observations: During SET, CPU was about 100% of one logical CPU for all
> three servers; CPU time per command was 4.5 µs for Rillcache versus 5.4/5.6 µs at pipeline 1, and
> 0.55 versus 0.76/0.87 µs at pipeline 16. CPU windows only approximate request timing, and
> tick-quantized zero idle CPU does not mean zero cost. Rillcache’s sampled RSS was lower (about 7.1
> MiB versus 9.0/8.4 MiB in equal-CPU SET), but RSS is an approximate endpoint, not workload peak;
> VmHWM is a lifetime peak. Measured voluntary switches per command were lower for Rillcache in these
> rows, but switch counts cover matched thread lifetimes, not guaranteed process totals, and do not
> establish cause.
> 
> Uncertainty: The cohort is validated (180 records), but results cover three runs, 8 clients, 1,024
> cyclic keys and 64-byte values. NX-existing rejects writes; XX-existing admits overwrites. The
> separate fixed-worker measurements are not native comparisons: four-worker SET ranged from 97k–108k
> commands/s versus 1.39M–1.48M for one worker, with batch p99 3,299 versus 1,024 µs; no process
> CPU/RSS accounting was collected.
> 
> Next investigations: 1. Test varied key cardinality, value sizes, client counts, and pipelines to
> see whether these relative results persist beyond this workload shape. 2. Repeat fixed-worker tests
> with per-process CPU/RSS and scheduling measurements, investigating the sharp four-worker
> write-throughput drop and run-to-run spread.

## Measurements

**Data quality: complete.** 180/180 records validated across 4/4 complete profiles.


Hardware: Intel(R) Xeon(R) 6975P-C. Rust 1.100.0 (0ef1bc386 2026-11-09).

References: Redis 8.10.2 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64 build=4bf17816b3d063f0; Valkey 9.1.2 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64 build=216712a17f3d92cd.

### SET at a glance

Median commands/s and median of the three runs' **whole-batch p99** values (µs). Positive rate delta means Rillcache is faster in this workload only.

| Profile | Rillcache cmd/s | Redis | Valkey | Rillcache vs Redis | Rillcache p99 µs | Redis p99 | Valkey p99 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| pipeline-1 | 226443 | 184846 | 175504 | +22.5% | 49.5 | 68.7 | 72.7 |
| pipeline-16 | 1830989 | 1321791 | 1150625 | +38.5% | 88.8 | 152.1 | 174.8 |
| single-core-pipeline-1 | 225304 | 186655 | 177607 | +20.7% | 49.6 | 67.7 | 71.4 |
| single-core-pipeline-16 | 1820384 | 1322381 | 1149403 | +37.7% | 88.1 | 152.2 | 174.7 |

CPU is relative to **one logical CPU**, so parallel servers can exceed 100%. Do not blend default-threading and single-core results or different pipelines. Shared VMs and unequal feature sets do not establish a general performance win or a cross-run regression.

<details>
<summary>pipeline-1: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 100000; clients: 8; pipeline: 1; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: inherited; client CPUs: inherited.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 245221 | 243728–245779 | 45.0 | 99.9 | 4.10 | 90.2 | 6.98 | 0.000010 | 0.000040 | unchanged |
| ping | redis | 200000 | 198237–200654 | 63.5 | 99.1 | 5.00 | 87.8 | 8.77 | 0.000300 | 0.000090 | unchanged |
| ping | valkey | 196084 | 195309–196267 | 64.7 | 100.1 | 5.10 | 84.6 | 8.43 | 0.000100 | 0.000060 | unchanged |
| set | rillcache | 226443 | 225084–228265 | 49.5 | 100.4 | 4.40 | 86.4 | 6.98 | 0.000010 | 0.000040 | unchanged |
| set | redis | 184846 | 183942–185315 | 68.7 | 99.8 | 5.40 | 81.5 | 8.77 | 0.000170 | 0.000030 | unchanged |
| set | valkey | 175504 | 175100–176263 | 72.7 | 98.7 | 5.60 | 78.9 | 8.43 | 0.000630 | 0.000050 | unchanged |
| get | rillcache | 237208 | 236480–237308 | 47.0 | 99.6 | 4.20 | 88.1 | 6.98 | 0.000010 | 0.000050 | unchanged |
| get | redis | 191489 | 191309–193371 | 66.4 | 101.4 | 5.30 | 83.0 | 8.77 | 0.000410 | 0.000030 | unchanged |
| get | valkey | 182497 | 181983–184667 | 69.4 | 100.0 | 5.50 | 81.8 | 8.43 | 0.000140 | 0.000060 | unchanged |
| set-nx-existing | rillcache | 232481 | 231607–233080 | 48.2 | 100.2 | 4.30 | 84.1 | 6.98 | 0.000010 | 0.000060 | unchanged |
| set-nx-existing | redis | 186653 | 186081–187929 | 68.0 | 99.6 | 5.30 | 83.0 | 8.77 | 0.000570 | 0.000080 | unchanged |
| set-nx-existing | valkey | 181754 | 179791–182181 | 69.4 | 99.9 | 5.50 | 78.2 | 8.43 | 0.000310 | 0.000060 | unchanged |
| set-xx-existing | rillcache | 223179 | 220955–226672 | 50.2 | 97.4 | 4.40 | 86.4 | 6.98 | 0.000010 | 0.000020 | unchanged |
| set-xx-existing | redis | 184058 | 183627–184110 | 68.9 | 99.4 | 5.40 | 81.5 | 8.77 | 0.000430 | 0.000070 | unchanged |
| set-xx-existing | valkey | 175977 | 173760–179949 | 74.1 | 98.9 | 5.60 | 74.1 | 8.43 | 0.000160 | 0.000080 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.59 | 5.59 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.52 | 8.52 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.23 | 8.23 | 10.0 | unchanged |

</details>

<details>
<summary>pipeline-16: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 1000000; clients: 8; pipeline: 16; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: inherited; client CPUs: inherited.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 2931484 | 2838796–2934049 | 59.6 | 99.3 | 0.34 | 69.7 | 6.96 | 0.000001 | 0.000005 | unchanged |
| ping | redis | 1969835 | 1968896–1983887 | 100.0 | 100.4 | 0.51 | 56.0 | 9.00 | 0.000026 | 0.000008 | unchanged |
| ping | valkey | 1780579 | 1776790–1786063 | 111.4 | 99.7 | 0.56 | 49.1 | 8.32 | 0.000024 | 0.000004 | unchanged |
| set | rillcache | 1830989 | 1829620–1835329 | 88.8 | 98.9 | 0.54 | 40.7 | 6.96 | 0.000001 | 0.000002 | unchanged |
| set | redis | 1321791 | 1319712–1324231 | 152.1 | 100.3 | 0.76 | 41.3 | 9.00 | 0.000009 | 0.000004 | unchanged |
| set | valkey | 1150625 | 1147400–1151377 | 174.8 | 99.8 | 0.87 | 36.0 | 8.32 | 0.000007 | 0.000004 | unchanged |
| get | rillcache | 2219183 | 2203803–2235422 | 76.2 | 99.8 | 0.45 | 57.8 | 6.96 | 0.000001 | 0.000003 | unchanged |
| get | redis | 1495372 | 1493308–1498327 | 135.1 | 98.9 | 0.66 | 48.5 | 9.00 | 0.000028 | 0.000005 | unchanged |
| get | valkey | 1353328 | 1344214–1354990 | 150.0 | 100.2 | 0.74 | 45.9 | 8.32 | 0.000006 | 0.000004 | unchanged |
| set-nx-existing | rillcache | 2056688 | 1926131–2078299 | 80.5 | 100.1 | 0.49 | 55.1 | 6.96 | 0.000001 | 0.000004 | unchanged |
| set-nx-existing | redis | 1365774 | 1361194–1366966 | 147.5 | 99.7 | 0.73 | 43.8 | 9.01 | 0.000007 | 0.000003 | unchanged |
| set-nx-existing | valkey | 1298715 | 1297681–1299522 | 154.1 | 100.0 | 0.77 | 40.3 | 8.32 | 0.000016 | 0.000007 | unchanged |
| set-xx-existing | rillcache | 1837575 | 1823953–1847608 | 88.4 | 99.2 | 0.54 | 37.0 | 6.96 | 0.000001 | 0.000004 | unchanged |
| set-xx-existing | redis | 1266910 | 1264802–1267883 | 158.7 | 100.1 | 0.79 | 36.7 | 9.00 | 0.000031 | 0.000004 | unchanged |
| set-xx-existing | valkey | 1115627 | 1114749–1117830 | 179.7 | 99.5 | 0.89 | 36.7 | 8.32 | 0.000010 | 0.000004 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.55 | 5.55 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.75 | 8.75 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.13 | 8.13 | 10.0 | unchanged |

</details>

<details>
<summary>single-core-pipeline-1: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 100000; clients: 8; pipeline: 1; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: 0; client CPUs: 1,2,3.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 245829 | 245096–247017 | 44.1 | 100.5 | 4.10 | 92.7 | 7.08 | 0.000010 | 0.000010 | unchanged |
| ping | redis | 200049 | 200003–201930 | 62.9 | 98.9 | 4.90 | 84.0 | 8.98 | 0.000160 | 0.000030 | unchanged |
| ping | valkey | 195723 | 195721–196239 | 64.5 | 99.8 | 5.10 | 84.3 | 8.37 | 0.000430 | 0.000060 | unchanged |
| set | rillcache | 225304 | 224954–226390 | 49.6 | 101.4 | 4.50 | 84.4 | 7.08 | 0.000010 | 0.000020 | unchanged |
| set | redis | 186655 | 185536–187186 | 67.7 | 100.2 | 5.40 | 81.5 | 8.98 | 0.000180 | 0.000030 | unchanged |
| set | valkey | 177607 | 177016–178361 | 71.4 | 99.8 | 5.60 | 78.9 | 8.37 | 0.000520 | 0.000010 | unchanged |
| get | rillcache | 238069 | 238050–238820 | 45.9 | 100.0 | 4.20 | 88.1 | 7.08 | 0.000010 | 0.000030 | unchanged |
| get | redis | 193193 | 193137–193662 | 66.0 | 100.7 | 5.20 | 83.0 | 8.99 | 0.000230 | 0.000010 | unchanged |
| get | valkey | 183931 | 183174–184506 | 69.0 | 100.7 | 5.50 | 80.0 | 8.37 | 0.000290 | 0.000020 | unchanged |
| set-nx-existing | rillcache | 232455 | 229580–232645 | 47.6 | 100.0 | 4.30 | 88.4 | 7.08 | 0.000010 | 0.000010 | unchanged |
| set-nx-existing | redis | 188900 | 188510–189442 | 66.8 | 100.1 | 5.30 | 81.1 | 8.99 | 0.000220 | 0.000010 | unchanged |
| set-nx-existing | valkey | 180861 | 180726–182174 | 69.5 | 99.4 | 5.50 | 80.0 | 8.37 | 0.000450 | 0.000040 | unchanged |
| set-xx-existing | rillcache | 222027 | 219865–226386 | 50.1 | 99.6 | 4.40 | 88.6 | 7.08 | 0.000010 | 0.000010 | unchanged |
| set-xx-existing | redis | 183828 | 183265–185252 | 68.7 | 100.8 | 5.50 | 81.5 | 8.98 | 0.000300 | 0.000020 | unchanged |
| set-xx-existing | valkey | 175456 | 175332–175667 | 72.7 | 100.1 | 5.70 | 77.2 | 8.37 | 0.000410 | 0.000010 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.68 | 5.68 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.74 | 8.74 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.18 | 8.18 | 10.0 | unchanged |

</details>

<details>
<summary>single-core-pipeline-16: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 1000000; clients: 8; pipeline: 16; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: 0; client CPUs: 1,2,3.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 2900009 | 2883966–2907025 | 59.5 | 98.6 | 0.34 | 70.6 | 7.05 | 0.000001 | 0.000001 | unchanged |
| ping | redis | 1972307 | 1957136–1975154 | 100.6 | 101.7 | 0.52 | 57.7 | 8.86 | 0.000014 | 0.000001 | unchanged |
| ping | valkey | 1769035 | 1761804–1772752 | 112.9 | 100.4 | 0.57 | 49.1 | 8.28 | 0.000009 | 0.000002 | unchanged |
| set | rillcache | 1820384 | 1813900–1825374 | 88.1 | 99.7 | 0.55 | 38.9 | 7.05 | 0.000004 | 0.000003 | unchanged |
| set | redis | 1322381 | 1320225–1326427 | 152.2 | 100.3 | 0.76 | 44.7 | 8.86 | 0.000005 | 0.000002 | unchanged |
| set | valkey | 1149403 | 1142734–1149435 | 174.7 | 100.0 | 0.87 | 34.5 | 8.28 | 0.000011 | 0.000004 | unchanged |
| get | rillcache | 2176296 | 2173036–2188469 | 76.9 | 100.1 | 0.46 | 58.7 | 7.05 | 0.000001 | 0.000002 | unchanged |
| get | redis | 1495789 | 1487827–1497508 | 135.8 | 98.8 | 0.66 | 47.0 | 8.88 | 0.000006 | 0.000002 | unchanged |
| get | valkey | 1353849 | 1353749–1354705 | 150.2 | 100.2 | 0.74 | 42.7 | 8.28 | 0.000008 | 0.000003 | unchanged |
| set-nx-existing | rillcache | 2062546 | 2050928–2067675 | 80.2 | 99.0 | 0.48 | 52.1 | 7.05 | 0.000002 | 0.000003 | unchanged |
| set-nx-existing | redis | 1357472 | 1352715–1359145 | 148.0 | 99.2 | 0.73 | 42.5 | 8.88 | 0.000015 | 0.000002 | unchanged |
| set-nx-existing | valkey | 1295052 | 1294100–1297333 | 155.4 | 99.9 | 0.77 | 41.6 | 8.28 | 0.000013 | 0.000005 | unchanged |
| set-xx-existing | rillcache | 1832855 | 1794744–1836017 | 87.3 | 101.0 | 0.55 | 38.9 | 7.05 | 0.000001 | 0.000003 | unchanged |
| set-xx-existing | redis | 1266857 | 1261398–1270234 | 158.7 | 100.1 | 0.79 | 39.2 | 8.86 | 0.000018 | 0.000003 | unchanged |
| set-xx-existing | valkey | 1114406 | 1114052–1116012 | 179.9 | 100.2 | 0.90 | 35.6 | 8.28 | 0.000010 | 0.000002 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.61 | 5.61 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.61 | 8.61 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.08 | 8.08 | 10.0 | unchanged |

</details>

### Fixed-worker mode measurements

30/30 separate embedded records validated. 8 clients; 10000 commands/workload/run; pipeline 16; three repetitions. These share the client/server host and inherited CPU affinity; they are **not native competitor comparisons or equal-per-core scaling evidence**. No process CPU/RSS accounting was collected for this group. Fixed lanes have a 1 ms idle polling wait. They actively poll for at most 50 µs after progress before returning to idle parking; this trades active CPU work for fewer premature sleeps, not epoll readiness or free CPU. Multiple lanes also request a cooperative yield after 100 µs of continuous active passes when more than one client is admitted. Progress does not rearm that separate budget; single lanes/lone clients do not periodically yield. This is checked between bounded passes, not a hard deadline or an OS fairness guarantee. The v2 interval restarts after a yield/park returns, excluding that explicit wait; involuntary descheduling can still consume wall time.

| Workload | 1 worker median cmd/s | 1 worker min–max | 4 workers median cmd/s | 4 workers min–max | 1 worker batch p99 µs | 4 workers batch p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| ping | 2135920 | 2132220–2169871 | 2263157 | 1794094–2897199 | 968.2 | 959.4 |
| set | 1482111 | 1392613–1482625 | 105273 | 96727–108253 | 1024.0 | 3298.6 |
| get | 1746831 | 1710305–1772986 | 101751 | 100477–102565 | 978.1 | 3283.2 |
| set-nx-existing | 1654410 | 1620464–1654982 | 112546 | 108860–120916 | 1016.4 | 3033.3 |
| set-xx-existing | 1468164 | 1422706–1474227 | 107081 | 106684–122685 | 1020.1 | 3249.6 |

### Interpretation limits

- Batch p99 is **not per-request p99**; never divide it by the pipeline length. Percentiles are not pooled across runs.
- CPU counters are tick-quantized; zero observed idle ticks do not prove zero CPU cost. CPU observation windows bracket, but are not identical to, request timers.
- RSS is an approximate endpoint sample, not allocator accounting or a workload peak; VmHWM includes startup, warmup and previous workloads.
- Context switches cover matched thread lifetimes only. Even unchanged endpoints cannot exclude threads born and destroyed between snapshots. PARTIAL coverage is not a process total.
- NX-existing measures rejected writes; XX-existing measures admitted overwrites. This is a small Redis-compatible subset, not equivalent functionality.
