---
type: workflow
title: Testing and delivery
description: Repository-specific guidance for choosing local checks, protected CI evidence, upstream compatibility comparisons, advisory performance measurements and exact-candidate delivery sign-offs without overstating production readiness.
tags: [testing, continuous-integration, compatibility, benchmarks, release, pull-requests, security]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-30T12:09:09.279Z
sources:
  - id: openwiki-source-d9332865c23c8b4a4c8af05d
    resource: repo://.github/pr-workflow-gates.json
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
generated: { by: "openwiki/0.9.0", at: "2026-11-30T12:09:09.279Z" }
---

# Testing and delivery

Rillcache uses layered evidence, not a single “green build” assertion. Local checks,
protected CI, upstream compatibility, advisory performance, acceptance and the
production-readiness loop answer different questions. A passing check is evidence
for its stated scope, never production approval or blanket Redis/Valkey
compatibility.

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

Caption: this is the evidence-selection order; it is not a promise that every stage is green or sufficient for production.

## Local and offline checks

The normal fast path uses the lockfile and Cargo offline mode:

```sh
export PATH="$HOME/.cargo/bin:$PATH"
make dev-check
make test
make ci
```

| Target | Proven scope |
| --- | --- |
| `make fmt-check` | Verify `cargo fmt --all`. |
| `make lint` | All targets and features under Clippy with warnings denied. |
| `make test-unit` | One offline library-test pass; not delivery validation. |
| `make dev-check` | Formatting, Clippy and one library-test pass. |
| `make test` | Full Cargo tests with `RILLCACHE_TEST_THREADS` set to `0`, `1` and `4`. |
| `make test-constrained` | Default TCP server tests on one allowed Linux CPU when `taskset` is available; otherwise portable policy coverage only. |
| `make test-async` | Opt-in Tokio server, readiness and transport-topology suites, plus a constrained Tokio run when available. |
| `make check` | Formatting, Clippy, readiness-loop tests, all worker modes, constrained tests and async tests. |
| `make ci` | `check`, release smoke (including thread-mode smoke) and the core benchmark. |
| `make command-matrix` | Fresh-binary command and wire-behaviour matrix. |
| `make acceptance-check` | Acceptance registry validation, outstanding-signature reporting and checker regression tests. |

`make ci` is fast verification, not release acceptance. Its core benchmark and
smoke measurements are not upstream or network performance gates. Storage faults,
restore, upgrade/rollback, containers and native-client compatibility require their
own environments. The optional `make bench` adds local microbenchmarks, thread-mode
benchmarks and a core benchmark; the comparative workflow is separate.

Focused tests should accompany a behaviour change. `tests/config_schema.rs` checks
documented defaults, file-before-CLI precedence, versioning, unknown keys and
invalid values through `--check-config` before a listener is bound. `tests/security_gate.rs`
keeps excluded scripting, replication, cluster and module surfaces as explicit
refusals without changing data; `tests/slo_contract.rs` checks that the published
SLO document remains linked to `ci/slo-v1.json` and its durability floors; and
`tests/report_workflow.rs` locks the worker-mode and report-publication boundaries.
The command matrix and documentation tests remain focused contract checks rather
than substitutes for acceptance.

## Protected CI and report publication

The CI workflow runs storage-fault, isolated restore and upgrade/rollback drills
before its `Tests and offline CI` job. That job runs `make ci` and retains drill and
benchmark evidence even on failure. It packages a successful non-pull-request
`main` build only; the package is a tested artefact, not a release authorisation.
The gate inventory in `.github/pr-workflow-gates.json` records expected contexts,
not proof of effective GitHub enforcement. Inspect policy with:

```sh
python3 scripts/pr_gate_policy.py
python3 scripts/pr_gate_policy.py --live
```

Comparative benchmark reporting is deliberately split between review and
publication:

```mermaid
flowchart LR
    evidence["Compare job writes exact-run evidence"] --> review["Read-only generation and optional inference"]
    review --> candidate["Public Markdown and manifest candidate"]
    candidate --> publish["Default-branch publication job"]
    publish --> pr["Controlled report PR"]
    publish -.-> checks["Dispatch read-only checks on PR head"]
```

Caption: review consumes only the compare job's artifact; publication writes the report through a controlled PR path.

The `review` job downloads the exact artifact ID from its `compare` dependency,
validates measurements and generates deterministic tables. It has read-only
repository permission plus the narrowly scoped `copilot-requests: write` inference
permission; it may retain only `report.md` and `manifest.json`, and records the
actual model when inference runs. The `publish` job is the only report writer: it
runs on the default branch, downloads that exact reviewed artifact, and has
contents, pull-request and action write permissions to propose the report PR and
dispatch checks. The workflow has no `pull_request_target`, no force push, and no
inference in publication. These are workflow controls, not approval of the report's
performance conclusions.

## Upstream compatibility: required scope

`.github/workflows/upstream-compatibility.yml` runs on every pull request and by
manual dispatch. It tests the harness, builds the locked candidate and fresh native
references, then shares exact same-run binaries and original Tcl trees with
profile, client, ACL, replication and Tcl jobs. Profile and client manifests have
offline `--check` validation, while execution records row-level results, logs,
exclusions and failures. Those prerequisite matrices are not optional green
subsets.

The required Tcl matrix selects `unit/type/string`, `unit/type/incr` and
`unit/keyspace` for each of Redis and Valkey. Each run executes the native control
first and then the same unchanged Tcl files, options and exclusions against a fresh
candidate over loopback TCP. Setup or native-control failure is evidence failure,
not a compatibility pass. The harness does not patch Tcl, proxy frames, rewrite
assertions or silently remove failing candidate tests; this is tested scope, not
general Redis or Valkey support. The optional `redis-py TLS diagnostic` is manual,
non-PR evidence and does not replace the client matrix.

## Pins and reproducibility

`ci/upstream/pins.json` is authoritative for Rust `1.100.0`, the locked candidate
build, Redis `8.10.2`, Valkey `9.1.2`, their revisions and archive SHA-256 values,
native `MALLOC=libc`, `BUILD_TLS=no`, `OPTIMIZATION=-O3`, the RESP2 load generator
and action SHAs. The preparation harness verifies toolchain and cross-file pins,
checksums source archives and records source, binary and Tcl hashes. Downstream jobs
consume the same-run bundle rather than an earlier run. These controls make
comparisons reproducible; they do not justify claims about unseen architectures,
TLS/module builds or unsupported upstream areas. See [compatibility and production gaps](../boundaries/compatibility-and-production-gaps.md).

## Performance is advisory evidence

`.github/workflows/upstream-performance.yml` is separate from compatibility. Its
daily and manual comparisons, fixed-host study and instrumented reactor captures
retain raw measurements, environment metadata and failures, but are advisory and
not protected PR checks. `.github/workflows/benchmarks.yml` similarly keeps its
weekly comparison and manual soak separate; the soak is explicitly not a PR check.
Use controlled SLO thresholds with the repository SLO and capacity documents, not
as a universal throughput or deployment claim. See [persistence and recovery](../storage/persistence-and-recovery.md).

## Acceptance and readiness-loop tooling

Acceptance is separate from automation. The registry selects an exact candidate
SHA and records security, performance, recovery and release scopes; missing or
withheld scopes remain visible. Security automation can validate structure and
reproducible probes, but cannot manufacture an independent reviewer signature.
Release validation does not itself publish or declare production readiness.

The persistent readiness prompt in `scripts/production-readiness-loop-prompt.md`
requires the Pi session to keep the status **NOT PRODUCTION READY**, use one owned
issue at a time, preserve failed evidence, and continue only with independently
actionable work. It explicitly distinguishes hosted builds/tests/benchmarks from
PR-only protected delivery and exact-current-head checks. `scripts/rillcache_pi_wake.py`
fingerprints main, open PRs and open issues, verifies the pinned tmux/Pi process and
idle transcript, then suppresses duplicate waiting prompts for an hour while waking
on changed GitHub state or a 24-hour heartbeat. Its tests cover pane ownership,
markers, fingerprint normalisation, atomic state writes and wake decisions.

The systemd service runs the controller as a root oneshot, and its timer invokes it
every ten minutes. Wake suppression, timer execution and an idle Pi prompt are
operational delivery tooling only: none is readiness, acceptance, production
approval or independent evidence. Do not use the timer to repeat unchanged audits.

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

Caption: the diagram shows branch-freshness reconciliation, not an automatic merge or production authorisation.

The updater is a delivery aid: it freezes and rechecks SHAs, matches immutable
run heads and workflow paths, and keeps races, failures and timeouts visible. It
does not replace protected checks, reviews, acceptance sign-offs or documented
production gaps. For onboarding commands and the tested default path, see
[quickstart](../quickstart.md).
