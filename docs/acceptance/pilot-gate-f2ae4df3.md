# Controlled-host pilot benchmark record

Generated from raw host evidence by `scripts/pilot_report.py`; every value
below is read from the evidence directory, never transcribed by hand.

## Candidate and host

| Field | Value |
| --- | --- |
| Checked out commit | `f2ae4df30b5f29be567eb1ecc9df8fd0ff6c0a33` |
| Host CPU | AMD EPYC-Milan Processor x 8 |
| Kernel | `Linux pilot-20261202T004442Z-be9f 6.8.0-151-generic #151-Ubuntu SMP PREEMPT_DYNAMIC Wed Nov 11 01:28:36 UTC 2026 x86_64 x86_64 x86_64 GNU/Linux` |
| Governor request | `Setting cpu: 0` |
| Started (UTC) | Wed Dec  2 12:45:20 AM UTC 2026 |
| Finished (UTC) | Wed Dec  2 12:53:55 AM UTC 2026 |
| Recipe exit | `exit_status=0` |
| Rented cost | EUR 0.10 (ccx33, 27 min) |

```text
a73231bea89bb83fbbefdd5784f676ba0725d7e3c1cdd05124d4157ec972f5cc  target/release/rillcache
e20beed3bfa88d6da8884686ba3618fc337ea0714eba85aa98efd36a4af1d0e4  target/release/rillcache-backup
32a7007ee7eb8bd22ec3907cf4b3a30ce5d2296f1e8d78a9adb7f51664da5da8  target/competitors/redis-8.10.2/src/redis-server
81559aadd3c7eeb09dbeff63ba8a51e6f4cf1499be8fc9df231636ad7532dbe9  target/competitors/valkey-9.1.2/src/valkey-server
```

## Protected-gate cohort on this host

`scripts/pr-performance-gate.py` produced **120 records** with outcome **PASS**, allowed CPUs `[0, 1, 2, 3, 4, 5, 6, 7]`, Valkey `Valkey server v=9.1.2 sha=00000000:0 malloc=jemalloc-5.3.0 bits=64 build=e38ab264155552e0`.

# PR Valkey performance gate

**PASS: 20/20 conditions strictly faster than Valkey.**

Gate: Rillcache median throughput must strictly exceed Valkey in EVERY condition; ties fail. No aggregate score or docs-only exemption. Three alternating native repetitions, default server modes, eight clients, 1024 cyclic keys, 64-byte values, 1000 warmups/client; 100k requests at pipeline 1 and 1m at pipeline 16. The frozen Rust client validates every reply.

p99 is whole-pipeline-batch completion, not per-request p99. CPU windows bracket request timers; tick quantization and matched-thread coverage remain in raw evidence. Inherited Rillcache can use multiple CPUs; equal-one-CPU servers use separate client CPUs. Shared-runner noise can block a PR; this is a scoped merge policy, not statistical certainty or a universal Valkey/production claim.

| Budget | Pipeline | Workload | Rillcache cmd/s [min–max] | Valkey cmd/s [min–max] | Rate lead | Batch p99 µs R/V | CPU µs/cmd R/V | Gate |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | --- |
| inherited | 1 | ping | 89557 [86968–98936] | 80278 [78773–86599] | +11.6% | 106.5/132.4 | 11.10/12.40 | PASS |
| inherited | 1 | set | 90049 [87476–92885] | 78022 [77803–84370] | +15.4% | 107.5/137.5 | 11.10/12.90 | PASS |
| inherited | 1 | get | 88582 [86944–92650] | 84707 [84545–85390] | +4.6% | 110.8/125.9 | 11.30/11.70 | PASS |
| inherited | 1 | set-nx-existing | 86592 [83888–88610] | 84153 [78222–84908] | +2.9% | 113.0/127.0 | 11.60/11.90 | PASS |
| inherited | 1 | set-xx-existing | 90170 [84927–96043] | 79024 [77714–83992] | +14.1% | 109.7/133.8 | 11.10/12.60 | PASS |
| inherited | 16 | ping | 1334498 [1297710–1337367] | 1057313 [1011798–1063142] | +26.2% | 118.8/167.6 | 0.75/0.94 | PASS |
| inherited | 16 | set | 1039330 [1012593–1046166] | 822109 [790810–833409] | +26.4% | 144.9/226.3 | 0.96/1.21 | PASS |
| inherited | 16 | get | 1152700 [1143156–1159193] | 878140 [857531–901034] | +31.3% | 129.7/206.9 | 0.86/1.14 | PASS |
| inherited | 16 | set-nx-existing | 1184273 [1147755–1188505] | 853941 [845879–857178] | +38.7% | 129.1/215.4 | 0.85/1.18 | PASS |
| inherited | 16 | set-xx-existing | 1075627 [1049417–1136869] | 764704 [754814–772105] | +40.7% | 141.3/242.8 | 0.93/1.31 | PASS |
| one-cpu | 1 | ping | 89787 [89029–90564] | 80205 [80011–81320] | +11.9% | 108.1/132.8 | 11.00/12.50 | PASS |
| one-cpu | 1 | set | 86237 [85467–87003] | 78256 [77463–79099] | +10.2% | 111.8/137.9 | 11.60/12.80 | PASS |
| one-cpu | 1 | get | 87640 [87341–90668] | 78991 [77810–79002] | +10.9% | 106.9/135.2 | 11.40/12.70 | PASS |
| one-cpu | 1 | set-nx-existing | 86553 [84960–87188] | 78698 [78466–79253] | +10.0% | 109.5/134.5 | 11.50/12.70 | PASS |
| one-cpu | 1 | set-xx-existing | 86415 [85521–87285] | 77841 [77818–77993] | +11.0% | 113.8/137.7 | 11.60/12.80 | PASS |
| one-cpu | 16 | ping | 1275191 [1271832–1295963] | 987137 [980744–1012955] | +29.2% | 118.4/181.6 | 0.79/1.01 | PASS |
| one-cpu | 16 | set | 1016769 [997031–1037577] | 780468 [773001–786724] | +30.3% | 145.0/237.0 | 0.98/1.28 | PASS |
| one-cpu | 16 | get | 1135807 [1120290–1146786] | 853704 [853431–864448] | +33.0% | 130.5/213.2 | 0.88/1.17 | PASS |
| one-cpu | 16 | set-nx-existing | 1116485 [1086632–1118061] | 820295 [814465–839529] | +36.1% | 134.7/225.2 | 0.89/1.22 | PASS |
| one-cpu | 16 | set-xx-existing | 1004868 [1002743–1026829] | 762597 [747962–765646] | +31.8% | 145.2/246.5 | 0.99/1.31 | PASS |

## .NET cache-adapter matrix

| Server | Value bytes | In flight | Run | ops/s | p50 µs | p95 µs | p99 µs | p999 µs | errors | hit rate |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| no matrix records | | | | | | | | | | |

Client parity (StackExchange.Redis + StackExchangeRedis cache adapter): not recorded.

## Limits

- One rented virtual machine with dedicated vCPUs, not bare metal: the governor
  request is recorded above, but physical topology and SMT siblings are the
  provider's choice, and `cpupower` may be unavailable in a guest.
- The benchmark client and the servers share this host, so absolute latency
  includes client/server CPU contention. All three servers are measured the
  same way, so the comparison is matched; the absolute numbers are not
  portable to another host.
- TLS is enabled and persistence disabled for the adapter matrix, matching the
  pilot profile; the reference servers are rebuilt from the repository's pinned
  archives with `BUILD_TLS=yes` because the default build has no TLS support.
- This is evidence for the declared profile, not a service-level objective and
  not a general Redis compatibility claim.
