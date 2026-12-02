# Pilot qualification package

Part of the [production-readiness plan](../production-readiness.md). This page is
the decision record for issue #872: it collects the evidence a named owner needs to
answer one question — *can this exact release be operated for one private,
standalone, rebuildable cache workload?* — and it says plainly what is still
missing. It is not a production-readiness claim.

## Declared scope

| Field | Value |
| --- | --- |
| Profile | `rillcache-standalone-0.1-draft` ([profile](../production-profile.md)) |
| Workload | One private standalone instance, rebuildable cache data, no sessions, locks, queues or idempotency records |
| Topology | One process, one local volume, external health routing; no replication, failover or cluster |
| Transport | TLS 1.3 with authenticated, least-privilege access |
| Owner | **Unassigned — this is an owner-level item, not an engineering one** |
| Decision | **Pending**: no go/no-go is recorded here |

## Acceptance criteria and their evidence

| Criterion (#872 EARS) | Evidence | State |
| --- | --- | --- |
| Common behaviour for the supported command subset matches pinned Redis and Valkey | differential corpus, profile matrix and Tcl matrix in the protected PR checks | covered |
| Startup requires TLS and authenticated, least-privilege access and fails closed when security configuration is missing or invalid | `--tls-require-ocsp`, ACL validation, `docs/tls.md`, `tests/native_tls.rs`, `tests/ocsp_fetch.rs` | covered |
| Limits, rejection and eviction counters, and per-connection pipeline ordering are preserved | `INFO`/OpenMetrics surface, `tests/clients.rs`, conformance `pipeline_order` check | covered |
| Malformed, unauthorized or over-limit requests fail without crashing or cross-client exposure | `tests/boundaries.rs`, `tests/acl_*.rs`, conformance `empty_value_distinct_from_missing` | covered |
| Restart or reconnect documents cached-data and in-flight status | [single-node availability contract](../availability.md) and its executed drills, plus the 24-hour soak | covered |
| Both required .NET clients work (StackExchange.Redis and the caching adapter, hash-backed entries, absolute and sliding expiry) | `benchmarks/dotnet-pilot`, client parity across rillcache, Redis 8.10.2 and Valkey 9.1.2 | covered on a rented host |
| Representative workload for 24 hours with declared thresholds | `scripts/soak.py` with pre-declared bounds in `ci/pilot-soak-thresholds.json`, graded by `scripts/check_soak_thresholds.py` | see the evidence table below |
| Controlled-hardware benchmark with the .NET adapter | `scripts/dotnet_benchmark.py` on a rented dedicated-vCPU host, recorded by `scripts/pilot_report.py` | see the evidence table below |
| Independent review of the exact candidate | tracked as S1 in the [canonical gap list](../production-readiness-gaps.md) | **outstanding (owner/external)** |
| Safe Rust, no third-party project dependencies | application code is `#![forbid(unsafe_code)]`; the reviewed rustls/Tokio/mio/core-affinity transitives are vendored by explicit policy | **exception, stated below** |
| Documentation: deployment, networking, rotation, monitoring, limits, support ownership, recovery | `docs/containers.md`, `docs/tls.md`, `docs/observability.md`, [availability](../availability.md), [recovery runbook](../runbooks/single-node-recovery.md) | covered; support ownership is an owner-level item |

## Evidence records

| Run | Record | Result |
| --- | --- | --- |
| Protected 20-condition Valkey gate on a dedicated host | [pilot-gate-f2ae4df3](../acceptance/pilot-gate-f2ae4df3.md) | **PASS 20/20**, +2.9% to +40.7% per condition |
| 24-hour soak with pre-declared thresholds | pending run | — |
| Declared .NET adapter matrix on a dedicated host | pending run | — |

Every record is generated from raw evidence by `scripts/pilot_report.py`; no number
is transcribed by hand.

## Dependency exception, stated instead of hidden

The #872 text asks for "no third-party project dependencies, including transitive,
optional, build, development or vendored dependencies". That is not what this
project is: it ships reviewed vendored transitives for rustls, Tokio, Mio and
core-affinity, with `CONTRIBUTING.md` recording the review and `vendor-config.toml`
pinning the offline build. The criterion is therefore met **only** in the sense of
"safe first-party Rust plus a small, reviewed, vendored dependency set". A decision
that needs literal zero dependencies cannot use this project.

## What the owner still has to decide

1. **Support ownership**: name the operational owner and the support channel.
2. **Independent security review (S1)**: an external review of RESP parsing,
   authentication, ACLs, TLS and resource-exhaustion handling for this exact
   candidate.
3. **Release identity**: the immutable artifact digest and the release tag.
4. **Go/no-go**: sign the decision for a named workload, or reject it.

Until those are recorded, the profile stays a draft and this package is an
evidence bundle, not an acceptance.
