# Fixed-worker compatibility boundary (2026-12-10)

Issue #947 investigation. This is an honest bound on the optional fixed-worker
mode, not a production throughput claim or a replacement for the default engine.

## Identity and method

| Field | Value |
| --- | --- |
| Source | `5d16c736` (`origin/main` after #951) |
| Server binary SHA-256 | `b96e2f27e2dc3c8fd365e0ed2a7567a84b1ada8c391672d833b807a7b3d75fbc` |
| Bench binary SHA-256 | `12adf2db774ee0fe73e7c1be3c57ff006b8bb5cfe34adafb91f89f5f89717713` |
| Host | `vmi3474918` (169.58.97.73), 6 logical CPUs, shared with other work |
| Workload | 100,000 SETs, 8 clients, pipeline 16, 1,024 keys, 64-byte values, 1,000 warm-up/client |
| Server placement | external native process, loopback, inherited affinity |
| Repetitions | Three external repetitions per worker count, server restarted for each; one representative 4-worker run for the per-thread table. The embedded 10k screen agrees on the direction and plateau. |

The external server was launched with `--threads N --appendonly no` and the
client used `--addr 127.0.0.1:PORT --server-pid PID --requests 100000 --clients 8
--pipeline 16 --workload set`. `/proc/<pid>/task/*/status` was sampled before and
after the run and divided by the 100,000 measured commands for per-lane wait
counters.

## Throughput and process cost

Medians of three external repetitions; ranges are in parentheses.

| Workers | SET ops/s | Batch p99 µs | Server CPU % | Voluntary switches | Involuntary switches |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 53,569 (37,759–91,142) | 24,604 (16,220–36,303) | 27.8 (21.1–45.5) | 1,003 (632–1,180) | 3,598 (3,519–3,726) |
| 2 | 14,024 (12,139–14,699) | 73,575 (58,767–109,133) | 52.0 (51.5–55.0) | 211,338 (209,681–212,490) | 49,432 (48,498–51,122) |
| 4 | 14,173 (13,985–16,927) | 101,821 (92,631–105,443) | 58.0 (56.3–64.8) | 221,124 (217,043–221,515) | 27,976 (22,360–33,556) |
| 8 | 12,250 (10,659–12,760) | 125,117 (109,548–130,301) | 61.7 (58.7–75.1) | 235,404 (232,440–236,457) | 20,366 (19,647–32,964) |

CPU is relative to one logical CPU and is quantized/tick-derived. The workers do
not scale: two, four and eight lanes all land near 12–14k SET/s while voluntary
context switches stay near 210–235k per 100k commands. The 1-worker row is not a
control for those rows. The shared host and client were also loaded, so the
1-worker absolute rate varies; the plateau and context-switch counts do not.

A representative 4-worker run also recorded user 2.82 s and system 22.24 s for
the server, versus user 0.26 s and system 1.03 s for one worker. System time
dominated the bridge cohort. The bench client process itself used 0.04 s user +
0.79 s system at one worker and 0.13 s + 1.50 s at four workers for the same
100k SETs, so the four-worker loss is server-side bridge serialization, not
client CPU.

## Per-lane evidence

Sampled thread counters for the same 100,000 SETs:

| Workers | Thread | User ticks | System ticks | Voluntary switches | Involuntary |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1 | `rillcache-io-0` | 26 | 99 | 712 | 740 |
| 1 | `rillcache` (main) | 1 | 30 | 1,202 | 22 |
| 4 | `rillcache-store` | 110 | 921 | 79,301 | 15,822 |
| 4 | `rillcache-io-0` | 41 | 313 | 39,545 | 3,479 |
| 4 | `rillcache-io-1` | 40 | 256 | 38,980 | 3,819 |
| 4 | `rillcache-io-2` | 35 | 291 | 39,025 | 3,272 |
| 4 | `rillcache-io-3` | 57 | 306 | 39,161 | 2,461 |

Ticks are 10 ms quantized endpoint deltas; they are directional, not precise
per-operation CPU accounting. The four-lane run created a `rillcache-store`
owner thread and roughly 236k voluntary context switches for 100k commands
(about 2.4 per command), while the one-lane run had no such owner thread.

## Why this is not a lane-count bug

`src/server/pool.rs` installs the local data owner only when `count == 1`:

```rust
if count == 1 && let Some((executor, inbox)) = store.install_local() { ... }
```

Every lane in a `>1` configuration uses `StoreHandle`, which submits each command
across the single-owner compatibility bridge. The data owner remains
single-threaded, so adding lanes adds bridge round trips rather than parallel
execution. Two, four and eight lanes therefore plateau together. A true
multi-owner/sharded design is the existing separate multi-owner route, not a
tuning change to `run_lane`'s polling windows.

## Decision and documentation

The optional fixed-worker mode is a compatibility/local-mode boundary, not a
per-core throughput mode. The benchmark dashboard now labels the columns
`1-worker local` and `4-worker bridge` and states that they are not a scaling
comparison. Any future claim of fixed-worker scaling needs a matched
multi-owner candidate on controlled hardware, not a comparison against the
one-worker local path.

## Limits

- Shared host, one screening repetition per cell, one workload; it is not a
  dedicated-hardware or tail-latency qualification.
- The 100k external run and the 10k embedded run are different cohorts; their
  absolute rates are not compared across forms.
- The bridge cost is measured as endpoint CPU/context switches, not as a
  per-command profile or a formal queueing model.
