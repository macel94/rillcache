---
type: workflow
title: Testing and delivery
description: Repository-specific guidance for choosing local checks, protected CI evidence, upstream compatibility comparisons, advisory performance measurements and exact-candidate delivery sign-offs without overstating production readiness.
tags: [testing, continuous-integration, compatibility, benchmarks, release, pull-requests, security]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-30T10:34:53.675Z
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
  - id: openwiki-source-dd0f2e18f85f0b69b20826c3
    resource: repo://tests/security_gate.rs
  - id: openwiki-source-b6ada455759c2274aaf2834c
    resource: repo://tests/slo_contract.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-30T10:34:53.675Z" }
---

# Testing and delivery

Rillcache uses layered evidence, not a single “green build” assertion. Fast local
checks protect Rust and documented contracts; protected CI adds storage, packaging,
security and environment checks; upstream jobs compare a declared profile with
pinned native references; and acceptance records add exact-candidate human
sign-offs. A passing check is evidence for its stated scope, not production
approval or blanket Redis/Valkey compatibility.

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

| Target | Scope |
| --- | --- |
| `make fmt-check` | Verify `cargo fmt --all`. |
| `make lint` | All targets and features under Clippy with warnings denied. |
| `make test-unit` | One offline library-test pass. |
| `make dev-check` | Formatting, Clippy and one library-test pass. |
| `make test` | Cargo tests with `RILLCACHE_TEST_THREADS` set to `0`, `1` and `4`. |
| `make test-constrained` | Default TCP tests on one allowed Linux CPU when `taskset` is available. |
| `make test-async` | Opt-in Tokio server, readiness and transport-topology tests, plus a constrained run when available. |
| `make check` | Formatting, lint, worker modes, constrained tests and async tests. |
| `make ci` | `check`, release build, smoke tests and the core benchmark. |
| `make command-matrix` | Fresh-binary command and wire-behaviour matrix. |
| `make acceptance-check` | Acceptance registry validation, outstanding-signature reporting and checker regression tests. |

`make ci` is fast verification, not release acceptance. Its benchmark is a
store-level/core measurement and its smoke path is not an upstream or network
performance gate. Storage faults, restore, upgrade/rollback, containers and
native-client compatibility require their own environments.

Focused tests should accompany a behaviour change. `tests/command_matrix.rs`
starts the server in default, one-worker and four-worker modes and checks the
committed command and wire matrix. `tests/config_schema.rs` checks documented
defaults, file-before-CLI precedence, versioning, unknown keys and invalid values
through `--check-config` before a listener is bound. `tests/documentation.rs`
keeps onboarding, readiness, release-lifecycle and acceptance checks executable;
`tests/security_gate.rs` keeps excluded scripting, replication, cluster and module
surfaces as explicit refusals without changing data; and `tests/slo_contract.rs`
checks that the published SLO document remains linked to `ci/slo-v1.json` and its
durability floors.

The package forbids application `unsafe_code`; the dependency exceptions are not
a licence to bypass a test or optimisation control. For request and server
behaviour, use [request lifecycle](../architecture/request-lifecycle.md); for
storage faults and recovery drills, use [persistence and recovery](../storage/persistence-and-recovery.md).

## Upstream compatibility: required scope

`.github/workflows/upstream-compatibility.yml` runs on every pull request and by
manual dispatch. The build job first runs the lightweight Python harness tests,
then builds the locked candidate and fresh native references. It shares the exact
candidate, reference binaries and original upstream Tcl trees with downstream jobs
as a same-run artifact; build, matrix and suite evidence is retained on failure.
The bundle is not a substitute for checking the exact candidate head.

The workflow has distinct auxiliary matrices: the declared profile and client
matrices, replication-exclusion probes and ACL allow/deny scenarios. The profile
and client manifests can be validated offline with `--check`; executing them
starts fresh listeners and records row-level results, logs and failures. The
profile/client checks are prerequisites for the Tcl jobs, not optional green
subsets.

The required Tcl matrix selects `unit/type/string`, `unit/type/incr` and
`unit/keyspace` for each of Redis and Valkey. The keyspace run includes the
selected unchanged child files described by the repository scope (including set,
bitfield, scan, quit, geo and hash coverage); it does not turn those files into
additional top-level matrix rows. Each run executes the native control first and
then the same unchanged Tcl files, options and exclusions against a fresh
candidate over loopback TCP. Native results, candidate results, counts,
prerequisites, exclusions and unreached tests are preserved. Setup or native
control failure is visible evidence failure, not a compatibility pass.

The harness does not patch Tcl, proxy protocol frames, rewrite assertions or
silently remove a failing candidate test. Exclusions and normalisations are
versioned and symmetric where the profile requires them; they describe tested
scope rather than general Redis or Valkey support. A green workflow therefore
means only that this exact candidate passed the declared profile and selected
checks, with the documented exclusions and unreached results.

The optional `redis-py TLS diagnostic` is available only from manual dispatch
with its boolean enabled. It installs the pinned client wheel and checks native
TLS and endpoint identity; it is not a pull-request requirement and does not
replace the client matrix or create a production approval.

## Pins and reproducibility

`ci/upstream/pins.json` is authoritative for the compatibility toolchain: Rust
`1.100.0`, candidate build command, Redis `8.10.2`, Valkey `9.1.2`, their
revisions and archive SHA-256 values, native `MALLOC=libc`, `BUILD_TLS=no` and
`OPTIMIZATION=-O3` flags, the RESP2 load generator, and the action commit SHAs.
`prepare.py` checks the Rust toolchain and cross-file upstream pins before building;
source archives are checksum-verified on download and again before reuse. It
refuses to reuse an extracted compiled source tree and records source, binary and
Tcl hashes. These controls make evidence reproducible; they do not imply general
Redis or Valkey compatibility.

The candidate is built with the pinned locked offline release command. Native
servers, CLIs and the Redis benchmark are built from the verified original
archives with the pinned flags. Only source archives are cacheable; downstream
jobs consume the same-run bundle rather than an earlier run. Do not claim an
unseen architecture, TLS build, module build, native implementation suite or
unsupported upstream area from this evidence. See [compatibility and production
gaps](../boundaries/compatibility-and-production-gaps.md) for the boundary map.

## Performance is advisory evidence

`.github/workflows/upstream-performance.yml` is separate from compatibility. It
runs on a daily schedule and by manual dispatch; its default daily comparison and
manual diagnostic modes are advisory, not protected PR checks. They build and
measure their declared exact sources and retain raw measurements, environment
metadata and failures. Fixed-host studies and instrumented reactor captures are
specialised diagnostics, not a universal throughput or SLO claim.

Do not use a scheduled/manual benchmark to replace required local or offline
checks, protected contexts or exact-candidate acceptance. Interpret controlled
SLO thresholds through the repository SLO and capacity documents, not as a promise
for every deployment. The benchmark boundaries and recovery limitations belong in
[persistence and recovery](../storage/persistence-and-recovery.md), while security
acceptance and residual risk belong in [security and audit](../operations/security-and-audit.md).

## Protected delivery gates

A delivery review should identify the changed invariant, its focused test, the
required protected context covering its environment, and every remaining gap.
Protected checks are exact-head evidence and should be re-run after a head changes;
failed drills, losing benchmark cohorts and outstanding sign-offs remain visible.
The tracked gate inventory describes expected contexts but is not proof of live
GitHub enforcement. Inspect effective policy with:

```sh
python3 scripts/pr_gate_policy.py
python3 scripts/pr_gate_policy.py --live
```

Acceptance is separate from automation. The acceptance registry selects an exact
candidate SHA and records profile, security, performance, recovery and release
scopes; missing or withheld scopes are reported rather than silently treated as
approval. Security automation can validate structure and reproducible probes, but
cannot manufacture an independent reviewer signature. Release validation checks
versioning, notes, readiness limitations, compatibility, migration and rollback;
validation does not itself publish or declare production readiness.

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
does not replace protected checks, reviews, acceptance sign-offs or the documented
production gaps. For onboarding commands and the tested default path, see
[quickstart](../quickstart.md).
