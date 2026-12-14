# Pilot qualification package

Part of the [production-readiness plan](../production-readiness.md). This page is
the decision record for issue #872: it collects evidence for one private,
standalone, rebuildable cache workload and makes unresolved requirements
explicit. It is not a production-readiness claim.

## Declared scope and decision

| Field | Value |
| --- | --- |
| Profile | `rillcache-standalone-0.1-draft` ([profile](../production-profile.md)) |
| Workload | One private standalone instance, rebuildable cache data, no sessions, locks, queues or idempotency records |
| Topology | One process, one local volume, external health routing; no automatic failover or cluster (an optional read-only replica link adds no failover) |
| Transport | TLS 1.3 with authenticated, least-privilege access |
| Operational owner | **Francesco Belacca (`macel94`)**, maintainer, via GitHub issues labelled `production-readiness` |
| Decision | **QUALIFIED for the declared workload** (2026-12-07). Maintainer acceptance recorded in [owner-acceptance-2026-12-07.md](../acceptance/owner-acceptance-2026-12-07.md): the post-fix matrix and 8/16/32 sweep are accepted without requiring the reference servers to be beaten, F-01/F-02 are accepted as documented residual limits, the zero-dependency wording is changed to the reviewed vendored exception set, support ownership is named and the distributable digest is recorded. **SO-2 independent review is unfilled and independence is not claimed.** |

## Dedicated TLS matrix findings

The complete, dedicated-host .NET matrix is preserved as the
[raw JSON](../benchmark-reports/tls-pilot-matrix-872-8b18f26a.json) and
[generated report](../benchmark-reports/tls-pilot-matrix-872-8b18f26a.md).
The source record is [issue #872 comment 7381038613](https://github.com/macel94/rillcache/issues/872#issuecomment-7381038613).
It contains 12 cohorts and all 36 measured repetitions, with clean server exits,
zero client/warmup errors and a 100% hit rate. The raw JSON SHA-256 is
`cec0c774232c31b0638199d25460009df873c9c987780d9fa3ea80dea1049951`.

Rillcache's median throughput is lower than both Redis 8.10.2 and Valkey 9.1.2
in every size/in-flight cohort. At P16, median p99 is 131.072 ms for 1 KiB
values (8× both references' 16.384 ms) and 65.536 ms for 16 KiB values (2×
the references' 32.768 ms). The separate 8/16/32-connection sweep also
reported p99 around 4× mixed-process plaintext; no tail-overhead threshold was
agreed before those measurements. These are findings, not an acceptance pass.

The matrix identifies source `8b18f26a3e57472dfd55098b70a618af0deb0af7`,
but its JSON does not contain the launched Rillcache binary SHA-256. The
separate soak used source `97faf4c3c75bd8c7a63e732532f1cc5ea0046638` and
binary SHA-256
`8c749f22390e1e4b05a5fa1b00613be12740d02fcef18fb38db0ad13517cef9a`.
The source-tree difference contains only diagnostic docs, scripts, tests and
generated OpenWiki pages, with no Rust or Cargo build-input changes. That
narrows the provenance gap but does not prove that the matrix launched the same
binary as the soak. Do not infer exact-candidate qualification from source
similarity. The managed matrix harness now records and checks candidate binary
SHA-256, source commit and worktree-dirty status in future runs; this cannot
retroactively recover the missing hash from this run.

## Post-fix dedicated TLS matrix (2026-12-07)

The matrix was rerun on the merged owner-local TLS transport after #937, on a
fresh dedicated `ccx33` (8 EPYC-Milan vCPU, `hel1`), exact source
`90324082ce7792b8e452fb82ad460bacec634ace`, candidate binary SHA-256
`72c5b52467f28922ca7c1a7ff71d1186c512af92492ed6596bb27915af2c3dfe` with a clean
worktree. Evidence: [raw JSON](../benchmark-reports/tls-pilot-matrix-90324082.json)
and [generated report](../benchmark-reports/tls-pilot-matrix-90324082.md), matrix
SHA-256 `a372db48d08bc4ea7c6da7712ab9c9ee8cf320bfc6a9a4b7fc8bb8378c48907f`. All 12
cohorts and 36 runs completed with clean exits, zero errors and a 100% hit rate.
Unlike the historical matrix, this JSON records the launched binary and source
identity itself.

| Cohort | Rillcache ops/s | Redis ops/s | Valkey ops/s | Rillcache / Valkey | Pre-fix ratio |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 KiB, P1 | 43,402 | 46,183 | 45,462 | 0.95× | 0.40× |
| 1 KiB, P16 | 134,800 | 49,405 | 48,867 | 2.76× | 0.48× |
| 16 KiB, P1 | 17,899 | 21,181 | 20,782 | 0.86× | 0.70× |
| 16 KiB, P16 | 22,392 | 21,840 | 21,550 | 1.04× | 0.79× |

Median p99 is at parity with both references in three cohorts (2.048 ms, 16.384 ms
and 4.096 ms) and better than Valkey in the fourth (32.768 ms against 65.536 ms),
so the historical 131.072 ms P16 tail no longer reproduces. Cross-run absolutes are
not comparable between the two matrices: in this cohort both references also ran
14–28% below their historical values on identical versions, so only within-run and
Rillcache-relative-to-Valkey comparisons are used above.

The companion 8/16/32-connection sweep on the same source measured TLS at
0.843–0.861 of the same configuration's plaintext listener with p99 at 1.0–1.26×,
and no connection-count collapse. As in the historical sweep, **no acceptable
overhead was agreed before those measurements**, so they describe the current gap
rather than establish acceptance.

## Acceptance criteria and evidence

| Criterion (#872) | Evidence | State |
| --- | --- | --- |
| Common behavior for the supported command subset matches pinned Redis and Valkey | Differential corpus, profile matrix and Tcl matrix in protected PR checks | covered |
| Startup requires TLS and authenticated, least-privilege access and fails closed on invalid security configuration | `docs/tls.md`, `tests/native_tls.rs`, ACL validation and offline checks | covered by project evidence |
| Limits, rejection/eviction counters and per-connection pipeline ordering are preserved | `INFO`/OpenMetrics, `tests/clients.rs` and conformance `pipeline_order` | covered by project evidence |
| Malformed, unauthorized or over-limit requests fail without crashes or cross-client exposure | `tests/boundaries.rs`, `tests/acl_*.rs` and conformance corpus | covered by project evidence |
| Restart/reconnect documents cached-data and in-flight status | [availability contract](../availability.md), executed drills and soak | covered; exact pilot artifact binding remains open |
| Both required .NET clients work, including hash-backed entries and absolute/sliding expiry | `benchmarks/dotnet-pilot`; parity run against Rillcache, Redis 8.10.2 and Valkey 9.1.2 | covered on dedicated host |
| Representative workload for 24 hours meets predeclared thresholds | Retained soak evidence described below; thresholds in `ci/pilot-soak-thresholds.json` | **soak passed; accepted as not rebound to the matrix binary** |
| Controlled-hardware .NET adapter matrix | [post-fix matrix](../benchmark-reports/tls-pilot-matrix-90324082.json) and [report](../benchmark-reports/tls-pilot-matrix-90324082.md); historical [raw](../benchmark-reports/tls-pilot-matrix-872-8b18f26a.json) and [report](../benchmark-reports/tls-pilot-matrix-872-8b18f26a.md) | **accepted for the declared workload; two cohorts remain 5–14% behind Valkey and the residual is tracked in #939** |
| Independent review of the exact candidate | [S1 scope and findings](../security/independent-review.md), `docs/security/review-registry.json` | **maintainer acceptance recorded; SO-2 independent review unfilled and not claimed** |
| Safe Rust and no third-party project dependencies | Application Rust forbids unsafe code, but the project ships reviewed rustls/Tokio/Mio/core-affinity dependencies | **requirement changed by owner decision to the reviewed, vendored exception set enforced by `tests/policy.rs`** |
| Deployment, networking, rotation, monitoring, limits, support and recovery documentation | `docs/containers.md`, `docs/tls.md`, `docs/observability.md`, [availability](../availability.md), [recovery runbook](../runbooks/single-node-recovery.md) | documentation present; support owner named (maintainer `macel94`, GitHub issues) |
| Immutable release identity and signed go/no-go for one named workload | Candidate digest and distributable package SHA-256 recorded; tag creation remains a separate owner action | **recorded** |

### Qualifying 24-hour soak

The frozen release binary passed `scripts/check_soak_thresholds.py` against the
predeclared thresholds. See the [completion record](https://github.com/macel94/rillcache/issues/872#issuecomment-7392342131); full evidence remains retained on the readiness host under
`/root/perf-evidence/pilot-soak-merged-97faf4c3/`. The report SHA-256 is
`fea2ef10cc71ee385c8480ada20e643827e99e9de2246815bc7b21e0edfdbb99` and the
grader SHA-256 is
`4c23c7a0a7f6133877915021258354fea693253b778c828fad481f32076895ed`. The
binary SHA-256 and source revision are recorded above. The 86,400-second run
completed 36,076,696 operations with zero errors, 32 recovered keys, graceful
stop, 1.483937-second recovery-to-PONG, 82.7 journal bytes per operation, and
6,373,376-byte peak RSS. This closes the soak threshold evidence only; it does
not bind the soak artifact to the matrix binary or qualify the profile. Earlier
failed/diagnostic soak evidence remains preserved and was not substituted for
this passing run.

## Recorded owner decisions (2026-12-07)

The decisions this page previously listed as outstanding are now recorded in
[owner-acceptance-2026-12-07.md](../acceptance/owner-acceptance-2026-12-07.md),
and the machine-checked registries carry the corresponding rows:

1. **Performance:** the post-fix matrix and the 8/16/32 TLS/plaintext sweep are
   accepted for the declared workload. Reference servers are **not** required to
   be beaten: 0.95×/2.76×/0.86×/1.04× versus Valkey with TLS at 0.844–0.850 of
   plaintext and p99 1.0–1.26× are accepted, with the remaining P1 gap tracked in
   #939 rather than waived silently.
2. **Security:** maintainer acceptance is recorded; `SO-2` independent review
   remains **unfilled** and independence is not claimed anywhere. F-01 and F-02
   are `risk-accepted` with written rationale for this private, authenticated,
   TLS-terminated profile; F-03 and F-04 remain medium and open and are accepted
   as known limits, not resolved.
3. **Dependency criterion:** changed by owner decision to the reviewed, vendored,
   policy-tested exception set. The literal zero-dependency wording is not
   restated as met.
4. **Operations:** support owner is the maintainer (`macel94`) through GitHub
   issues labelled `production-readiness`.
5. **Release identity:** source commit, measured and release binary digests and
   the distributable package SHA-256 are recorded. The soak remains explicitly
   not rebound to the matrix binary, and creating a release tag stays a separate
   owner action.
6. **Go/no-go:** signed for the declared workload only — one private, standalone,
   rebuildable cache instance with TLS and authenticated least-privilege access.

Outside that envelope (multi-tenant exposure, unauthenticated default mode,
durability guarantees, HA) the profile is not qualified and needs its own
evidence.
