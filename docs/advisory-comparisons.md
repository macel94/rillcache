# Advisory comparisons

The protected merge gates measure a deliberately narrow surface: PING, SET, GET
hit, SET NX rejected and SET XX accepted, at pipeline 1 and 16, one key shape and
one value size. Those measurements decide whether a change may merge. They say
nothing about collection operations, mixed traffic with TTL and transaction
contention, TLS plus authentication, or durability acknowledgement.

This page documents the separate, **advisory** comparison that covers those
cases. It is not a merge gate, not release acceptance and not a production
readiness claim.

## What it measures

| Group | Cases | Setup |
| --- | --- | --- |
| `collections` | hash HSET/HGET, list LPUSH, set SADD, sorted-set ZADD, stream XADD | 128 seeded entries, 64-byte payload, pipeline 1, one client; write rows reuse those slots, so HSET/SADD/ZADD must keep 128 while LPUSH/XADD must grow by exactly the successful writes |
| `mixed` | 80/20 GET/SET with `EXPIRE` churn and one `MULTI`/`EXEC` per 20 operations | 512-key window, 64-byte payload, pipeline 1, four clients |
| `deployment` | SET/GET over TLS 1.3 with `AUTH`, and SET under `appendfsync always` and `everysec` | 128/64 keys, 64-byte payload, one client; durability rows also record journal growth and restart recovery |

Each row names exactly the commands it issues. A row is one case, not a claim
about the whole command family.

## Comparability rules

- Every engine runs with matched setup: protocol (RESP2), key cardinality,
  payload size, pipeline depth, client count and durability mode. CPU pinning and
  runner identity are recorded in the environment file.
- Rounds are repeated and rotated, so the engine that always runs first cannot
  own a warm-cache advantage. The median is reported with the observed minimum
  and maximum.
- A capability the reference cannot provide in this configuration — for example,
  a reference build without TLS, or an engine without matching append-only
  acknowledgement semantics — is reported `not-comparable` with the reason and is
  **not ranked**. Mismatched configurations are never compared.
- A row that records protocol errors, fails reply/state validation, or recovers
  fewer acknowledged keys than it wrote is `invalid`, and the harness exits
  non-zero. Partial or invalid evidence is refused rather than published as a
  completed comparison.

## Running it

Hosted, opt-in (standard hosted runner; the report records the CPU shape it ran
on rather than assuming a larger runner):

```text
gh workflow run advisory-comparisons.yml \
  --repo macel94/rillcache \
  -f cases=collections,mixed,deployment \
  -f rounds=3 -f seconds=5
```

The run uploads `report.json`, `report.md` and `environment.txt` as the
`advisory-comparison-<run id>` artifact.

Locally, with pinned reference builds:

```text
cargo build --release --bin rillcache
make competitors
python3 scripts/advisory_comparison.py \
  --rillcache target/release/rillcache \
  --redis target/competitors/redis-*/src/redis-server \
  --valkey target/competitors/valkey-*/src/valkey-server \
  --cases collections,mixed,deployment --rounds 3 --seconds 5 \
  --json /tmp/advisory.json --markdown /tmp/advisory.md
```

`--cases` accepts group names (`collections`, `mixed`, `deployment`) or exact case
ids. A Dragonfly binary can be supplied with `--dragonfly`; without it those rows
are `not-run`, never silently measured against a different engine.

## Evidence and provenance

`report.json` records the generator identity (`advisory_comparison/1`), schema
version, protocol, runner identity, the exact binary path, SHA-256 digest and
reported version of every engine, the detected capabilities, every case's setup,
all round samples, and the refusal list. `report.md` is the human-readable view of
the same document, and `environment.txt` records the commit, the cargo and server
versions, the runner shape and the reference digests.

Offline controls live in `scripts/test_advisory_comparison.py` and run in the
required offline CI graph through `tests/documentation.rs`. They pin the case
table, the comparability and refusal rules, provenance hashing and report
rendering, including an end-to-end check that a failing engine produces a
non-zero exit and a recorded refusal.

## Non-claims

- These measurements are advisory and separate from the required merge gates.
- They do not cover every command in a family, every topology, or controlled
  hardware; the runner shape is recorded instead of assumed.
- They are not performance sign-offs (`V3`), not durability acceptance (`R6`) and
  not evidence of production readiness.
