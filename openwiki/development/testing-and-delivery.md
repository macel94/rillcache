---
type: workflow
title: Testing and delivery
description: Current local, CI and release workflow for Rillcache, including benchmark and SLO evidence gates, documentation and acceptance checks, and protected pull-request branch reconciliation.
tags: [testing, continuous-integration, benchmarks, release, pull-requests, SLO]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-30T00:39:10.817Z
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
  - id: openwiki-source-a940a1d796e3291af6f12314
    resource: repo://scripts/test_check_acceptance.py
  - id: openwiki-source-a5f3190cc60ab94a8c1b8e8d
    resource: repo://scripts/test_durability_measure.py
  - id: openwiki-source-f446ca9e5160e3d10de9ed70
    resource: repo://scripts/test_production_readiness.py
  - id: openwiki-source-fbea6da3c7a1f443806e4955
    resource: repo://scripts/test_security_review_probe.py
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
generated: { by: "openwiki/0.9.0", at: "2026-11-30T00:39:10.817Z" }
---

# Testing and delivery

Rillcache uses layered evidence rather than a single “green build” claim. Local
checks provide fast feedback; protected CI verifies behaviour, compatibility,
storage drills and packaging; benchmark and SLO checks measure bounded scenarios;
and release acceptance adds candidate-specific human sign-off. None of those
measurements, alone or together, is proof of production readiness.

## From a local change to protected delivery

```mermaid
flowchart LR
    edit["Edit one logical change"] --> focused["Run focused tests"]
    focused --> local["make dev-check and make test"]
    local --> ci["make ci and review documentation"]
    ci --> pr["Open ready pull request"]
    pr --> protected["Protected checks and reviews"]
    protected --> merge["Squash merge to main"]
    merge --> release["Candidate acceptance and release gates"]
```

This flow shows the repository path from local feedback to a release candidate; a
measurement or check is evidence for its defined scope, not a production approval.

### Local feedback ladder

```sh
export PATH="$HOME/.cargo/bin:$PATH"
make dev-check
make test
make ci
```

The Make targets have deliberately different scopes:

| Target | What it checks |
| --- | --- |
| `make fmt` / `make fmt-check` | Apply or verify `cargo fmt --all`. |
| `make lint` | All targets and features under Clippy with warnings denied. |
| `make test-unit` | One offline library-test pass. |
| `make dev-check` | Formatting, Clippy and one library-test pass. |
| `make test` | The Cargo suite under worker modes `0`, `1` and `4`. |
| `make test-constrained` | Default TCP server tests on one allowed CPU when Linux `taskset` is available; otherwise it reports that the affinity test is unavailable. |
| `make test-async` | Opt-in Tokio server/network, readiness and transport-topology tests, with a one-CPU run when available. |
| `make check` | Formatting, Clippy, the worker-mode suite, constrained tests and async tests. |
| `make ci` | `check`, release build/smoke checks and the core benchmark. |
| `make command-matrix` | Real binaries against the committed command and wire-behaviour matrix. |
| `make acceptance-check` | Acceptance-registry validation, outstanding-signature reporting and checker regression tests. |

`make ci` is the fast verification used by the required CI job. Its smoke path
checks replies with multiple clients and worker variants; the core benchmark is a
store-level measurement, not a network performance gate. Storage-fault tests,
backup/restore drills, container checks and native compatibility runs need their
specific environments and are not silently substituted by an offline local run.

## Focused contracts and documentation checks

The command-matrix integration test starts real servers in default, one-worker and
four-worker modes, then compares the advertised command surface and wire replies
with the committed matrix. A separate offline check validates matrix invariants.

The configuration-schema test is the startup contract. It compares documented
defaults with `Config::default`, merges file options before later CLI overrides,
and exercises `--check-config` without binding a listener. Versioned, misplaced,
unknown and invalid settings fail the check; the test also records that an
unversioned file remains accepted for compatibility.

Documentation is tested as part of delivery, not treated as decoration:

- `tests/documentation.rs` runs onboarding, readiness, release-lifecycle and
  acceptance checks and verifies the public entry points link the canonical
  readiness inventory.
- `scripts/production_readiness.py --check --check-evidence` is the executable
  integrity check for the nine-area readiness inventory: it validates the status,
  item ordering, entry-point links and cited evidence paths. Its report separates
  open P0/P1 blockers from follow-ups and explicitly does **not** authorise a
  release; `scripts/test_production_readiness.py` tests the checker itself.
- `scripts/check_acceptance.py` validates the tab-separated registry and findings
  log. A signed row needs a named reviewer, full candidate SHA, evidence,
  review-scope statement, valid date and closed referenced findings. Security may
  be signed only by an independent reviewer. Plain validation checks row and
  findings integrity; `--require-all` additionally rejects missing, `unassigned`
  or `withheld` scopes, while `--candidate <full SHA>` implies that release mode,
  selects only rows for that exact candidate and rejects duplicate scopes. The
  `--outstanding` report exits successfully while listing each missing scope and
  required reviewer kind; `--request` is also read-only and emits an editable
  packet, including the candidate, evidence, finding status and human-supplied
  reviewer fields. The security scope accepts either a named maintainer or an
  independent reviewer; maintainer acceptance must not be described as independent
  review.
- `scripts/check_release_notes.py` ensures every version in `CHANGELOG.md` links
  existing notes with compatibility, migration, rollback, support-window,
  limitations and verification sections. It keeps current limitations aligned
  with the readiness checklist and requires the upgrade and restore drills.
- `tests/slo_contract.rs` checks that the published SLO page and machine-readable
  contract remain linked, including the durability floors and controlled-host
  runner.

Run the focused controls directly when editing these contracts:

```sh
python3 scripts/production_readiness.py --check --check-evidence
python3 scripts/test_production_readiness.py
python3 scripts/test_check_acceptance.py
python3 -m unittest scripts.test_check_release_notes -v
python3 scripts/test_durability_measure.py
```

`tests/documentation.rs` runs the acceptance regression in the required CI graph,
not only from an operator shell. `scripts/test_check_acceptance.py` deliberately
exercises both valid and failing cases: open scopes pass ordinary validation but
fail `--require-all`; a maintainer- or independent-signed security row still
fails when security findings are open, while missing evidence, a shortened
candidate, placeholder reviewer, non-ISO date, absent review scope, unknown
finding, duplicate scope and missing closed-finding retest are rejected. Its
release-cutter fixtures also prove that unsigned, stale, unready or dirty stable
candidates cannot pass, while an exact accepted candidate validates without
tagging; both permitted security reviewer routes are exercised. These are
negative controls for the checker and release wrapper, not evidence that the
repository is production ready.

## Security-review probes and boundaries

The independent-review charter is an optional external hand-off contract, not
an in-repository security approval. It defines the threat-model scope and fourteen
penetration cases across authentication, authorisation, TLS/SNI, parsing, slow
readers, memory, journal integrity, audit custody, supply chain and excluded
features. An independent reviewer records a candidate-specific verdict, findings,
retest evidence and signature; the project may also record a separately labelled
maintainer acceptance in the release registry. A green project test, CI status,
merge approval or maintainer comment cannot create an independent signature.

`scripts/security_review_probe.py --binary target/release/rillcache` is the
reproducible evidence generator for the reviewer. It runs twelve disposable-server
cases (including extra admission, ACL, TLS/SNI, subscriber and journal
configurations), reports two prerequisite-dependent cases as `SKIP` with their
missing prerequisites, prints a case-keyed table and can write JSON with `--json`;
an absent binary fails closed. Each runnable case is recorded as `pass` or `fail`,
and an unexpected socket/process/value error is converted into a `fail` detail
rather than crashing the review run; the process returns non-zero if any case
fails. Its output is explicitly project evidence for re-execution, never the
independent verdict. Use `--dry-run` to inspect the complete runnable/skipped plan,
and run the offline controls with:

```sh
python3 scripts/test_security_review_probe.py
python3 scripts/security_review_probe.py --dry-run
python3 scripts/security_review_probe.py --binary target/release/rillcache
```

`tests/security_gate.rs` is a separate regression tripwire: for default, one- and
four-worker servers it checks that scripting, replication/failover, cluster and
module commands fail explicitly and leave existing state untouched. It protects
the excluded-feature boundary; it is not a penetration test and does not replace
independent review. Treat readiness and compatibility boundaries as scoped
limitations rather than production claims; see
[compatibility and production gaps](../boundaries/compatibility-and-production-gaps.md).

## Compatibility and failure probes

Compatibility is tested against declared references and clients, not inferred from
passing the Rust suite. The upstream workflow first runs its lightweight harness
unit tests, then builds the pinned candidate and native reference tools from
validated source archives. Its profile matrix checks every declared command row,
exclusion and client row on the candidate and both pinned references; its language
client matrix runs the pinned redis-py, node-redis and go-redis cases. Separate
jobs check that pinned Redis/Valkey replicas do not link to the standalone binary,
exercise the ACL allow/deny matrix, and run the selected Tcl string, increment and
keyspace suites with native controls before the identical candidate suite. Each
matrix preserves per-row results, logs and failures as run artefacts. The optional
redis-py TLS job is a diagnostic workflow-dispatch path, not a pull-request gate.

Use the offline matrix validators before spending time on native builds, then treat
an upstream pass as evidence for its pinned profile and client versions only:

```sh
python3 scripts/upstream/profile_matrix.py --check
python3 scripts/upstream/client_matrix.py --check
python3 -m unittest discover -s scripts/upstream -p 'test_*.py' -v
```

Storage and lifecycle probes have similarly explicit failure boundaries. The
required CI graph runs a real tmpfs ENOSPC/short-write/rewrite-fault test, an
isolated backup/restore drill, and an exact old/new upgrade, failed-upgrade and
rollback drill before `make ci`; their outputs are retained even when a job fails.
These drills are stronger than an offline unit run but still do not establish
power-loss, device-level, cross-platform or production-environment behaviour.

## CI evidence and protected checks

The required CI workflow runs storage-fault, isolated restore and upgrade/rollback
drills before `Tests and offline CI`. That final job runs `make ci`, packages
successful main builds, and retains benchmark-smoke evidence. The drills preserve
failure evidence as well as successful results; a packaged binary is a tested
artifact, not a production-readiness statement.

### What merge gates do and do not prove

The required contexts are merge-quality checks with declared scope. `Tests and
offline CI` proves the workspace, offline execution modes, dependency audit and
documentation checks; the Valkey gates prove only their pinned shared-runner
cohorts; container jobs prove build and in-image verification on their tested
platforms; and the selected Tcl jobs prove only their named Redis or Valkey test
files. The gate-scope inventory is checked so every required context has a
property it proves and an explicit limitation. No merge-gate combination proves
production readiness, controlled-host SLOs, durability, a complete compatibility
profile or human security and candidate acceptance. Those missing properties are
release evidence, not green-build implications.

Protected `main` accepts pull requests only: direct and force pushes, deletion and
administrator bypass are disallowed; squash is the merge method, the head must be
current, review threads must be resolved, and configured policy changes require
code-owner review. Required contexts are produced by the GitHub Actions app. The
tracked workflow inventory is not itself proof of live enforcement:

```sh
python3 scripts/pr_gate_policy.py
python3 scripts/pr_gate_policy.py --live
```

The live mode performs bounded read-only ruleset checks. Redacted bypass actors are
reported as `UNVERIFIED`, not as an empty bypass list. Review the actual run and
check identities before treating a protected result as evidence.

## Benchmark and SLO evidence gates

The PR benchmark gates are comparative tests with explicit limits, not universal
performance claims. The Valkey gate measures 20 fixed workload/profile conditions
and requires every Rillcache median to be strictly higher than its pinned Valkey
control. It freezes the PR base and head, checks candidate behaviour before timing,
uses the protected base harness and preserves raw evidence even when the gate
fails. The independent four-CPU workflow uses unchanged `valkey-benchmark`, equal
CPU budgets, fixed clients, keys, values, warmups, samples and alternating runs;
missing, duplicate, mismatched or corrupt evidence fails closed. A bootstrap
interval containing parity is inconclusive, while a resolved loss fails. Its
Dragonfly comparison is diagnostic and does not decide the required Valkey result.

The weekly `benchmarks.yml` workflow refreshes comparative evidence, measures the
journal durability floors and can run an optional manual mixed-workload soak. It is
not a pull-request gate. Do not select a favourable sample, omit a losing workload
or rerun an unchanged failed candidate until it passes. Preserve the source
revision, environment, raw evidence and failed cohorts for review; fixed
shared-runner workloads do not cover persistence, TLS, eviction, large values,
mixed TTLs or long-running failure modes.

`ci/slo-v1.json` is the machine-readable contract for a dedicated single-tenant
host: minimum 800 operations/second, p50 at most 5 ms, p99 at most 150 ms, zero
errors, restart at most 2 seconds and RSS at most 268435456 bytes. Its durability
regression floors are fractions of the matched AOF-off baseline: `no` 0.40,
`everysec` 0.40 and `always` 0.03. `scripts/durability_measure.py --check-floors`
measures each policy with a matched `set` workload, samples PING latency before and
during rewrite, and fails when a floor is violated. These are controlled evidence
thresholds for their stated envelope, not an SLO for every production deployment
and not proof that the system is production ready.

## Candidate acceptance and release

A merge gate is not release acceptance. `docs/release-acceptance.md` defines five
candidate scopes: compatibility profile, security, performance, recovery and
release. Each stable candidate needs one signed registry row for the exact full
commit SHA. The security scope may be accepted by a named maintainer or an
independent reviewer, but maintainer acceptance is not independent review; an
`unassigned` or `withheld` row keeps the gap visible and never counts as accepted.
Findings must be closed with disposition and retest evidence before a signed row
can reference them.

`scripts/cut-release.sh` validates the package version, release notes, changelog,
readiness limitations and (for stable versions) the exact candidate's five signed
scopes. With `--publish`, it additionally requires recorded public package
visibility and a reproducible clean rebuild, then insists the candidate is on
`main` and still matches `origin/main` before tagging. The release lifecycle keeps
versioning, support, migration and rollback policy separate from experimental
`0.x` limitations. Use validation without publishing first:

```sh
scripts/cut-release.sh --version 0.1.0
scripts/cut-release.sh --version 1.0.0 --acceptance-registry /path/to/signoffs.tsv
```

A release note must state the compatibility profile, migration and rollback
position, support window and accepted limitations. The release cutter's structural
checks do not verify a person's identity and cannot replace human review or, when
that route is used, independent security review.

Release evidence also includes distribution obligations, not just a tag. The
published licensing record states BSD 3-Clause package metadata, requires `LICENSE`
and `container/notices/` to travel with source and binary distributions, and
records the reviewed vendored/runtime notices. It is a review record rather than
legal advice: adding or upgrading a dependency requires repeating that inventory,
and the experimental container remains explicitly not production ready.

## Protected branch updates

Branch freshness is maintained by the hosted updater, not a local daemon. It runs
read-only self-tests on pull requests; its privileged reconciliation runs only from
trusted `main`, checks out `main` without checkout credentials and never consumes PR
artifacts or merges. It considers open same-repository pull requests targeting
`main`, including drafts, but excludes forks, malformed identities and other
repositories.

```mermaid
sequenceDiagram
    participant Main as Protected main
    participant Updater as Branch updater
    participant GitHub as GitHub API
    participant Checks as Required checks
    Main->>Updater: Trigger push, schedule or workflow completion
    Updater->>GitHub: List and validate open PR identities
    Updater->>GitHub: Compare frozen main and head SHAs
    GitHub-->>Updater: Current, ahead, behind or diverged
    Updater->>GitHub: Update at most one stale branch with expected head
    GitHub-->>Updater: Observe new head or report conflict
    Updater->>Checks: Reconcile exact-head runs and required check identities
    Checks-->>Updater: Pass, fail, pending or approval-held
    Updater-->>Main: Retain summary and per-PR evidence
```

This sequence shows local-to-protected branch reconciliation and its evidence boundary.

The updater freezes and rechecks the current `main` and PR head before calling
GitHub's branch-update API; it never pushes or force-pushes. A pass performs at
most one successful refresh, so each new head is re-gated without stampeding CI.
Conflicts, races, timeouts and API errors remain visible. It matches workflow runs
by immutable run `head_sha`, branch and workflow path, and accepts only the exact
required GitHub Actions checks. A genuine exact-head failure remains sticky and is
not retried until the owner changes the source; cancelled or superseded runs are
not verdicts.

The workflow definition is checked against protected `main` before privileged
dispatch or approval. Approval-held `pull_request` runs are approved only after
that identity check; workflow-dispatch evidence alone does not satisfy the PR merge
box. The updater does not alter reviews, protection, labels, auto-merge or merge
strategy. Its 1,000-PR pagination bound, 90-second update observation and 90-day
outcome artifact are operational limits, not acceptance guarantees.

## Delivery discipline and evidence review

1. Work on one branch and open a ready pull request; never commit directly to
   `main`.
2. Add a regression test before or with a behaviour change, and run the focused
   contract that owns the changed invariant.
3. Run `make test` after a logical change and `make ci` before review; check
   documentation and release-note drift when contracts change.
4. Treat benchmark, SLO, compatibility, readiness and acceptance outputs as
   scoped evidence. State their workload, candidate and limits rather than calling
   them production proof.
5. Keep failures, losing cohorts and unresolved sign-offs visible. Do not weaken a
   threshold, omit a workload, self-approve or use administrator bypass.
6. A workflow change becomes active only after its protected PR merges to `main`.

The OpenWiki freshness workflow checks saved evidence on main pushes and weekly and
opens or updates a maintenance issue when a semantic refresh is needed; it does not
silently rewrite or re-sign claims.

For the broader boundary, see [compatibility and production gaps](../boundaries/compatibility-and-production-gaps.md).
For operational signals, see [observability and health](../operations/observability-and-health.md).
For recovery drills, see [persistence and recovery](../storage/persistence-and-recovery.md).
