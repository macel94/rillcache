---
type: workflow
title: Testing and delivery
description: Maps focused tests, full CI, compatibility checks, security and durability drills, benchmark policies, and candidate-specific hosted evidence to their actual proof boundaries. Explains local validation, protected PR gates, and release review without treating any single green result as production approval.
tags: [testing, continuous-integration, compatibility, security, durability, benchmarks, delivery]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T13:02:59.063Z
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
  - id: openwiki-source-4a19ec6c6a60611aca93dc56
    resource: repo://tests/platform_matrix.rs
  - id: openwiki-source-0bc71f0932833b3c08525798
    resource: repo://tests/protocol_fuzz.rs
  - id: openwiki-source-dd0f2e18f85f0b69b20826c3
    resource: repo://tests/security_gate.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T13:02:59.063Z" }
---

# Testing and delivery

Rillcache uses several evidence lanes rather than one test command. Focused local
checks provide fast feedback; full CI validates the repository contract; protocol,
compatibility, security and durability suites prove selected invariants; benchmark
gates enforce explicit comparison policies; and release review combines exact-head
checks with human decisions. A result is evidence only for the scope it declares.
A green test, benchmark, sign-off row or hosted run is not by itself production
approval.

For supported clients and known production gaps, see [compatibility and production
gaps](../boundaries/compatibility-and-production-gaps.md). For persistence limits,
see [persistence and recovery](../storage/persistence-and-recovery.md).

## OpenWiki freshness is semantic maintenance

The repository's OpenWiki freshness audit is a maintenance control, not a test or
compatibility gate. `scripts/check_openwiki_freshness.mjs` uses the pinned OpenWiki
repository-evidence resolver to check every grounded Claim's source and evidence
version, including moved line ranges. It reports missing, changed or relocated
evidence without rewriting or re-signing a Claim. The scheduled and main-push
workflow runs the audit, publishes a summary, and opens or updates an issue when
semantic review is needed; when all evidence is current it closes that issue.
The checked-in page remains the deployed visualiser while review is pending.

A stale citation therefore requires re-reading the current implementation and
reconciling the proposition: confirm it, revise it, or remove it. Do not treat a
freshness pass as proof that the documented behaviour is correct, and do not treat
benchmark output or tests as broad compatibility or production evidence.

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
    bench --> hosted["Optional candidate-specific hosted measurements"]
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
| Protected PR | Required GitHub contexts in `.github/pr-workflow-gates.json` | The exact, up-to-date PR head satisfies the declared merge policy. | Universal performance, production SLOs or independent human review. |
| Compatibility | `upstream-compatibility.yml`, `make command-matrix` | Declared wire/client behaviour against the documented matrix. | Support beyond tested clients, commands and versions. |
| Benchmark | Valkey and four-CPU Valkey gates | Strict comparison under the gate's fixed workload and evidence rules. | Stable hardware claims, realistic mixed traffic or production readiness. |
| Hosted/advisory | Manual comparison or pilot workflows | Candidate-specific measurements with retained environment and failure data. | A merge gate, portable absolute performance or power-loss proof. |
| Acceptance/release | `make acceptance-check` and exact-SHA review | Machine-checked registry invariants plus scoped human decisions. | Acceptance of another SHA or independent review by a maintainer. |

## Advisory lane classification

`scripts/lane_check.py` compares the merge base with the working tree and applies
ordered lane patterns. It reports named feature lanes, cross-cutting `surface`
paths and `unowned` paths, with text or JSON output:

```sh
python3 scripts/lane_check.py
python3 scripts/lane_check.py --json
python3 scripts/lane_check.py --strict
python3 scripts/lane_check.py --allow-shared
```

`--strict` fails for shared or unowned edits; `--allow-shared` permits an
intentional shared-surface change. This is a local preflight, not a required CI
check and not an ownership approval. Its behaviour is regression-tested by
`scripts/test_lane_check.py`; declare intentional cross-cutting work in the PR
instead of disguising it as a feature-lane edit.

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
set to `0`, `1` and `4`. `make check` adds the readiness-loop, constrained
single-CPU and opt-in Tokio paths. `make ci` adds release smoke, reply-validated
standalone checks and the harness-free core benchmark. `make command-matrix`
checks the documented command matrix against a fresh binary. `make test-storage-faults`
is a privileged/opt-in real tmpfs fault drill, not part of ordinary `make test`.

Focused tests are contracts, not coverage claims:

- `tests/model_suite.rs` applies a seeded operation sequence to a live TCP server
  and a model, reporting the seed needed to replay a mismatch.
- `tests/protocol_fuzz.rs` exercises binary frames, every fragmentation boundary,
  random bytes and tight frame/bulk/argument limits; it checks bounded execution,
  not all protocol behaviour.
- `tests/network_modes.rs`, `tests/declared_modes.rs` and the server suites cover
  declared reactor/Tokio and worker-mode behaviour. `tests/platform_matrix.rs`
  keeps the documented platform/support boundary aligned with container builds.
- `tests/security_gate.rs` verifies that scripting, replication, failover, cluster
  routing and module loading remain explicit refusals and do not mutate state.
  `tests/policy.rs` enforces the reviewed dependency allowlist; ACL, auth, TLS,
  audit and secret-source suites test their respective security surfaces.
- `tests/durability_crash.rs` starts the real binary and kills it to check
  append-only recovery and `WAITAOF` behaviour. `tests/durability_faults.rs` and
  the storage-fault CI job cover bounded ENOSPC, short-write and rewrite-fault
  drills when the host can mount the test medium. These are not power-loss or
  device-failure proofs: same-host SIGKILL evidence cannot establish host-loss or
  power-loss behaviour, and the crash suite explicitly leaves ENOSPC, fsync failure
  and permission-loss injection open.
- `benches/core.rs` is a harness-free microbenchmark of parser, dispatch, encoding
  and store operations. Its seven samples and median are local engineering
  feedback; it is not the protected Valkey comparison.

Preserve failing seeds, logs, raw outputs and exit status. A failure is evidence
to diagnose, not a reason to omit a case or rerun until it becomes green.

## Full CI and compatibility boundaries

The `Tests and offline CI` job depends on the upgrade/rollback, isolated
backup/restore and real storage-fault jobs before running `make ci`. Those jobs
retain artefacts on failure. A `SKIP`, missing privilege or unavailable tool is not
a pass and contributes no readiness proof. CI also runs the release build and smoke
checks; the successful main path packages checksummed Linux binaries for testing,
not automatic public production deployment. Container verification and native amd64/arm64 builds
are separate workflow contexts, and the platform tests distinguish built
architectures from behaviourally supported platforms.

The compatibility workflow builds its pinned TCP tools and runs every catalogued
Redis/Valkey Tcl reference and suite context. Its auxiliary command, client,
replication-exclusion and ACL checks are dependencies rather than silently optional
rows. `make command-matrix` is a local replay of the repository's declared command
and wire behaviour. Neither path implies that an untested client, command, target,
TLS combination or version is supported.

## Protected PR policy

Changes reach `main` only through a protected pull request; direct pushes,
administrator bypass, hidden losing cases, threshold relaxation and reuse of
historical passes are prohibited. The tracked inventory in
`.github/pr-workflow-gates.json` names the PR workflows, jobs, matrix members and
non-PR studies. Run this local audit to detect inventory/workflow drift:

```sh
python3 scripts/pr_gate_policy.py
python3 scripts/pr_gate_policy.py --live
```

The required contexts include `Tests and offline CI`, `Valkey performance gate`,
`Valkey 4-CPU performance gate`, container verification/native builds, all
catalogued Tcl contexts and PR policy self-tests. The live option checks effective
GitHub protection and active workflows; a tracked JSON file alone is not proof of
live enforcement. The PR head must be current, and policy, benchmark, CI and
safety/build changes require the configured code-owner review.

### Benchmark gates are deliberately narrow

The original Valkey gate compares the candidate and pinned Valkey over 20 fixed
workload/profile/pipeline rows, with alternating server order, three repetitions,
reply validation, source and binary identity, and all raw records retained. Every
candidate median must be strictly higher: ties, losses, incomplete or corrupt
cohorts fail. It is a shared-runner merge policy for that workload, not a stable
hardware SLO, realistic mixed-traffic result or universal win.

The independent four-CPU gate uses the unchanged official `valkey-benchmark`, five
workloads at pipeline 1 and 16, five repetitions and ten Valkey comparisons. Its
parallel row jobs retain host fingerprints and the aggregator fails closed on
missing, duplicate, mismatched or corrupt evidence. Dragonfly rows are diagnostic;
only Valkey rows decide the required context. Inconclusive intervals are not wins,
resolved losses fail, and complete losing evidence remains visible. This gate still
measures logical CPU placement on CI runners, not four physical cores or production
saturation.

`ci/daily-pins.json` makes daily-only Dragonfly, Garnet and .NET inputs reproducible;
those pins do not turn daily comparisons into merge gates or support commitments.
The local `bench-core`, `make bench` and advisory comparison outputs must not be
presented as protected-gate results. Candidate admission should record a mechanism,
prediction, matched baseline and rejection condition before an expensive experiment;
two failed experiments or 30 minutes without new evidence trigger diagnosis rather
than knob changes.

## Candidate-specific hosted evidence

Manual comparison workflows and the pilot are separate from PR gates. The pilot
workflow is `workflow_dispatch` only, exposes `hour` and `gate` choices, invokes
`scripts/pilot_host.py`, and uploads `target/pilot-evidence` on every job outcome
(with a 90-day retention). It is explicitly non-gating. The driver reads
`HCLOUD_TOKEN` from the environment or a file and passes it through the `hcloud`
child environment, never argv or rendered cloud-init. It waits until a deadline
one minute before `--max-lifetime`, requires the `DONE` sentinel, collects evidence
before cleanup, rejects missing or malformed `env/exit.txt` and any non-zero
status, and destroys a created host by default after success, timeout or collection
failure. `--keep-on-failure` is the explicit billing-risk exception; labelled
cleanup can remove leftovers. The workflow keeps the host lifetime below its
360-minute job timeout and rejects values above 330 minutes.

```mermaid
sequenceDiagram
    participant Driver as pilot_host.py
    participant Cloud as Cloud provider
    participant Host as Disposable host
    participant Evidence as Retained evidence
    Driver->>Cloud: Create labelled host with rendered cloud-init
    Cloud-->>Host: Boot and schedule independent shutdown
    Host->>Host: Verify pins and build exact candidate
    Host->>Host: Run selected gate, matrix, both or hour profile
    Host->>Host: Publish status, logs and DONE
    Driver->>Evidence: Collect evidence after DONE
    Driver->>Cloud: Destroy host by default
```

Caption: the pilot publishes bounded candidate evidence before normal cleanup; the hosted measurement remains non-portable and non-gating.

The cloud-init recipe records host metadata, checks out the requested commit,
verifies the checked-out `dotnet_sdk` URL and SHA-512 pin, then runs
`cargo build --locked --offline --release --bins`, `make competitors` and TLS-enabled
Redis/Valkey competitor builds. It records SHA-256 identities for the candidate,
Valkey, frozen benchmark client and backup binary. For `gate` or `both`, it resolves
`git rev-parse HEAD`, runs `scripts/pr-performance-gate.py` with the candidate,
Valkey and frozen client plus that exact source SHA, and runs the controlled cohort.
For `matrix` or `both`, it runs the managed `scripts/dotnet_benchmark.py` path and
writes its output under the evidence directory; it does not run the old daily smoke
scripts. The default `hour` profile runs two independent gate cohorts and a
15-minute candidate soak to use the rented hour. The driver also refuses profiles
that cannot use the paid hour unless `--allow-short-run` is explicit, and enforces
longer minimum lifetimes for the matrix profiles. These benchmark outputs are run
artefacts under `/var/lib/pilot/evidence`, not generated benchmark source committed
to the repository. The exit trap writes status to `/var/lib/pilot/EXIT` and
`evidence/env/exit.txt`, preserves the log and touches `DONE`; an independent
shutdown timer limits a host even if the recipe never starts. Failed evidence is
retained for diagnosis, but a hosted VM does not prove bare-metal performance,
portability, power-loss recovery, compatibility beyond the selected profile or
production readiness.

## Acceptance and release review

`docs/acceptance/signoffs.tsv` defines five scopes: `profile`, `security`,
`performance`, `recovery` and `release`. `scripts/check_acceptance.py` fails
closed on malformed rows, missing evidence, open or unknown findings, missing
review fields, invalid dates and non-full candidate SHAs. Use:

```sh
make acceptance-check
python3 scripts/check_acceptance.py --outstanding
python3 scripts/check_acceptance.py --require-all
python3 scripts/check_acceptance.py --candidate FULL_CANDIDATE_SHA
```

`--outstanding` reports gaps; it does not authorize release. `--require-all`
rejects unassigned or withheld scopes, and `--candidate` requires all five scopes
for that exact SHA while rejecting stale or duplicate rows. Documentation tests
run acceptance/checker regressions, but they do not manufacture human sign-offs or
independent review.

```mermaid
stateDiagram-v2
    [*] --> Evidence
    Evidence --> Candidate: exact SHA and valid evidence
    Candidate --> Review: checker passes
    Candidate --> Blocked: missing, stale or open evidence
    Review --> Accepted: scoped human decision
    Review --> Blocked: unassigned or withheld
    Accepted --> ReleaseDecision: all five scopes for candidate
    ReleaseDecision --> [*]
```

Caption: automated checks validate the registry and candidate identity; release remains a scoped human decision.

For a release, retain the exact SHA, commands, toolchain and pin files, raw
measurements, failed rows, artefacts and exit status. Combine protected checks,
compatibility limits, durability/security evidence and exact-candidate acceptance
in review. Do not summarize the result as “tests passed, therefore production
ready.”
