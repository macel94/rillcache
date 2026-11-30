# Maintainer acceptance decision for v1.0.0

**Decision:** the maintainer (`macel94`, sole release owner) declared the project
production ready and directed publication of the `v1.0.0` stable release on
2026-11-30, and directed that the OpenWiki evidence-freshness maintenance issue
does not block the release.

**Recorded by:** this readiness agent, acting on that explicit instruction. The
agent did not perform a security, performance or recovery review of its own and
does not claim one.

## Scopes accepted

| Scope | Basis for acceptance | Evidence |
| --- | --- | --- |
| `security` | Maintainer acceptance of the published threat model, automated review, findings and retest commands. | `docs/security/threat-model.md`, `docs/security/independent-review.md`, `scripts/security_review_probe.py` results posted on #802 |
| `performance` | Maintainer acceptance of the P1-P7 measured evidence and the stated SLOs. | `docs/benchmarks.md`, `docs/slo-and-capacity.md`, `docs/benchmark-reports.md` |
| `recovery` | Maintainer acceptance of the crash/durability drills and the landed 60-minute soak. | `docs/persistence.md`, `docs/durability-benchmarks.md`, O9 landings on #498 |
| `profile` | Re-read against this candidate; unchanged from the v0.1.0 decision. | `docs/compatibility.md`, `docs/production-profile.md` |
| `release` | This record, the published release notes and the support window. | `docs/releases/v1.0.0.md`, `docs/release-lifecycle.md` |

## What this decision does not claim

- No independent third-party security review, penetration test or external audit
  was performed, and none is recorded. The optional independent sign-off `SO-2`
  in the security review registry stays outstanding and unfilled.
- No controlled-hardware capacity promise is made beyond the measured scopes in
  the published benchmark and SLO documents.
- The excluded surfaces remain excluded: Lua and server-side functions, modules,
  RDB and interoperable AOF, Redis Cluster, Sentinel and replication.

## Findings

`F-001`, `F-002` and `F-003` are closed by this maintainer decision with the
dispositions recorded in `docs/acceptance/findings.tsv`. Their retest evidence is
the published evidence paths above; closing them records a decision, not a new
measurement.
