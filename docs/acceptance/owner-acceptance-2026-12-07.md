# Pilot acceptance record — 2026-12-07

Maintainer acceptance for the declared pilot profile
`rillcache-standalone-0.1-draft`, recorded so the machine-checked registries
(`docs/acceptance/signoffs.tsv`, `docs/acceptance/findings.tsv`) can bind the
decision to one candidate. This is **maintainer acceptance, not independent
review**; `SO-2` remains unfilled and must never be described as independent.

## Candidate identity

| Field | Value |
| --- | --- |
| Source commit | `90324082ce7792b8e452fb82ad460bacec634ace` |
| Measured TLS matrix binary | `72c5b52467f28922ca7c1a7ff71d1186c512af92492ed6596bb27915af2c3dfe` (built on the dedicated host from that commit, clean worktree) |
| Release binary, clean-tree build | `119c3c9add2f7092ec6821a70a0e941b5e3e6718b1019399cffe0e7635737ec2` |
| Benchmark binary, clean-tree build | `5575c633d6ca58799f809c162416456e6cfc6cd2fa53b919b202412b2feb3440` |
| Package archive (`rillcache-linux-x86_64.tar.gz`) | `ad19fcccf24d0bc999a89bff8a736a3f338b08e46d56d6d71c769f00db1a05c6` |
| Toolchain | Rust `1.100.1` (`rust-toolchain.toml`), vendored crates, `--locked --offline` |
| Chart of record | [pilot qualification package](../production-readiness/pilot-qualification.md) |

The measured binary and the clean-tree artifacts are two builds of the same
source commit, not byte-identical: the release path embeds different build
directories. Byte-identity is **not** claimed between them. The measured matrix
is bound to the source commit and to the measured binary digest, which is what
the earlier matrix lacked.

## Decisions recorded

### 1. Performance (accepted, without benchmark superiority)

The measured evidence is accepted for the declared workload. Baseline on the
candidate, TLS on, persistence off, 32 connections, 10,000 keys, 1 KiB and 16 KiB
values, P1/P16:

| Cohort | Rillcache | Redis 8.10.2 | Valkey 9.1.2 | Rillcache / Valkey |
| --- | --: | --: | --: | --: |
| 1 KiB P1 | 43,402 | 46,183 | 45,462 | 0.95× |
| 1 KiB P16 | 134,800 | 49,405 | 48,867 | 2.76× |
| 16 KiB P1 | 17,899 | 21,181 | 20,782 | 0.86× |
| 16 KiB P16 | 22,392 | 21,840 | 21,550 | 1.04× |

Reference servers are not required to be beaten for this profile. The accepted
residual is: 5% behind Valkey at 1 KiB/P1, 14% behind at 16 KiB/P1, flat 16 KiB
throughput versus the pre-fix build, and an 8/16/32 TLS-versus-plaintext cost of
0.844–0.850 throughput with p99 at 1.0–1.26×. The connection-count collapse and
the 131.072 ms P16 tail that motivated #897 no longer reproduce. Follow-on
improvement is tracked separately in #939; accepting this baseline does not close
that work.

### 2. Security (maintainer acceptance, independence not claimed)

The published threat model, review scope, tracked findings and retest commands
are accepted for this candidate by the maintainer, in the same shape as the
v1.0.0 decision. `SO-2` independent review remains **unfilled**; nothing here may
be described as independent review. Residual risks accepted, with rationale:

- **F-01** — the implicit no-password default user with unbounded unauthenticated
  sessions applies to default mode only. The pilot profile requires TLS plus
  authenticated, least-privilege access and fails closed without it, so the
  exposure is out of scope for this deployment. Unchanged default behaviour is
  documented rather than silently altered.
- **F-02** — the RSS bound is enforced on the derived payload budget, not a hard
  allocator cap; allocator-level accounting would require swapping the allocator,
  which is outside the reviewed dependency set, and kernel OOM behaviour needs
  dedicated-hardware drills. Accepted as a documented limit for a single private
  instance with a declared bound.
- **F-03** (slow-client fairness) and **F-04** (terminator anti-bypass
  attestation) remain medium and open in the security registry; both are recorded
  as known limits rather than resolved. They are accepted for this profile
  because the instance is private, single-tenant and terminates TLS in-process.

### 3. Dependency criterion (requirement change, authorised)

The umbrella issue's literal "no third-party dependencies, including
transitive" requirement is not met: the project ships reviewed `rustls`,
`Tokio`, `Mio` and `core-affinity` exceptions with vendored transitives under
`tests/policy.rs`. For this pilot profile the requirement is changed to "no
dependencies outside the reviewed, vendored and policy-tested exception set",
which is what `docs/requirements.md` and `tests/policy.rs` enforce. This is an
explicit requirement change, not a relabelling of the exceptions as zero
dependencies.

### 4. Operations (support ownership named)

Support owner: **Francesco Belacca (`macel94`)**, the repository maintainer.
Support channel: GitHub issues on `macel94/rillcache`, labelled `production-readiness`.
Response expectations, escalation and the rollback position are in
[release notes](../releases/v1.0.0.md) and the
[single-node recovery runbook](../runbooks/single-node-recovery.md).

### 5. Release identity

Identity for this candidate is the source commit plus the digests above. The
package archive digest is the distributable identity and is recorded here rather
than pushed as a release tag: creating the tag is an owner action, and the pilot
decision references the digest so it does not depend on a tag existing.

## Go/no-go

**GO for the declared workload only**: one private, standalone, rebuildable cache
instance; TLS 1.3 with authenticated least-privilege access; no HA, replication,
failover, durability guarantee, sessions, locks, queues or idempotency records.

Anything outside that envelope — multi-tenant exposure, default-mode
(unauthenticated) exposure, durability claims, or HA — is out of scope and needs
its own evidence.

## Non-claims

- Not independent security review; `SO-2` is unfilled.
- Not H/A, replication or failover capability.
- Not a durability guarantee; the journal remains a documented, bounded feature.
- Not a benchmark ranking position; references are not required to be beaten.
- Not acceptance of F-03/F-04 as resolved; they are accepted residual limits.
