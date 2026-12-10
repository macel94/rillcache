# Performance

Rillcache aims to make Redis-style cache workloads faster without changing how
applications use a cache. Every number below comes from a named workload and CPU
budget, with raw evidence linked. The latest verified evidence is from
**29 November–1 December 2026**, on `main` at `f69d992` (v1.0.0).

Different cohorts use different generators, runners and CPU budgets. Compare
rows within a table, not across tables, and do not read a later run as a causal
before/after experiment.

## At a glance

| Question | Latest verified answer |
| --- | --- |
| Protected four-CPU Valkey gate | **10/10 medians strictly faster**; 8 resolved wins, 2 pipeline-1 rows inconclusive but not failed. [Run](https://github.com/macel94/rillcache/actions/runs/46541036051) |
| Original 20-case Valkey gate | **20/20 strict median wins**; 120 validated records. [Run](https://github.com/macel94/rillcache/actions/runs/46541036168) |
| Diagnostic four-CPU Dragonfly comparison | **9/10 medians faster**; PING at pipeline 1 is a resolved loss (0.925x). [Run](https://github.com/macel94/rillcache/actions/runs/46541036051) |
| Latest generated Redis/Valkey comparison | **20/20 workload/profile medians faster**; 180/180 records validated. [Report](../benchmarks/reports/46268668311-1.md) |
| Protected 20-condition gate on a dedicated host | **20/20 strict wins**, 120 validated records, **+2.9% to +40.7%** per condition, on a rented `ccx33` (8 dedicated AMD EPYC-Milan vCPU) instead of a shared runner. [Record](acceptance/pilot-gate-f2ae4df3.md) |
| Latest advisory five-server daily run | Rillcache ahead of Redis, Valkey and Dragonfly in **all 10** conditions; ahead of Garnet in **8/10**. [Run](https://github.com/macel94/rillcache/actions/runs/46467805120) |

The gate, generated report and daily run are separate cohorts. The gate is a
merge policy; the daily run is an advisory five-server comparison. Neither is a
universal performance claim.

## Official four-CPU Valkey gate

This is the protected `Valkey 4-CPU performance gate` on PR
[#864](https://github.com/macel94/rillcache/pull/864), whose candidate
`9cffb3b` merged as `f69d992` (v1.0.0). Only documentation changed in that PR;
the runtime source is the current `main`.

Both servers receive **four logical CPUs**. The same unmodified, checksum-pinned
official `valkey-benchmark` drives both, with eight clients, two generator
threads, 1,024 random keys, 64-byte values, seed 42, 8,000 warmup commands,
ten-second measured samples and **five alternating repetitions**. Each workload
row is measured by its own partial job on a separately allocated four-CPU runner
of the same type, not on one shared host. That gives 100 fresh native server
samples. Generator CPUs are disjoint when available, otherwise they share the
four server CPUs. The generator is not the Rust benchmark client used by the
original 20-case gate.

`Rillcache / Valkey` is the median of the five per-run throughput ratios. The
bracketed interval is a deterministic paired-bootstrap 95% interval. A row is a
resolved win only when the whole-cohort median is higher **and** the interval is
entirely above 1.0. An interval containing 1.0 is inconclusive and is not failed.

| Workload | P | Rillcache req/s | Valkey req/s | Rillcache / Valkey | 95% CI | Batch p99 ms R / V | Outcome |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| ping | 1 | 143,534 | 142,213 | 1.009x | 0.975–1.015 | 0.079 / 0.087 | Inconclusive |
| ping | 16 | 1,996,403 | 1,319,899 | 1.518x | 1.487–1.537 | 0.087 / 0.143 | Pass |
| set | 1 | 187,516 | 144,519 | 1.291x | 1.251–1.299 | 0.151 / 0.095 | Pass |
| set | 16 | 1,629,107 | 892,531 | 1.819x | 1.714–1.881 | 0.135 / 0.191 | Pass |
| get | 1 | 110,384 | 102,964 | 1.045x | 0.992–1.076 | 0.119 / 0.151 | Inconclusive |
| get | 16 | 1,370,085 | 702,787 | 1.955x | 1.886–1.993 | 0.223 / 0.271 | Pass |
| set-nx-existing | 1 | 242,810 | 201,136 | 1.207x | 1.194–1.219 | 0.095 / 0.063 | Pass |
| set-nx-existing | 16 | 2,236,275 | 1,291,042 | 1.722x | 1.625–1.774 | 0.079 / 0.119 | Pass |
| set-xx-existing | 1 | 136,827 | 124,132 | 1.104x | 1.036–1.155 | 0.135 / 0.111 | Pass |
| set-xx-existing | 16 | 1,400,747 | 787,731 | 1.821x | 1.699–1.867 | 0.135 / 0.223 | Pass |

The cohort passes because every median is strictly higher. PING and GET at
pipeline 1 remain marked **inconclusive** rather than resolved wins. Batch p99 is
whole-pipeline-batch completion; it is not per-request latency and must not be
divided by the pipeline length.

The separate [original 20-case gate](https://github.com/macel94/rillcache/actions/runs/46541036168)
also passed: **20/20 conditions strictly faster, with 120 validated records**.
It uses the frozen Rust client, the same five workloads and pipelines, inherited
and equal-one-CPU server profiles, eight clients, 1,024 cyclic keys, 64-byte
values, 1,000 warmups per client and three alternating native repetitions. It
remains the original merge policy; the four-CPU gate is additional evidence.

Both gate jobs and the Dragonfly comparison used the same candidate binary,
SHA-256 `7d58070d7fb603502c0f55c79c5fc6faa2e7d298af949d7803e6f661413c91cd`.
Pinned references were Valkey 9.1.2 and Dragonfly 2.0.2.

## Diagnostic four-CPU Dragonfly comparison

The same gate run also measures Dragonfly 2.0.2 with the same official generator
and the same four-CPU, five-repetition method. Dragonfly is a **diagnostic**
target, not a required merge win: the ten Valkey medians decide the required
check, while every Dragonfly row and FAIL marker is retained.

| Workload | P | Rillcache req/s | Dragonfly req/s | Rillcache / Dragonfly | Batch p99 ms R / D | Outcome |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| ping | 1 | 252,861 | 273,267 | 0.925x | 0.087 / 0.047 | **Loss** |
| ping | 16 | 3,007,946 | 2,340,101 | 1.285x | 0.127 / 0.071 | Pass |
| set | 1 | 234,403 | 164,690 | 1.423x | 0.087 / 0.095 | Pass |
| set | 16 | 1,942,120 | 1,033,346 | 1.879x | 0.087 / 0.191 | Pass |
| get | 1 | 144,761 | 89,181 | 1.623x | 0.087 / 0.175 | Pass |
| get | 16 | 1,800,557 | 815,133 | 2.209x | 0.199 / 0.271 | Pass |
| set-nx-existing | 1 | 135,733 | 87,845 | 1.545x | 0.111 / 0.183 | Pass |
| set-nx-existing | 16 | 1,629,466 | 783,037 | 2.081x | 0.127 / 0.263 | Pass |
| set-xx-existing | 1 | 228,172 | 171,155 | 1.333x | 0.071 / 0.095 | Pass |
| set-xx-existing | 16 | 1,862,830 | 1,016,757 | 1.832x | 0.087 / 0.191 | Pass |

Dragonfly ratios are ratios of the reported medians; the Valkey table uses the
gate's paired per-run ratios. Dragonfly is an optional BSL-1.1 non-production
benchmark target, not an application dependency.

**The PING/pipeline-1 loss is real and remains visible.** The 2 November snapshot
previously on this page reported a small Dragonfly win there; that was a different
source and runner cohort and is not current evidence.

## Controlled-host pilot cohort

The protected gate was re-run on a single rented, dedicated-CPU host
(`ccx33` in Hetzner `hel1`, 8 dedicated AMD EPYC-Milan vCPU) so the merge-gate
result could be checked outside a shared runner: **20 of 20 conditions strictly
faster than Valkey**, from +2.9% (`inherited`, pipeline 1, `set-nx-existing`) to
+40.7% (`inherited`, pipeline 16, `set-xx-existing`), 120 validated records,
Valkey 9.1.2. The raw evidence, host identity, binary checksums and limits are in
[the record](acceptance/pilot-gate-f2ae4df3.md); it is generated from the
evidence by `scripts/pilot_report.py`.

The same host also exposed a **TLS-specific regression** that no shared-runner
cohort had shown: with the .NET cache adapter, the native TLS listener falls from
10,095 ops/s at 8 connections to 1,203 ops/s at 32 while the plaintext listener
stays flat at ~62k and Redis/Valkey over TLS stay at ~48-50k. That defect is
tracked in #897 and blocks the TLS-required pilot profile; the measurements are in
the [pilot qualification package](production-readiness/pilot-qualification.md).

## Latest generated Redis/Valkey comparison

The checked-in [report for run #37](../benchmarks/reports/46268668311-1.md) was
generated on 29 November 2026 from source `3c2a624`, with **180/180 records
validated** across four complete profiles. It uses the reply-validating Rust
client, not the official generator: three repetitions, 100,000 requests at
pipeline 1 and 1,000,000 at pipeline 16, eight clients, 1,024 cyclic keys,
64-byte values and 1,000 warmup commands per client.

The default-threading results:

| Workload | Rillcache P1 | vs Redis | vs Valkey | Rillcache P16 | vs Redis | vs Valkey |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| ping | 119,023 | 1.078x | 1.099x | 1,718,156 | 1.209x | 1.239x |
| set | 115,017 | 1.061x | 1.092x | 1,370,534 | 1.207x | 1.358x |
| get | 117,193 | 1.103x | 1.101x | 1,550,440 | 1.261x | 1.334x |
| set-nx-existing | 116,777 | 1.090x | 1.102x | 1,494,786 | 1.279x | 1.303x |
| set-xx-existing | 115,990 | 1.091x | 1.122x | 1,359,509 | 1.240x | 1.386x |

With the server limited to **one logical CPU**, the same ordering held in all ten
conditions. At pipeline 1 Rillcache led Redis by 1.064–1.079x and Valkey by
1.095–1.106x; at pipeline 16 it led Redis by 1.177–1.274x and Valkey by
1.212–1.364x. In the default-threading profiles, whole-batch p99 was 77–81 µs at
pipeline 1 and 85–108 µs at pipeline 16, versus Redis 91–98/122–171 µs and
Valkey 93–99/126–194 µs.

Resource observations from the same validated report: at pipeline 16 Rillcache
used 0.58–0.73 µs CPU per command, versus Redis 0.70–0.90 and Valkey 0.72–1.02.
Idle RSS was about 5.4 MiB, versus about 8.6 MiB for Redis and 8.1 MiB for
Valkey. These are endpoint samples and tick-quantized CPU counters, not allocator
accounting or workload peaks.

## Advisory five-server daily snapshot

The [30 November daily run](https://github.com/macel94/rillcache/actions/runs/46467805120)
completed with **250/250 validated samples**. It uses one fresh owned server at a
time, four logical server CPUs, the same official `valkey-benchmark`, five balanced
rotated repetitions and 250 ten-second measured samples. Redis, Valkey, Dragonfly
and Garnet are compared in the same cohort. This is advisory, not a merge gate.

`Rillcache / reference` is the ratio of median throughput in that run. Above
1.00x means Rillcache was faster in that condition. The two bold values are
losses to Garnet and remain visible.

| Workload | P | Rillcache req/s | vs Redis | vs Valkey | vs Dragonfly | vs Garnet |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| ping | 1 | 114,011 | 1.05x | 1.09x | 1.19x | 1.19x |
| ping | 16 | 1,593,405 | 1.57x | 1.84x | 1.44x | 1.20x |
| set | 1 | 111,352 | 1.16x | 1.17x | 1.79x | 1.25x |
| set | 16 | 1,098,691 | 1.86x | 2.09x | 2.06x | **0.96x** |
| get | 1 | 111,439 | 1.06x | 1.05x | 1.73x | 1.21x |
| get | 16 | 1,382,165 | 1.97x | 2.20x | 2.37x | 1.18x |
| set-nx-existing | 1 | 114,113 | 1.09x | 1.10x | 1.80x | 1.27x |
| set-nx-existing | 16 | 1,374,718 | 2.23x | 2.36x | 2.46x | 1.17x |
| set-xx-existing | 1 | 112,015 | 1.11x | 1.23x | 1.79x | 1.23x |
| set-xx-existing | 16 | 1,115,966 | 1.94x | 2.17x | 2.14x | **0.98x** |

The daily run did **not** establish a single reference leader across every row:
its advisory noise band is max(5%, twice either sample CV), not a significance
test. Approximate process RSS endpoints were 5.9–6.9 MiB for Rillcache,
6.6–7.1 MiB for Redis, 6.6–6.9 MiB for Valkey, 30–32 MiB for Dragonfly and
89–103 MiB for Garnet. These are not equal-RSS guarantees, and Garnet's pinned
private .NET runtime and explicitly sized log/page/index settings differ from a
Redis maxmemory configuration.

## What this does and does not prove

The scope is small-string RESP2 cache traffic at pipelines 1 and 16, with
persistence and TLS disabled. The results do **not** establish many-core scaling,
large-value or mixed-traffic performance, production tail-latency SLOs or full
Redis compatibility. They are native-process results, not container throughput.
Shared-runner variability and timer quantization remain visible limits.

Failed and unresolved evidence is retained:

- Dragonfly PING at pipeline 1 lost in the latest four-CPU comparison (0.925x).
- Two Valkey pipeline-1 rows are inconclusive by their paired intervals, despite
  higher medians.
- Garnet beat Rillcache for SET and SET-XX at pipeline 16 in the advisory daily run.
- The earlier [PR160 four-CPU run](https://github.com/macel94/rillcache/actions/runs/41405957883)
  won only 8/10 Valkey cases (losing PING/P1 and NX-existing/P1). It remains
  failed evidence, not a pass.
- Fixed-worker mode is not a native competitor comparison and is not a throughput
  win. This is an architecture boundary, not a lane-count tuning result: one
  worker installs the local data owner, while every >1-worker lane submits
  through the single-owner compatibility `Store` bridge. Two, four and eight
  lanes plateau together with roughly 210k–235k voluntary context switches per
  100k commands; the 1-worker column is not a scaling control. See the
  [fixed-worker compatibility bound](acceptance/fixed-worker-bound-2026-12-10.md).
  This embedded cohort is not equal-per-core scaling evidence.

Batch p99 at pipeline sizes above one is whole-batch completion, not per-command
latency. CPU counters are tick-quantized; zero observed idle ticks do not prove
zero CPU cost. RSS is an approximate endpoint, not allocator accounting or a
workload peak.

## Find results or measure your workload

- [Daily five-server comparison](daily-benchmarks.md): method, run commands and
  reference-ranking rules for Rillcache, Redis, Valkey, Dragonfly and Garnet.
- [Benchmark dashboard](../benchmarks/README.md): latest generated report and
  retained per-run history.
- [Methodology](benchmarks.md): parameters, validation, timing and native process
  ownership.
- [Runtime and hot paths](hot-paths.md): architecture, measured decisions and
  trade-offs.
- [Upstream evidence](upstream-ci.md): original-tool compatibility and performance
  execution.
- [Advisory comparisons](advisory-comparisons.md), [performance trends](performance-trends.md)
  and the [durability profile](persistence-performance.md): separate scopes that
  should not be blended with the gate.

From a checkout, optional native development comparisons are available with:

```sh
make bench
make bench-threads
make compare
make compare BENCH_ARGS='--requests 10000 --clients 4 --pipeline 1 --runs 3'
```

Competitor builds need the documented native C tools; they are not application
Rust dependencies. The reply-validating client writes throughput and batch-tail
data, seeds reads and conditional writes, and excludes setup/warmup. A contended
development run is not a protected-gate pass or a substitute for a matched study.
For instrumentation and controlled experiments, follow the
[Actions-only development workflow](development-cycle.md).

## Earlier investigations

These retain earlier transport versions, losses and resource trade-offs; they
are history, not interchangeable evidence for the current executable:

- [Profile-guided before/after study](../benchmarks/studies/d57cb2e/README.md).
- [Kernel-guided I/O scheduling](../benchmarks/studies/io-scheduling/README.md).
- [Single-CPU client handoffs](../benchmarks/studies/client-handoffs/README.md).
- [Architecture and rejected approaches](plans/performance-architecture.md).
- [Automated report generation and analysis](benchmark-reports.md).

Contributors must satisfy the unchanged [protected quality gates](pr-quality-gate.md):
the 20 original and 10 four-CPU Valkey comparisons, every required check, an
up-to-date source and actual review requirements. The Dragonfly comparison is
diagnostic and never substitutes for a required Valkey win. A historical snapshot,
fastest sample or averaged score never substitutes for fresh acceptance, and
failed evidence is retained.

[Documentation home](README.md) · [Get started](getting-started.md)
