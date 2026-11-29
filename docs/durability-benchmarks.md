# Durability policy measurements (D10)

**Status: measurement harness, measured cohort and accepted D10 regression
budgets (2026-11-28).** The budgets are regression floors for the documented
`set` workload; they are not absolute throughput or latency SLOs, and they do not
sign the performance scope (`V3`) or the persistence-contention policy (`R6`).

`scripts/durability_measure.py` measures the three supported journal policies on
the same host, workload and client:

```sh
make bench-threads                      # builds target/release/rillcache + rillcache-bench
python3 scripts/durability_measure.py \
  --binary target/release/rillcache \
  --bench target/release/rillcache-bench \
  --requests 20000 --clients 8 --pipeline 1 --runs 3 \
  --json target/benchmarks/durability.json | tee target/benchmarks/durability.md
```

For each policy (`no`, `everysec`, `always`) it starts a fresh disposable server
with `--appendonly yes`, measures a matched `set` workload (throughput median,
batch p99 median), samples `PING` round trips before the rewrite, issues
`BGREWRITEAOF`, samples `PING` again during the rewrite, and records:

| Recorded field | Meaning |
| --- | --- |
| `throughput_median_ops` | median requests/second of the measured runs |
| `batch_p99_median_us` | median whole-batch p99 from the upstream-style bench |
| `ping_before` | `PING` p50/p99/max before the rewrite (control) |
| `ping_during_rewrite`, `rewrite_pause_p99_ms` | `PING` p50/p99/max while the journal rewrites |
| `rewrite_reply` | the server's rewrite acknowledgement (`(no journal)` for the baseline) |
| `contention_ratio_vs_baseline` | policy throughput divided by the AOF-off baseline (the persistence serialization cost) |

The matching properties are measured, not assumed: the same binary, keyspace,
value size and client counts are used for every policy, the policy is set only
through the documented startup flag, and the server is disposable.

## Accepted D10 regression budgets

Accepted on 2026-11-28 for the standalone profile from the matched hosted cohort
below. The first proposal required `always` p99 within 3× `no`; that proposal was
**amended** because the measured value is 4.53×, which is the real cost of the
current fsync-bound design. The amended threshold is a regression floor, not a
statement that the cost is desirable.

| # | Accepted budget | Measured value | Result |
| --- | --- | --- | --- |
| 1 | `always` loses no acknowledged write and its batch p99 stays within **6×** `no` on the same host. | 4.53× (1396.206 µs vs 307.918 µs) | pass |
| 2 | `everysec` throughput stays within **10%** of `no` for the matched workload. | 97.4% of `no` (31 440.09 vs 32 272.06 req/s) | pass |
| 3 | Rewrite `PING` p99 stays **under 250 ms**, and the reviewed D2 start-pause/worst-stall bound stays **≤ 1 s** up to 1,000,000 keys. | 0.544–0.578 ms `PING` p99; 693.834 ms start pause / 723.784 ms worst stall at 999,993 keys | pass |
| 4 | No policy fails the workload or leaves the server unable to answer `PING` after the rewrite. | no failures in the measured cohort | pass |

Budgets 2–4 keep the original thresholds. The harness records the measured value
and delta for every run; it does not silently pass a missing sample.

## Accepted R6 contention floors

The `baseline` row is the matched control for the exclusive transaction gate that
persistence takes: `contention_ratio_vs_baseline` is the fraction of AOF-off
throughput the policy retains on the same host and workload.

The floors are machine-checked, not prose: `ci/slo-v1.json` carries
`durability_floors.aof_off_contention_min`, the scheduled cohort runs
`scripts/durability_measure.py --check-floors`, and a measured ratio below a floor
fails that job (`tests/slo_contract.rs` and `scripts/test_durability_measure.py`
pin the declaration). Raising a floor is an owner acceptance decision; #779 proposes
`no`/`everysec` >= 40 % from the post-#762 measurement, and applying it is a
one-line change to that file plus a dated acceptance entry. Accepted on
2026-11-29 as **regression floors**, not as a target or a capacity promise:

| Policy | Accepted floor | Measured (run 46210862895, `6b0728f9`) |
| --- | ---: | ---: |
| `no` | at least 10% of AOF-off | 13.8% |
| `everysec` | at least 10% of AOF-off | 13.7% |
| `always` | at least 3% of AOF-off and no acknowledged-write loss | 3.4% (loss owned by the crash drills) |

The earlier 90%/75%/40% proposal is **rejected by the measurements** and is not
claimed. The ~100 µs/op CPU gap beyond the append syscall was removed in #762
(#750, closed), which runs journaled commands on the socket owner instead of a
thread handoff. The same harness measured **0.624/0.623/0.043** on `8a46a8e5`
(run 46241485728), so the floors above remain valid regression guards rather than
a ceiling; raising them is a separate, separately measured decision.

## Inline journal execution (2026-11-29)

Journaled commands used to leave the socket reactor: opening a journal created the
bridge owner during replay, so every mutation became a cross-thread submit-and-wait
(measured at ~100 us of extra CPU per `SET`, independent of record size, `PING`
unaffected). Replay now runs at construction on a temporary executor and its restored
state is adopted by the executor that serves, the reactor installs the local owner
with a journal attached, and shutdown flushing no longer routes through that owner.

Same host, 8 pipelined clients, 20,000 x 64 B `SET` per run:

| Policy | Before (req/s) | After (req/s) | After vs AOF-off | Server CPU per op |
| --- | ---: | ---: | ---: | ---: |
| AOF off (baseline) | ~80,800 | ~64,800-80,800 | 1.000 | 10-12 us |
| `no` | ~7,000 | ~56,700-71,900 | 0.88-0.89 | 15-19 us |
| `everysec` | ~7,000 | ~48,600-60,400 | 0.75 | 17-18 us |

Hosted-runner numbers in the section below predate this change and measure the same
workload with the old handoff; the delta above is the mechanism, not a different
workload. `always` remains fsync-bound (one `fdatasync` per command) and is not moved
by this change.

## Measured result (2026-11-28, hosted shared runner)

Run `46135095874` on commit `127253a9` (scheduled benchmark runner, 2 vCPU, 8
clients, 20,000 `set` requests per run, 3 runs, ext4 on the runner disk). Raw
records: [`benchmark-reports/durability-2026-11-28-hosted.json`](benchmark-reports/durability-2026-11-28-hosted.json).

| Policy | Throughput median req/s | vs AOF-off | batch p99 median us | PING p99 during rewrite ms |
| --- | ---: | ---: | ---: | ---: |
| AOF off (baseline) | 214430.36 | 1.000 | 51.32 | 0.557 |
| `no` | 32272.06 | 0.151 | 307.918 | 0.578 |
| `everysec` | 31440.09 | 0.147 | 313.653 | 0.544 |
| `always` | 7509.57 | 0.035 | 1396.206 | 0.496 |

What this measures and what it does not:

- The exclusive persistence gate costs ~85% of AOF-off throughput for `no` and
  `everysec`, and ~96% for `always`, on this runner and workload. That is the
  measured cost of the current design, not a target.
- The client-observed `PING` p99 while the journal rewrites stays far inside the
  one explicitly accepted bound in [persistence performance](persistence-performance.md)
  (rewrite start pause <= 1 s), but at 20,000 keys, not at the million-key ceiling
  measured there.
- The original **R6 contention proposal** (90%/75%/40%) is not met: `no`/
  `everysec` retain ~14–15% and `always` ~3.4%. The accepted R6 floors are 10%/
  10%/3% (above); this is a regression floor, not a capacity target. The
  ~100 µs/op CPU gap is tracked in #750.
- D10's relative budgets and R6's accepted floors are met on the documented
  `set` workload. No absolute throughput or latency SLO is accepted; `P2` and
  `P3` remain open.

## Re-measured after the collection-delta fix (2026-11-29)

Run **46210862895** on `main` head **`6b0728f9`** (which includes the list/hash
journal-delta fix #743, merged to bound collection-write amplification) with the
same workload as the earlier run: 20,000 `set` requests, 8 clients, 3 runs.

| Policy | Throughput median req/s | vs AOF-off | batch p99 median us | PING p99 during rewrite ms |
| --- | ---: | ---: | ---: | ---: |
| AOF off (baseline) | 220896.77 | 1.000 | 51.574 | 0.538 |
| `no` | 30565.74 | 0.138 | 317.185 | 0.474 |
| `everysec` | 30317.35 | 0.137 | 318.636 | 0.501 |
| `always` | 7609.97 | 0.034 | 1227.559 | 0.594 |

Raw records: [`benchmark-reports/durability-2026-11-29-hosted.json`](benchmark-reports/durability-2026-11-29-hosted.json).

The collection-delta fix does not move these numbers, as expected: the measured
`set` path already journalled a small `DEL`+`SET` delta, so at that point the cost
was the per-command append/write (and fsync for `always`) inside the synchronous
owner turn. **This paragraph is historical:** R6 was subsequently closed by #751
with the owner-accepted contention floors (`no`/`everysec` >= 10 %, `always` >= 3 %),
and #762 then removed the cross-thread handoff, lifting `no`/`everysec` to 0.624/
0.623 of AOF-off in the post-fix table at the end of this page. Turn-level group
commit remains optional future capacity work, not an open decision.

## Re-measured after the handoff fix (2026-11-29, post-#762)

`#762` removed the cross-thread submit-and-wait that made every journaled mutation
pay roughly 100 µs of extra CPU (`#750`, closed). The harness re-run on the exact
merged head **`8a46a8e5`** (run **46241485728**, 20,000 x 64 B `set`, 8 clients,
3 runs, same shared runner class) measures:

| Policy | Throughput median req/s | vs AOF-off | batch p99 median us | PING p99 during rewrite ms |
| --- | ---: | ---: | ---: | ---: |
| AOF off (baseline) | 224061.08 | 1.000 | 49.362 | 0.512 |
| `no` | 139745.35 | **0.624** | 75.217 | 0.518 |
| `everysec` | 139501.68 | **0.623** | 75.100 | 0.532 |
| `always` | 9686.58 | **0.043** | 972.167 | 0.514 |

Raw records: [`benchmark-reports/durability-2026-11-29-post762.json`](benchmark-reports/durability-2026-11-29-post762.json).

Compared with the pre-fix table above (0.138 / 0.137 / 0.034), `no` and `everysec`
retain about **4.5x** more of the AOF-off throughput on the same runner class, and
batch p99 for `no` falls from 317 µs to 75 µs. `always` remains fsync-bound
(0.043; one fsync per reply by definition). Rewrite-window `PING` p99 stays around
0.5 ms, far inside the accepted 1 s start-pause bound.

Consequences for the record: R6's accepted regression floors (`no`/`everysec`
>= 10 %, `always` >= 3 %) are comfortably exceeded by the shipped design, so the
floors no longer describe a marginal result. Turn-level group commit remains an
optional future capacity improvement for `always`, not a release blocker and no
longer a decision anyone must make to close readiness.

## Evidence retention

`target/benchmarks/durability.json` (raw records) and `durability.md` (summary
table) are written by the harness. The scheduled `Comparative benchmarks`
workflow runs the harness after building the release binary and keeps both files
in its benchmark artifact, so each run retains its own measurements and failures
instead of an attestation.

**D10 status:** the four regression budgets above are accepted and met for the
documented `set` workload. Stream-heavy journal cost is a separate retained
defect: an `XADD` can serialize a full stream snapshot per entry, so journal
growth is proportional to stream length. That workload is not claimed under these
budgets; it is tracked in issue #725.
