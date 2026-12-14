# Original upstream TCP compatibility and native performance evidence

Two **independent**, read-only workflows use `ubuntu-latest`. They do not replace,
relax or feed historical passes into the existing **Tests and offline CI** and
**Valkey performance gate** and **Valkey 4-CPU performance gate** protections.
The original gate requires all 20 scoped medians; the latter uses the official
`valkey-benchmark` and requires all 10 four-CPU workload/pipeline medians to win.
The four-CPU context, compatibility build and all six Tcl matrix checks are now
live-required: [full Actions gate audit](actions-gate-audit.md). The separate
daily/manual performance workflow is not a PR gate. Its daily job compares all
five servers, including Dragonfly and Garnet; see [daily benchmarks](daily-benchmarks.md). These workflows do not grant full
Redis/Valkey compatibility, production readiness, or a universal performance claim.

## Run and inspect

- `.github/workflows/upstream-compatibility.yml`: every PR and manual dispatch.
- `.github/workflows/upstream-performance.yml`: **daily at 05:17 UTC and manual**,
  separate from compatibility. The default daily job compares all five servers
  on one runner; `daily=false` retains the legacy three-server study below.
  The new daily schedule is active only after its protected PR merges to main.
- Actions UI: select the workflow, **Run workflow**, choose the task branch.
  With an authenticated CLI: `gh workflow run upstream-compatibility.yml --ref BRANCH`
  or `gh workflow run upstream-performance.yml --ref BRANCH`. A new manual-only
  workflow may not be dispatchable before its definition exists on the default
  branch; a 404/422 is not a test result. Do not bypass branch protection to test it.
- Inspect completed runs with `gh run view RUN_ID --log` and
  `gh run download RUN_ID`. Summaries are convenience views; JSON and original
  logs are the evidence. Never claim a pass from a queued/running run.
- Build/suite/performance logs upload on failure with `always()`, retained 30
  days; same-run build bundle retained 7 days. Cancellation/runner loss can still
  prevent final artifact upload. No blanket `continue-on-error`, masked pipeline
  statuses, performance retry-until-green, local daemon or secret is needed.
- Expensive work is Actions-only. Local validation is limited to
  `python3 -m unittest discover -s scripts/upstream -p 'test_*.py' -v` and static
  syntax/policy checks. No local server build, upstream suite or benchmark is
  necessary. Python helpers use only its standard library, not Rust dependencies.

## Pins, build and cache

`ci/upstream/pins.json` records Rust **1.100.1**, Redis **8.12.2**, Valkey **9.2.2**,
archive SHA-256s and tag commit identities. Version/checksum pins are checked
against `benchmarks/targets.mk`; Rust must match `rust-toolchain.toml`. The build
is the existing `rillcache` Cargo binary with default features:
`cargo build --release --locked --offline --bin rillcache`. Cargo.lock is kept;
no workspace/feature/manifest rewrite or extra crate is introduced.

Native core servers, CLIs and Redis's **single pinned `redis-benchmark` executable**
are built from checksum-verified original source (`make -C src -j2 MALLOC=libc
BUILD_TLS=no OPTIMIZATION=-O3 ...`). Optional bundled modules are not built or
loaded. Native build prerequisites are installed explicitly. Allocator, TLS and
optimization flags are identical for both references. This is external test
infrastructure, not a C/C++ dependency or FFI in the Rust server. Native C unit,
module API, allocator/layout and implementation integration suites are not run
against the Rust candidate.

Only source archives are cached, keyed by the complete pin file, and checksums
are revalidated on every use. Extracted/compiled native trees and Cargo target
output are **not reused** across runner images, architectures, compilers,
features, source heads or flags. Rust dependencies are limited to the vendored
rustls exception, so registry caching is not relied upon. Compatibility builds once and shares a same-workflow
artifact (never a previous-run or privileged-workflow artifact); performance
builds and measures all three servers in its own single job. ImageOS/ImageVersion,
OS/kernel, CPU/affinity, memory, toolchain/compiler/linker/libc/Tcl versions,
source head and built checkout (including PR merge SHA), commands, options,
archive and executable hashes are retained.

To update pins, independently verify the upstream tag commit and archive hash,
change both pin files together, and verify action tag-to-commit identities with
GitHub's API. Every `uses:` is a full verified commit SHA; action identities are
also recorded in `pins.json`. Preserve old run evidence and disclose changes.
Never reuse compiled native sources with different make flags.

## Opt-in deterministic differential corpus v1

The initial command-group corpus compares binary strings, expiry, wrong-type errors,
transaction execution/discard, integer counters, list ordering, set membership/cardinality, hash field access, key deletion and conditional SET options against the exact Redis/Valkey pins. It is not
part of the required Tcl/performance gates and is not full compatibility evidence.
The runner deliberately preserves error text, so Redis/Valkey dialect differences
remain visible; expiry TTL timing is reduced to semantic validity/persistence checks rather than exact milliseconds.

On a clean GitHub Actions `ubuntu-latest` checkout with native build prerequisites,
provision candidate and references by running:

```sh
python3 scripts/upstream/prepare.py --bundle
python3 scripts/upstream/differential.py \\
  --candidate target/upstream/rillcache \\
  --output target/upstream/evidence/differential-v1
```

`prepare.py` itself refuses to build outside Actions; it checksum-verifies the
pinned source archives and builds the candidate plus pinned Redis 8.12.2 and
Valkey 9.2.2 servers. Do not use binaries from another head/run or unverified
source trees. The runner also defaults `--candidate` to that prepared candidate.
The output directory retains `result.json`, each owned server's command identity
and logs, candidate hash, reference versions, exact replies/errors, divergences
and replay seeds. A divergence exits 1 after retaining evidence; provisioning or
execution failures exit nonzero and leave partial result/logs. Do not rerun a
failed candidate unchanged to seek a preferred outcome. This is an opt-in hosted
study; existing required workflows remain unchanged and no differential pass is
claimed until it executes on the exact candidate.

The same build job now also runs `tests/rdb.rs` against those two freshly built
reference servers with `RILLCACHE_RDB_INTEROP=require`. The test loads Rillcache's
`SAVE` output, compares values/TTLs, asks each reference to `SAVE`, restarts it
from its own dump and compares again. This is a required-step failure in the
existing `Build pinned TCP compatibility tools` check, not a new check identity
and not a broader RDB compatibility claim.

## Pinned language-client matrix

The `Pinned language-client matrix` job runs on every PR after the build job and
executes the versioned matrix in `ci/upstream/clients-v1.json` (matrix
`rillcache-language-clients`, gap C7). Three pinned clients — `redis-py` 5.2.1
from a hash-pinned wheel, `node-redis` 6.4.0 from an integrity-pinned lock file
and `go-redis` v9.14.0 from checksum-pinned modules — each run the same fourteen
declared cases against fresh candidate listeners: a password/ACL plaintext
listener, a TLS listener presenting the test CA identity and a TLS listener whose
certificate must be rejected. The cases cover handshake, AUTH/ACL and an ACL
denial, RESP2 and RESP3 round-trips, pipeline, transaction, Pub/Sub, wrong-type
and unknown-command errors, an unauthenticated connection, reconnect and both TLS
outcomes.

`scripts/upstream/client_matrix.py` refuses to run when a manifest version
differs from its pinned lock file or a client reports a different version at
runtime, and fails on a missing, failed, duplicated or undeclared case. A client
expectation that freezes a known bounded-subset shape must match its declared
pattern exactly, so a change on either side fails the job. The six required Tcl
contexts depend on this job as a declared auxiliary dependency. `result.json`,
`summary.md`, per-client `cases.json`/`harness.log` and the owned server logs
upload even on failure. See [the client matrix](language-clients.md).

## Declared compatibility profile matrix

`ci/upstream/profile-v1.json` is the versioned, machine-readable
[production compatibility profile](production-profile.md) (profile
`rillcache-standalone-0.1`, version 1). It declares the pinned reference
versions, deployment topology, supported command rows, executable exclusions,
client matrix and declared divergences. `scripts/upstream/profile_matrix.py`
executes it.

The `Declared compatibility profile matrix` job runs on every PR after the build
job, consumes the same pinned bundle as the Tcl contexts, and the six required Tcl
checks depend on it as a declared auxiliary dependency. A failed matrix therefore
blocks the required contexts instead of reporting a green compatibility subset.

Every declared row executes on the candidate and on both pinned native
references, and every exclusion executes on a freshly started pair so topology or
persistence fixtures cannot leak between checks. `result.json` and `summary.md`
record per-row pass/fail with the exact candidate and reference replies for any
difference, the candidate sha256/head, both reference versions and binary
sha256 values, the command-surface comparison and every exclusion outcome.
Artifacts upload on failure.

The comparison is exact except for the normalizations the manifest declares per
row: a live TTL within its bound, explicitly named non-deterministic ordering
(set members, random members, cursor tails), reply shape for random selections,
geo coordinate values at 1e-6 instead of text formatting, and implementation
metadata fields excluded from `XINFO` replies. Reviewed differences that cannot be
normalized are frozen verbatim: the manifest stores the candidate and reference
reply sha256 for each declared row divergence, the runner keeps the exact payloads
in `result.json`, and any drift fails the job. The current frozen divergences are
the XPENDING consumer-count and empty-summary reply types, `XINFO GROUPS
entries-read` reporting `0` where both references report a null, and the bounded
`ERR unknown command` text that does not echo client-supplied bytes.

The command-surface row compares every `COMMAND LIST` name against both
references by presence and arity. Reference-only commands are counted, not
required; only candidate commands absent from a reference, arity mismatches, and
undocumented differences fail. Six divergences are declared: the `PFDEBUG` arity
form and `DIGEST`, `DELIFEQ`, `DELEX`, `SDIFFCARD`, `SUNIONCARD`, which are
Redis-only or candidate extensions.

Validate the manifest offline without building or starting a server:

```sh
python3 scripts/upstream/profile_matrix.py --check
```

A green matrix is per-row evidence for the exact candidate head. It is not a
compatibility approval, support window, language-client commitment or release
acceptance, and it does not close the remaining P0 items.

## Compatibility contract and exclusions

The six required reference/row contexts run the original upstream Tcl files
`unit/type/string`, `unit/type/incr`, and `unit/keyspace` against both Redis and
Valkey. Each keyspace context additionally runs the original `unit/type/set`,
`unit/bitfield`, `unit/scan`, `unit/quit` and `unit/geo` files as separate
native-first child runs, so they add no matrix rows, optional checks or policy bypass.
Matrix fail-fast is
disabled. An original native control runs **first**
against that upstream's external TCP server; the identical file, options and
filter selection then run against a fresh Rillcache instance. The endpoints
are loopback TCP, not linked libraries. Native results are saved before candidate
execution and remain available even if the candidate crashes or setup fails. The
selected original keyspace suite's raw inline SET/GET/PING socket requests are
served natively by both endpoints; Rillcache handles inline and RESP requests on
the same connection without changing the original Tcl/support sources.
A failed native control invalidates attribution, but candidate diagnostics still
run; it is not silently retried or treated as candidate conformance evidence.

The original `unit/type/hash` file is mandatory too. It runs as a native-first
child of each keyspace context, so the six required Tcl rows are unchanged. Reviewed unchanged upstream cases are declared with their reasons in
`ci/upstream/scope.json` under `named_test_exclusions` and passed as
`--skiptest` to **both** the native control and the candidate: the two
`DUMP`/`RESTORE` hash cases, the Redis 8.12.2 lazyfree-config DELEX case, the
Valkey 9.2.2 `INCREX` block (a new command absent from the standalone surface),
the Valkey `INCRBYFLOAT` literal-NaN wording case, the Lua-driven keyspace
rehashing-pause case (scripting excluded), the Valkey DELEX non-string
error-wording case, and the new embedded-suite assertions for BITFIELD growth,
ZSCAN cursor/subnormal formatting, the randomized SSCAN rehash stress loop,
repeated/antipodal-by-centroid GEOSEARCH polygons, HINCRBYFLOAT wording,
SISMEMBER `XX`, and commandstats-timing-shaped HRANDFIELD/SRANDMEMBER cases.
The exact names and reasons are in `ci/upstream/scope.json`; the bumped-reference
cases are genuine new divergences recorded explicitly, no assertion is edited,
and the command matrix records the new absent upstream commands and arity
differences. An exclusion therefore cannot hide a candidate-only
divergence, and no upstream assertion is rewritten. The earlier manual hash
diagnostic (run
[45153905180](https://github.com/macel94/rillcache/actions/runs/45153905180))
retained the red two-case result; this is the reviewed, symmetric exclusion for
that known out-of-profile dependency, not a retry-until-green or a passing hash
claim over `DUMP`/`RESTORE`.

### Supported family coverage map

The supported surface is the `COMMAND LIST` set described in
[the production profile](production-profile.md). Every supported family has
required evidence on every PR: the original pinned Tcl file where a complete
standalone subset exists, and the versioned differential rows in
`ci/upstream/profile-v1.json` for every family. A dash in the Tcl column means
the unchanged file is not selected in the mandatory matrix; the declared profile
rows are that family's required evidence. Retained red Tcl diagnostics are never
counted as passes, and exhaustive per-command/per-edge corpus work remains
[V2](production-readiness-gaps.md#9-verification-and-documentation-integrity).

| Supported family | Mandatory original Tcl evidence | Declared differential rows |
| --- | --- | --- |
| Strings and counters | `unit/type/string`, `unit/type/incr` | strings, errors, connection |
| Keyspace and expiry | `unit/keyspace`, `unit/scan`, `unit/quit` | keyspace |
| Bitmaps | `unit/bitfield` | bitmaps |
| Sets | `unit/type/set` | sets |
| Hashes | `unit/type/hash` (two reviewed `DUMP`/`RESTORE` exclusions) | hashes |
| Geospatial | `unit/geo` | geospatial |
| Lists | — | lists |
| Sorted sets | — | sorted-sets |
| Streams | — | streams |
| HyperLogLog | — | hyperloglog |
| Transactions | — | transactions |
| `SORT` | — | sort |
| Pub/Sub, notifications, ACL, TLS, persistence, configuration | dedicated client/ACL/security and persistence evidence; not an upstream Tcl unit in this matrix | declared profile exclusions and their required gaps |

The profile matrix also compares the complete `COMMAND LIST` surface by presence
and arity on both pinned references, so a supported command cannot be silently
absent from the corpus. Its declared exclusions are the reviewed out-of-profile
surfaces (scripting, modules, multiple databases, RDB import/serialization,
replication, client tracking, idle/frequency stats, latency graph and config
rewrite). Together the mandatory Tcl files, those rows and those exclusions are
the coverage evidence for V1; they are not a claim that every upstream assertion
or every command edge passes.

The candidate is started with the public `--error-dialect redis` or
`--error-dialect valkey` setting matching the reference for the entire suite.
For `MSETEX` short pairs, pinned Redis expects `ERR wrong number of key-value
pairs`, while pinned Valkey expects `ERR syntax error`. The setting also
selects `HGETDEL` wording for an incorrect `FIELDS` token, a malformed count,
or a nonpositive or mismatched count. It does not change validation order,
data handling, or other command behavior. The default application
setting remains Valkey. The runner records the dialect in result JSON, the
summary and `server.json` alongside the exact argv; no test name, command input,
assertion or exclusion controls this choice. The original Tcl is unchanged.
These configured results are not proof that one unconfigured default returns
both contradictory errors or that all other vendor divergences are supported.
Performance runs retain the unchanged default configuration.

`ci/upstream/scope.json` is the capability/exclusion manifest. Each generated
`unit-inventory.json` labels source units `mandatory`, `diagnostic` or `excluded`
and carries the manifest's reason. The set, bitfield, scan, quit, geo and hash
files are additional mandatory original units embedded in each keyspace matrix
context; their native and candidate artifacts are retained alongside that
context's keyspace evidence. The scan selection preserves the complete pinned
files, including Redis/Valkey-specific scan options; the cursor implementation is
not claimed to be an internal hash-table or cluster equivalent.
There are no hand-copied or Rust-reimplemented upstream assertions and no test patches,
protocol proxy, shim server, injected Tcl callbacks or renamed expectations.
All original Tcl/runtest hashes are recorded before build and checked before and
after execution. The original `tests/test_helper.tcl` coordinator and support
files are used unchanged with upstream external-server switches. Tcl manages
its own test client processes; `--clients 1` serializes destructive commands on
the endpoint. Native and candidate never share state or run simultaneously.

Portable scope limits are applied **identically**:

- `--singledb`: no automatic SELECT 9; upstream `singledb:skip` tests are omitted.
- `--ignore-encoding`, `--ignore-digest`: disable upstream encoding/debug-digest
  validations; no object layout or DEBUG digest equivalence claim.
- Denied tags: `needs:debug`, `needs:repl`, `slow`, with reasons in the manifest.
  No individual failing test is silently removed. Unsupported public commands
  reached inside selected tests remain failures.
- External-mode upstream `external:skip` behavior is automatic, not evidence of
  candidate support. `unit/protocol` is excluded from this profile, but it is
  **not** a zero-test unit: external mode does not skip its `protocol`/`network`
  tags. The unchanged Valkey file includes untagged HELLO/availability-zone
  CONFIG behavior and a partial-command-after-BLPOP assertion on `CLIENT LIST`
  `qbuf`, outside the current profile. The full unit remains excluded rather than
  filtering those assertions. Other units, modules, cluster and integration
  scopes remain untested; every pinned source unit receives an inclusion/exclusion
  reason in `unit-inventory.json`.
- Upstream may conditionally omit tests without emitting events. Thus skip/ignore
  **events** (especially group-level ignores) are not exact skipped assertion
  counts. Native observed names provide an auditable lower-bound universe, not
  a static total inferred from grep. `unreached_native_observed_tests` lists
  names seen in control but not passed/failed/individually skipped on candidate;
  unobserved dynamic tests are explicitly unknown. Full original logs remain.

### Prerequisites and file-level blockers — never test passes

Unchanged external setup requires `FLUSHALL`, `FUNCTION FLUSH` and, for Redis,
`SCRIPT FLUSH` and CONFIG operations before test assertions. Rillcache now
implements the single-keyspace flush/bootstrap surface, empty-registry flushes
and logical metadata; this does not imply scripting execution or every CONFIG
setting is supported. Diagnostic prerequisite probes record actual support,
**then still invoke the original harness**. A candidate may still encounter an
unsupported setting or operation during a file, outside a named test body.
Missing prerequisites with **zero assertions run** remain `prerequisite_blocked`.
That is a failing job, never a skipped test, green supported subset, or reason
to alter upstream Tcl or emulate missing behavior.

`--durable` lets upstream continue after many assertion/command errors. It does
not guarantee continuation after setup or file-level exceptions. The report
separates named upstream test failures (assertions **or** in-test command
exceptions) from bare `err` packets outside a test body and coordinator exceptions.
Only the unchanged upstream `test` procedure supplies the name/file prefix used
to count a failed test. Bare setup/file errors never increment `tests_executed`
or the failed-assertion count. JSON records explicit executed/passed/named-failure,
harness-error, exception and skip/ignore-event counts. Mixed failures remain
`test_and_harness_failures`; preceding passes or a zero child exit cannot hide a
file-level failure. Explicit skip/ignore events, timeouts, server exits, zero-test
failures and native-observed unreached names remain visible. Any nonzero original exit,
missing prerequisite, incomplete unit or zero executed tests cannot pass.
Wrapper exit 1 means candidate failure; exit 2 means invalid native control or
infrastructure. Raw child exit codes are independently retained in command JSON.

## Legacy manual matched performance contract

Select `daily=false` for this preceding three-server contract. The new default
five-server contract, generator and CPU budget are documented separately in
[daily benchmarks](daily-benchmarks.md); results from the two are not interchangeable.

The same pinned Redis `redis-benchmark` binary is used unchanged for every server,
not Rillcache's Rust benchmark client and not one client per reference. Fixed
settings in the scope manifest are 16 keepalive RESP2 connections, uniform 1,024
key space, 64-byte string values, pipelines 1 and 16, fixed RNG seed, 30,000 warmup
operations and 300,000 measured operations. PING, SET, GET-hit, GET-miss and INCR
make 10 scoped conditions. Six repetitions rotate order Rillcache/Redis/Valkey,
Redis/Valkey/Rillcache, Valkey/Rillcache/Redis, repeated twice. These fixed repeats
are the experiment, **not retries after failures**.

Each sample starts one new isolated instance and directory, seeds every possible
hit key, validates **all 1,024 values**, warms up, validates again, measures, then
validates again. INCR sums all counters against exact warmup/measured operation
counts; misses intentionally use a separate absent namespace. PING is checked;
all preload SET replies and all sampled generator replies must be successful.
The upstream generator aborts at its first command/connection error and only
prints a successful result after its completion count is reached. CSV must
contain exactly one expected command, finite positive throughput and monotonic
latency percentiles. Unknown stderr, zero output, timeouts, crashes, bad data and
partial samples fail validation. A known unsupported `CONFIG` **metadata probe**
warning is retained separately; it does not hide workload errors. A failed
process has unknown total error count, never zero.

Only **one comparison server at a time** runs in this one job/runner. Server and
client use fixed disjoint allowed CPU affinities; a runner with fewer than two
allowed CPUs is an infrastructure failure. Candidate uses `--threads 1`, native
references `--io-threads 1`. Native background threads/candidate control threads
still exist, so this is an equal CPU-affinity budget, not identical architecture.
All disable persistence, TLS/auth, eviction and clustering; loopback bind,
maxclients and 256 MiB configured data/memory limits are fixed. Compatibility
runs configure the candidate with `--max-bulk-bytes 8388608 --max-frame-bytes
16777216` and Redis/Valkey with `--proto-max-bulk-len 8388608
--client-query-buffer-limit 16777216`. The exact argv and
bounds are retained in each endpoint's `server.json`; these matched finite limits
support selected multi-megabyte original string cases. MGET remains separately
capped at a 2 MiB RESP reply. Candidate's payload budget is **not** native RSS/
maxmemory accounting equivalence; the bounded small dataset must stay below both. Server CONFIG/debug changes made by Tcl
suites never leak into performance's fresh instances.

Reports include median/min/max throughput and coefficient of variation; medians
of mean/p50/p95/p99 latency summaries; command/connection errors; server process
CPU delta and one-core percentage; post-load RSS and fresh-process lifetime peak
RSS; generator CPU and peak RSS. `/proc` CPU deltas exclude setup/warmup; resource
wall time includes generator startup, CSV parsing and wrapper overhead. Peak RSS
includes preload/warmup and is **not** an isolated measured-window peak. GNU time
accounts generator resources separately. Pipeline latency is the upstream
client's pipeline/request timing, **not independently measured per-command**
latency; medians of percentiles are not pooled percentiles.

An incomplete/invalid condition is retained in tables and invalidates the entire
matched cohort: no ratio/winner is reported for that cohort. All raw samples,
failures, run order and commands persist. Deltas within max(5%, twice either
throughput CV) are explicitly inconclusive; larger differences are descriptive,
not statistical significance. This workflow fails on invalid infrastructure/data,
not on small or negative speed differences. It is exploratory shared-runner
evidence, not a replacement for the protected all-20-case Valkey gate, dedicated
hardware, production workloads, client saturation analysis or full compatibility.

## Lifecycles and failure diagnosis

Each endpoint has a bounded TCP PING readiness loop **and** live-process check.
Socket I/O has deadlines and bounded RESP sizes. Each child command has its own
wall deadline; Tcl also has an upstream no-progress timeout. Process groups are
owned by the harness, terminated in `finally`, waited for, and forcibly killed
only after bounded waits; no system-wide pkill. Temporary storage and ports are
unique; no shared service or concurrently destructive suite uses an endpoint.
SIGINT/SIGTERM runs cleanup where the OS permits. The standalone binary now
handles those signals with bounded worker joins and journal flush; the dedicated
subprocess shutdown test verifies exit and journal recovery separately from the
upstream compatibility harness. A signal stop drains replies for commands
already dispatched, but it is not a full client drain: idle/incomplete clients,
subscriptions, blocked commands and deadline-expired replies may be abandoned.

When a run fails, inspect in order: build prerequisites/checksums and command
status; server startup log/readiness and process status; prerequisite JSON; native
control; candidate Tcl events; unreached names; benchmark warmup/data validation;
raw generator stderr/CSV; affinity/environment and per-sample resource metrics.
Fix genuine infrastructure defects and preserve original failed runs. Candidate
compatibility defects remain red until real server behavior changes; do not add
exclusions, rerun unchanged performance gates until green, or report missing
coverage as support. Workflow changes require configured code-owner review.

## Upstream references

- [Pinned Redis build instructions](https://github.com/redis/redis/blob/048c952b2e2625af56ed152431a18556804a322d/README.md)
- [Pinned Redis Tcl helper](https://github.com/redis/redis/blob/048c952b2e2625af56ed152431a18556804a322d/tests/test_helper.tcl)
- [Pinned Valkey build instructions](https://github.com/valkey-io/valkey/blob/c949477343c6fcdd984530d905f8b73f35951da8/README.md)
- [Pinned Valkey test instructions](https://github.com/valkey-io/valkey/blob/c949477343c6fcdd984530d905f8b73f35951da8/tests/README.md)
- [Redis benchmark methodology and limitations](https://redis.io/docs/latest/operate/oss_and_stack/management/optimization/benchmarks/)
- [GitHub hosted runner labels/images](https://docs.github.com/en/actions/reference/runners/github-hosted-runners)
