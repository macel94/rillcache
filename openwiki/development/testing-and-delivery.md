---
type: workflow
title: Testing and delivery
description: Repository-specific guidance for selecting local checks, protected CI evidence, migration and runtime-mode coverage, advisory performance measurements and delivery acceptance without overstating production readiness.
tags: [testing, continuous-integration, migration, compatibility, benchmarks, release, security]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-01T20:41:26.228Z
sources:
  - id: openwiki-source-d9332865c23c8b4a4c8af05d
    resource: repo://.github/pr-workflow-gates.json
  - id: openwiki-source-ceeb2198548d67ca9caf06a8
    resource: repo://.github/workflows/advisory-comparisons.yml
  - id: openwiki-source-a1df48dc3e1e0da5b9487e78
    resource: repo://.github/workflows/benchmarks.yml
  - id: openwiki-source-164e2da859b5277df81c7d94
    resource: repo://.github/workflows/ci.yml
  - id: openwiki-source-d3da66ac58439053884e3d28
    resource: repo://.github/workflows/container.yml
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
  - id: openwiki-source-b5cb75f58b84021d06bb81f9
    resource: repo://docs/acceptance/owner-acceptance-v1.0.0.md
  - id: openwiki-source-c63c561f2a586773688cbde6
    resource: repo://docs/acceptance/package-visibility.md
  - id: openwiki-source-2ebd60ec7fcf22573068e5c5
    resource: repo://docs/acceptance/signoffs.tsv
  - id: openwiki-source-796a6be7cd7592c1844f8094
    resource: repo://docs/actions-gate-audit.md
  - id: openwiki-source-62efa77c0072f1d3ed3db38f
    resource: repo://docs/advisory-comparisons.md
  - id: openwiki-source-305ffd806180900c66f1a2a1
    resource: repo://docs/availability.md
  - id: openwiki-source-910e65f71a026772cdd38812
    resource: repo://docs/parallel-pr-delivery.md
  - id: openwiki-source-e600869a83d04cf90374b713
    resource: repo://docs/pr-quality-gate.md
  - id: openwiki-source-c23acd0ff2503357d054416d
    resource: repo://docs/production-readiness-gaps.md
  - id: openwiki-source-5f1fe7e7f1592897b27425c0
    resource: repo://docs/release-acceptance.md
  - id: openwiki-source-28994278bc6f0164d51a0632
    resource: repo://docs/release-licensing.md
  - id: openwiki-source-0459bddad56312b433da4cce
    resource: repo://docs/release-lifecycle.md
  - id: openwiki-source-fa043690383fe9ca182e8cdf
    resource: repo://docs/runbooks/single-node-recovery.md
  - id: openwiki-source-2e29c46aa9900102b40d2a9f
    resource: repo://docs/security/independent-review.md
  - id: openwiki-source-87b43b9ea0e6d6fda3d9563a
    resource: repo://docs/slo-and-capacity.md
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
  - id: openwiki-source-a8bebf0f03c812b0d5f9466c
    resource: repo://scripts/availability_drills.py
  - id: openwiki-source-fe3b2704e0fc84c0566a1b10
    resource: repo://scripts/check_acceptance.py
  - id: openwiki-source-6760eb9f106dfc3cb0d71d48
    resource: repo://scripts/check_availability_runbook.py
  - id: openwiki-source-1674f1ed58c7fa46540a227d
    resource: repo://scripts/check_package_visibility.py
  - id: openwiki-source-55c126a13f356d15861e44e8
    resource: repo://scripts/check_release_notes.py
  - id: openwiki-source-0aeec8340bbf1272cfe00cec
    resource: repo://scripts/check_slo_baseline.py
  - id: openwiki-source-ca5bb0c9dc5f4757dd1eeca3
    resource: repo://scripts/command_matrix.py
  - id: openwiki-source-dd2f779bd1f7e74e51653d2a
    resource: repo://scripts/controlled_run.py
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
  - id: openwiki-source-f8fad44bcc633bf18ae02d79
    resource: repo://scripts/test_check_availability_runbook.py
  - id: openwiki-source-419d3b1bf7b7b4d185cc6a16
    resource: repo://scripts/test_check_package_visibility.py
  - id: openwiki-source-ebb13e8651bc172b3440a446
    resource: repo://scripts/test_controlled_run.py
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
  - id: openwiki-source-2f9c767bcfca953553c05d19
    resource: repo://tests/durability_crash.rs
  - id: openwiki-source-e1b9a63022b9e84ddc8bdf84
    resource: repo://tests/durability_faults.rs
  - id: openwiki-source-4a20a701ca5a8f135e07d2be
    resource: repo://tests/migration.rs
  - id: openwiki-source-c9210d71e41208cc0892f414
    resource: repo://tests/model_suite.rs
  - id: openwiki-source-decd3d2436e24c1119cf9879
    resource: repo://tests/native_tls.rs
  - id: openwiki-source-8b1cf066d6cb019122f073f8
    resource: repo://tests/network_modes.rs
  - id: openwiki-source-e7135c9351944d256035411e
    resource: repo://tests/persistence.rs
  - id: openwiki-source-3e417a0d5d866383075e6dba
    resource: repo://tests/pr_policy.rs
  - id: openwiki-source-0bc71f0932833b3c08525798
    resource: repo://tests/protocol_fuzz.rs
  - id: openwiki-source-46f55b5544267461612a33c1
    resource: repo://tests/report_workflow.rs
  - id: openwiki-source-dd0f2e18f85f0b69b20826c3
    resource: repo://tests/security_gate.rs
  - id: openwiki-source-b6ada455759c2274aaf2834c
    resource: repo://tests/slo_contract.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-01T20:41:26.228Z" }
---

# Testing and delivery

Rillcache uses layered evidence. A local check answers an editing question; a
protected context answers a merge-policy question; a comparison or benchmark
bounds a measured workload; acceptance records human decisions; and the readiness
loop maintains outstanding work. None of these, alone or together, turns a green
build, package, benchmark or CI result into production approval.

The repository currently has two distinct delivery facts: the Rust crate declares
`publish = false`, while the container workflow can publish tested OCI images to
GHCR. The committed package-visibility record has an `unverified` row for `0.1.0`
and a `public-verified` row for `1.0.0`, including both platform digests, the
verifier, date and anonymous-pull method. Record validation and a published image
are still separate from maintainer acceptance, independent review and production
readiness.

## Evidence flow

```mermaid
flowchart LR
    change["Logical change"] --> local["Focused local checks"]
    local --> matrix["Full mode and contract tests"]
    matrix --> gates["Protected merge contexts"]
    gates --> drills["Storage, restore and upgrade drills"]
    drills --> candidate["Exact-candidate evidence"]
    candidate --> human["Acceptance sign-offs"]
    human --> publish["Release validation and publication"]
    publish --> gaps["Readiness gaps remain separately maintained"]
```

Caption: the flow separates evidence collection, human acceptance and release publication; it is not a production-readiness guarantee.

## Local checks and focused contracts

The editing ladder is deliberately explicit:

| Command | Scope and boundary |
| --- | --- |
| `make fmt-check` | Checks `cargo fmt --all`. |
| `make lint` | Runs locked, offline, all-target/all-feature Clippy with warnings denied. |
| `make test-unit` | One offline library-test pass; editing feedback only. |
| `make dev-check` | Formatting, Clippy and one library-test pass. |
| `make test` | Runs the Cargo graph with `RILLCACHE_TEST_THREADS=0`, `1` and `4`. |
| `make test-constrained` | Runs the default TCP server on one allowed Linux CPU when `taskset` is available; otherwise reports that affinity is unavailable and retains portable coverage. |
| `make test-async` | Opt-in Tokio server/readiness/transport suites and a one-CPU Tokio run when available. |
| `make check` | Formatting, lint, readiness-loop tests, the full matrix, constrained tests and Tokio tests. |
| `make ci` | `check`, release smoke (including thread modes) and the core benchmark; fast verification, not release acceptance. |
| `make command-matrix` | Builds a disposable binary and checks the documented command and wire-behaviour matrix. |
| `make acceptance-check` | Validates the acceptance registry, reports outstanding scopes and runs checker regressions. |
| `make advisory-test` | Offline tests of advisory case selection, refusal, provenance and rendering. |
| `make advisory-compare` | Opt-in comparison of the candidate with pinned references; outside merge gates and release acceptance. |

The Makefile also exposes `test-storage-faults` and `restore-drill`; these require
specialised conditions and are not hidden inside ordinary `make test`. The default
worker matrix is the proven reactor path, while Tokio is opt-in. The dependency
policy forbids application `unsafe` code and the crate enables `unsafe_code =
"forbid"`; this does not remove the need for runtime or failure drills.

Focused tests preserve boundaries rather than merely increasing count. The
configuration suite checks documented defaults, precedence, unknown keys and
invalid values before binding. The standalone binary handles `--check-config`
first, validates the merged file and CLI options without starting a server, and
only otherwise dispatches to healthcheck or `run_server`; this is the entrypoint
contract exercised by `tests/config_schema.rs`, not evidence that every runtime
configuration is production-safe. `tests/security_gate.rs` preserves explicit
refusals for scripting, replication/failover, cluster and module surfaces across
`None`, one-worker and four-worker server configurations. `tests/command_matrix.rs`
replays the documented command and wire-behaviour matrix in those worker modes.
`tests/slo_contract.rs` checks the published SLO and durability floors.
`tests/report_workflow.rs` keeps benchmark inference separate from repository
write access. It checks that compare and review jobs are read-only, that only the
trusted publication job has repository write permission, and that publication
creates a report pull request rather than writing `main`. `tests/documentation.rs`
runs the readiness, advisory, gate-scope, release-notes and acceptance-registry
controls in the Rust test graph. Its SLO test invokes
`scripts/check_slo_baseline.py` and its offline regression suite, so the
repository checks both the documentation and the checker rather than treating a
benchmark result as acceptance.

### Behavioural proof by test family

The integration tests are deliberately narrower than a compatibility claim. They
prove selected invariants at the boundary where a contributor can reproduce them:

- `tests/model_suite.rs` applies a seeded sequence of `SET`, `GET`, `DEL`,
  `APPEND`, `EXPIRE`, `PERSIST` and `EXISTS` operations to a live TCP server and
  a small model, checking observable state after each step in the default, one-
  and four-worker modes. The printed seed and operation history make a failure
  replayable; the model covers this corpus, not every command or timing
  interleaving.
- `tests/protocol_fuzz.rs` uses deterministic xorshift inputs to exercise binary
  RESP frames, every fragmentation boundary, pipelines, random bytes and tight
  frame/bulk/argument limits. It asserts that valid frames round-trip, incomplete
  prefixes do not dispatch, and malformed input neither panics nor executes more
  than once. This is a bounded parser/property corpus, not coverage of all
  adversarial inputs.
- `tests/native_tls.rs` runs TLS 1.3 and explicitly rejects TLS 1.2, checks
  plaintext remains available, fragmented TLS pipelines preserve reply order,
  SNI selects the intended certificate, mTLS and certificate-to-ACL mapping are
  enforced, and handshake/idle deadlines, reload atomicity, CRL and OCSP failure
  behaviour are bounded. The fixtures and selected worker modes make these
  protocol and security contracts reproducible; they do not constitute an
  independent security review.
- `tests/durability_crash.rs` starts the real binary, kills it without a graceful
  flush and verifies acknowledged-write recovery for `appendfsync always`, the
  contiguous recovered prefix for `everysec`, and `WAITAOF` acknowledgements for
  `no` and `everysec`. It is process-crash evidence on the same host; it does not
  prove power-loss, device-failure or filesystem-corruption recovery.
- `tests/command_matrix.rs` starts fresh servers in the default, one- and
  four-worker modes, then runs `scripts/command_matrix.py` against the documented
  absent-command and wire-behaviour matrix and its offline invariants. A matrix
  pass therefore protects the documented compatibility boundary rather than
  proving complete Redis compatibility.
- `tests/pr_policy.rs` is a policy test, not application behaviour: it checks
  that the tracked rules and workflows retain required contexts, exact-head and
  read-only boundaries, four-CPU gate ingredients, and the branch-updater/report
  publication restrictions. It cannot prove that GitHub's live settings match;
  use `python3 scripts/pr_gate_policy.py --live` where permissions allow.

`tests/model_suite.rs`, `tests/protocol_fuzz.rs`, `tests/native_tls.rs` and
`tests/durability_crash.rs` are valuable focused filters during editing, but a
focused pass never replaces `make test`, `make ci`, the required performance
contexts, or the protected compatibility and container checks. Keep failing
seeds, raw protocol/crash output and benchmark losses: failed evidence is part of
the delivery record, not a reason to rerun until green.

### SLO-evidence proof path

The SLO page separates three kinds of statement: the thresholds in
`ci/slo-v1.json` are **stated targets**; a controlled run produces **measured
observations**; and a cohort is **validated evidence** only when its recording
conditions and documentation pass the checker. The committed profile is
explicitly not independently accepted, and the current shared-host cohort is
marked unvalidated because contention produced a 2.5× throughput spread. A
passing run of the helper or a passing objective check therefore does not imply
production readiness.

```mermaid
flowchart TD
    targets["ci/slo-v1.json targets"] --> runner["controlled_run.py"]
    runner --> observations["Cohort measurements"]
    observations --> metadata["Host metadata and round spread"]
    metadata --> checker["check_slo_baseline.py"]
    checker --> contract["Rust SLO and documentation contract"]
    contract --> evidence["Validated evidence for this cohort"]
    checker --> limits["Unvalidated or rejected evidence"]
```

Caption: the proof path turns a controlled run into bounded evidence only after objective and recording contracts pass; it does not grant production approval.

`python3 scripts/controlled_run.py --binary target/release/rillcache --json`
pins the server and generator to separate CPUs, runs the mixed GET/SET/HSET/XADD
workload for three rounds by default, records per-round operations, latency and
errors, then records restart readiness and resident memory. It also runs the
`durability-everysec` and `memory-bound` cohorts unless those options are skipped.
The JSON includes the binary and toolchain identity, CPU model, pinned CPUs,
kernel, processor count, one-minute load average, cohort medians and min/median/
max plus max/min spread. The helper compares the default cohort's medians with
all six objective keys and returns non-zero for a failed objective; that is a
measurement result, not a release gate.

`check_slo_baseline.py` loads every objective key from `ci/slo-v1.json`, requires
committed `docs/benchmark-reports/slo-baseline-*.json` reports to contain the
required environment fields and the `default`, `durability-everysec` and
`memory-bound` cohorts with medians and spread, and requires the documentation to
name each objective and link each report. A report with load average at least
1.0 remains explicitly unvalidated. It also permits no committed cohort when the
page says the objectives are unvalidated. `scripts/test_controlled_run.py`
regresses spread calculation (including zero), and checks that the runner's
objective-key set matches the checker.

The Rust contracts reinforce the same boundary. `tests/slo_contract.rs` requires
the published targets, unvalidated status, load-average wording and controlled
runner/checker links, and checks that the durability-floor keys and all six
objective keys remain in `ci/slo-v1.json`. `tests/documentation.rs` runs the
checker and its Python regression suite inside the documentation test graph.
These checks prevent overstated or drifting evidence; they do not execute the
controlled workload and do not convert measured observations into production
acceptance.

### Grounded claims

- **Targets are not observations:** `ci/slo-v1.json#L1-L23` defines the six
  objective keys and durability floors; `docs/slo-and-capacity.md#L1-L18`
  labels the profile as stated and unvalidated.
- **The runner records a cohort, not a verdict:**
  `scripts/controlled_run.py#L202-L325` pins server and generator CPUs, records
  environment metadata, cohort medians and spread, and returns failed objective
  checks; `scripts/test_controlled_run.py#L16-L56` covers spread and objective-key
  alignment.
- **The checker enforces the evidence shape:**
  `scripts/check_slo_baseline.py#L20-L89` requires objective keys, environment
  metadata, the three cohort names, medians, spread and documentation links;
  `tests/documentation.rs#L570-L602` runs it and its regression suite.
- **The Rust contract prevents documentation drift:**
  `tests/slo_contract.rs#L7-L61` requires the target, unvalidated-status,
  load-average, cohort-link, durability-floor and objective-key text.

### Migration boundary

`tests/migration.rs` is an offline end-to-end contract for the
`rillcache-migrate import` entrypoint. It imports RESP/AOF command streams with
strings, binary values, hashes, lists, sets, sorted sets, TTLs and transaction
wrappers, then starts the server against the produced directory and checks the
result through TCP. A second case verifies checkpoint resume from a previously
verified prefix. The negative cases are as important as the happy path: reads,
admin/database-wide commands and non-zero database selection are rejected, and a
changed input prefix fails its checkpoint CRC. This establishes migration
fidelity and refusal boundaries; it is not proof of arbitrary AOF compatibility
or safe production cutover.

### Current runtime-mode boundary

`tests/network_modes.rs` runs the same protocol and lifecycle scenarios across
the default Mio reactor, explicit one- and four-worker modes, and opt-in Tokio.
It covers fragmented and pipelined RESP with isolated errors, blocked list and
Pub/Sub progress, bounded shutdown, dynamic ACL key checks and atomic SORT
behaviour, plus per-user connection caps and slot release. The mode matrix is
therefore evidence that these selected behaviours hold across the declared
execution modes, not a claim that every command or workload is equivalent in
every mode. `make test` covers the default reactor's worker matrix; `make test-async` is the explicit Tokio path.

### Persistence and recovery boundary

`tests/persistence.rs` exercises journal replay after restart for multiple data
types, TTL and stream/group state, partial-tail recovery, visible corruption
failure, in-place mutation/watch semantics and background rewrite recovery. It
also verifies that journalling is off by default and that invalid journal
configuration is rejected. These are focused state and lifecycle contracts;
they do not replace the separate crash-kill, bounded-tmpfs fault, restore or
upgrade/rollback drills.

Failure evidence is deliberately more specific than a passing suite. The
crash tests kill the real process and check the acknowledged-prefix and
`WAITAOF` recovery contracts; the Linux fault drill uses a real bounded tmpfs to
exercise `ENOSPC`, short writes and rewrite failure. `durability_faults` is
intentionally outside the normal matrix: without `RILLCACHE_MOUNT_FAULTS=1` it
reports `SKIP`, but with that variable set a mount failure is a test failure.
CI enables the variable, runs `make test-storage-faults`, and retains the fault
artefact even when the job fails. These tests do not cover device-level `EIO`,
power loss, block rotation or filesystem corruption.

## Availability, recovery and runbook contracts

The availability contract is a bounded single-node statement, not an SLO or a
failover design. It requires a local `fsync`-honouring volume, one writer per
data directory, a restart supervisor, health routing and verified off-host
archives. Recovery is either journal replay on the same volume or restoration of
the newest verified archive; there is no promotion, election, fencing or
cross-host reconciliation. The runbook makes the same boundary executable with
pinned image digests, revision labels, ownership checks, health probes and
abort conditions. See [the availability contract](../../docs/availability.md) and
[the single-node recovery runbook](../../docs/runbooks/single-node-recovery.md).

`tests/documentation.rs` runs the offline runbook checker through the Rust test
graph. `scripts/check_availability_runbook.py` parses server and backup flags,
compares the documented `appendfsync` policies with the journal implementation,
checks that every drill in the contract exists in
`scripts/availability_drills.py`, and resolves local links. Its regression tests
also prove that an invented flag, renamed drill, removed fsync policy or broken
link is rejected. This is a drift contract, not execution of every operational
dependency.

`python3 scripts/availability_drills.py` runs the real binary in disposable
directories. The matrix covers orderly restart, `SIGKILL` under `always`,
`everysec` and `no`, a torn journal tail, refusal of a live backup, refusal to
overwrite an occupied restore destination, and verified-archive host-loss
restore. An optional `published-image-crash-rto` case checks an exact container
digest, its revision label, same-volume restart and archive restore. Results
carry binary checksums, host metadata, measured times and an explicit
`does_not_prove` explanation; a drill failure is non-zero. `SKIP` is not a pass:
it records a missing privilege or tool and contributes no evidence to a
readiness claim.

A same-host `SIGKILL` is deliberately limited evidence. It can establish the
`appendfsync always` acknowledged-write check and the contiguous-prefix property
for `everysec`/`no`, but it retains the page cache and therefore cannot establish
the host-loss or power-loss window. The contract also does not claim that
`everysec`'s approximate one-second loss bound was measured by that drill. The
bounded-tmpfs tests establish real `ENOSPC` and short-write behaviour only; they
do not turn into device, power-loss or filesystem-corruption evidence.

```mermaid
flowchart TD
    source["Rust tests and operator scripts"] --> contract["Documentation and runbook contract checks"]
    contract --> drill["Candidate availability and recovery drills"]
    drill --> evidence["Retained exact-candidate evidence"]
    evidence --> readiness["Readiness and delivery review"]
    skip["SKIP or unavailable privilege"] --> boundary["No pass and no readiness proof"]
    drill --> skip
    evidence --> boundary
```

Caption: focused tests verify selected behaviour, contract checks prevent documentation drift, and drills supply candidate-specific operational evidence without making unavailable or host-loss scenarios appear passed.

## Protected merge contexts

`.github/pr-workflow-gates.json` is an inventory, not proof that GitHub currently
enforces the policy. Its PR-triggered surface covers offline CI, the Valkey
performance contexts, container verification and both native builds, the pinned
Redis/Valkey compatibility build and six Tcl rows, plus their declared dependent
matrices and policy self-tests. Scheduled studies, publication jobs and manual
diagnostics are explicitly outside that inventory. Use
`python3 scripts/pr_gate_policy.py` and, where permissions allow,
`python3 scripts/pr_gate_policy.py --live` to inspect effective protection.

The ordinary Valkey gate is a narrow, strict comparison: fixed PING/SET/GET and
conditional-SET workloads, pipelines 1 and 16, fixed clients/keyspace/payload,
three alternating repetitions and validated native replies. Every one of its 20
conditions must beat pinned Valkey; incomplete, corrupt, mismatched or losing
evidence fails. The separate four-CPU gate uses the unchanged official
`valkey-benchmark`, ten-second samples and five alternating repetitions. A Valkey
row is a pass only when its median beats Valkey and its bootstrap interval excludes
parity; an interval containing parity is inconclusive, not a win, and a resolved
loss fails. Its Dragonfly comparison is diagnostic, not a required merge win.
These are merge policies for selected workloads, not broad compatibility or
production SLOs.

```mermaid
flowchart TD
    inventory["Tracked gate inventory"] --> live["Live protection inspection"]
    live --> required["Required PR contexts"]
    required --> result["Scoped merge result"]
    result --> boundary["No automatic production approval"]
```

Caption: the inventory and live inspection establish merge-policy evidence; neither is a release sign-off.

## CI drills and artefact boundaries

The CI workflow runs three prerequisites before `Tests and offline CI`: bounded
real storage-fault tests, an isolated backup/restore drill, and an exact old/new
upgrade, downgrade, failed-upgrade and rollback drill. Their evidence is retained
even on failure. The verification job then runs `make ci`; only successful
non-pull-request `main` runs package Linux binaries and checksums. Benchmark smoke
output and packages are retained evidence, not release authorisation.

The container workflow is a separate delivery lane. Its `verify` job repeats the
offline checks, each native `amd64` and `arm64` build runs container smoke tests,
SBOM generation and evidence export, and `publish` consumes only those exact
artifacts. It pushes SHA-labelled platform images and an OCI index, signs
provenance and platform SBOMs, then `public-pull` uses an empty Docker
configuration to require anonymous pulls and verify attestations. This proves the
tested image and its registry evidence for that run; it does not by itself make a
GHCR package public or authorise a release.

```mermaid
sequenceDiagram
    participant CI as CI workflow
    participant Drills as Fault, restore and upgrade drills
    participant Verify as Tests and offline CI
    participant Package as Tested package
    participant Review as Acceptance review
    CI->>Drills: Run prerequisite drills
    Drills-->>Verify: Pass or fail with retained evidence
    Verify->>Verify: Run make ci
    Verify-->>Package: Package eligible main result
    Package-->>Review: Provide scoped evidence only
    Review-->>CI: Human decision remains separate
```

Caption: CI orders drills before verification and packaging, but the package still requires separate acceptance review.

## Pinned compatibility and performance lanes

The pull-request/manual upstream compatibility workflow first runs lightweight
harness tests and builds checksum-verified pinned candidate and native tools. It
shares the exact binaries and original Tcl trees within that run. Profile,
language-client, replication-exclusion and ACL matrices run before six selected
Redis/Valkey Tcl rows (string, incr and keyspace). Each Tcl row runs native control
first, then the unchanged suite against a fresh candidate over TCP; setup or
native-control failure is evidence failure. The optional `redis-py TLS` job is a
manual diagnostic, not a PR context. This is exact-candidate declared-scope
evidence, not general Redis or Valkey approval.

The scheduled/manual upstream-performance lane and the scheduled/manual benchmark
lane retain raw measurements, environment metadata and failures for diagnostics,
including fixed-host, matched-baseline and instrumented studies. They are advisory
and cannot replace protected contexts or acceptance. Do not document generated
benchmark output, vendor sources or target contents as repository facts.

## Advisory comparisons

`.github/workflows/advisory-comparisons.yml` is manual-dispatch only and never a PR
check, required context or release-acceptance step. It selects `collections`,
`mixed` and optionally `deployment` cases, with default three rotated rounds of
five seconds, on `ubuntu-24.04`; it records commit, runner shape, tool versions
and binary digests, and uploads a separate evidence artefact for 90 days.

`make advisory-compare` builds the candidate and pinned Redis/Valkey references and
writes the selected report outside the normal CI graph. Collections cover hash,
list, set, sorted-set and stream operations; mixed covers GET/SET/EXPIRE/MULTI/EXEC;
deployment covers TLS/authentication and `appendfsync` modes. This remains a
selected corpus, not complete command coverage or a production performance claim.

The harness accepts group names or exact case IDs and rejects empty or unknown
selection. Matched setup, rotated rounds and a median/range are recorded. Missing
capabilities become `not-comparable`, absent binaries become `not-run`, and
protocol/state/recovery errors or incomplete rounds become `invalid`. Only rows
with the same comparability key are ranked. Provenance includes versions,
digests, configuration, generator and runner identity. Invalid or partial runs
are refused and return non-zero; `scripts/test_advisory_comparison.py` and
`tests/documentation.rs` keep these negative controls offline.

```mermaid
sequenceDiagram
    participant User as Manual dispatch or local user
    participant Harness as Advisory harness
    participant Engines as Candidate and pinned engines
    participant Evidence as Separate comparison artefact
    User->>Harness: Select cases, rounds and duration
    Harness->>Engines: Matched setup and rotated rounds
    Engines-->>Harness: Valid, invalid or not-comparable rows
    Harness->>Evidence: Record provenance and bounded result
    Evidence-->>User: Inspect this run only
```

Caption: advisory comparisons preserve comparability and refusal decisions without feeding merge or release approval.

## Repository freshness and evidence maintenance

OpenWiki freshness is a repository check, not a content-generation shortcut. The
`openwiki-freshness` workflow runs on pushes to `main` and on its weekly schedule;
it installs the pinned OpenWiki resolver, tests the audit fixtures, then checks
every grounded Claim and source reference against the checked-out source head.
Stale findings open or update an issue and are not silently re-signed; a clean
run closes the issue. This page should therefore be refreshed when source claims
change, rather than treating an old green visualisation or generated timestamp as
current evidence.

## Acceptance, readiness and release publication

Acceptance is a human decision recorded by machine-checkable evidence. The five
scopes are `profile`, `security`, `performance`, `recovery` and `release`. A signed
row needs the exact full candidate SHA, named reviewer, evidence, review-scope
statement, ISO date and valid findings; `unassigned` and `withheld` rows remain
visible and do not count. Security may be accepted by a maintainer or independent
reviewer, but maintainer acceptance is not independent review. CI, PR approvals
and automated output support the review; they do not manufacture it.

`make acceptance-check` runs ordinary registry validation, `--outstanding` and
checker regressions. `--require-all` rejects unassigned/withheld scopes;
`--candidate` requires all scopes for that exact SHA and rejects stale or duplicate
rows. `--outstanding` is reporting, not authorisation. The checker and
`scripts/test_check_acceptance.py` fail closed on malformed rows, missing evidence,
open findings and omitted human review fields. The committed sign-off registry
still contains historical-candidate rows and `unassigned` security,
performance and recovery scopes; the separate v1.0.0 owner record closes findings
by maintainer decision. Do not treat either document as an independent review or
as proof that a new candidate has all five exact-SHA sign-offs.

Package visibility is checked independently. `scripts/check_package_visibility.py --check`
requires one well-formed row for every version in `CHANGELOG.md`, but allows
`unverified`; `--require-public` additionally requires `public-verified`, two
SHA-256 platform digests, a verifier, an ISO date and a method. The current record
therefore accepts the `0.1.0` row in ordinary record mode, while `1.0.0` satisfies
the stricter recorded-public shape. The release cutter invokes that stricter mode
only with `--publish`; `--verify-remote` additionally queries GHCR through
authenticated `gh` and requires the selected record row already to be
`public-verified`. The workflow's `public-pull` job uses an empty Docker
configuration for the actual anonymous pull and then verifies attestations; this
is remote registry evidence, not a package-visibility record update. The exact
record and fail-closed release boundary are regression-tested by
`tests/documentation.rs` and `scripts/test_check_package_visibility.py`.

`scripts/production_readiness.py --check --check-evidence` validates the canonical
nine-area inventory, status line, ordering, entry-point links and cited evidence
paths. Its normal report distinguishes open P0/P1 blockers and explicitly says
that it does not authorise a release. The canonical checklist currently states
**PRODUCTION READY** for its declared profile, while retaining exclusions and
limits such as the absence of independent third-party review and the
non-reproducible container rebuild boundary. That status is a recorded readiness
claim, not an unrestricted Redis-compatibility claim and not a substitute for the
release owner's exact-candidate acceptance and publication gates.

The release cutter validates the version, release notes, support window,
compatibility, migration/rollback notes, changelog and open-P0 limitations. A
stable candidate additionally needs a production-ready checklist, all five exact-
candidate acceptance scopes and a clean checkout. `--publish` adds public package
visibility and reproducible-clean-rebuild checks, then requires `main`, a new tag,
`origin/main` identity and the release-owner publication path. Validation without
`--publish` does not tag; publication is not allowed to convert acceptance evidence
into a blanket compatibility or production claim.

```mermaid
stateDiagram-v2
    [*] --> Evidence
    Evidence --> Candidate: exact head and release contract
    Candidate --> Accepted: five human scopes signed
    Candidate --> Blocked: readiness or acceptance gap
    Accepted --> PublishValidation: cutter checks publication gates
    PublishValidation --> Published: release owner publishes
    PublishValidation --> Blocked: visibility, rebuild or identity failure
    Blocked --> Evidence: new evidence or reviewed decision
    Published --> [*]
```

Caption: release publication is a gated lifecycle after evidence and human acceptance; readiness blockers remain explicit.

## Readiness-loop maintenance

The Pi controller is operational tooling only. The root oneshot service is invoked
by a ten-minute systemd timer. It verifies the pinned tmux pane and process
identity, waits for an idle completed turn, fingerprints `main`, open pull requests
and open issues, and suppresses repeated waiting prompts for an hour unless the
external state changes or a heartbeat is due. It does not merge, sign, bypass
protection or produce independent acceptance evidence. A pause marker and failed
identity/idle checks cause a safe skip.

For onboarding and the tested default path, see [quickstart](../quickstart.md).
Storage and recovery boundaries are described in [persistence and recovery](../storage/persistence-and-recovery.md), while compatibility and production
exclusions are collected in [compatibility and production gaps](../boundaries/compatibility-and-production-gaps.md).
