---
type: workflow
title: Testing and delivery
description: Repository-specific guidance for selecting local checks, protected CI evidence, upstream compatibility comparisons, advisory performance measurements and delivery acceptance without overstating production readiness.
tags: [testing, continuous-integration, compatibility, benchmarks, release, pull-requests, security]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-30T15:27:10.583Z
sources:
  - id: openwiki-source-d9332865c23c8b4a4c8af05d
    resource: repo://.github/pr-workflow-gates.json
  - id: openwiki-source-ceeb2198548d67ca9caf06a8
    resource: repo://.github/workflows/advisory-comparisons.yml
  - id: openwiki-source-a1df48dc3e1e0da5b9487e78
    resource: repo://.github/workflows/benchmarks.yml
  - id: openwiki-source-164e2da859b5277df81c7d94
    resource: repo://.github/workflows/ci.yml
  - id: openwiki-source-380a394a4ec8e02da4e26a7a
    resource: repo://.github/workflows/openwiki-freshness.yml
  - id: openwiki-source-368ac3b30880c42db49e6dc5
    resource: repo://.github/workflows/pr-branch-updater.yml
  - id: openwiki-source-bb116eaf4dabfeff99afa5ff
    resource: repo://.github/workflows/pr-multicpu-quality.yml
  - id: openwiki-source-8d7f403260329864df4ebf64
    resource: repo://.github/workflows/pr-quality.yml
  - id: openwiki-source-b07692311eca9c3589d68fcb
    resource: repo://.github/workflows/upstream-compatibility.yml
  - id: openwiki-source-5e8ace4377057a21a782bc08
    resource: repo://.github/workflows/upstream-performance.yml
  - id: openwiki-source-8037e2358a2c4f9b2c722a11
    resource: repo://AGENTS.md
  - id: openwiki-source-651d1fb6c9e49916a916ab51
    resource: repo://Cargo.toml
  - id: openwiki-source-4fa3524567a5716d4731b072
    resource: repo://ci/slo-v1.json
  - id: openwiki-source-aa5332c76d48c0a0c4f22cbe
    resource: repo://ci/upstream/pins.json
  - id: openwiki-source-f317ee207e1653d2033c81a4
    resource: repo://CONTRIBUTING.md
  - id: openwiki-source-796a6be7cd7592c1844f8094
    resource: repo://docs/actions-gate-audit.md
  - id: openwiki-source-62efa77c0072f1d3ed3db38f
    resource: repo://docs/advisory-comparisons.md
  - id: openwiki-source-910e65f71a026772cdd38812
    resource: repo://docs/parallel-pr-delivery.md
  - id: openwiki-source-e600869a83d04cf90374b713
    resource: repo://docs/pr-quality-gate.md
  - id: openwiki-source-5f1fe7e7f1592897b27425c0
    resource: repo://docs/release-acceptance.md
  - id: openwiki-source-28994278bc6f0164d51a0632
    resource: repo://docs/release-licensing.md
  - id: openwiki-source-0459bddad56312b433da4cce
    resource: repo://docs/release-lifecycle.md
  - id: openwiki-source-2e29c46aa9900102b40d2a9f
    resource: repo://docs/security/independent-review.md
  - id: openwiki-source-3989644b876c3ddd6e4b127e
    resource: repo://docs/upstream-ci.md
  - id: openwiki-source-012f2c78e3b1446dfc35803f
    resource: repo://Makefile
  - id: openwiki-source-221aa0ee0d2f1d9c33e74f77
    resource: repo://ops/systemd/rillcache-pi-wake.service
  - id: openwiki-source-cbcfb955e1f24231df713eb3
    resource: repo://ops/systemd/rillcache-pi-wake.timer
  - id: openwiki-source-410d3fefc7798566d20de855
    resource: repo://scripts/advisory_comparison.py
  - id: openwiki-source-fe3b2704e0fc84c0566a1b10
    resource: repo://scripts/check_acceptance.py
  - id: openwiki-source-55c126a13f356d15861e44e8
    resource: repo://scripts/check_release_notes.py
  - id: openwiki-source-ca5bb0c9dc5f4757dd1eeca3
    resource: repo://scripts/command_matrix.py
  - id: openwiki-source-f252418e4c76ed35b3442a33
    resource: repo://scripts/cut-release.sh
  - id: openwiki-source-42a59452d704ac0058be5dab
    resource: repo://scripts/durability_measure.py
  - id: openwiki-source-09a820a7145b3cd5f8ae5126
    resource: repo://scripts/pr_gate_policy.py
  - id: openwiki-source-6a04ba8233a9f7d53ce168fa
    resource: repo://scripts/production_readiness.py
  - id: openwiki-source-26289cb46ce2055c1ebbd527
    resource: repo://scripts/production-readiness-loop-prompt.md
  - id: openwiki-source-45a125f1d540c62528d46538
    resource: repo://scripts/rillcache_pi_wake.py
  - id: openwiki-source-f26413961a085fc9c6a23b4e
    resource: repo://scripts/security_review_probe.py
  - id: openwiki-source-b41bd074654dc955764c88ec
    resource: repo://scripts/security_review.py
  - id: openwiki-source-3f918b9adab04b6e5aaff62e
    resource: repo://scripts/test_advisory_comparison.py
  - id: openwiki-source-a940a1d796e3291af6f12314
    resource: repo://scripts/test_check_acceptance.py
  - id: openwiki-source-a5f3190cc60ab94a8c1b8e8d
    resource: repo://scripts/test_durability_measure.py
  - id: openwiki-source-f446ca9e5160e3d10de9ed70
    resource: repo://scripts/test_production_readiness.py
  - id: openwiki-source-6230c5d405e1918dda831a1f
    resource: repo://scripts/test_rillcache_pi_wake.py
  - id: openwiki-source-fbea6da3c7a1f443806e4955
    resource: repo://scripts/test_security_review_probe.py
  - id: openwiki-source-5c599415856cc44729055109
    resource: repo://scripts/test_security_review.py
  - id: openwiki-source-3a0937e3f368e5294a954a52
    resource: repo://scripts/update-pr-branches.py
  - id: openwiki-source-1f00bc8d37c572904fdae73e
    resource: repo://scripts/upstream/prepare.py
  - id: openwiki-source-2216d3a6855638a50a52e5eb
    resource: repo://scripts/upstream/profile_matrix.py
  - id: openwiki-source-b55a21a31ede1b56cd31a6a6
    resource: repo://src/main.rs
  - id: openwiki-source-e7728f321a4d96d57770bdef
    resource: repo://tests/command_matrix.rs
  - id: openwiki-source-9dc64221d59fdfd32e9041ef
    resource: repo://tests/config_schema.rs
  - id: openwiki-source-6379d286f608c9f7e3ff7e87
    resource: repo://tests/documentation.rs
  - id: openwiki-source-46f55b5544267461612a33c1
    resource: repo://tests/report_workflow.rs
  - id: openwiki-source-dd0f2e18f85f0b69b20826c3
    resource: repo://tests/security_gate.rs
  - id: openwiki-source-b6ada455759c2274aaf2834c
    resource: repo://tests/slo_contract.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-30T15:27:10.583Z" }
---

# Testing and delivery

Rillcache uses layered evidence rather than a single “green build” assertion. Local
checks, protected CI, pinned upstream compatibility, advisory comparisons,
acceptance and the readiness loop answer different questions. A passing check is
evidence for its stated scope; it is not production approval or blanket Redis or
Valkey compatibility.

## Validation flow

```mermaid
flowchart LR
    change["Make one logical change"] --> focused["Run focused Rust or script tests"]
    focused --> offline["Run offline check and command matrix"]
    offline --> protected["Run required protected checks"]
    protected --> upstream["Use exact-candidate compatibility evidence"]
    upstream --> acceptance["Complete acceptance sign-offs"]
    acceptance --> delivery["Validate delivery and remaining gaps"]
```

Caption: this is an evidence-selection order, not a promise that every stage is green or sufficient for production.

## Local validation ladder

The smallest useful editing loop is:

```sh
export PATH="$HOME/.cargo/bin:$PATH"
make dev-check
make test
make ci
```

| Target | Exact scope |
| --- | --- |
| `make fmt-check` | Check `cargo fmt --all`. |
| `make lint` | Run offline, locked Clippy for all targets and features with warnings denied. |
| `make test-unit` | One offline library-test pass; explicitly not delivery validation. |
| `make dev-check` | `fmt-check`, `lint` and one `test-unit` pass. |
| `make test` | Run the full Cargo test graph three times with `RILLCACHE_TEST_THREADS=0`, `1` and `4`. |
| `make test-constrained` | Run default TCP server tests on one allowed Linux CPU when `taskset` is available; otherwise report that affinity is unavailable and retain portable policy/ownership coverage. |
| `make test-async` | Opt-in Tokio server, readiness and transport-topology suites, plus a one-CPU Tokio server run when available. |
| `make check` | `fmt-check`, `lint`, readiness-loop tests, `test`, constrained tests and async tests. |
| `make ci` | `check`, release smoke (including thread-mode smoke) and `bench-core`. It is fast verification, not release acceptance. |
| `make command-matrix` | Build a fresh binary and verify the documented command and wire-behaviour matrix. |
| `make acceptance-check` | Validate the acceptance registry, report outstanding signatures and run checker regression tests. |
| `make advisory-test` | Run offline policy, case-table, refusal, provenance, rendering and summarising tests for advisory comparisons. |
| `make advisory-compare` | Opt-in local comparison: build the candidate and pinned competitors, then run selected cases and rotated rounds. It is outside normal offline CI. |

The exact recipes are in `Makefile`: `dev-check` is intentionally smaller than
`check`; `test` is the worker-mode Cargo matrix; `check` adds readiness, constrained
and Tokio validation; and `ci` adds smoke and the core benchmark to `check`. The
optional `bench` additionally runs local microbenchmarks and thread-mode TCP
benchmarks. None of these commands proves storage-fault handling, isolated restore,
upgrade/rollback, container behaviour, native-client compatibility or production
readiness.

Focused contract tests matter alongside the ladder. `tests/config_schema.rs`
checks documented defaults, precedence, unknown keys and invalid values before a
listener binds. `tests/security_gate.rs` preserves explicit refusals for excluded
scripting, replication, cluster and module surfaces. `tests/slo_contract.rs` checks
the published SLO link and durability floors. `tests/report_workflow.rs` checks
worker-mode and report-publication boundaries, while `tests/documentation.rs`
invokes the readiness, advisory and release-contract regression checks. These are
focused contracts, not substitutes for acceptance or hosted comparative evidence.

## Protected CI and delivery boundary

`.github/pr-workflow-gates.json` is the inventory of expected contexts; it is not
proof that GitHub is enforcing them. The protected PR surface includes `Tests and
offline CI`, the Valkey performance contexts, container verification, the pinned
Redis/Valkey Tcl compatibility build and six Tcl suite rows, plus their declared
matrix dependencies and policy self-tests. The inventory explicitly separates
non-PR publication, scheduled studies and manual diagnostics. Use
`python3 scripts/pr_gate_policy.py` and, where access permits,
`python3 scripts/pr_gate_policy.py --live` to inspect effective policy.

The CI workflow makes real storage-fault, isolated restore and upgrade/rollback
drills prerequisites of `Tests and offline CI` (`.github/workflows/ci.yml`). The
job runs `make ci`, uploads drill and benchmark evidence even on failure, and only
packages a successful non-pull-request `main` build. That archive is a tested
artefact, not release authorisation. The package boundary therefore must not be
read as production sign-off.

```mermaid
flowchart TD
    faults["Storage-fault, restore and upgrade drills"] --> verify["Tests and offline CI"]
    verify --> smoke["Release smoke and core benchmark"]
    smoke --> package["Package successful non-PR main build"]
    package --> signoff["Separate acceptance and production-gap review"]
```

Caption: CI produces scoped evidence and, on eligible main runs, a tested package; acceptance and production sign-off remain separate.

The protected performance workflows are hard PR gates with their documented narrow
workloads and thresholds. By contrast, `.github/workflows/upstream-performance.yml`
is daily/manual diagnostic evidence, not a PR context, and the workflow below is
also deliberately advisory.

## Opt-in advisory comparisons

`.github/workflows/advisory-comparisons.yml` is manual-dispatch only. It is **opt-in
evidence**: never a PR check, required context or release-acceptance step. Its
inputs select `collections`, `mixed` and optionally `deployment` cases, rotated
rounds and seconds per round; the default is collections plus mixed, three rounds
and five seconds. The job builds the candidate and pinned Redis and Valkey
references on the standard `ubuntu-24.04` hosted runner while recording its runner shape, can accept an explicitly supplied
Dragonfly binary, records the commit, selected setup, runner, tool versions and
SHA-256 identities, and uploads only its `target/advisory/` evidence artifact for
90 days. It does not write reports to the repository or promote a comparison into
a gate.

`make advisory-compare` is the corresponding local entrypoint. It defaults to
`collections,mixed`, three rounds and five seconds, writes `target/advisory/report.json`,
`report.md` and `environment.txt`, and requires the pinned competitor build. The
collection cases cover hash, list, set, sorted-set and stream operations; mixed
covers a GET/SET/EXPIRE/MULTI/EXEC workload; deployment cases cover TLS/auth and
`appendfsync` durability modes. This is broader than the protected PING/SET/GET
throughput gates but still a selected corpus, not complete command coverage.

Case selection accepts group names or exact case IDs and rejects an empty or unknown selection. Every measured row carries its commands, cardinality, payload, pipeline, clients, durability mode and a comparability key. Engines use matched setup and rotated repeated rounds, with a median and observed range. A capability that an engine cannot provide becomes `not-comparable` with a reason and is never ranked; an engine without a configured binary is `not-run`, not silently substituted. Protocol or state-validation errors, recovery mismatches, missing completed workload evidence and incomplete measured rounds become `invalid`. Ranking is limited to measured rows sharing the same comparability key. The harness records these problems, refuses completed publication and returns a non-zero exit rather than presenting partial evidence as a comparison. JSON and Markdown retain binary digests, versions, configuration, generator identity and runner identity. `scripts/test_advisory_comparison.py` keeps the case-selection, comparability, refusal, provenance, rendering and exit-code rules offline, including the failing-engine end-to-end refusal; `tests/documentation.rs` runs that regression suite in the Rust test graph.

Advisory comparison evidence must therefore be read at its artifact boundary: the
exact run's raw JSON, Markdown and environment record. It is not the same-run
pinned compatibility bundle, not the Valkey merge gate, not the separate daily or
manual upstream-performance study, and not release acceptance. A favourable
collection or deployment result cannot be extrapolated to broad Redis/Valkey
compatibility, a universal performance claim or production readiness.

```mermaid
sequenceDiagram
    participant Dispatch as Manual dispatch
    participant Compare as Advisory compare job
    participant Engines as Candidate and pinned engines
    participant Artifact as Advisory artifact
    Dispatch->>Compare: Select cases, rounds and duration
    Compare->>Engines: Matched setup and rotated measurements
    Engines-->>Compare: Valid, invalid or not-comparable rows
    Compare->>Artifact: Retain provenance and report
    Artifact-->>Dispatch: Inspect exact-run evidence only
```

Caption: the advisory workflow collects and bounds comparison evidence; it does not feed PR gates or release acceptance.

## Pinned upstream compatibility

`.github/workflows/upstream-compatibility.yml` runs on every pull request and manual
dispatch. Its build job runs harness tests, builds the locked candidate and fresh
native references, and shares the exact binaries and original Tcl trees through a
same-run bundle. Profile, client, ACL and replication jobs consume that bundle;
the six required Tcl rows run `unit/type/string`, `unit/type/incr` and
`unit/keyspace` for each of Redis and Valkey. Native control runs first, followed
by the unchanged Tcl files and options against a fresh candidate over loopback TCP.
Setup or native-control failure is evidence failure, not a compatibility pass.
The optional `redis-py TLS diagnostic` is manual non-PR evidence.

`ci/upstream/pins.json` fixes Rust `1.100.0`, Redis `8.10.2`, Valkey `9.1.2`,
revisions, archive SHA-256 values, native `MALLOC=libc`, `BUILD_TLS=no`,
`OPTIMIZATION=-O3`, the RESP2 generator and action SHAs. Preparation verifies
cross-file pins and checksums; downstream jobs use the same-run bundle rather than
an earlier run. These controls make a bounded, reproducible comparison, not broad
Redis or Valkey support across unseen architectures, TLS/module builds or excluded
upstream surfaces.

## Performance, acceptance and sign-off

`.github/workflows/upstream-performance.yml` retains raw measurements, environment
metadata and failures for daily, fixed-host, matched baseline/candidate and
instrumented reactor studies. They are advisory diagnostics, separate from the
protected PR gates. `.github/workflows/benchmarks.yml` likewise keeps weekly
comparison and manual soak evidence separate; soak is not a PR check. Use the
repository SLO and capacity documents for operational interpretation, not these
runs as a universal throughput or deployment claim.

Acceptance is a separate evidence and sign-off process. `make acceptance-check`
validates the registry and checker regressions; it does not create an independent
reviewer signature. Missing or withheld scopes remain visible, and release
validation does not publish or declare production readiness. The readiness loop
keeps **NOT PRODUCTION READY** until its owned gaps and exact-current-head evidence
are resolved. The Pi wake controller and timer are delivery tooling only, not
acceptance or independent evidence.

## Branch freshness and delivery evidence

```mermaid
sequenceDiagram
    participant Main as Protected main
    participant Updater as Trusted updater
    participant API as GitHub API
    participant Checks as Required checks
    Main->>Updater: Trigger push, schedule or workflow completion
    Updater->>API: List eligible same-repository PRs
    Updater->>API: Compare main and PR head SHAs
    API-->>Updater: Current, ahead, behind or diverged
    Updater->>API: Update at most one stale branch
    API-->>Updater: New head or conflict
    Updater->>Checks: Reconcile exact-head results
    Checks-->>Updater: Pass, fail, pending or approval-held
    Updater-->>Main: Retain outcome evidence
```

Caption: branch-freshness reconciliation preserves exact-head evidence; it is not an automatic merge or production authorisation.

The updater freezes and rechecks SHAs, matches immutable run heads and workflow
paths, and keeps races, failures and timeouts visible. It does not replace
protected checks, reviews, acceptance sign-offs or documented production gaps. For
onboarding commands and the tested default path, see [quickstart](../quickstart.md).
