# Dedicated .NET TLS pilot matrix — issue #872

Generated from the retained matrix JSON by `scripts/pilot_matrix_report.py`;
the report contains every cohort median and run, not a selected sample.

## Identity and scope

| Field | Value |
| --- | --- |
| Reported source commit | `8b18f26a3e57472dfd55098b70a618af0deb0af7` (see [source record](https://github.com/macel94/rillcache/issues/872#issuecomment-7381038613)) |
| Candidate source worktree dirty | `not recorded` |
| Candidate binary SHA-256 | **Not recorded in the matrix JSON** |
| Dedicated host | Hetzner ccx33 (8 dedicated vCPU), `hel1` |
| Matrix JSON SHA-256 | `cec0c774232c31b0638199d25460009df873c9c987780d9fa3ea80dea1049951` |
| Managed / smoke | `true` / `false` |
| Client SDK | .NET 10.0.404 |
| Client assembly SHA-256 | `775d7c53ea92106589285fcb0ef7fcd2698e410bcd3023474d556471360ad989` |
| Client packages | StackExchange.Redis 3.4.35; Microsoft.Extensions.Caching.StackExchangeRedis 10.0.15 |
| Reference servers | Redis 8.10.2 and Valkey 9.1.2 (as recorded in the source issue update) |
| TLS certificate fingerprint | `7255ba1e3c515d78619fc8fed4fd991f141a0472131d8d87c81be01770423e0e` |
| Declared workload | 32 connections; 10,000 keys; 80/20 reads/writes; 300 s TTL; 1 KiB and 16 KiB values; P1/P16; 300 s warmup; 3 × 900 s |

The source SHA is recorded in the linked issue update, not embedded in the matrix JSON. The soak source (`97faf4c3c75bd8c7a63e732532f1cc5ea0046638`) and matrix source differ; their tree diff contains only diagnostic docs, scripts, tests and generated OpenWiki pages, with no Rust or Cargo build-input changes. Still, the matrix JSON does not record the launched server binary's SHA-256, so it cannot prove that the matrix binary equals the separately hashed soak binary. Preserve that missing artifact binding; do not infer an exact candidate pass from matching application source files alone.

## Cohort results

All 12 cohorts completed with three approximately 900-second runs, clean server exits,
zero warmup/client errors and a 100% hit rate. Values below are medians
across the three retained runs. This records measurements; it does not
declare a qualification pass.

| Value bytes | In flight | Server | Median ops/s | Median p99 µs | Run ops/s | Run p99 µs | RSS range bytes | Cgroup range bytes |
| ---: | ---: | --- | ---: | ---: | --- | --- | --- | --- |
| 1024 | 1 | rillcache | 22563 | 8192 | 22757 / 22563 / 22373 | 8192 / 8192 / 8192 | 40833024–41390080 | 123772928–127864832 |
| 1024 | 1 | redis | 56521 | 2048 | 56343 / 56906 / 56521 | 2048 / 2048 / 2048 | 32698368–32702464 | 85098496–86327296 |
| 1024 | 1 | valkey | 55816 | 2048 | 55846 / 55816 / 55084 | 2048 / 2048 / 2048 | 32489472–32493568 | 86859776–90877952 |
| 1024 | 16 | rillcache | 27204 | 131072 | 27204 / 27196 / 27336 | 131072 / 131072 / 131072 | 43909120–44347392 | 142073856–144908288 |
| 1024 | 16 | redis | 59753 | 16384 | 59023 / 60271 / 59753 | 16384 / 16384 / 16384 | 33697792–33804288 | 100270080–102731776 |
| 1024 | 16 | valkey | 56738 | 16384 | 57448 / 56169 / 56738 | 16384 / 16384 / 16384 | 33161216–33222656 | 106704896–109608960 |
| 16384 | 1 | rillcache | 19737 | 8192 | 19827 / 19737 / 19727 | 8192 / 8192 / 8192 | 199876608–200925184 | 291667968–296607744 |
| 16384 | 1 | redis | 29362 | 4096 | 29291 / 29415 / 29362 | 4096 / 4096 / 4096 | 228913152–228945920 | 290856960–293289984 |
| 16384 | 1 | valkey | 28159 | 4096 | 28165 / 28157 / 28159 | 4096 / 4096 / 4096 | 228134912–228241408 | 298975232–299724800 |
| 16384 | 16 | rillcache | 22296 | 65536 | 21749 / 22296 / 22455 | 65536 / 65536 / 65536 | 202952704–203902976 | 313118720–319954944 |
| 16384 | 16 | redis | 28521 | 32768 | 28521 / 28896 / 28465 | 32768 / 32768 / 32768 | 229990400–230187008 | 315375616–317534208 |
| 16384 | 16 | valkey | 28595 | 32768 | 27790 / 28595 / 28909 | 32768 / 32768 / 32768 | 229494784–229756928 | 317321216–320761856 |

## Acceptance interpretation

- This matrix tests 32 connections only; it does not assess whether the
  original 8-to-32 throughput cliff persists. At 32 connections, Rillcache's
  median throughput was below both TLS references in
  4/4 size/in-flight cohorts: 1024 bytes/P1, 1024 bytes/P16, 16384 bytes/P1, 16384 bytes/P16
- P16 median p99 by payload size: 1024 bytes: Rillcache 131.072 ms, Redis 16.384 ms, Valkey 16.384 ms; 16384 bytes: Rillcache 65.536 ms, Redis 32.768 ms, Valkey 32.768 ms.
- The separate 8/16/32 sweep reports p99 about 4× mixed-process plaintext.
  No tail-overhead threshold was agreed before those measurements.
- Therefore this is complete measurement evidence, **not an acceptance pass**.
  The pilot remains unqualified pending a candidate-bound matrix/soak
  identity, the tail-latency decision/remediation, and the remaining review,
  support, release-identity and go/no-go records.
