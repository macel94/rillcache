---
type: workflow
title: Testing and delivery
description: Repository-specific proof and delivery workflow for lane classification, acceptance validation, pinned comparisons and disposable pilot-host evidence, with explicit boundaries on what each check proves.
tags: [testing, continuous-integration, acceptance, benchmarks, delivery, security]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T03:14:40.287Z
sources:
  - id: openwiki-source-d9332865c23c8b4a4c8af05d
    resource: repo://.github/pr-workflow-gates.json
  - id: openwiki-source-b6c17b83ab773985589883f6
    resource: repo://.github/workflows/pilot-benchmark.yml
  - id: openwiki-source-8037e2358a2c4f9b2c722a11
    resource: repo://AGENTS.md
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
  - id: openwiki-source-929906c602c605dbe1985b84
    resource: repo://docs/pilot-benchmark-host.md
  - id: openwiki-source-c23acd0ff2503357d054416d
    resource: repo://docs/production-readiness-gaps.md
  - id: openwiki-source-012f2c78e3b1446dfc35803f
    resource: repo://Makefile
  - id: openwiki-source-a8bebf0f03c812b0d5f9466c
    resource: repo://scripts/availability_drills.py
  - id: openwiki-source-fe3b2704e0fc84c0566a1b10
    resource: repo://scripts/check_acceptance.py
  - id: openwiki-source-1da3c3666683b4276c68f6ff
    resource: repo://scripts/lane_check.py
  - id: openwiki-source-7f85b81d10a090802da0489a
    resource: repo://scripts/pilot_host.py
  - id: openwiki-source-a940a1d796e3291af6f12314
    resource: repo://scripts/test_check_acceptance.py
  - id: openwiki-source-ef8292ab5964f6c76fc323b6
    resource: repo://scripts/test_pilot_host.py
  - id: openwiki-source-6379d286f608c9f7e3ff7e87
    resource: repo://tests/documentation.rs
  - id: openwiki-source-2f9c767bcfca953553c05d19
    resource: repo://tests/durability_crash.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T03:14:40.287Z" }
---

# Testing and delivery

Rillcache separates editing feedback, merge gates, comparisons, pilot evidence and
human acceptance. A green check is evidence for its declared scope; it is not a
production-readiness decision. In particular, do not infer readiness from a
passing test, a sign-off row, a benchmark result or a disposable-host run.
Historical passes cannot be reused, losing cases must not be hidden, and a run
must not be repeated merely until it becomes green.

For the command and client scope exercised by the compatibility and benchmark
lanes, see [compatibility and production gaps](../boundaries/compatibility-and-production-gaps.md).
This page describes the evidence workflow rather than duplicating that matrix.

## Evidence lanes

```mermaid
flowchart TD
    edit["Changed files"] --> lane["lane_check advisory classification"]
    lane --> focused["Focused local checks"]
    focused --> full["make test or make ci"]
    full --> gates["Protected PR gates"]
    gates --> compare["Pinned daily or advisory comparison"]
    compare --> pilot["Optional disposable pilot evidence"]
    gates --> accept["Exact-candidate human acceptance"]
    pilot --> accept
    accept --> release["Release-owner delivery decision"]
    release --> boundary["Readiness limits remain explicit"]
```

Caption: checks supply scoped evidence in sequence; none of the automated lanes grants production approval.

| Lane | Entry point | What it establishes | What it does not establish |
| --- | --- | --- | --- |
| Local advisory | `python3 scripts/lane_check.py` | Classifies changed paths and exposes shared or unowned surfaces before review. | A merge requirement, code correctness or ownership approval. |
| Local contracts | `make dev-check`, focused Cargo tests and `make test` | Reproducible editing and behaviour feedback across selected modes. | Complete compatibility, operational safety or release acceptance. |
| Protected merge | `Tests and offline CI`, `Valkey performance gate`, `Valkey 4-CPU performance gate` and the other contexts in `.github/pr-workflow-gates.json` | The exact PR head satisfies the repository's declared merge policy. | A broad support promise, an SLO, independent review or production approval. |
| Daily comparison | The pinned daily workflow and `ci/daily-pins.json` | A time-bounded comparison against the committed daily references. | A merge gate or a claim that the references are supported in production. |
| Pilot | `python3 scripts/pilot_host.py` and `ci/pilot-host-cloud-init.yaml` | Candidate-specific measurements with recorded host, toolchain and failure evidence. | Portable absolute performance, power-loss proof or production readiness. |
| Acceptance | `make acceptance-check` and exact-candidate sign-off validation | Registry and reviewer invariants, plus recorded human decisions. | Independent review when the reviewer is a maintainer, or acceptance of a different SHA. |

## Lane classification is advisory

`scripts/lane_check.py` compares the merge base with the working tree and groups
paths using its explicit `LANE_PATTERNS`. The `tooling` lane includes scripts,
CI, `Makefile`, `ci/daily-pins.json`, `ci/pilot-host-cloud-init.yaml` and the
compatibility-matrix documentation; cross-cutting files are reported as the
`surface` lane and paths matching no rule are `unowned`. The report is useful for
finding accidental spill from a feature lane.

Use the human or machine-readable report as appropriate:

```sh
python3 scripts/lane_check.py
python3 scripts/lane_check.py --json
python3 scripts/lane_check.py --strict
python3 scripts/lane_check.py --allow-shared
```

`--strict` returns failure for shared or unowned edits, while `--allow-shared`
allows an intentional surface-lane change. This remains a local advisory: it is
not wired into required CI and cannot replace review, tests or the protected
merge policy. Its regressions are offline-tested by `scripts/test_lane_check.py`.
Declare an intentional shared-surface change in the PR rather than disguising it
as a feature-lane edit.

## Local validation ladder

During editing, run the narrowest relevant check, then widen it after the logical
change is complete:

```sh
make fmt-check
make lint
make dev-check
make test
make check
make ci
```

`make dev-check` runs formatting, locked offline all-target Clippy and one library
pass. `make test` runs the Cargo graph with `RILLCACHE_TEST_THREADS=0`, `1` and
`4`; `make check` adds readiness-loop, constrained and opt-in Tokio coverage.
`make ci` adds release smoke and the core benchmark. `make command-matrix`
replays the documented command and wire-behaviour matrix against a disposable
binary. `make acceptance-check` validates the registry, reports outstanding
scopes and runs checker regressions.

These targets are filters and contracts, not interchangeable delivery evidence.
The focused suites cover selected invariants: `tests/model_suite.rs` compares a
seeded operation sequence with a model; `tests/protocol_fuzz.rs` bounds parser
and fragmentation cases; `tests/network_modes.rs` covers declared reactor and
Tokio scenarios; and `tests/durability_crash.rs` checks process-crash recovery.
Their limits matter: none proves all commands, all timings, power loss, device
failure or a complete security review. Preserve failing seeds, logs and raw
outputs; a failure is evidence, not a prompt to rerun until green.

## Protected merge gates and pinned comparisons

The repository policy requires an up-to-date PR head and the protected
`Tests and offline CI`, `Valkey performance gate` and `Valkey 4-CPU performance
gate`. The full required-context inventory is
`.github/pr-workflow-gates.json`; use `python3 scripts/pr_gate_policy.py --live`
where permissions permit to inspect live protection rather than assuming the
tracked inventory is active. `CONTRIBUTING.md` and `AGENTS.md` prohibit direct
pushes, administrator bypass, omitted losing cases, threshold relaxation and
historical-pass reuse.

The Valkey gates are scoped benchmark policies, not general compatibility or
production SLOs. They require the declared workload and all rows to remain
visible; ties, losses, invalid evidence and incomplete runs block the gate. The
four-CPU lane uses the unchanged official benchmark and its own comparison. A
passing gate says only that this candidate met that protected workload policy on
that run.

`ci/daily-pins.json` pins Dragonfly 2.0.2, Garnet 2.2.5, the private .NET runtime
10.0.14 and SDK 10.0.404 with URLs and hashes. These references belong to daily
or pilot comparisons, not application runtime dependencies. The compatibility
matrix records that Dragonfly, Garnet and the .NET references are daily-only and
that `dotnet_sdk` is pilot-only. A pin makes input provenance reproducible; it
does not make a comparison a merge gate or turn a vendor result into support.

## Acceptance and sign-off evidence

Acceptance is a human decision constrained by machine validation. The registry
`docs/acceptance/signoffs.tsv` has five scopes: `profile`, `security`,
`performance`, `recovery` and `release`. A signed row must identify the full
40-character candidate SHA, a named reviewer and reviewer kind, evidence,
review-scope text, ISO date and valid findings. `unassigned` and `withheld` rows
remain visible and do not count. Maintainer acceptance is not independent
review.

The checker `scripts/check_acceptance.py` fails closed on malformed rows, missing
evidence, open or unknown findings, missing review fields and invalid candidate
SHAs. Ordinary validation is distinct from release validation:

```sh
make acceptance-check
python3 scripts/check_acceptance.py --outstanding
python3 scripts/check_acceptance.py --require-all
python3 scripts/check_acceptance.py --candidate <full-candidate-sha>
```

`--outstanding` reports gaps and is not authorisation. `--require-all` rejects
unassigned or withheld scopes. `--candidate` requires all five scopes for that
exact SHA and rejects stale or duplicate rows. The committed registry contains
historical rows and currently visible unassigned historical scopes; that is not
evidence that a new candidate has five sign-offs. The separate readiness
checklist records declared-profile limits and does not replace exact-candidate
acceptance or independent review.

```mermaid
stateDiagram-v2
    [*] --> Evidence
    Evidence --> Candidate: exact SHA and valid evidence
    Candidate --> Review: checker passes
    Candidate --> Blocked: missing, stale or open evidence
    Review --> Accepted: human scope signed
    Review --> Blocked: unassigned or withheld
    Accepted --> ReleaseDecision: all five scopes for candidate
    ReleaseDecision --> [*]
```

Caption: the registry records a candidate-specific human decision; automated validation only enforces its shape and invariants.

## Disposable pilot-host execution

The pilot is deliberately separate from protected merge gates. The manual
`.github/workflows/pilot-benchmark.yml` workflow is `workflow_dispatch` only and
uploads the evidence as an artefact; it is never a merge gate. Its driver
`scripts/pilot_host.py` rents one labelled dedicated-CPU host, renders
`ci/pilot-host-cloud-init.yaml`, waits for `/var/lib/pilot/DONE`, collects
`/var/lib/pilot/evidence` with `rsync`, and destroys the host. `--dry-run` renders
without contacting the provider; `cleanup --label ...` removes labelled leftovers
after a client failure.

Token secrecy is an invariant: `HCLOUD_TOKEN` is read from the environment or a
file and supplied to the `hcloud` child through that child process's environment,
never as a command-line argument or cloud-init content. The rendered recipe
contains no credential. After a host has been created, the driver destroys it on
success, failed completion and evidence-collection failure by default.
`--keep-on-failure` is the explicit billing-risk exception: it keeps a failed host
and prints the deletion command. A failed create has no host to destroy.

The client deadline is `--max-lifetime` minus one minute. Independently, cloud-init
schedules `shutdown -h +<max-lifetime>` when the host is initialised, including if
the recipe never starts. On normal or failed recipe exit, its trap writes the
numeric status to `/var/lib/pilot/EXIT` and touches `/var/lib/pilot/DONE`; the
client then collects the evidence before its normal destruction path. If the host
powers off before `DONE`, the driver reports that boundary and stops waiting. A
collection error is a failure, not a successful pilot, but the default cleanup
still runs. These boundaries leave the retained logs, exit status and partial
results available when collection succeeds.

The cloud-init recipe records CPU, kernel, memory, governor and process metadata,
checks out the requested commit, verifies the pinned .NET SDK hash, builds the
candidate and references, records binary checksums, and runs either the gate
profile, the daily matrix profile or both. Its evidence is exact-candidate
measurement on one hosted VM: it does not prove bare-metal performance,
portability, power-loss recovery, compatibility beyond the declared scope or
production readiness. `scripts/test_pilot_host.py` tests token handling,
complete rendering, command secrecy and success, failure, cleanup, collection
failure, powered-off-host and lifetime behaviour without contacting the provider.

```mermaid
sequenceDiagram
    participant Driver as pilot_host.py
    participant Cloud as Cloud provider
    participant Host as Disposable host
    participant Store as Retained evidence
    Driver->>Cloud: Create labelled host with rendered cloud-init
    Cloud-->>Host: Boot and schedule shutdown timer
    Host->>Host: Run recipe and trap writes EXIT and DONE
    Driver->>Host: Poll DONE until client deadline
    Driver->>Store: Collect evidence with rsync
    Driver->>Cloud: Destroy host by default
```

Caption: the client waits to its deadline, collects evidence after DONE and then destroys the labelled host unless the explicit billing-risk exception is selected.

## What the repository checks in CI

`tests/documentation.rs` runs documentation and checker regressions in the Rust
test graph, including the acceptance controls and readiness contracts. This
prevents documentation/checker drift; it does not execute the hosted pilot or
create human sign-offs. The workflow artefacts for fault, restore, upgrade and
benchmark jobs are candidate evidence and must be retained on failure. A `SKIP`,
missing privilege or unavailable tool is not a pass and contributes no readiness
proof.

Before review, preserve the exact candidate SHA, command, pin files, host metadata,
raw measurements, failed rows and exit status. For a release, combine protected
merge evidence with exact-candidate acceptance, release validation and an
explicit review of the limits collected in [compatibility and production gaps](../boundaries/compatibility-and-production-gaps.md).
Never collapse those distinct facts into “tests passed, therefore production
ready”.

## Grounded claims

- **Lane classification is advisory:** `repo://scripts/lane_check.py#L1-L14`,
  `repo://scripts/lane_check.py#L181-L239` and
  `repo://docs/parallel-work-lanes.md#L96-L108` define the classifier, its
  shared/unowned handling and its local-only strict mode; regression coverage is
  `repo://scripts/test_lane_check.py#L31-L95`.
- **The local ladder has explicit boundaries:** `repo://Makefile#L35-L104` defines
  `dev-check`, the worker matrix, constrained/Tokio paths and `ci`; focused
  behaviour limits are exercised by `repo://tests/model_suite.rs`,
  `repo://tests/protocol_fuzz.rs` and `repo://tests/durability_crash.rs`.
- **Acceptance is fail-closed and candidate-specific:**
  `repo://scripts/check_acceptance.py#L1-L18`,
  `repo://scripts/check_acceptance.py#L119-L207` and
  `repo://scripts/check_acceptance.py#L265-L323` enforce evidence, findings,
  reviewer, exact-SHA and `--require-all` rules; the required scopes and current
  rows are visible in `repo://docs/acceptance/signoffs.tsv#L1-L11`.
- **Acceptance regressions are part of the proof path:**
  `repo://Makefile#L107-L116`, `repo://scripts/test_check_acceptance.py#L1-L13`
  and `repo://tests/documentation.rs#L249-L293` run and test the controls.
- **Daily inputs are pinned but non-gating:** `repo://ci/daily-pins.json#L1-L32`
  records versions and hashes, while `repo://docs/compatibility-matrix.md#L15-L31`
  distinguishes daily-only and pilot-only references.
- **Pilot secrets and lifecycle are bounded:**
  `repo://scripts/pilot_host.py#L21-L66`, `repo://scripts/pilot_host.py#L100-L169`
  and `repo://scripts/pilot_host.py#L207-L338` keep tokens out of argv, bound
  waiting, collect evidence and clean up; `repo://ci/pilot-host-cloud-init.yaml#L21-L43`,
  `repo://ci/pilot-host-cloud-init.yaml#L113-L129` show the exit trap, independent
  shutdown timer and recipe work. `repo://scripts/test_pilot_host.py#L1-L12`,
  `repo://scripts/test_pilot_host.py#L49-L86` and
  `repo://scripts/test_pilot_host.py#L124-L217` preserve rendering, token,
  cleanup, collection-failure and powered-off-host invariants.
- **The hosted pilot is manual and non-gating:**
  `repo://.github/workflows/pilot-benchmark.yml#L1-L12`,
  `repo://.github/workflows/pilot-benchmark.yml#L35-L99` define manual dispatch,
  the driver invocation and retained artefact upload; the policy inventory marks
  it non-PR and never a merge gate in
  `repo://.github/pr-workflow-gates.json#L131-L139`.
- **CI checks documentation rather than manufacturing acceptance:**
  `repo://tests/documentation.rs#L249-L293` invokes acceptance controls, while
  `repo://AGENTS.md#L1-L18` and `repo://CONTRIBUTING.md#L8-L32` prohibit bypass,
  hidden losses, historical-pass reuse and direct-main delivery.
