---
type: workflow
title: Testing and delivery
description: Maps focused tests, local validation, protected CI gates, compatibility checks, security and durability drills, benchmark policies, release acceptance, and OpenWiki freshness to their actual proof boundaries. Explains why no green result alone is production approval.
tags: [testing, continuous-integration, compatibility, security, durability, benchmarks, delivery]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T21:01:29.744Z
sources:
  - id: openwiki-source-d9332865c23c8b4a4c8af05d
    resource: repo://.github/pr-workflow-gates.json
  - id: openwiki-source-164e2da859b5277df81c7d94
    resource: repo://.github/workflows/ci.yml
  - id: openwiki-source-380a394a4ec8e02da4e26a7a
    resource: repo://.github/workflows/openwiki-freshness.yml
  - id: openwiki-source-b6c17b83ab773985589883f6
    resource: repo://.github/workflows/pilot-benchmark.yml
  - id: openwiki-source-bb116eaf4dabfeff99afa5ff
    resource: repo://.github/workflows/pr-multicpu-quality.yml
  - id: openwiki-source-8d7f403260329864df4ebf64
    resource: repo://.github/workflows/pr-quality.yml
  - id: openwiki-source-8037e2358a2c4f9b2c722a11
    resource: repo://AGENTS.md
  - id: openwiki-source-32d526603f5b582dbbb36a36
    resource: repo://benches/core.rs
  - id: openwiki-source-14cac9eba6718a2e04e05589
    resource: repo://ci/daily-pins.json
  - id: openwiki-source-3e3faf27548c150a6f704268
    resource: repo://ci/pilot-host-cloud-init.yaml
  - id: openwiki-source-f317ee207e1653d2033c81a4
    resource: repo://CONTRIBUTING.md
  - id: openwiki-source-2ebd60ec7fcf22573068e5c5
    resource: repo://docs/acceptance/signoffs.tsv
  - id: openwiki-source-13b88bc68a8f7d3107a6a226
    resource: repo://docs/compatibility-matrix.md
  - id: openwiki-source-bd13155505f4cd65c449e3bf
    resource: repo://docs/parallel-work-lanes.md
  - id: openwiki-source-6332341db3038964b440c122
    resource: repo://docs/platforms.md
  - id: openwiki-source-e600869a83d04cf90374b713
    resource: repo://docs/pr-quality-gate.md
  - id: openwiki-source-c23acd0ff2503357d054416d
    resource: repo://docs/production-readiness-gaps.md
  - id: openwiki-source-012f2c78e3b1446dfc35803f
    resource: repo://Makefile
  - id: openwiki-source-a8bebf0f03c812b0d5f9466c
    resource: repo://scripts/availability_drills.py
  - id: openwiki-source-fe3b2704e0fc84c0566a1b10
    resource: repo://scripts/check_acceptance.py
  - id: openwiki-source-99e1b7e7068e2a426f8fef04
    resource: repo://scripts/check_openwiki_freshness.mjs
  - id: openwiki-source-1da3c3666683b4276c68f6ff
    resource: repo://scripts/lane_check.py
  - id: openwiki-source-7f85b81d10a090802da0489a
    resource: repo://scripts/pilot_host.py
  - id: openwiki-source-09a820a7145b3cd5f8ae5126
    resource: repo://scripts/pr_gate_policy.py
  - id: openwiki-source-6a04ba8233a9f7d53ce168fa
    resource: repo://scripts/production_readiness.py
  - id: openwiki-source-a940a1d796e3291af6f12314
    resource: repo://scripts/test_check_acceptance.py
  - id: openwiki-source-ef8292ab5964f6c76fc323b6
    resource: repo://scripts/test_pilot_host.py
  - id: openwiki-source-6379d286f608c9f7e3ff7e87
    resource: repo://tests/documentation.rs
  - id: openwiki-source-2f9c767bcfca953553c05d19
    resource: repo://tests/durability_crash.rs
  - id: openwiki-source-c9210d71e41208cc0892f414
    resource: repo://tests/model_suite.rs
  - id: openwiki-source-62c560bed8d7003365782d31
    resource: repo://tests/observability_contract.rs
  - id: openwiki-source-4a19ec6c6a60611aca93dc56
    resource: repo://tests/platform_matrix.rs
  - id: openwiki-source-0bc71f0932833b3c08525798
    resource: repo://tests/protocol_fuzz.rs
  - id: openwiki-source-a353bdd30a04fa6967165033
    resource: repo://tests/reference_baseline.rs
  - id: openwiki-source-dd0f2e18f85f0b69b20826c3
    resource: repo://tests/security_gate.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T21:01:29.744Z" }
---

# Testing and delivery

Rillcache uses several evidence lanes rather than one test command. Focused local
checks provide fast feedback; full CI validates the repository contract; protocol,
compatibility, security and durability suites prove selected invariants; benchmark
gates enforce explicit comparison policies; and release review combines exact-head
checks with human decisions. Each result is evidence only for the scope it declares.
A green test, benchmark, sign-off row or hosted run is not by itself production
approval.

For supported clients and known production gaps, see [compatibility and production
gaps](../boundaries/compatibility-and-production-gaps.md). For persistence limits,
see [persistence and recovery](../storage/persistence-and-recovery.md); for the
health and metrics boundary, see [observability and health](../operations/observability-and-health.md).

## Evidence lanes

```mermaid
flowchart TD
    changed["Changed files"] --> advisory["lane_check local advisory"]
    advisory --> focused["Focused tests"]
    focused --> local["make test and make check"]
    local --> ci["make ci and CI dependencies"]
    ci --> pr["Protected PR checks"]
    pr --> compat["Compatibility matrix"]
    pr --> bench["Scoped benchmark gates"]
    bench --> hosted["Optional hosted measurements"]
    compat --> review["Exact-candidate release review"]
    hosted --> review
    pr --> review
```

Caption: validation widens from local feedback to protected evidence, while compatibility, benchmark and release decisions remain separate scopes.

| Lane | Entry point | Establishes | Does not establish |
| --- | --- | --- | --- |
| Local classification | `python3 scripts/lane_check.py` | Changed-path ownership and shared/unowned surface warnings. | Correctness, review approval or a merge requirement. |
| Focused tests | Filtered Cargo tests, `make dev-check` | A selected invariant or subsystem is reproducible on the local toolchain. | Complete command, mode, compatibility or operational coverage. |
| Full local validation | `make test`, `make check`, `make ci` | The repository's offline test, mode, smoke and core-benchmark contracts. | Shared-runner performance superiority or release acceptance. |
| Protected PR | Required GitHub contexts in `.github/pr-workflow-gates.json` | The exact, current PR head satisfies the declared merge policy. | Universal performance, production SLOs or independent human review. |
| Compatibility | `upstream-compatibility.yml`, `make command-matrix` | Declared wire/client behaviour against the documented matrix. | Support beyond tested clients, commands and versions. |
| Benchmark | Valkey and four-CPU Valkey gates | Strict comparison under each gate's fixed workload and evidence rules. | Stable hardware claims, realistic mixed traffic or production readiness. |
| Hosted/advisory | Manual comparison or pilot workflows | Candidate-specific measurements with retained environment and failure data. | A merge gate, portable absolute performance or power-loss proof. |
| Acceptance/release | `make acceptance-check` and exact-SHA review | Machine-checked registry invariants plus scoped human decisions. | Acceptance of another SHA or independent review by a maintainer. |

## Local validation ladder

Run the narrowest relevant test while editing, then widen after the logical change
is complete. Cargo commands use the pinned toolchain, lockfile and offline mode.

```sh
cargo test --locked --offline --lib FILTER
cargo test --locked --offline --test TARGET FILTER
make fmt-check
make lint
make dev-check
make test
make check
make ci
```

`make dev-check` runs formatting, all-target/all-feature Clippy and one offline
library pass. `make test` runs the full Cargo graph with `RILLCACHE_TEST_THREADS`
set to `0`, `1` and `4`; this is the ordinary worker-mode matrix, not a claim that
all transport engines or platforms are covered. `make check` adds the readiness-loop,
constrained single-CPU and opt-in Tokio paths. `make ci` adds release smoke,
reply-validated standalone checks and the harness-free core benchmark. `make
command-matrix` checks the documented command matrix against a fresh binary.
`make test-storage-faults` is a privileged/opt-in real tmpfs fault drill, not part
of ordinary `make test`; `make restore-drill` is likewise a separately invoked
backup/restore exercise.

The transport/worker split matters: the default matrix exercises the proven
per-client reactor in 0, 1 and 4-worker configurations, while `make test-async`
explicitly selects `RILLCACHE_TEST_THREADS=tokio` for server/network suites and,
when Linux `taskset` is available, repeats a constrained one-CPU server run. A
missing `taskset`, privilege or external tool makes that lane unavailable rather
than silently equivalent to a passing full matrix. The platform contract therefore
recognizes Linux x86_64/glibc as supported and tested; arm64 and musl build paths
are useful build evidence but remain behaviourally untested and excluded from the
support claim (`tests/platform_matrix.rs`).

The local lane classifier is deliberately advisory. It applies ordered feature-lane
patterns and reports `surface` and `unowned` paths; `--strict` fails on those
categories, while `--allow-shared` records an intentional shared-surface change.
It is not a CI ownership approval:

```sh
python3 scripts/lane_check.py
python3 scripts/lane_check.py --json
python3 scripts/lane_check.py --strict
python3 scripts/lane_check.py --allow-shared
```

### Focused proof boundaries

- `tests/protocol_fuzz.rs` uses deterministic xorshift seeds to test binary frames,
  fragmentation boundaries, random bytes and tight frame/bulk/argument limits. It
  checks bounded parsing and at-most-once dispatch, not all protocol behaviour.
- `tests/documentation.rs` runs offline documentation, readiness, advisory and
  release-contract checks and exercises a small loopback PING/SET/GET example.
  It proves repository documentation contracts and that example, not general
  deployment correctness.
- `tests/platform_matrix.rs` requires the documented Linux glibc support claim to
  match the container architectures built by CI; arm64 being built does not make
  it behaviourally supported. The matrix explicitly excludes other platforms,
  network/shared filesystems and treats tmpfs as test/dev only.
- `tests/security_gate.rs` checks that scripting, replication, failover, cluster
  routing and module loading remain explicit refusals in zero-, one- and
  four-worker modes, and that refused commands do not mutate state. It is a
  negative gate for excluded features, not a complete security assessment.
- `tests/durability_crash.rs` starts the real binary and kills it to check
  append-only recovery and `WAITAOF` behaviour. `appendfsync always` checks that
  acknowledged writes survive same-host `SIGKILL`; `everysec` checks a contiguous
  recovered prefix; `WAITAOF` checks acknowledged values for `no` and `everysec`.
  These are not power-loss, device-failure or host-loss proofs: the test itself
  leaves ENOSPC, fsync-failure and permission-loss injection open.
- `benches/core.rs` is a harness-free microbenchmark of RESP parsing/dispatch,
  encoding and store operations. It warms each operation, takes seven samples of
  50,000 iterations and reports a local median. Its output is engineering
  feedback, not the protected Valkey comparison; do not document generated
  benchmark output.
- `tests/reference_baseline.rs` is the broad deterministic RESP2 baseline corpus:
  it exercises supported strings, collections, streams, transactions, errors and
  session behavior in the per-client, one-worker and four-worker modes. Its
  native Redis/Valkey comparison test is `#[ignore]` and requires a disposable
  `RILLCACHE_REFERENCE_ADDR` plus `RILLCACHE_REFERENCE_KIND`; the local corpus
  passing is not differential compatibility proof. The actual upstream matrix and
  client lanes are separate hosted evidence.
- `tests/observability_contract.rs` is a Linux contract test for the health probe:
  it requires failure on admission saturation, missing AOF state or impossible
  payload headroom and checks recovery after capacity returns. It supports the
  documented probe boundary; it is not proof of an external collector, audit
  custody, RSS accounting or an operational SLO.

### Documentation and readiness evidence

`tests/documentation.rs` is a contract aggregator, not a prose-only link check. It
runs offline onboarding, advisory-comparison, pilot qualification and availability
checks; a loopback PING/SET/GET example; readiness inventory and evidence-path
validation; release lifecycle and release-notes checks; acceptance-registry and
gate-scope checks; compatibility-corpus, package-visibility, reproducibility and
SLO-link checks. The test proves that repository documentation and its checkers are
internally consistent at that commit. It does not create human sign-offs, prove
production readiness, or turn a draft compatibility profile into a support claim.

`scripts/production_readiness.py --check --check-evidence` validates the canonical
checklist's structure, status, contiguous gap IDs, entry-point links and referenced
file paths. Its normal report lists open P0/P1 items; `--check` is an integrity
check, not release authorization. The checklist can declare a readiness status
while the profile and platform pages retain narrower scope and exclusions, so
review must reconcile all three rather than cite the status line alone. Keep
closed-item evidence paths real and specific; a renamed or missing path must fail
freshness/documentation review.

Preserve failing seeds, logs, raw outputs and exit status. A failure is evidence
to diagnose, not a reason to omit a case or rerun until it becomes green.

## CI and compatibility boundaries

The `Tests and offline CI` job depends on the upgrade/rollback, isolated
backup/restore and real storage-fault jobs before running `make ci`. Those jobs
retain artefacts on failure. A `SKIP`, missing privilege or unavailable tool is not
a pass and contributes no readiness proof. CI packages checksummed Linux binaries
on successful main builds for immediate testing; that is not automatic public
production deployment. Container verification and native amd64/arm64 builds are
separate contexts, and platform tests distinguish built architectures from
behaviourally supported platforms.

The compatibility workflow builds its pinned TCP tools and runs the catalogued
Redis/Valkey Tcl contexts. Its command-matrix, client-matrix,
replication-exclusion and ACL checks are dependencies rather than silently
optional rows. `make command-matrix` is a local replay of declared command and
wire behaviour. Neither path implies that an untested client, command, target,
TLS combination or version is supported.

## Protected PR policy

Changes reach `main` through a protected pull request; direct pushes, administrator
bypass, hidden losing cases, threshold relaxation and reuse of historical passes
are prohibited. `.github/pr-workflow-gates.json` inventories every workflow, job,
matrix member and non-PR study. Run the local audit to detect inventory/workflow
drift; `--live` additionally checks effective GitHub protection and active workflows:

```sh
python3 scripts/pr_gate_policy.py
python3 scripts/pr_gate_policy.py --live
```

The required contexts include `Tests and offline CI`, `Valkey performance gate`,
`Valkey 4-CPU performance gate`, container verification/native builds, all
catalogued Tcl contexts and PR policy self-tests. A tracked inventory alone is
not proof of live enforcement. The tested PR head must be current, and policy,
benchmark, CI and safety/build changes require the configured code-owner review.

### Benchmark gates are deliberately narrow

The original Valkey gate compares the candidate and pinned Valkey over 20 fixed
workload/profile/pipeline rows, alternating server order and retaining three
repetitions, reply validation, source and binary identity, and raw records. Every
candidate median must be strictly higher: ties, losses, incomplete or corrupt
cohorts fail. It is a shared-runner merge policy for those workloads, not a stable
hardware SLO, realistic mixed-traffic result or universal win.

The independent four-CPU gate runs five workloads at pipeline 1 and 16, five
repetitions and ten Valkey comparisons. Parallel row jobs retain host fingerprints;
the aggregator fails closed on missing, duplicate, mismatched or corrupt evidence.
Dragonfly rows are diagnostic; only Valkey rows decide the required context.
Inconclusive intervals are not wins, resolved losses fail, and complete losing
evidence remains visible. This measures logical CPU placement on CI runners, not
four physical cores or production saturation.

Daily pins make non-gating comparison inputs reproducible. Local `bench-core`,
`make bench` and advisory comparison output must not be presented as protected-gate
results. Candidate admission should record a mechanism, prediction, matched
baseline and rejection condition before an expensive experiment; ambiguous or
failed evidence calls for diagnosis rather than threshold changes.

## Hosted candidate evidence

Manual comparison workflows and the pilot are separate from PR gates. The pilot is
`workflow_dispatch` only, invokes `scripts/pilot_host.py`, and uploads evidence on
every outcome. Its driver takes `HCLOUD_TOKEN` from the environment or a file and
passes it through the child environment, never argv or rendered cloud-init. It
waits for `DONE`, collects evidence before cleanup, rejects missing or malformed
status and non-zero exits, and destroys a created host by default. `--keep-on-failure`
is the explicit billing-risk exception. The host lifetime is bounded below the
workflow timeout.

```mermaid
sequenceDiagram
    participant Driver as pilot_host.py
    participant Cloud as Cloud provider
    participant Host as Disposable host
    participant Evidence as Retained evidence
    Driver->>Cloud: Create labelled host with rendered cloud-init
    Cloud-->>Host: Boot and schedule independent shutdown
    Host->>Host: Verify pins and build exact candidate
    Host->>Host: Run selected profile
    Host->>Host: Publish status, logs and DONE
    Driver->>Evidence: Collect evidence after DONE
    Driver->>Cloud: Destroy host by default
```

Caption: the pilot publishes bounded candidate evidence before normal cleanup; the hosted measurement remains non-portable and non-gating.

A hosted VM does not prove bare-metal performance, portability, power-loss
recovery, compatibility beyond the selected profile or production readiness.

## Acceptance and release review

`make acceptance-check` validates the production acceptance registry, reports
outstanding scopes and runs checker regressions. Use the checker explicitly when
reviewing a candidate:

```sh
make acceptance-check
python3 scripts/check_acceptance.py --outstanding
python3 scripts/check_acceptance.py --require-all
python3 scripts/check_acceptance.py --candidate FULL_CANDIDATE_SHA
```

The checker fails closed on malformed rows, missing evidence, open or unknown
findings, missing review fields, invalid dates and non-full candidate SHAs.
`--outstanding` reports gaps; it does not authorise release. `--require-all` rejects
unassigned or withheld scopes, while `--candidate` requires all five scopes for
that exact SHA and rejects stale or duplicate rows. Documentation tests validate
checker regressions, but cannot manufacture human sign-offs or independent review.

```mermaid
stateDiagram-v2
    [*] --> Evidence
    Evidence --> Candidate: exact SHA and valid evidence
    Candidate --> Review: checker passes
    Candidate --> Blocked: missing, stale or open evidence
    Review --> Accepted: scoped human decision
    Review --> Blocked: unassigned or withheld
    Accepted --> ReleaseDecision: all scopes for candidate
    ReleaseDecision --> [*]
```

Caption: automated checks validate the registry and candidate identity; release remains a scoped human decision.

## OpenWiki freshness is semantic maintenance

The repository's OpenWiki freshness audit is a maintenance control, not a test or
compatibility gate. `scripts/check_openwiki_freshness.mjs` uses the pinned OpenWiki
repository-evidence resolver to check every grounded Claim's source and evidence
version, including moved line ranges. It reports missing, changed or relocated
evidence without rewriting or re-signing a Claim. The push and scheduled workflow
runs the audit, publishes a summary, and opens or updates an issue when semantic
review is needed; when evidence is current it closes that issue. The checked-in
page remains the deployed visualiser while review is pending.

A stale citation requires re-reading current implementation and reconciling the
proposition: confirm it, revise it or remove it. A freshness pass does not prove
that the documented behaviour is correct, and tests or benchmark output do not
become broad compatibility or production evidence merely because they are current.

```mermaid
flowchart TD
    source["Repository source changes"] --> audit["Freshness audit"]
    audit --> current["Evidence current"]
    audit --> finding["Changed, moved or missing evidence"]
    current --> publish["Keep checked-in visualiser current"]
    finding --> issue["Open or update semantic-review issue"]
    issue --> review["Re-read source and revise Claim"]
    review --> publish
```

Caption: freshness detects evidence drift; semantic review, rather than the audit, decides whether a Claim still holds.

For a release, retain the exact SHA, commands, toolchain and pin files, raw
measurements, failed rows, artefacts and exit status. Combine protected checks,
compatibility limits, durability/security evidence and exact-candidate acceptance
in review. Do not summarise the result as “tests passed, therefore production
ready.”
