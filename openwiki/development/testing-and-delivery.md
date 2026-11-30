---
type: workflow
title: Testing and delivery
description: How Rillcache turns focused Rust and native integration tests, scripts, acceptance checks, benchmark evidence, security review probes and protected pull requests into scoped change evidence.
tags: [testing, continuous-integration, benchmarks, release, pull-requests, security]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-30T08:08:42.578Z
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
  - id: openwiki-source-8037e2358a2c4f9b2c722a11
    resource: repo://AGENTS.md
  - id: openwiki-source-651d1fb6c9e49916a916ab51
    resource: repo://Cargo.toml
  - id: openwiki-source-4fa3524567a5716d4731b072
    resource: repo://ci/slo-v1.json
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
generated: { by: "openwiki/0.9.0", at: "2026-11-30T08:08:42.578Z" }
---

# Testing and delivery

Rillcache uses layered evidence rather than a single “green build” claim. Focused
checks give fast feedback; the offline suite, native compatibility jobs, storage
drills and packaging checks protect defined contracts; benchmark and SLO jobs
measure bounded scenarios; and candidate acceptance adds human sign-off. None of
these, individually or together, is a blanket production-readiness claim.

## Validation flow

```mermaid
flowchart LR
    change["Make one logical change"] --> focused["Run focused Rust or script tests"]
    focused --> local["make dev-check and make test"]
    local --> ci["make ci and review contract drift"]
    ci --> pr["Open a ready pull request"]
    pr --> gates["Protected checks and reviews"]
    gates --> candidate["Candidate acceptance"]
    candidate --> release["Validate release or publish"]
```

This flow shows ordering, not a guarantee that any check is currently passing.

### Local feedback

All Cargo checks use the repository lockfile and offline mode:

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
| `make test` | The Cargo suite with `RILLCACHE_TEST_THREADS` set to `0`, `1` and `4`. |
| `make test-constrained` | Default TCP tests on one allowed Linux CPU when `taskset` is available; otherwise reports that the affinity run is unavailable. |
| `make test-async` | Opt-in Tokio server, readiness and transport-topology tests, plus a constrained run when available. |
| `make check` | Formatting, lint, all worker modes, constrained tests and async tests. |
| `make ci` | `check`, release build, reply-validated smoke tests and the core benchmark. |
| `make command-matrix` | Fresh-binary command and wire-behaviour matrix. |
| `make acceptance-check` | Acceptance registry validation, outstanding-signature reporting and checker regression tests. |

`make ci` is fast verification, not release acceptance. Its benchmark is a
store-level/core measurement and its smoke path is not the network performance
gate. Storage faults, restore, upgrade/rollback, containers and native client
compatibility require their own environments and jobs.

## Focused contracts that matter

A behaviour change should add or update a focused unit or wire-level test before
requesting review. The command-matrix integration test starts real servers in
default, one-worker and four-worker modes and compares the advertised commands and
wire replies with the committed matrix. Configuration tests cover documented
defaults, file-before-CLI precedence, `--check-config`, versioning, unknown keys
and invalid values without binding a listener.

Documentation and policy are executable contracts:

- `tests/documentation.rs` runs documentation, readiness, release-lifecycle and
  acceptance checks, including `scripts/check_acceptance.py` and
  `scripts/security_review.py`.
- `scripts/check_acceptance.py` checks the tab-separated registry and findings log.
  Signed rows require a named reviewer, full 40-character candidate SHA, evidence,
  review-scope statement, ISO date and closed referenced findings. `--require-all`
  rejects missing, `unassigned` or `withheld` scopes; `--candidate <SHA>` selects
  the exact candidate, implies release mode and rejects duplicate scopes.
  `--outstanding` is deliberately a successful report of missing decisions, not
  proof that they exist. The checker’s regression script exercises malformed rows,
  stale candidates, missing evidence, open findings and both permitted security
  reviewer routes.
- `scripts/security_review.py --check` validates the security-review registry:
  every threat has controls, residual risk and existing evidence; findings have
  valid status and tracking or closure/retest evidence; and sign-off records are
  structurally honest. The independent record may remain `outstanding`; this is
  not the same thing as an independent review having happened. Run
  `python3 scripts/test_security_review.py` for its negative controls.
- The readiness checker and release-note checker validate the published inventory,
  limitations, compatibility, migration, rollback and support-window links. They
  report gaps; they do not authorise a release.

Useful focused commands are:

```sh
python3 scripts/test_check_acceptance.py
python3 scripts/security_review.py --check
python3 scripts/test_security_review.py
python3 scripts/production_readiness.py --check --check-evidence
python3 scripts/test_production_readiness.py
python3 -m unittest scripts.test_check_release_notes -v
```

The application remains unsafe-free: `unsafe_code = "forbid"` applies package-wide
and crate roots repeat the prohibition. The reviewed dependency exceptions are
rustls, Tokio/Mio for safe networking and `core_affinity`; application FFI, native
extensions, build scripts and unapproved exceptions are not a way to make a test
or optimisation pass.

## Native, storage and compatibility evidence

The required CI graph runs three stronger-than-offline probes before `Tests and
offline CI`: a bounded tmpfs ENOSPC/short-write/rewrite-fault test, an isolated
backup/restore drill, and an exact old/new upgrade, failed-upgrade and rollback
drill. Their outputs are retained on failure as well as success. They still do not
prove power-loss, device-level, cross-platform or production-environment behaviour.

Upstream compatibility is declared-profile evidence rather than an inference from
Rust tests. The workflow builds pinned native reference tools and runs the command,
ACL, client and selected Tcl matrices; native-control and setup failures count.
Container verification and both native amd64/arm64 builds are separate required
contexts. Optional diagnostics and scheduled comparisons do not substitute for
these gates.

## Protected pull requests

`main` is PR-only. The required policy includes `Tests and offline CI`,
`Valkey performance gate`, `Valkey 4-CPU performance gate`, container verification
and native builds, every declared Tcl matrix member, and PR-policy self-tests.
The tracked inventory in `.github/pr-workflow-gates.json` describes the expected
contexts, but is not proof of live GitHub enforcement. Check the effective ruleset
with:

```sh
python3 scripts/pr_gate_policy.py
python3 scripts/pr_gate_policy.py --live
```

Direct and force pushes, deletion and administrator bypass are disallowed; the
head must be current, review threads resolved and merge is squash-only. Workflow,
policy, benchmark and safety changes require configured code-owner review. Never
omit a losing case, lower a threshold, reuse historical evidence or rerun an
unchanged candidate until it is favourable. A changed head needs fresh checks.

The required CI job runs `make ci`, retains benchmark-smoke evidence and packages
successful main builds with checksums. A package is a tested artefact, not proof of
production readiness. Normal workflows use read-only permissions and do not retain
checkout credentials; privileged branch reconciliation runs only from trusted
`main`.

## Benchmark and SLO boundaries

The ordinary Valkey PR gate is comparative and exact: five workloads (PING, SET
overwrite, GET hit, NX-existing rejection and XX-existing overwrite), pipelines 1
and 16, fixed clients/keys/value size, alternating native servers and three
repetitions. Rillcache must have a strictly higher median in all 20 conditions.
Missing, corrupt, duplicate, mismatched or incomplete evidence fails closed, and
raw results, losses and environment are retained. This is shared-runner merge
policy, not a stable-hardware SLO or universal performance claim.

The separate four-CPU gate uses the unchanged official `valkey-benchmark`, equal
logical-CPU budgets and ten Valkey workload/pipeline comparisons. Five repetitions
and deterministic bootstrap intervals classify rows as pass, inconclusive or
resolved loss; a resolved loss fails, while inconclusive evidence is not counted
as a win. Its Dragonfly comparison is diagnostic only. The original 20-row gate is
not replaced or weakened.

`ci/slo-v1.json` defines a controlled single-tenant envelope: at least 800
operations/second, p50 at most 5 ms, p99 at most 150 ms, zero errors, restart at
most 2 seconds and RSS at most 268435456 bytes, with separate durability floors.
`scripts/durability_measure.py --check-floors` measures matched AOF-off baselines
and fails on a floor violation. These are controlled evidence thresholds, not an
SLO for every deployment.

## Security and candidate acceptance

The security-review charter is an external hand-off contract, not an automated
approval. It defines threat-model scope, controls, findings, residual risk and
reviewer records. Automated probes and CI can demonstrate reproducible project
evidence; they cannot create an independent signature. A maintainer security
acceptance must remain labelled as maintainer acceptance.

A stable candidate needs five exact-SHA acceptance scopes: profile, security,
performance, recovery and release. Findings must be closed with disposition and
retest evidence before a signed row can reference them. `scripts/cut-release.sh`
validates versioning, release notes, readiness limitations and, for stable
versions, those five exact candidate scopes. Validation does not tag or publish;
`--publish` additionally requires a clean reproducible rebuild, public package
visibility and an exact `main` head. Human identity and judgement are outside the
structural checker.

## Branch freshness and delivery evidence

```mermaid
sequenceDiagram
    participant Main as Protected main
    participant Updater as Trusted updater
    participant API as GitHub API
    participant Checks as Required checks
    Main->>Updater: Trigger push, schedule or workflow completion
    Updater->>API: List eligible same-repository PRs
    Updater->>API: Compare current main and PR head SHAs
    API-->>Updater: Current, ahead, behind or diverged
    Updater->>API: Update at most one stale branch
    API-->>Updater: New head or conflict
    Updater->>Checks: Reconcile exact-head workflow results
    Checks-->>Updater: Pass, fail, pending or approval-held
    Updater-->>Main: Retain per-PR outcome evidence
```

The updater’s read-only self-tests run on PRs. Its privileged reconciliation runs
only from trusted `main`, excludes forks and malformed identities, never consumes
PR artefacts or merges, and updates at most one branch per pass. It freezes and
rechecks SHAs, matches immutable run `head_sha`, branch and workflow path, and
keeps failures, races and timeouts visible. It does not alter reviews,
protection, labels or auto-merge. Its pagination, observation and artefact
retention limits are operational bounds, not acceptance guarantees.

A disciplined delivery review therefore asks: which invariant changed, which
focused test owns it, which required context covers the environment, and what
limitations remain? Keep losing cohorts, failed drills and outstanding sign-offs
visible. A workflow change is active only after its protected PR merges to `main`.

For compatibility boundaries, see [compatibility and production gaps](../boundaries/compatibility-and-production-gaps.md). For recovery drills, see [persistence and recovery](../storage/persistence-and-recovery.md). For operational security, see [security and audit](../operations/security-and-audit.md).
