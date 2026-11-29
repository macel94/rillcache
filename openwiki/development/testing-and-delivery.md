---
type: workflow
title: Testing and delivery
description: Local Rust and Python checks, focused integration and compatibility suites, protected pull-request gates, benchmark evidence and the contributor delivery contract for Rillcache.
tags: [testing, ci, benchmarks, compatibility, delivery, pull-requests]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T10:44:47.088Z
sources:
  - id: openwiki-source-d9332865c23c8b4a4c8af05d
    resource: repo://.github/pr-workflow-gates.json
  - id: openwiki-source-164e2da859b5277df81c7d94
    resource: repo://.github/workflows/ci.yml
  - id: openwiki-source-380a394a4ec8e02da4e26a7a
    resource: repo://.github/workflows/openwiki-freshness.yml
  - id: openwiki-source-bb116eaf4dabfeff99afa5ff
    resource: repo://.github/workflows/pr-multicpu-quality.yml
  - id: openwiki-source-b07692311eca9c3589d68fcb
    resource: repo://.github/workflows/upstream-compatibility.yml
  - id: openwiki-source-8037e2358a2c4f9b2c722a11
    resource: repo://AGENTS.md
  - id: openwiki-source-f317ee207e1653d2033c81a4
    resource: repo://CONTRIBUTING.md
  - id: openwiki-source-796a6be7cd7592c1844f8094
    resource: repo://docs/actions-gate-audit.md
  - id: openwiki-source-e600869a83d04cf90374b713
    resource: repo://docs/pr-quality-gate.md
  - id: openwiki-source-3989644b876c3ddd6e4b127e
    resource: repo://docs/upstream-ci.md
  - id: openwiki-source-012f2c78e3b1446dfc35803f
    resource: repo://Makefile
  - id: openwiki-source-ca5bb0c9dc5f4757dd1eeca3
    resource: repo://scripts/command_matrix.py
  - id: openwiki-source-09a820a7145b3cd5f8ae5126
    resource: repo://scripts/pr_gate_policy.py
  - id: openwiki-source-b55a21a31ede1b56cd31a6a6
    resource: repo://src/main.rs
  - id: openwiki-source-e7728f321a4d96d57770bdef
    resource: repo://tests/command_matrix.rs
  - id: openwiki-source-9dc64221d59fdfd32e9041ef
    resource: repo://tests/config_schema.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T10:44:47.088Z" }
---

# Testing and delivery

Rillcache separates fast local feedback from merge evidence. Local Cargo checks use
the pinned toolchain, `Cargo.lock` and vendored dependencies; the normal path is
`--locked --offline`. Hosted workflows add native reference builds, compatibility
matrices, container builds and performance measurements. A passing focused test is
evidence for one behaviour, not permission to merge.

## Local feedback ladder

```mermaid
flowchart TD
    edit["Edit a logical change"] --> dev["make dev-check"]
    dev --> test["make test"]
    test --> ci["make ci"]
    ci --> review["Open a ready pull request"]
    review --> gates["Protected CI and evidence gates"]
```

This diagram shows the intended progression from editing feedback to protected delivery.

```sh
export PATH="$HOME/.cargo/bin:$PATH"
make dev-check   # fmt-check, all-target Clippy and one library-test pass
make test        # all default worker modes and the TCP suite
make ci          # offline checks, smoke validation and core benchmark
```

The Make targets are intentionally distinct:

| Target | Scope |
| --- | --- |
| `make fmt` / `make fmt-check` | Apply or verify `cargo fmt --all` |
| `make lint` | All targets and features under Clippy with warnings denied |
| `make test-unit` | One offline library-test pass |
| `make dev-check` | `fmt-check`, `lint`, `test-unit` |
| `make test` | `RILLCACHE_TEST_THREADS=0`, `1` and `4`, each running the Cargo suite |
| `make test-constrained` | Default TCP server tests on one allowed CPU when Linux `taskset` is available; otherwise it reports that the affinity test is unavailable |
| `make test-async` | Opt-in Tokio server/network tests, readiness and transport topology; adds a one-CPU Tokio run when available |
| `make check` | Formatting, Clippy, the worker-mode suite, constrained test and async test |
| `make ci` | `check`, release build/smoke and the `core` benchmark |
| `make command-matrix` | Build binaries and compare the committed command matrix with a disposable server |

`make test` covers the proven default reactor; Tokio is opt-in (`--io-mode tokio`),
so it has a separate target. The constrained targets need Linux affinity support,
while the ordinary matrix remains portable. `make ci` is the same fast verification
invoked by the required `Tests and offline CI` job. The smoke test sends requests at
pipeline eight with four clients and also checks one- and four-worker variants,
validating replies rather than only process exit. The core benchmark is a
store-level benchmark, not a network performance gate.

Some checks are deliberately outside the offline path. `make test-storage-faults`
needs a bounded tmpfs and root or passwordless `sudo`; `restore-drill` builds the
release binaries and measures backup/restore behaviour. Container targets need a
container engine and network access. Native Redis/Valkey compatibility and the
comparative performance gates run in GitHub Actions, not as a local prerequisite.

## What the tests protect

- **Library and integration tests** cover parsing, data structures, expiry,
  accounting, eviction, journal replay, transactions, authentication, routing,
  ownership transitions and server behaviour over real RESP/TCP.
- **Focused contract tests** prevent documentation and runtime drift. The
  `command_matrix` integration test starts the server in default, one-worker and
  four-worker modes, then runs `scripts/command_matrix.py`; a companion check
  validates the matrix invariants offline. The `config_schema` test checks that
  documented defaults match `Config::default`, that overrides are merged before
  validation, and that invalid or future ordered configuration fails through the
  side-effect-free `--check-config` entrypoint.
- **Upstream profile and client checks** validate the versioned compatibility
  profile, pinned language clients and declared exclusions against fresh candidate
  listeners. They are distinct from the required Tcl contexts.
- **Tcl compatibility** runs original upstream files against pinned Redis and
  Valkey controls. Native control runs first; setup failures, candidate failures
  and zero executed assertions remain failures. The workflow also runs the
  declared profile, client, replication-exclusion and ACL auxiliary checks before
  the six required Tcl rows.
- **Policy and documentation checks** audit workflow inventory, gate identity,
  dependency/safety policy and source hygiene.

For a behaviour change, add a test that fails before the implementation and passes
after it. For performance work, record the mechanism, predicted effect, matched
baseline and rejection condition before measuring. A focused test does not establish
compatibility, production readiness or a performance win.

## Protected main and required checks

`main` is pull-request only: no direct or force pushes, deletion or administrator
bypass. Squash merging is the only merge method; the head must be up to date and
all review threads resolved. Required contexts must be produced by the GitHub
Actions integration, and configured code-owner review applies to CI, benchmark,
pin, safety and build-policy changes. Ordinary implementation PRs have no blanket
approving-review quota, and authors cannot approve their own PRs.

The repository tracks **14 app-pinned required contexts across six PR workflows**:

| Workflow | Required contexts |
| --- | --- |
| `ci.yml` | `Tests and offline CI` |
| `pr-quality.yml` | `Valkey performance gate` |
| `pr-multicpu-quality.yml` | `Valkey 4-CPU performance gate` |
| `container.yml` | `verify`, amd64 native build and arm64 native build |
| `upstream-compatibility.yml` | pinned tool build and six Redis/Valkey Tcl rows |
| `pr-branch-updater.yml` | `read-only-self-tests` |

`.github/pr-workflow-gates.json` is an inventory, not proof that GitHub is enforcing
it. Run `python3 scripts/pr_gate_policy.py` for the tracked policy and
`python3 scripts/pr_gate_policy.py --live` for bounded read-only ruleset checks.
GitHub may redact bypass actors; the checker reports that as `UNVERIFIED`, not as an
empty bypass list. The exact required contexts and effective controls are therefore
part of the live operator check.

## Performance evidence and limits

The original Valkey gate has 20 rows: PING, SET overwrite, GET hit, NX-existing
rejection and XX-existing overwrite, at inherited and one-logical-CPU server
profiles, with pipelines 1 and 16. It uses eight clients, 1,024 cyclic keys,
64-byte values, 1,000 warmup commands per client and three alternating repetitions.
Every Rillcache median must be strictly higher than pinned Valkey; ties, a slower
row, incomplete or corrupt evidence and a successful no-op fail the gate.

The independent four-CPU workflow uses the unchanged official `valkey-benchmark`,
eight connections, two generator threads, 1,024 random keys, 64-byte values, 8,000
warmups, seed 42, ten-second samples and five alternating repetitions. Both servers
receive the same first four allowed logical CPUs, and ten workload/pipeline rows run
as parallel matrix cohorts. The aggregation job reloads the raw evidence and fails
closed on missing, duplicate, mismatched or corrupt rows. A Valkey row passes only
when its whole-cohort Rillcache median is strictly above Valkey's and its
bootstrap interval excludes parity; an interval containing 1.0 is inconclusive and
is not a win. A resolved loss fails. The gate does not retry until green, choose a
favourite sample or remove a workload.

The same run records a **diagnostic** Rillcache-versus-Dragonfly comparison using
the same generator and ten rows. Dragonfly losses do not decide the required
context, but missing, partial or corrupt Dragonfly evidence still fails closed.
This must not be described as Valkey-versus-Dragonfly or as a universal performance
claim. Shared runners, small RESP2 values, cyclic/random key choices and fixed
workloads are measurement limits, not a production SLO; persistence, TLS, eviction,
large values, mixed TTLs and long-running failure modes need separate evidence.

Weekly `benchmarks.yml` refreshes benchmark reports and supports an optional manual
mixed-workload soak; it is not a PR gate. Daily/manual comparative studies are also
advisory. Preserve raw logs, hashes, environment and failed cohorts rather than
publishing only a summary.

## Compatibility workflow and environment

`upstream-compatibility.yml` is PR-triggered and manual. Its build job runs pinned
Python harness tests, installs native build prerequisites and Tcl, checksum-verifies
pinned archives, and shares exact same-run tools. The required matrix runs the
unchanged `unit/type/string`, `unit/type/incr` and `unit/keyspace` files for both
Redis and Valkey, with native control first. The keyspace context additionally
covers the unchanged set, bitfield, scan, quit and geo child files. It does not
patch upstream Tcl, proxy protocol frames or invent feedback for unsupported
features; exclusions are recorded and unobserved or partial results remain visible.

Local validation for this expensive workflow is limited to:

```sh
python3 -m unittest discover -s scripts/upstream -p 'test_*.py' -v
python3 scripts/upstream/profile_matrix.py --check
```

A hosted run needs Ubuntu, native compiler prerequisites, Tcl, checksum-pinned
archives and GitHub Actions artifacts. Inspect a completed run with
`gh run view RUN_ID --log` and `gh run download RUN_ID`; queued or cancelled runs
are not passes. The binary/client/profile artifacts and failure logs are retained
for investigation, but no local daemon, secret or third-party service is required.

## Delivery rules

1. Work on one branch and open a ready pull request; never commit to `main`.
2. Include complete behaviour, wiring and tests; do not substitute a plan or stub.
3. Run focused checks while editing, `make test` after a logical change and `make ci`
   before review. Mark only behaviour actually verified by tests as supported.
4. Preserve failed benchmark evidence. Do not omit a losing workload, lower a
   threshold, select the best sample or rerun an unchanged failed candidate until
   it passes.
5. Do not self-approve, disable gates or use administrator bypass. Required reviews,
   failed checks and conflicts remain visible blockers.
6. A workflow change becomes active only after its protected PR merges to `main`.
   If using protected auto-merge, pin it to the reviewed head with
   `gh pr merge <PR> --auto --squash --match-head-commit <SHA>` and verify the state.

The OpenWiki freshness workflow separately checks saved evidence on main pushes and
weekly, opening or updating a maintenance issue when a semantic refresh is needed;
it does not silently rewrite or re-sign claims.

For the broader compatibility boundary, see
[compatibility and production gaps](../boundaries/compatibility-and-production-gaps.md).
For persistence drills, see [persistence and recovery](../storage/persistence-and-recovery.md).
