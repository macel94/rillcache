# Current benchmark performance

Generated: 2026-11-28T23:35:41Z · [Benchmark run #33](https://github.com/macel94/rillcache/actions/runs/46200730668) · [Tested source `8e756a4`](https://github.com/macel94/rillcache/commit/8e756a4a947bc013e15fc290850f22be199b756e)

**Benchmark job: success. Data: validated. Copilot review: completed.**

Benchmark attempt: 1; review attempt: 1. Preferred model: `gpt-6-luna` via **GitHub Copilot**.

[This report's permanent copy](https://github.com/macel94/rillcache/blob/main/benchmarks/reports/46200730668-1.md) · [Report history](https://github.com/macel94/rillcache/tree/main/benchmarks/reports) · [Methodology](https://github.com/macel94/rillcache/blob/main/docs/benchmarks.md)

## AI review

Actual model(s): **gpt-6-luna**. Selection: automatic-fallback. Authentication: workflow-token.

AI interpretation, **not measurements or a performance gate**. Verify claims against the deterministic tables below.

> Bottom line: In this validated native cohort (180 records), Rillcache leads the measured SET
> workloads on throughput and whole-batch p99, with lower sampled RSS. This is evidence for these
> workloads—not a general Redis/Valkey victory or a comparison across different runs.
> 
> Equal-one-logical-CPU results: With pipeline 1, SET reached 64,654 commands/s versus Redis’s 60,017
> (+7.7%); whole-batch p99 was 149.7 µs versus 179.7 µs. With pipeline 16, throughput was 770,018
> versus 610,779 (+26.1%), and batch p99 was 197.7 versus 312.3 µs. These are batch percentiles, not
> per-request latency; they should not be divided by pipeline size. The separate inherited-affinity
> profiles also show higher Rillcache SET throughput and lower batch p99, but are not equal-one-CPU
> budgets.
> 
> Resources and scheduling: CPU was near 100% of one logical CPU in these SET profiles; reported CPU
> cost was lower for Rillcache (pipeline 16: 1.29 vs Redis 1.64 µs/command). System CPU share varied.
> Sampled RSS was about 6.4 MiB for Rillcache versus 8.7–8.8 MiB for Redis; these are approximate
> endpoints, not workload peaks. Idle CPU reads of zero are tick-quantized. Native thread endpoints
> were unchanged, and switch counts were small, but counters cover matched thread lifetimes—not
> guaranteed process totals—and do not establish causes.
> 
> The separate fixed-worker measurements deserve caution: four workers delivered only about 37.7k SET
> commands/s versus 688k with one worker, with batch p99 5.9 ms versus 912 µs. This is not a
> native-competitor or equal-per-core comparison; CPU and RSS were not collected.
> 
> Uncertainty and next investigations: Results are three-run medians on a shared VM, with different
> feature sets and limited workloads; CPU windows do not exactly match request timers, and batch p99
> does not describe individual request tails. First, investigate the fixed-worker multi-lane SET/GET
> throughput collapse and tail increase, measuring CPU and scheduling alongside it. Second, repeat
> native tests across client counts, pipeline depths, and key/value sizes with per-request latency
> histograms to test whether the observed throughput and batch-tail pattern holds. NX-existing rejects
> writes; XX-existing admits overwrites.

## Measurements

**Data quality: complete.** 180/180 records validated across 4/4 complete profiles.


Hardware: AMD EPYC 7763 64-Core Processor. Rust 1.100.0 (0ef1bc386 2026-11-09).

References: Redis 8.10.2 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64 build=55bf5be0c606ed5d; Valkey 9.1.2 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64 build=219dc2188ddd71c3.

### SET at a glance

Median commands/s and median of the three runs' **whole-batch p99** values (µs). Positive rate delta means Rillcache is faster in this workload only.

| Profile | Rillcache cmd/s | Redis | Valkey | Rillcache vs Redis | Rillcache p99 µs | Redis p99 | Valkey p99 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| pipeline-1 | 66544 | 60296 | 59383 | +10.4% | 146.6 | 179.4 | 181.8 |
| pipeline-16 | 792967 | 614272 | 540345 | +29.1% | 192.1 | 308.7 | 357.4 |
| single-core-pipeline-1 | 64654 | 60017 | 58405 | +7.7% | 149.7 | 179.7 | 183.8 |
| single-core-pipeline-16 | 770018 | 610779 | 539290 | +26.1% | 197.7 | 312.3 | 357.9 |

CPU is relative to **one logical CPU**, so parallel servers can exceed 100%. Do not blend default-threading and single-core results or different pipelines. Shared VMs and unequal feature sets do not establish a general performance win or a cross-run regression.

<details>
<summary>pipeline-1: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 100000; clients: 8; pipeline: 1; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: inherited; client CPUs: inherited.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 70898 | 70600–71557 | 137.5 | 100.2 | 14.00 | 94.3 | 6.39 | 0.000020 | 0.000120 | unchanged |
| ping | redis | 63162 | 62953–64105 | 166.0 | 100.0 | 15.80 | 89.2 | 8.84 | 0.000070 | 0.000050 | unchanged |
| ping | valkey | 61530 | 61265–62200 | 172.7 | 100.1 | 16.30 | 85.9 | 8.33 | 0.000070 | 0.000070 | unchanged |
| set | rillcache | 66544 | 66458–67020 | 146.6 | 99.8 | 15.00 | 89.3 | 6.39 | 0.000030 | 0.000100 | unchanged |
| set | redis | 60296 | 60104–60318 | 179.4 | 99.7 | 16.60 | 81.3 | 8.85 | 0.000070 | 0.000060 | unchanged |
| set | valkey | 59383 | 58907–59472 | 181.8 | 99.7 | 16.90 | 85.2 | 8.34 | 0.000080 | 0.000060 | unchanged |
| get | rillcache | 68493 | 67974–68624 | 142.3 | 100.0 | 14.60 | 91.8 | 6.39 | 0.000020 | 0.000090 | unchanged |
| get | redis | 61555 | 61368–61679 | 173.4 | 100.5 | 16.30 | 85.9 | 8.87 | 0.000310 | 0.000070 | unchanged |
| get | valkey | 60167 | 60039–60973 | 178.5 | 100.0 | 16.60 | 83.9 | 8.34 | 0.000050 | 0.000070 | unchanged |
| set-nx-existing | rillcache | 67037 | 66121–67525 | 145.7 | 99.9 | 14.80 | 90.5 | 6.39 | 0.000020 | 0.000070 | unchanged |
| set-nx-existing | redis | 60919 | 60873–61851 | 176.3 | 99.8 | 16.40 | 85.4 | 8.87 | 0.000170 | 0.000050 | unchanged |
| set-nx-existing | valkey | 60464 | 59642–60634 | 178.2 | 99.6 | 16.50 | 83.5 | 8.34 | 0.000070 | 0.000080 | unchanged |
| set-xx-existing | rillcache | 65472 | 65405–66448 | 148.4 | 100.1 | 15.30 | 90.2 | 6.39 | 0.000010 | 0.000080 | unchanged |
| set-xx-existing | redis | 59959 | 59166–60775 | 180.5 | 100.1 | 16.70 | 81.2 | 8.87 | 0.000200 | 0.000060 | unchanged |
| set-xx-existing | valkey | 59119 | 58747–59251 | 184.1 | 99.9 | 16.90 | 85.8 | 8.34 | 0.000080 | 0.000430 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.02 | 5.02 | 99.0 | unchanged |
| redis | 1.001 | 0.000 | 8.64 | 8.64 | 9.0 | unchanged |
| valkey | 1.001 | 0.000 | 8.18 | 8.18 | 10.0 | unchanged |

</details>

<details>
<summary>pipeline-16: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 1000000; clients: 8; pipeline: 16; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: inherited; client CPUs: inherited.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 1044324 | 1044001–1055306 | 149.7 | 100.2 | 0.96 | 86.3 | 6.53 | 0.000001 | 0.000002 | unchanged |
| ping | redis | 830994 | 825483–832826 | 216.0 | 99.7 | 1.20 | 74.2 | 8.79 | 0.000012 | 0.000003 | unchanged |
| ping | valkey | 763982 | 763536–774446 | 239.3 | 99.9 | 1.30 | 63.4 | 8.35 | 0.000010 | 0.000005 | unchanged |
| set | rillcache | 792967 | 773537–808272 | 192.1 | 99.9 | 1.26 | 63.5 | 6.53 | 0.000001 | 0.000007 | unchanged |
| set | redis | 614272 | 613115–619693 | 308.7 | 100.1 | 1.62 | 61.7 | 8.79 | 0.000016 | 0.000019 | unchanged |
| set | valkey | 540345 | 540268–546104 | 357.4 | 99.9 | 1.85 | 45.4 | 8.34 | 0.000003 | 0.000005 | unchanged |
| get | rillcache | 909653 | 891532–920606 | 169.0 | 100.7 | 1.11 | 71.3 | 6.53 | 0.000001 | 0.000002 | unchanged |
| get | redis | 688948 | 688144–692903 | 270.6 | 99.7 | 1.44 | 63.9 | 8.79 | 0.000008 | 0.000004 | unchanged |
| get | valkey | 622945 | 622582–628379 | 304.5 | 99.6 | 1.60 | 61.9 | 8.35 | 0.000003 | 0.000006 | unchanged |
| set-nx-existing | rillcache | 870002 | 862940–884957 | 175.7 | 100.0 | 1.15 | 67.8 | 6.53 | 0.000001 | 0.000003 | unchanged |
| set-nx-existing | redis | 641486 | 641070–649965 | 293.7 | 100.1 | 1.56 | 49.7 | 8.79 | 0.000013 | 0.000004 | unchanged |
| set-nx-existing | valkey | 604373 | 603564–608832 | 315.7 | 100.3 | 1.65 | 57.0 | 8.35 | 0.000004 | 0.000019 | unchanged |
| set-xx-existing | rillcache | 776273 | 766353–780451 | 197.0 | 99.9 | 1.28 | 60.9 | 6.53 | 0.000002 | 0.000005 | unchanged |
| set-xx-existing | redis | 595625 | 594555–600478 | 320.2 | 100.0 | 1.68 | 56.5 | 8.79 | 0.000006 | 0.000004 | unchanged |
| set-xx-existing | valkey | 527446 | 526293–529742 | 368.4 | 99.7 | 1.89 | 55.6 | 8.35 | 0.000007 | 0.000006 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.05 | 5.05 | 99.0 | unchanged |
| redis | 1.001 | 0.000 | 8.56 | 8.56 | 10.0 | unchanged |
| valkey | 1.001 | 0.000 | 8.16 | 8.16 | 9.0 | unchanged |

</details>

<details>
<summary>single-core-pipeline-1: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 100000; clients: 8; pipeline: 1; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: 0; client CPUs: 1,2,3.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 69727 | 68533–69940 | 139.8 | 99.4 | 14.40 | 95.1 | 6.46 | 0.000010 | 0.000050 | unchanged |
| ping | redis | 62480 | 62463–62559 | 168.6 | 99.9 | 16.00 | 89.9 | 8.71 | 0.000120 | 0.000050 | unchanged |
| ping | valkey | 61387 | 61166–61501 | 171.8 | 100.0 | 16.30 | 87.1 | 8.30 | 0.000350 | 0.000070 | unchanged |
| set | rillcache | 64654 | 63352–66480 | 149.7 | 100.1 | 15.50 | 89.7 | 6.46 | 0.000010 | 0.000060 | unchanged |
| set | redis | 60017 | 59942–60058 | 179.7 | 99.5 | 16.60 | 80.8 | 8.72 | 0.000030 | 0.000040 | unchanged |
| set | valkey | 58405 | 58237–58517 | 183.8 | 99.8 | 17.10 | 84.7 | 8.31 | 0.000100 | 0.000040 | unchanged |
| get | rillcache | 66808 | 66116–67221 | 146.0 | 99.5 | 14.80 | 92.6 | 6.46 | 0.000010 | 0.000050 | unchanged |
| get | redis | 61201 | 61101–61539 | 174.1 | 99.7 | 16.30 | 87.1 | 8.72 | 0.000100 | 0.000030 | unchanged |
| get | valkey | 59833 | 59679–59949 | 178.4 | 100.1 | 16.70 | 85.0 | 8.32 | 0.000200 | 0.000050 | unchanged |
| set-nx-existing | rillcache | 66901 | 66829–67108 | 146.3 | 99.6 | 14.90 | 90.6 | 6.46 | 0.000020 | 0.000070 | unchanged |
| set-nx-existing | redis | 60395 | 60353–60431 | 177.5 | 99.7 | 16.50 | 83.6 | 8.72 | 0.000310 | 0.000060 | unchanged |
| set-nx-existing | valkey | 59620 | 59452–59678 | 179.1 | 99.5 | 16.70 | 82.7 | 8.32 | 0.000080 | 0.000050 | unchanged |
| set-xx-existing | rillcache | 64622 | 64188–65208 | 150.4 | 99.8 | 15.50 | 89.0 | 6.46 | 0.000010 | 0.000070 | unchanged |
| set-xx-existing | redis | 59717 | 59517–59787 | 181.0 | 99.7 | 16.70 | 82.6 | 8.72 | 0.000080 | 0.000060 | unchanged |
| set-xx-existing | valkey | 58194 | 58062–58244 | 184.6 | 99.6 | 17.10 | 83.6 | 8.32 | 0.000100 | 0.000060 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 5.03 | 5.03 | 99.0 | unchanged |
| redis | 1.001 | 0.000 | 8.53 | 8.53 | 9.0 | unchanged |
| valkey | 1.001 | 0.000 | 8.15 | 8.15 | 9.0 | unchanged |

</details>

<details>
<summary>single-core-pipeline-16: all five workloads, CPU, memory and scheduling</summary>

Requests/workload/run: 1000000; clients: 8; pipeline: 16; cyclic keys: 1024; value bytes: 64; warmup/client: 1000; repetitions: 3. Server CPUs: 0; client CPUs: 1,2,3.

| Workload | Server | Median cmd/s | Min–max cmd/s | Batch p99 µs | CPU % | CPU µs/cmd | System % of CPU | RSS MiB | Voluntary switches/cmd | Involuntary/cmd | Thread endpoints |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | rillcache | 1036642 | 1030475–1058550 | 149.8 | 99.5 | 0.96 | 84.4 | 6.36 | 0.000001 | 0.000001 | unchanged |
| ping | redis | 816824 | 813558–819683 | 220.1 | 99.6 | 1.22 | 72.1 | 8.76 | 0.000013 | 0.000004 | unchanged |
| ping | valkey | 758659 | 758643–759301 | 242.0 | 100.1 | 1.32 | 58.3 | 8.31 | 0.000008 | 0.000004 | unchanged |
| set | rillcache | 770018 | 755594–783695 | 197.7 | 99.7 | 1.29 | 62.9 | 6.36 | 0.000001 | 0.000006 | unchanged |
| set | redis | 610779 | 609835–612422 | 312.3 | 100.0 | 1.64 | 60.4 | 8.76 | 0.000005 | 0.000003 | unchanged |
| set | valkey | 539290 | 539071–539611 | 357.9 | 99.8 | 1.85 | 47.0 | 8.30 | 0.000004 | 0.000005 | unchanged |
| get | rillcache | 896911 | 875705–900412 | 172.3 | 99.9 | 1.11 | 71.3 | 6.36 | 0.000001 | 0.000003 | unchanged |
| get | redis | 683118 | 682596–683873 | 273.5 | 99.7 | 1.46 | 61.0 | 8.77 | 0.000003 | 0.000004 | unchanged |
| get | valkey | 620369 | 620020–620619 | 305.8 | 99.9 | 1.61 | 60.9 | 8.30 | 0.000010 | 0.000004 | unchanged |
| set-nx-existing | rillcache | 870157 | 863037–875908 | 178.6 | 100.1 | 1.15 | 66.1 | 6.36 | 0.000001 | 0.000003 | unchanged |
| set-nx-existing | redis | 639176 | 637086–639465 | 295.3 | 100.4 | 1.57 | 66.5 | 8.76 | 0.000011 | 0.000004 | unchanged |
| set-nx-existing | valkey | 602042 | 601353–603086 | 315.7 | 99.5 | 1.65 | 58.1 | 8.31 | 0.000004 | 0.000005 | unchanged |
| set-xx-existing | rillcache | 766133 | 757784–767062 | 197.9 | 100.3 | 1.31 | 61.8 | 6.36 | 0.000002 | 0.000004 | unchanged |
| set-xx-existing | redis | 590953 | 586348–591706 | 322.9 | 100.0 | 1.70 | 55.9 | 8.77 | 0.000011 | 0.000004 | unchanged |
| set-xx-existing | valkey | 524675 | 520047–526015 | 368.6 | 100.2 | 1.91 | 56.5 | 8.31 | 0.000003 | 0.000004 | unchanged |

| Idle server | Observation s | CPU % | RSS MiB | Lifetime peak MiB | Voluntary switches/s | Thread endpoints |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| rillcache | 1.000 | 0.000 | 4.95 | 4.95 | 99.0 | unchanged |
| redis | 1.000 | 0.000 | 8.54 | 8.54 | 10.0 | unchanged |
| valkey | 1.001 | 0.000 | 8.14 | 8.14 | 10.0 | unchanged |

</details>

### Fixed-worker mode measurements

30/30 separate embedded records validated. 8 clients; 10000 commands/workload/run; pipeline 16; three repetitions. These share the client/server host and inherited CPU affinity; they are **not native competitor comparisons or equal-per-core scaling evidence**. No process CPU/RSS accounting was collected for this group. Fixed lanes have a 1 ms idle polling wait. They actively poll for at most 50 µs after progress before returning to idle parking; this trades active CPU work for fewer premature sleeps, not epoll readiness or free CPU. Multiple lanes also request a cooperative yield after 100 µs of continuous active passes when more than one client is admitted. Progress does not rearm that separate budget; single lanes/lone clients do not periodically yield. This is checked between bounded passes, not a hard deadline or an OS fairness guarantee. The v2 interval restarts after a yield/park returns, excluding that explicit wait; involuntary descheduling can still consume wall time.

| Workload | 1 worker median cmd/s | 1 worker min–max | 4 workers median cmd/s | 4 workers min–max | 1 worker batch p99 µs | 4 workers batch p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| ping | 956588 | 954655–957475 | 1445788 | 1444247–1621572 | 908.5 | 1050.4 |
| set | 688390 | 682693–741274 | 37738 | 37509–38032 | 911.5 | 5918.7 |
| get | 849994 | 778716–871562 | 37782 | 37276–37794 | 926.0 | 6361.7 |
| set-nx-existing | 799620 | 763102–822120 | 37950 | 36320–38274 | 934.4 | 6753.1 |
| set-xx-existing | 716005 | 684456–750974 | 37571 | 37143–37682 | 923.1 | 6371.8 |

### Interpretation limits

- Batch p99 is **not per-request p99**; never divide it by the pipeline length. Percentiles are not pooled across runs.
- CPU counters are tick-quantized; zero observed idle ticks do not prove zero CPU cost. CPU observation windows bracket, but are not identical to, request timers.
- RSS is an approximate endpoint sample, not allocator accounting or a workload peak; VmHWM includes startup, warmup and previous workloads.
- Context switches cover matched thread lifetimes only. Even unchanged endpoints cannot exclude threads born and destroyed between snapshots. PARTIAL coverage is not a process total.
- NX-existing measures rejected writes; XX-existing measures admitted overwrites. This is a small Redis-compatible subset, not equivalent functionality.
