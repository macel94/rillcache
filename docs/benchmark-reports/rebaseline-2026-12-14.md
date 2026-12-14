# Reference pin re-baseline gate report — 2026-12-14 (PR #980, issue #963)

This report records the protected PR gate runs on the pin-bump candidate and the
candidate's new-pin local validation. The protected harness deliberately builds
its comparison binaries from the **base branch's** pins, so the required PR
gates on this pin-bump head measured the previous base pins (Valkey 9.1.2 and
Dragonfly 2.0.2). The bumped pins (Redis 8.12.2, Valkey 9.2.2, Dragonfly 2.2.0)
become the base pins for subsequent PR gates once this change merges. No
historical report is rewritten.

## Identity and scope

| Field | Value |
| --- | --- |
| PR / issue | #980 / #963 |
| Measured candidate head | `3d4114205091a8b4945d48e1c8ff79a8d591f487` (candidate source `cce154014ba7432acb5f09baa7e12afc8c0c6625`) |
| Base source at measurement | `65b084117b9402f9d51e42d77bd482e098685be2` |
| Candidate binary SHA-256 | `3cb22963e761401f9456597e34fdbb5767562ea7c969dd8f2994a14ff53ee18e` |
| New pins in candidate | Redis `8.12.2`, Valkey `9.2.2`, Dragonfly `2.2.0` (archives verified in `benchmarks/targets.mk` / `ci/upstream/pins.json` / `ci/daily-pins.json`) |
| Protected gate Valkey measured | `Valkey server v=9.1.2` (`build=fffdb3ac4c6658e1`), binary SHA-256 `dc400dd7…a5de` |
| Protected gate Dragonfly measured | advisory `2.0.2` (base pin), binary SHA-256 `2cf7bea7…e116` |
| Standard gate workflow run | `49407123015` — `Valkey performance gate` (20/20 pass) |
| Four-CPU gate workflow run | `49407122849` — `Valkey 4-CPU performance gate` / Dragonfly advisory (10/10 Valkey pass; Dragonfly 9/10 advisory) |
| Host scope | GitHub-hosted `ubuntu-24.04`; standard gate records allowed CPUs `[0,1,2,3]`, inherited and equal-one-CPU profiles, 120 records; four-CPU gate uses four logical server CPUs per row |
| Artifacts | compact manifests/results and the standard summary are committed beside this file; full per-run artifacts remain in the GitHub Actions artifacts for the run IDs above |

## Required standard Valkey gate (20/20)

Raw summary: [`valkey20-summary.md`](rebaseline-2026-12-14/valkey20-summary.md); manifest: [`valkey20-manifest.json`](rebaseline-2026-12-14/valkey20-manifest.json).

# PR Valkey performance gate

**PASS: 20/20 conditions strictly faster than Valkey.**

Gate: Rillcache median throughput must strictly exceed Valkey in EVERY condition; ties fail. No aggregate score or docs-only exemption. Three alternating native repetitions, default server modes, eight clients, 1024 cyclic keys, 64-byte values, 1000 warmups/client; 100k requests at pipeline 1 and 1m at pipeline 16. The frozen Rust client validates every reply.

p99 is whole-pipeline-batch completion, not per-request p99. CPU windows bracket request timers; tick quantization and matched-thread coverage remain in raw evidence. Inherited Rillcache can use multiple CPUs; equal-one-CPU servers use separate client CPUs. Shared-runner noise can block a PR; this is a scoped merge policy, not statistical certainty or a universal Valkey/production claim.

| Budget | Pipeline | Workload | Rillcache cmd/s [min–max] | Valkey cmd/s [min–max] | Rate lead | Batch p99 µs R/V | CPU µs/cmd R/V | Gate |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | --- |
| inherited | 1 | ping | 70254 [69795–70761] | 62079 [61907–62136] | +13.2% | 138.8/171.8 | 14.30/16.10 | PASS |
| inherited | 1 | set | 66318 [64988–66704] | 59422 [59146–59663] | +11.6% | 148.8/181.8 | 15.10/16.70 | PASS |
| inherited | 1 | get | 67839 [66959–68339] | 60686 [60540–60817] | +11.8% | 146.1/177.5 | 14.80/16.50 | PASS |
| inherited | 1 | set-nx-existing | 67873 [67433–68024] | 60374 [60373–60567] | +12.4% | 144.9/179.5 | 14.70/16.50 | PASS |
| inherited | 1 | set-xx-existing | 65638 [64673–66648] | 59376 [59270–59483] | +10.5% | 151.1/182.8 | 15.30/16.80 | PASS |
| inherited | 16 | ping | 1035192 [1033430–1046349] | 763604 [762166–765013] | +35.6% | 150.9/240.4 | 0.97/1.31 | PASS |
| inherited | 16 | set | 765151 [756791–773922] | 553001 [552627–559876] | +38.4% | 199.8/347.9 | 1.30/1.81 | PASS |
| inherited | 16 | get | 883389 [872305–897339] | 632388 [630388–633314] | +39.7% | 176.2/296.6 | 1.13/1.58 | PASS |
| inherited | 16 | set-nx-existing | 856486 [854164–857267] | 611025 [608160–616312] | +40.2% | 181.2/311.4 | 1.17/1.62 | PASS |
| inherited | 16 | set-xx-existing | 757910 [755853–775201] | 539733 [539639–542041] | +40.4% | 200.2/356.0 | 1.32/1.85 | PASS |
| one-cpu | 1 | ping | 69903 [69604–70677] | 62120 [62032–62164] | +12.5% | 140.7/171.4 | 14.30/16.10 | PASS |
| one-cpu | 1 | set | 65513 [65192–66243] | 59414 [59316–59440] | +10.3% | 150.6/181.7 | 15.30/16.80 | PASS |
| one-cpu | 1 | get | 66362 [65796–67304] | 60410 [60042–60578] | +9.9% | 159.2/178.1 | 15.10/16.60 | PASS |
| one-cpu | 1 | set-nx-existing | 66369 [63723–66697] | 60237 [60228–60355] | +10.2% | 149.8/178.4 | 15.10/16.60 | PASS |
| one-cpu | 1 | set-xx-existing | 66268 [66258–66454] | 59194 [59021–59248] | +11.9% | 149.6/182.6 | 15.10/16.80 | PASS |
| one-cpu | 16 | ping | 1041616 [1027669–1041907] | 769674 [767213–770722] | +35.3% | 151.6/239.2 | 0.96/1.30 | PASS |
| one-cpu | 16 | set | 760098 [755216–781641] | 557645 [548227–558816] | +36.3% | 198.9/345.3 | 1.31/1.80 | PASS |
| one-cpu | 16 | get | 882224 [866010–884571] | 630398 [629997–633246] | +39.9% | 175.9/298.7 | 1.14/1.59 | PASS |
| one-cpu | 16 | set-nx-existing | 857427 [837375–864890] | 612362 [606592–613327] | +40.0% | 182.9/310.3 | 1.17/1.63 | PASS |
| one-cpu | 16 | set-xx-existing | 757300 [753248–765395] | 543544 [539018–545925] | +39.3% | 200.4/354.3 | 1.32/1.84 | PASS |

## Required four-CPU Valkey gate (10/10) and advisory Dragonfly (9/10)

Raw Valkey results: [`multicpu-valkey-results.json`](rebaseline-2026-12-14/multicpu-valkey-results.json); Dragonfly results: [`multicpu-dragonfly-results.json`](rebaseline-2026-12-14/multicpu-dragonfly-results.json); identity: [`identity.json`](rebaseline-2026-12-14/identity.json).

### Valkey 9.1.2 (base-protected gate reference; required)

| Workload | P | Rillcache median [min–max] req/s | Valkey median [min–max] req/s | p99 ms R/V | Gate |
| --- | ---: | ---: | ---: | ---: | --- |
| ping | 1 | 251220.00 [248626.59–253452.80] | 218553.09 [215475.91–219107.20] | 0.087/0.055 | PASS |
| ping | 16 | 2954156.75 [2934683.25–3011350.50] | 1862998.38 [1852236.75–1880899.25] | 0.175/0.095 | PASS |
| set | 1 | 153598.00 [149369.20–160892.09] | 129928.80 [123379.00–136580.59] | 0.143/0.095 | PASS |
| set | 16 | 1670264.00 [1644635.25–1756430.38] | 1035619.19 [1025276.81–1077665.62] | 0.103/0.167 | PASS |
| get | 1 | 113499.90 [109716.00–117178.00] | 112749.20 [101812.80–113569.10] | 0.111/0.127 | INCONCLUSIVE |
| get | 16 | 1376590.38 [1336753.62–1408606.38] | 733521.62 [671331.19–764868.81] | 0.231/0.263 | PASS |
| set-nx-existing | 1 | 240199.91 [238702.59–241906.00] | 199057.00 [197516.41–201461.59] | 0.095/0.063 | PASS |
| set-nx-existing | 16 | 2213816.00 [2210224.00–2267416.00] | 1283844.75 [1281070.38–1299480.00] | 0.079/0.119 | PASS |
| set-xx-existing | 1 | 142784.80 [130406.80–148781.80] | 115500.40 [114903.20–125929.60] | 0.167/0.111 | PASS |
| set-xx-existing | 16 | 1550233.62 [1525820.75–1595772.75] | 944459.19 [890745.62–966294.38] | 0.119/0.191 | PASS |

The `get`/P1 row is marked INCONCLUSIVE by the gate's paired-interval rule
(4/5 wins, paired interval contains 1.0) and does not count as a loss; the
required whole-cohort median comparison is 10/10 PASS.

### Dragonfly 2.0.2 (base-protected advisory reference)

| Workload | P | Rillcache median [min–max] req/s | Dragonfly median [min–max] req/s | p99 ms R/D | Gate |
| --- | ---: | ---: | ---: | ---: | --- |
| ping | 1 | 235505.30 [234537.30–238308.00] | 303947.59 [258014.59–313043.81] | 0.103/0.039 | FAIL |
| ping | 16 | 2868017.50 [2817412.75–2938963.25] | 2184292.75 [2031604.75–2349448.00] | 0.239/0.079 | FAIL |
| set | 1 | 105642.90 [101679.10–106484.80] | 70557.10 [65139.40–70914.30] | 0.167/0.199 | FAIL |
| set | 16 | 1114540.75 [1091788.75–1122753.62] | 598012.81 [586630.38–628622.38] | 0.167/0.343 | FAIL |
| get | 1 | 235381.80 [233670.09–239058.00] | 169735.30 [157996.59–174948.30] | 0.087/0.103 | FAIL |
| get | 16 | 2315339.25 [2286974.50–2346460.75] | 1079777.62 [988651.19–1103664.00] | 0.087/0.183 | FAIL |
| set-nx-existing | 1 | 235235.80 [231588.91–237321.00] | 172159.59 [162465.41–173306.80] | 0.087/0.095 | FAIL |
| set-nx-existing | 16 | 2220859.25 [2184942.50–2238158.50] | 1061376.00 [1058104.00–1068342.38] | 0.079/0.183 | FAIL |
| set-xx-existing | 1 | 226319.00 [225397.91–227606.30] | 175551.41 [165031.80–178757.20] | 0.079/0.087 | FAIL |
| set-xx-existing | 16 | 1875833.62 [1854046.38–1901350.38] | 1012937.62 [947068.81–1021875.19] | 0.087/0.191 | FAIL |

The Dragonfly ping/P1 row is a visible loss; Dragonfly remains
advisory/non-gating under its BSL-1.1 benchmark-use notice.

## New-pin validation on this pin bump

- `make competitors` built and verified Redis `8.12.2` and Valkey `9.2.2` from
  the new SHA-256-pinned archives; `make command-matrix` and the regenerated
  upstream inventory (redis=468, valkey=425, union=500 names) pass.
- Local `scripts/upstream/profile_matrix.py` on the built new references:
  0 undeclared mismatches on Redis/Valkey, 105/105 non-divergent rows passed,
  28/28 client rows passed; four new Valkey 9.2.2 arity divergences are
  declared in `ci/upstream/profile-v1.json`.
- Local `scripts/upstream/compatibility.py` passes all six required Tcl rows on
  the new references with the reviewed symmetric named exclusions recorded in
  `ci/upstream/scope.json`; `replication_exclusion.py` passes with both new
  native replica builds.
- The protected performance workflows on the exact head above passed 20/20 and
  10/10 against the base-protected pins. A protected workflow cannot read the
  candidate branch's pin changes by design, so a new-pin 20/20/10/10 protected
  run requires a follow-up PR after this pin bump becomes `main`; no gate was
  weakened, no losing row hidden and no historical result reused.

## Limits

- Shared GitHub-hosted runners; absolute rates are not transferable and can
  block a PR through noise. Only the protected check verdicts decide merge.
- Standard gate inherited Rillcache may use multiple CPUs; equal-one-CPU rows
  isolate the reference comparison. Tail values are batch completion, not
  per-request p99.
- Dragonfly is advisory/non-gating and is not a production dependency.
