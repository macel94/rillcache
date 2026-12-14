# Geospatial compatibility

Rillcache stores geographic points in ordinary sorted sets: a member's score is
the 52-bit interleaved WGS-84 geohash used by Redis (26 longitude bits and 26
latitude bits). TYPE, EXISTS, DEL, TTL, expiry, RENAME, COPY, SCAN, ZADD/ZREM and
payload accounting therefore apply to geo keys. Searches use a lazy, bounded
derived score index; the canonical value remains an ordinary sorted set with no
format change. The latitude range is the EPSG:900913/Web-Mercator range
`-85.05112878..85.05112878`; longitude is `-180..180`.

## Supported commands

- `GEOADD key [NX|XX] [CH] longitude latitude member ...` validates every
  coordinate before touching the key, encodes all triples, and applies the normal
  sorted-set `ZADD` semantics. `NX`, `XX` and `CH` behave as in `ZADD`; existing
  TTLs are preserved and failed/admission-limited writes leave the previous value
  intact. `NX` with `XX` is a syntax error.
- `GEOPOS key member [member ...]` returns one `[longitude, latitude]` pair per
  member with 17 fractional digits and trailing zeroes removed, or a null array
  for a missing or non-decodable member. A missing key returns one null array per
  requested member.
- `GEOHASH key member [member ...]` decodes each point and re-encodes it with the
  standard `-180..180`/`-90..90` geohash ranges, returning 11-character base-32
  strings. Missing members return null.
- `GEODIST key member1 member2 [M|KM|FT|MI]` returns the great-circle distance in
  the requested unit (metres by default) with exactly four fractional digits, or
  null if either member is missing. Units are case-insensitive.
- `GEOSEARCH key ((FROMMEMBER member | FROMLONLAT longitude latitude)
  (BYRADIUS radius unit | BYBOX width height unit) | BYPOLYGON vertex-count
  longitude latitude ...)
  [ASC|DESC] [COUNT count [ANY]] [WITHCOORD] [WITHDIST] [WITHHASH]` returns
  matching members. Radius/box searches require one origin and one shape;
  polygon searches take at least three coordinate pairs and reject an origin.
  Polygon membership uses the pinned Valkey ray-casting rule in longitude/latitude
  space; its spherical Cartesian vertex centroid supplies the distance/sort origin.
  Radius/box dimensions must be non-negative; `COUNT` must be positive and `ANY`
  requires `COUNT`. `COUNT` without an order implies ascending distance. `WITHDIST`
  reports the distance in the search unit, `WITHHASH` the stored 52-bit score and
  `WITHCOORD` the decoded `[longitude, latitude]` pair.
- `GEORADIUS key longitude latitude radius unit [options]` and
  `GEORADIUSBYMEMBER key member radius unit [options]` provide the legacy radius
  API over the same search. Options may appear in any order: `WITHCOORD`,
  `WITHDIST`, `WITHHASH`, `COUNT count [ANY]`, `ASC`/`DESC`, `STORE key` and
  `STOREDIST key`. The last store option wins; `STORE` writes geohash scores and
  `STOREDIST` writes distances in the requested unit. The read-only
  `GEORADIUS_RO`/`GEORADIUSBYMEMBER_RO` variants reject both store options.
  Combining a store option with `WITHCOORD`/`WITHDIST`/`WITHHASH` fails with the
  legacy GEORADIUS incompatibility error.
- `GEOSEARCHSTORE destination source ... [STOREDIST]` stores the same matches as
  a sorted set and returns the stored count. The destination is replaced
  atomically, its previous TTL is cleared, and an empty result deletes it.
  `STOREDIST` stores the distance in the requested unit instead of the geohash
  score. `WITHCOORD`/`WITHDIST`/`WITHHASH` are rejected for the store variant.
- `FROMMEMBER` on an existing source with a missing or non-decodable member
  returns the selected vendor's pinned error wording. A missing source yields an
  empty reply, or deletes the store destination and returns zero.

Searches derive the same center-plus-neighbor geohash cells used by the pinned
servers. On the first search after a mutation, the owning shard lazily builds a
per-key index of `(score, member)` sorted by score then member; each query uses
two binary searches per cell to visit only the candidate cell score ranges
instead of copying and sorting the whole member set. The index is invalidated by
the key's mutation version or dropped on value replacement, `RENAME`/`COPY`,
`DEL`, expiry, eviction and journal rebuild; conversions between the compact and
full zset representations replace the value atomically and rebuild lazily.
Sorted+counted searches with `COUNT <= 4096` use a bounded worst-first heap so
they do not materialize all matches. The index is a derived cache excluded from
`max_data_bytes` but bounded separately at 16 MiB per key and 32 MiB total; when
a key exceeds that bound, the search falls back to the bounded full scan rather
than failing. The exact Redis haversine formula
(`EARTH_RADIUS_IN_METERS = 6372797.560856`), rectangle checks, or polygon
ray-casting decide membership. Unsorted results and `COUNT ... ANY` retain
geohash-cell traversal order, with members within each cell ordered by
score/member; sorted searches order by distance. Native-first `unit/geo` is the
compatibility gate; a source change alone is not a compatibility claim.

`GEOADD` changes publish a `zadd` keyspace event. `GEOSEARCHSTORE` publishes
`geosearchstore` when it writes a destination and `del` when an empty result
removes one. Legacy `GEORADIUS*` store variants commit journal state but publish
no separate destination event, matching standalone Redis.

## Measured scan bound and ordered index

C11 was initially closed by an accepted latency limit at **100,000 members per
geo key**; the 2026-12-10 record measured median `COUNT 10` searches at
13.6–122.3 ms and a full 100,000-member return at 484.8 ms, with about 27.6 MiB
RSS after population. A lazy bounded score index landed on 2026-12-14 and
removed the per-query full copy/sort: ten repetitions on the same host measured
0.11 ms for small-radius `COUNT 10`, 14.22 ms for all-match radius `COUNT 10`,
302.01 ms for a full 100,000-member return, 20.17 ms for all-match box and
11.89 ms for polygon (100,000 members), all inside the accepted limits and the
issue's 25% / +10% bounds. RSS after 100,000 members was about 30.6 MiB
(3.9 MiB index overhead). Larger sets beyond the 16 MiB/key or 32 MiB total
index bounds fall back to the full scan; larger sets, concurrent heavy scans and
other hardware remain unqualified. The reproducible harness is
`scripts/geo_complexity.py`; raw method, before/after data and limits are in the
[2026-12-10 scan record](acceptance/geo-complexity-2026-12-10.md) and the
[2026-12-14 index record](acceptance/geo-index-2026-12-14.md).

## Limits

This is not full geospatial compatibility. The legacy `GEORADIUS` family is
implemented as an adapter over the same indexed geohash-cell traversal. The
index is derived, lazily rebuilt after mutations and bounded; requests above its
caps fall back to the previous O(N log N) full-scan path. The first search after
a mutation still pays index construction. Scores written by ordinary `ZADD` are
decoded best-effort: non-finite or negative scores are treated as non-geographic,
while arbitrary finite scores may map to clamped coordinates. Geo keys are still
sorted sets, so `ZREM`/`ZADD` can change them outside the geo API. Replication, RDB import and cross-process durability retain their general
project limits; `SAVE`/`BGSAVE` export geo keys as ordinary sorted sets, and the
append-only journal rebuilds them as `ZADD` records.

Reference research: pinned Redis `src/geo.c`, `src/geohash.c`,
`src/geohash_helper.c` and the Redis command metadata for `GEOADD`, `GEOPOS`,
`GEODIST`, `GEOHASH`, `GEORADIUS*`, `GEOSEARCH` and `GEOSEARCHSTORE`.
