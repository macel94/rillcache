# What each merge gate proves

Every required context in `.github/pr-workflow-gates.json` is a **merge-quality**
check on shared CI. This table states the property each one actually proves and,
explicitly, what it does not. No row here is a production acceptance, an SLO, a
durability proof or a security review; `scripts/check_gate_scope.py` fails the
required CI graph if a context is unmapped, if a row loses its "does not prove"
column, or if this document claims a production pass.

## Gate map

| Required context | Proves | Does not prove |
| --- | --- | --- |
| `Tests and offline CI` | Builds the workspace, runs the offline test suite in every execution mode, the dependency/vendored audit and the documentation checks. | Any compatibility claim against Redis or Valkey, a latency or throughput figure, a durability proof, a security review, or a production SLO. |
| `Valkey performance gate` | The candidate beats the pinned Valkey build on the protected single-CPU cohort (20 medians) on the shared CI runner, with recorded cohorts and retained failures. | Absolute capacity, tail latency as a distribution, controlled hardware, other hardware generations, or any non-default mode. |
| `Valkey 4-CPU performance gate` | The candidate has no resolved loss against the pinned Valkey build on the protected four-CPU cohort (10 medians) on the shared runner; a row whose paired 95% interval contains 1.0 is recorded inconclusive and does not fail. | That four-worker mode is the production recommendation, any SLO, or that shared-runner noise cannot cost a strict win. |
| `verify` | The container image builds from the pinned toolchain and its in-image verification steps pass on the tested platform. | Runtime durability, compatibility or performance of the image, or any architecture that only builds. |
| `build (amd64, ubuntu-24.04)` | The amd64 container image builds and its in-image checks pass. | That the image is signed, published, reproducible, or behaviourally verified on amd64. |
| `build (arm64, ubuntu-24.04-arm)` | The arm64 container image builds on the arm runner. | Behavioural verification on arm64, which the platform matrix explicitly excludes. |
| `Build pinned TCP compatibility tools` | The candidate and both pinned reference servers build from the pinned sources and the Tcl harness prerequisites resolve. | That any upstream Tcl test executed or passed; it is the harness build stage only. |
| `Tcl redis / string` | The selected Redis 8.12.2 `unit/type/string` file is executed against the candidate and Redis with the pinned options and recorded exclusions, including the lazyfree-config-only DELEX case added in 8.12.2. | Hash, list, set, sorted-set, stream, scripting, module, cluster, persistence or cross-version replication behaviour. |
| `Tcl redis / incr` | The selected Redis 8.12.2 `unit/type/incr` file is executed against the candidate and Redis. | Integer semantics outside that file, overflow/edge coverage in other families, or any performance property. |
| `Tcl redis / keyspace` | The selected Redis 8.12.2 `unit/keyspace` file is executed against the candidate and Redis, plus the embedded set/bitfield/scan/quit/geo/hash blocks in that context. | Expiry, eviction, keyspace notifications, stream metadata or anything outside those files, and the two reviewed out-of-profile `DUMP`/`RESTORE` hash cases. |
| `Tcl valkey / string` | The same `unit/type/string` file is executed against Valkey 9.2.2 and the candidate, with the reviewed DELEX non-string error-wording exclusion. | That Valkey and Redis agree everywhere, or that unselected files are covered. |
| `Tcl valkey / incr` | The same `unit/type/incr` file is executed against Valkey 9.2.2 and the candidate, with the reviewed new-`INCREX` block, literal-NaN wording and embedded-suite exclusions recorded in `ci/upstream/scope.json`. | Any family outside that file. |
| `Tcl valkey / keyspace` | The same `unit/keyspace` context and embedded set/bitfield/scan/quit/geo/hash blocks are executed against Valkey 9.2.2 and the candidate, with the reviewed named exclusions recorded in `ci/upstream/scope.json` (two `DUMP`/`RESTORE` hash cases, Lua keyspace, and the new 8.12.2/Valkey 9.2.2 embedded-suite cases). | Coverage of the supported profile's other families, and the reviewed out-of-profile named exclusions. |
| `read-only-self-tests` | The gate-inventory self-tests prove the required-check policy file and the workflow wiring still agree, including that this mapping is enforced. | Runtime behaviour of the product, or that any runtime gate passed. |

## What no merge gate proves

- It does not prove production readiness, and no combination of these contexts does:
  the canonical checklist stays open until its own evidence exists.
- It does not replace the documented human security review or the
  candidate-specific acceptance sign-offs recorded for a release, and merge
  approval by a maintainer is not a release sign-off
  (`docs/release-acceptance.md`).
- It does not measure controlled hardware: every latency and throughput row comes
  from shared GitHub runners (`P2`, `P5`, `P6`).
- It does not cover compatibility beyond the selected Tcl files, the differential
  corpus, the language-client matrix and the declared profile exclusions
  (`V2`, `C7`).
- It does not prove durability: fsync-policy behaviour is measured by the
  [durability performance profile](persistence-performance.md) (`D10`), and fault
  injection, crash-recovery kill points and recovery bounds are covered by
  [the crash-recovery matrix](recovery-matrix.md) (`D11`) and the drill jobs, not by
  the merge gate.
- It does not exercise the non-default modes (TLS, persistence, Tokio, multi-owner)
  as production recommendations (`P5`, `R2`).

## Production gates still missing

None at the declared profile. The canonical checklist has no unchecked gap; C11 is
closed by the measured 100,000-member accepted limit, and larger or concurrent
geospatial scans remain unqualified.

The security review and the candidate-specific release acceptance are recorded
for the 1.0.0 release through the maintainer acceptance decision in
`docs/acceptance/owner-acceptance-v1.0.0.md`; this section and the checklist must
stay in agreement. That decision is a maintainer decision and does not claim an
independent third-party review.

## Where the production evidence lives

- Merge-gate identity and the required set: `.github/pr-workflow-gates.json`.
- Release contract and the gates a tag needs: `docs/release-lifecycle.md`, `scripts/cut-release.sh`.
- Acceptance recording and sign-offs: `docs/production-readiness/acceptance-runbook.md`,
  `docs/release-acceptance.md`, `docs/acceptance/signoffs.tsv`.
- Readiness inventory: `docs/production-readiness-gaps.md` (the authoritative list).
