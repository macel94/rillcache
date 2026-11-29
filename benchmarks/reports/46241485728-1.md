# Current benchmark performance

Generated: 2026-11-29T08:26:43Z · [Benchmark run #35](https://github.com/macel94/rillcache/actions/runs/46241485728) · [Tested source `8a46a8e`](https://github.com/macel94/rillcache/commit/8a46a8e53a3b7e3d9f6c962a916365933ce289df)

**Benchmark job: success. Data: validated. Copilot review: completed.**

Benchmark attempt: 1; review attempt: 1. Preferred model: `gpt-6-luna` via **GitHub Copilot**.

[This report's permanent copy](https://github.com/macel94/rillcache/blob/main/benchmarks/reports/46241485728-1.md) · [Report history](https://github.com/macel94/rillcache/tree/main/benchmarks/reports) · [Methodology](https://github.com/macel94/rillcache/blob/main/docs/benchmarks.md)

## AI review

Actual model(s): **gpt-6-luna**. Selection: automatic-fallback. Authentication: workflow-token.

AI interpretation, **not measurements or a performance gate**. Verify claims against the deterministic tables below.

> Bottom line: In this validated, narrow SET workload, Rillcache led the native Redis and Valkey runs
> in both default-threading and equal-one-logical-CPU profiles. That is workload-specific evidence,
> not a general Redis/Valkey victory.
> 
> Equal-CPU tradeoff: With one server logical CPU, pipeline-1 throughput was 223,718 commands/s for
> Rillcache versus 187,591 for Redis and 177,781 for Valkey; whole-batch p99 was 49.9 µs versus 66.9
> and 70.9 µs. At pipeline-16, rates were 1.829m versus 1.317m and 1.153m commands/s, with whole-batch
> p99 of 85.2 µs versus 153.1 and 173.6 µs. These are batch percentiles, not per-request latency;
> they should not be divided by pipeline length. NX-existing rejects writes, while XX-existing admits
> overwrites.
> 
> Resource observations: In equal-CPU pipeline-16 SET, CPU was roughly 99–102% for all three; reported
> CPU time was 0.54 µs/command for Rillcache, 0.76 for Redis, and 0.87 for Valkey. Endpoint RSS was
> about 7.08, 8.84, and 8.20 MiB, respectively. Scheduling counters show very low measured switches
> per command, but cover matched thread lifetimes, not guaranteed process totals. Idle CPU readings of
> zero are tick-quantized; RSS is an approximate endpoint sample, and VmHWM is a lifetime peak.
> Default-threading results are separate from equal-one-CPU results.
> 
> Uncertainty and next investigations: The 180 native records are validated, but cover 8 clients,
> 1,024 cyclic keys, 64-byte values, and a small command subset; shared-VM measurements and different
> feature sets limit generalization. First, test varied client counts, key cardinalities, value sizes,
> and longer runs with per-request latency distributions to check whether the throughput and
> batch-tail pattern holds. Second, investigate fixed-worker scaling separately: its embedded
> four-worker SET result was 107,118 commands/s versus 1,498,837 with one worker, but this group has
> no CPU/RSS accounting and is not a native or equal-per-core comparison.

## Measurements

**Data quality: complete.** 180/180 records validated across 4/4 complete profiles.


Hardware: Intel(R) Xeon(R) 6975P-C. Rust 1.100.0 (0ef1bc386 2026-11-09).

References: Redis 8.10.2 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64 build=607862997d934d89; Valkey 9.1.2 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64 build=e81de766f7f78a5d.

### SET at a glance

Median commands/s and median of the three runs' **whole-batch p99** values (µs). Positive rate delta means Rillcache is faster in this workload only.

| Profile | Rillcache cmd/s | Redis | Valkey | Rillcache vs Redis | Rillcache p99 µs | Redis p99 | Valkey p99 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| pipeline-1 | 226388 | 187487 | 176766 | +20.7% | 49.1 | 67.6 | 72.4 |
| pipeline-16 | 1821639 | 1331924 | 1158239 | +36.8% | 85.8 | 151.5 | 172.7 |
| single-core-pipeline-1 | 223718 | 187591 | 177781 | +19.3% | 49.9 | 66.9 | 70.9 |
| single-core-pipeline-16 | 1829235 | 1317450 | 1152630 | +38.8% | 85.2 | 153.1 | 173.6 |

CPU is relative to **one logical CPU**, so parallel servers can exceed 100%. Do not blend default-threading and single-core results or different pipelines. Shared VMs and unequal feature sets do not establish a general performance win or a cross-run regression.

<details>
<summary>pipeline-1: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 100000; clients: 8; pipeline: 1; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: inherited; client CPUs: inherited.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 248284 | 246639–249111 | 43.6 | 99.6 | 4.00 | 90.0 | 6.74 | 0.000010 | 0.000030 | unchanged |
| ping | redis | 201939 | 201513–202119 | 62.5 | 100.7 | 5.00 | 87.8 | 9.11 | 0.000140 | 0.000060 | unchanged |
| ping | valkey | 196006 | 194892–196211 | 64.3 | 99.3 | 5.10 | 84.0 | 8.26 | 0.000210 | 0.000030 | unchanged |
| set | rillcache | 226388 | 225369–226615 | 49.1 | 99.7 | 4.40 | 86.4 | 6.74 | 0.000010 | 0.000020 | unchanged |
| set | redis | 187487 | 186932–187812 | 67.6 | 99.0 | 5.30 | 83.0 | 9.11 | 0.000220 | 0.000050 | unchanged |
| set | valkey | 176766 | 176734–177830 | 72.4 | 100.7 | 5.70 | 78.9 | 8.26 | 0.000290 | 0.000070 | unchanged |
| get | rillcache | 238730 | 237364–239498 | 45.8 | 100.2 | 4.20 | 90.5 | 6.74 | 0.000010 | 0.000060 | unchanged |
| get | redis | 195177 | 194663–195811 | 64.4 | 99.5 | 5.10 | 84.0 | 9.11 | 0.000450 | 0.000040 | unchanged |
| get | valkey | 184780 | 183462–188563 | 68.9 | 99.9 | 5.40 | 77.4 | 8.26 | 0.000350 | 0.000090 | unchanged |
| set-nx-existing | rillcache | 232106 | 231253–232669 | 47.7 | 99.8 | 4.30 | 88.4 | 6.74 | 0.000010 | 0.000050 | unchanged |
| set-nx-existing | redis | 190065 | 189317–190303 | 66.4 | 100.3 | 5.30 | 83.0 | 9.11 | 0.000160 | 0.000040 | unchanged |
| set-nx-existing | valkey | 181642 | 180624–189320 | 70.7 | 100.3 | 5.50 | 80.4 | 8.26 | 0.000320 | 0.000070 | unchanged |
| set-xx-existing | rillcache | 224413 | 224213–226428 | 49.5 | 99.6 | 4.40 | 84.1 | 6.74 | 0.000010 | 0.000050 | unchanged |
| set-xx-existing | redis | 185394 | 185165–188510 | 67.7 | 100.1 | 5.40 | 79.6 | 9.11 | 0.001530 | 0.000070 | unchanged |
| set-xx-existing | valkey | 174850 | 174637–176857 | 73.3 | 99.6 | 5.70 | 77.6 | 8.26 | 0.000760 | 0.000040 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.31 | 5.31 | 99.0 | unchanged |
| redis | 1.001 | 0.000 | 8.87 | 8.87 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.07 | 8.07 | 10.0 | unchanged |

</details>

<details>
<summary>pipeline-16: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 1000000; clients: 8; pipeline: 16; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: inherited; client CPUs: inherited.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 2849556 | 2848338–2915140 | 59.8 | 99.7 | 0.35 | 71.4 | 6.74 | 0.000001 | 0.000004 | unchanged |
| ping | redis | 1988756 | 1914545–1995476 | 99.6 | 99.4 | 0.50 | 58.0 | 8.89 | 0.000037 | 0.000006 | unchanged |
| ping | valkey | 1778054 | 1730933–1789742 | 111.7 | 100.4 | 0.57 | 50.0 | 8.45 | 0.000037 | 0.000006 | unchanged |
| set | rillcache | 1821639 | 1807820–1825109 | 85.8 | 100.2 | 0.55 | 41.8 | 6.74 | 0.000001 | 0.000004 | unchanged |
| set | redis | 1331924 | 1330315–1332212 | 151.5 | 99.9 | 0.75 | 44.0 | 8.89 | 0.000006 | 0.000004 | unchanged |
| set | valkey | 1158239 | 1157112–1158296 | 172.7 | 100.6 | 0.87 | 34.9 | 8.45 | 0.000004 | 0.000003 | unchanged |
| get | rillcache | 2183071 | 2174713–2186480 | 75.3 | 100.6 | 0.46 | 56.5 | 6.74 | 0.000001 | 0.000002 | unchanged |
| get | redis | 1508070 | 1506261–1512098 | 134.2 | 101.0 | 0.67 | 46.3 | 8.90 | 0.000018 | 0.000003 | unchanged |
| get | valkey | 1363183 | 1360398–1364934 | 148.5 | 99.5 | 0.73 | 45.2 | 8.45 | 0.000008 | 0.000005 | unchanged |
| set-nx-existing | rillcache | 2054576 | 2051200–2054766 | 77.5 | 100.5 | 0.49 | 52.1 | 6.74 | 0.000001 | 0.000004 | unchanged |
| set-nx-existing | redis | 1375370 | 1375272–1377393 | 145.7 | 100.4 | 0.73 | 41.7 | 8.90 | 0.000005 | 0.000004 | unchanged |
| set-nx-existing | valkey | 1306027 | 1302458–1306967 | 153.0 | 100.5 | 0.77 | 40.3 | 8.45 | 0.000017 | 0.000003 | unchanged |
| set-xx-existing | rillcache | 1796692 | 1794731–1829842 | 85.7 | 98.8 | 0.55 | 37.5 | 6.74 | 0.000001 | 0.000003 | unchanged |
| set-xx-existing | redis | 1272489 | 1271580–1274875 | 158.1 | 100.5 | 0.79 | 40.5 | 8.89 | 0.000018 | 0.000004 | unchanged |
| set-xx-existing | valkey | 1123386 | 1122653–1125523 | 177.6 | 99.9 | 0.89 | 38.2 | 8.45 | 0.000008 | 0.000005 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.46 | 5.46 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.63 | 8.63 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.26 | 8.26 | 10.0 | unchanged |

</details>

<details>
<summary>single-core-pipeline-1: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 100000; clients: 8; pipeline: 1; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: 0; client CPUs: 1,2,3.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 245475 | 244618–247365 | 44.0 | 98.2 | 4.00 | 90.0 | 6.88 | 0.000010 | 0.000020 | unchanged |
| ping | redis | 202596 | 201679–203120 | 62.1 | 101.3 | 5.00 | 83.7 | 8.87 | 0.000560 | 0.000020 | unchanged |
| ping | valkey | 197447 | 196785–198501 | 63.5 | 98.4 | 5.00 | 84.0 | 8.36 | 0.000310 | 0.000010 | unchanged |
| set | rillcache | 223718 | 221162–225175 | 49.9 | 99.1 | 4.40 | 86.4 | 6.88 | 0.000010 | 0.000010 | unchanged |
| set | redis | 187591 | 187267–187788 | 66.9 | 101.1 | 5.40 | 79.6 | 8.87 | 0.000410 | 0.000020 | unchanged |
| set | valkey | 177781 | 177114–177840 | 70.9 | 99.6 | 5.60 | 78.6 | 8.36 | 0.000330 | 0.000000 | unchanged |
| get | rillcache | 236724 | 235113–238000 | 46.4 | 101.1 | 4.30 | 88.4 | 6.88 | 0.000010 | 0.000010 | unchanged |
| get | redis | 194811 | 194541–195890 | 64.6 | 101.1 | 5.20 | 82.7 | 8.87 | 0.000300 | 0.000010 | unchanged |
| get | valkey | 184458 | 184389–184920 | 68.1 | 99.5 | 5.40 | 79.6 | 8.36 | 0.000450 | 0.000030 | unchanged |
| set-nx-existing | rillcache | 228153 | 227606–234067 | 48.3 | 100.6 | 4.40 | 86.4 | 6.88 | 0.000010 | 0.000010 | unchanged |
| set-nx-existing | redis | 189522 | 189412–190586 | 66.4 | 98.5 | 5.20 | 82.7 | 8.87 | 0.000330 | 0.000020 | unchanged |
| set-nx-existing | valkey | 182704 | 181804–182713 | 69.1 | 100.0 | 5.50 | 80.0 | 8.36 | 0.000260 | 0.000040 | unchanged |
| set-xx-existing | rillcache | 223927 | 222813–224119 | 49.4 | 100.7 | 4.50 | 82.6 | 6.88 | 0.000010 | 0.000010 | unchanged |
| set-xx-existing | redis | 185849 | 185740–186025 | 67.5 | 100.3 | 5.40 | 79.6 | 8.87 | 0.000140 | 0.000010 | unchanged |
| set-xx-existing | valkey | 175864 | 175367–176222 | 72.0 | 99.9 | 5.70 | 77.2 | 8.36 | 0.000450 | 0.000010 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.38 | 5.38 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.63 | 8.63 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.18 | 8.18 | 10.0 | unchanged |

</details>

<details>
<summary>single-core-pipeline-16: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 1000000; clients: 8; pipeline: 16; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: 0; client CPUs: 1,2,3.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 2966416 | 2927378–2989415 | 56.9 | 99.5 | 0.34 | 73.5 | 7.08 | 0.000001 | 0.000000 | unchanged |
| ping | redis | 1980208 | 1975861–1981386 | 100.5 | 101.0 | 0.51 | 56.0 | 8.84 | 0.000015 | 0.000002 | unchanged |
| ping | valkey | 1784249 | 1784116–1785068 | 111.4 | 99.9 | 0.56 | 51.8 | 8.20 | 0.000012 | 0.000001 | unchanged |
| set | rillcache | 1829235 | 1829152–1839148 | 85.2 | 99.3 | 0.54 | 38.9 | 7.08 | 0.000002 | 0.000002 | unchanged |
| set | redis | 1317450 | 1315791–1319248 | 153.1 | 100.1 | 0.76 | 42.1 | 8.84 | 0.000016 | 0.000002 | unchanged |
| set | valkey | 1152630 | 1147728–1152720 | 173.6 | 100.3 | 0.87 | 36.8 | 8.20 | 0.000027 | 0.000002 | unchanged |
| get | rillcache | 2198968 | 2191626–2211550 | 74.8 | 100.8 | 0.46 | 55.6 | 7.08 | 0.000001 | 0.000002 | unchanged |
| get | redis | 1493256 | 1487590–1494413 | 135.8 | 99.6 | 0.67 | 47.0 | 8.84 | 0.000012 | 0.000002 | unchanged |
| get | valkey | 1361956 | 1359225–1369550 | 148.1 | 100.0 | 0.73 | 41.9 | 8.20 | 0.000016 | 0.000001 | unchanged |
| set-nx-existing | rillcache | 2058506 | 2057849–2066392 | 77.0 | 98.8 | 0.48 | 45.8 | 7.08 | 0.000001 | 0.000001 | unchanged |
| set-nx-existing | redis | 1356702 | 1356577–1360247 | 148.8 | 100.6 | 0.74 | 43.2 | 8.84 | 0.000018 | 0.000002 | unchanged |
| set-nx-existing | valkey | 1304061 | 1300004–1305079 | 153.4 | 100.4 | 0.77 | 39.0 | 8.20 | 0.000008 | 0.000002 | unchanged |
| set-xx-existing | rillcache | 1806162 | 1803218–1818804 | 85.9 | 101.8 | 0.56 | 37.5 | 7.08 | 0.000002 | 0.000001 | unchanged |
| set-xx-existing | redis | 1263059 | 1263014–1264979 | 159.9 | 99.9 | 0.79 | 39.2 | 8.84 | 0.000010 | 0.000003 | unchanged |
| set-xx-existing | valkey | 1119532 | 1119058–1122142 | 178.4 | 99.6 | 0.89 | 37.1 | 8.20 | 0.000006 | 0.000001 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.62 | 5.62 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.58 | 8.58 | 10.0 | unchanged |
| valkey | 1.000 | 0.000 | 8.01 | 8.01 | 10.0 | unchanged |

</details>

### Fixed-worker mode measurements

30/30 separate embedded records validated. 8 clients; 10000 commands/workload/run; pipeline 16; three repetitions. These share the client/server host and inherited CPU affinity; they are **not native competitor comparisons or equal-per-core scaling evidence**. No process CPU/RSS accounting was collected for this group. Fixed lanes have a 1 ms idle polling wait. They actively poll for at most 50 µs after progress before returning to idle parking; this trades active CPU work for fewer premature sleeps, not epoll readiness or free CPU. Multiple lanes also request a cooperative yield after 100 µs of continuous active passes when more than one client is admitted. Progress does not rearm that separate budget; single lanes/lone clients do not periodically yield. This is checked between bounded passes, not a hard deadline or an OS fairness guarantee. The v2 interval restarts after a yield/park returns, excluding that explicit wait; involuntary descheduling can still consume wall time.

| Workload | 1 worker median cmd/s | 1 worker min–max | 4 workers median cmd/s | 4 workers min–max | 1 worker batch p99 µs | 4 workers batch p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| ping | 2198520 | 2111592–2199981 | 2670231 | 2594440–2846311 | 1012.4 | 960.4 |
| set | 1498837 | 1363248–1512119 | 107118 | 102446–111632 | 1017.4 | 2699.7 |
| get | 1742423 | 1708648–1777606 | 103419 | 100250–106297 | 1017.7 | 3099.8 |
| set-nx-existing | 1662049 | 1627260–1700327 | 115137 | 112668–121314 | 1014.9 | 2854.5 |
| set-xx-existing | 1472374 | 1464321–1495526 | 109810 | 104893–110036 | 1025.5 | 3007.9 |

### Interpretation limits

- Batch p99 is **not per-request p99**; never divide it by the pipeline length. Percentiles are not pooled across runs.
- CPU counters are tick-quantized; zero observed idle ticks do not prove zero CPU cost. CPU observation windows bracket, but are not identical to, request timers.
- RSS is an approximate endpoint sample, not allocator accounting or a workload peak; VmHWM includes startup, warmup and previous workloads.
- Context switches cover matched thread lifetimes only. Even unchanged endpoints cannot exclude threads born and destroyed between snapshots. PARTIAL coverage is not a process total.
- NX-existing measures rejected writes; XX-existing measures admitted overwrites. This is a small Redis-compatible subset, not equivalent functionality.
