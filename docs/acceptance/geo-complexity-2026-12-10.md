# GEOSEARCH scan-cost acceptance (2026-12-10)

Closes the documentation/limit branch of C11. This is an accepted latency bound
at a named scale, not a native geospatial index and not a claim above that scale.
A follow-up bounded ordered search index and its same-host before/after evidence
are recorded in [geo-index-2026-12-14.md](geo-index-2026-12-14.md).

## Identity and method

| Field | Value |
| --- | --- |
| Source | `93669945` (`origin/main` after #958) |
| Server binary SHA-256 | `b7ec587d83ba59d1bc9d47fca45736142f9996bc8db20fbc7e8fa1d2f2ef3633` |
| Host | `vmi3474918`, 6 logical CPUs, shared with other work |
| Members | 1,000 / 10,000 / 100,000 per key, deterministic 100 x 1000 grid within ±10° |
| Searches | `GEOSEARCH` radius (small and all-match), radius full result, box, polygon; legacy `GEORADIUS` |
| Repetitions | 10 measured requests per shape, after population; one disposable server |
| Client | `scripts/geo_complexity.py`, loopback RESP; wall time includes server execution, reply encoding and client parsing |
| RSS | `/proc/<server>/status` `VmRSS` after each population; not allocator accounting |

The measured request shapes use `COUNT 10` except `radius-all-full`, which returns
all 100,000 members. The script starts and joins one release server itself:

```sh
python3 scripts/geo_complexity.py \
  --server target/release/rillcache \
  --members 1000,10000,100000 --repetitions 10 \
  --json target/geo-complexity.json --markdown target/geo-complexity.md
```

## Results

| Members | Shape | Median ms | Max ms | Matches | RSS bytes |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1,000 | radius small, COUNT 10 | 1.67 | 2.59 | 0 | 5,844,992 |
| 1,000 | radius all, COUNT 10 | 1.96 | 4.55 | 10 | 5,844,992 |
| 1,000 | radius all, full | 4.77 | 15.51 | 1,000 | 5,844,992 |
| 1,000 | box all, COUNT 10 | 1.38 | 72.37 | 10 | 5,844,992 |
| 1,000 | polygon all, COUNT 10 | 0.68 | 2.15 | 10 | 5,844,992 |
| 1,000 | legacy radius, COUNT 10 | 0.57 | 1.56 | 10 | 5,844,992 |
| 10,000 | radius small, COUNT 10 | 3.97 | 43.95 | 0 | 8,474,624 |
| 10,000 | radius all, COUNT 10 | 5.72 | 29.57 | 10 | 8,474,624 |
| 10,000 | radius all, full | 76.96 | 188.94 | 10,000 | 8,474,624 |
| 10,000 | box all, COUNT 10 | 4.75 | 19.71 | 10 | 8,474,624 |
| 10,000 | polygon all, COUNT 10 | 4.74 | 13.45 | 10 | 8,474,624 |
| 10,000 | legacy radius, COUNT 10 | 7.42 | 14.62 | 10 | 8,474,624 |
| **100,000** | radius small, COUNT 10 | **13.57** | 52.97 | 1 | **28,942,336** |
| **100,000** | radius all, COUNT 10 | **80.90** | 154.61 | 10 | **28,942,336** |
| **100,000** | radius all, full | **484.77** | 670.11 | 100,000 | **28,942,336** |
| **100,000** | box all, COUNT 10 | **122.25** | 192.86 | 10 | **28,942,336** |
| **100,000** | polygon all, COUNT 10 | **116.32** | 283.06 | 10 | **28,942,336** |
| **100,000** | legacy radius, COUNT 10 | **114.56** | 579.05 | 10 | **28,942,336** |

The implementation still sorts source references and scans up to nine score
ranges; it has no native geohash neighbour index. The measured scaling is
consistent with that bound: a full 100k return is dominated by producing and
parsing 100k result arrays, while `COUNT 10` searches remain in the tens of
milliseconds for radius/polygon and roughly 80–122 ms for the all-match/legacy
shapes.

## Accepted limit and decision

For **one geo key with up to 100,000 members on this reference host class**, the
accepted end-to-end limits are:

- `COUNT`-limited radius/box/polygon/legacy search: **median ≤ 250 ms and max ≤ 750 ms**.
- Full-result search returning all 100,000 members: **median ≤ 1,000 ms and max ≤ 1,500 ms**.

All measured cells are inside those limits with headroom. The limit is an
operator-facing scan bound, not a p99 SLO, a universal hardware promise or a
guarantee for concurrent heavy searches. Above 100,000 members, and for
multi-tenant concurrent geospatial scans, the linear cost is **not qualified**;
the existing one-million-element/payload caps remain safety bounds, not a
latency claim. Operators needing larger or tail-bounded geo workloads should use
a reviewed native-index design or a different store.

## Limits

- Shared development host; no dedicated CPU isolation, SMT control or cgroup
  quota. Absolute numbers are not transferable to another host.
- One key, one client and no concurrent traffic; expiry/accounting background
  work and multi-client contention are not measured.
- The full-result cell includes RESP encoding and client-side list parsing; it is
  end-to-end, not a server-only timer.
- RSS is an endpoint sample after population, not peak or allocator accounting.
- No native index, no change to GEOSEARCH semantics and no new dependency.
