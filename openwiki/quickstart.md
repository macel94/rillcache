---
type: contributor quickstart
title: Rillcache wiki quickstart
description: A compact task-routing map for coding agents working on Rillcache’s request path, ownership model, protocol, storage, operations, security and delivery evidence. Use it to find the owning page and focused proof without mistaking repository checks for production approval.
tags: [quickstart, navigation, architecture, operations, security, delivery, compatibility]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-30T18:40:05.049Z
sources:
  - id: openwiki-source-d9332865c23c8b4a4c8af05d
    resource: repo://.github/pr-workflow-gates.json
  - id: openwiki-source-ceeb2198548d67ca9caf06a8
    resource: repo://.github/workflows/advisory-comparisons.yml
  - id: openwiki-source-8037e2358a2c4f9b2c722a11
    resource: repo://AGENTS.md
  - id: openwiki-source-62efa77c0072f1d3ed3db38f
    resource: repo://docs/advisory-comparisons.md
  - id: openwiki-source-b043a13fb5b305282e0ccf86
    resource: repo://docs/client-sessions.md
  - id: openwiki-source-1453aa758a930efe85c45f2d
    resource: repo://docs/getting-started.md
  - id: openwiki-source-0117ac68a72ed7ce495ae997
    resource: repo://docs/persistence.md
  - id: openwiki-source-e600869a83d04cf90374b713
    resource: repo://docs/pr-quality-gate.md
  - id: openwiki-source-c23acd0ff2503357d054416d
    resource: repo://docs/production-readiness-gaps.md
  - id: openwiki-source-47a81750a327c234b48484fd
    resource: repo://docs/production-readiness/acceptance-runbook.md
  - id: openwiki-source-7971e767196d7ecc1b5342c0
    resource: repo://docs/readiness-loop-controller.md
  - id: openwiki-source-5f1fe7e7f1592897b27425c0
    resource: repo://docs/release-acceptance.md
  - id: openwiki-source-ac7cbaacb6b4f9b0c71806fd
    resource: repo://docs/tls.md
  - id: openwiki-source-012f2c78e3b1446dfc35803f
    resource: repo://Makefile
  - id: openwiki-source-221aa0ee0d2f1d9c33e74f77
    resource: repo://ops/systemd/rillcache-pi-wake.service
  - id: openwiki-source-cbcfb955e1f24231df713eb3
    resource: repo://ops/systemd/rillcache-pi-wake.timer
  - id: openwiki-source-23775c3de52f3ab95a13cb8b
    resource: repo://README.md
  - id: openwiki-source-410d3fefc7798566d20de855
    resource: repo://scripts/advisory_comparison.py
  - id: openwiki-source-45a125f1d540c62528d46538
    resource: repo://scripts/rillcache_pi_wake.py
  - id: openwiki-source-3f918b9adab04b6e5aaff62e
    resource: repo://scripts/test_advisory_comparison.py
  - id: openwiki-source-ccfe8cc4504f25c304787a46
    resource: repo://src/engine.rs
  - id: openwiki-source-b55a21a31ede1b56cd31a6a6
    resource: repo://src/main.rs
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-cee75ed2a6d71c1c027b379c
    resource: repo://src/server/ocsp.rs
  - id: openwiki-source-6547ad77aa21e207968c77ed
    resource: repo://src/server/ocsp/authentication.rs
  - id: openwiki-source-bf6cda76234f60dd7eecaa7f
    resource: repo://src/session/mod.rs
  - id: openwiki-source-decd3d2436e24c1119cf9879
    resource: repo://tests/native_tls.rs
  - id: openwiki-source-46f55b5544267461612a33c1
    resource: repo://tests/report_workflow.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-30T14:49:03.182Z" }
---

# Rillcache wiki quickstart

Rillcache is early-stage software for development and evaluation: it is **not
production ready** and is not a drop-in Redis replacement. Treat this page as a
coding-agent route map, not a product guide. Start with [compatibility and
production gaps](boundaries/compatibility-and-production-gaps.md) for the tested
profile, exclusions and readiness evidence; the canonical checklist is
[`docs/production-readiness-gaps.md`](../docs/production-readiness-gaps.md).

## Orient yourself

Read the repository [README](../README.md), [contribution rules](../CONTRIBUTING.md)
and [agent instructions](../AGENTS.md). The native binary defaults to
`127.0.0.1:6379`; authentication and append-only persistence are off by default.
Important defaults include 128 clients, a 64 MiB key/value payload budget, 1 MiB
bulk and 2 MiB frame limits, 30-second idle and write-stall timeouts, a 60-second
incomplete-frame deadline and a 25-second shutdown deadline. The payload budget is
not an RSS or process-memory limit. Use [configuration and startup](operations/configuration-and-startup.md)
for precedence, validation, secrets, TLS and healthchecks.

A safe first run is loopback-only and uses the pinned offline toolchain:

```sh
cargo run --locked --offline --release --bin rillcache
redis-cli -2 PING
```

`--check-config` is the validation-only path: it must be the first argument and
returns without binding, starting workers or opening journal/audit resources. A
normal run installs signal supervision, serves until cancellation, then joins
workers; enabled journal flushing contributes to the shutdown result. Native TLS
1.3 is an optional distinct listener, so enabling it does not remove plaintext.
See [runtime overview](architecture/runtime-overview.md) before changing
listeners, workers, I/O mode or shutdown, and [request lifecycle](architecture/request-lifecycle.md)
for transport-to-session flow.

## Route a change

| If you are changing… | Read this first | Then check |
| --- | --- | --- |
| Process startup, workers, runtime modes or shutdown | [Runtime overview](architecture/runtime-overview.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| Socket acceptance, framing, TLS, OCSP or bounded I/O | [Network frontends](architecture/network-frontends.md) | [Request lifecycle](architecture/request-lifecycle.md) |
| RESP parsing, sessions, authentication, dispatch or replies | [Request lifecycle](architecture/request-lifecycle.md) | [Client sessions and discovery](protocol/client-sessions-and-discovery.md) |
| Owners, shards, mailboxes, reservations or concurrency | [Ownership and sharding](architecture/ownership-and-sharding.md) | [Transactions, blocking and Pub/Sub](features/transactions-blocking-and-pubsub.md) |
| Commands, collections, atomicity or unsupported commands | [Data types and commands](features/data-types-and-commands.md) | [Data model and expiry](storage/data-model-and-expiry.md) |
| Expiry, payload accounting, eviction or memory bounds | [Data model and expiry](storage/data-model-and-expiry.md) | [Observability and health](operations/observability-and-health.md) |
| Transactions, blocking, pause, notifications or Pub/Sub | [Transactions, blocking and Pub/Sub](features/transactions-blocking-and-pubsub.md) | [Ownership and sharding](architecture/ownership-and-sharding.md) |
| Append-only journal, fsync, replay, rewrite or backup | [Persistence and recovery](storage/persistence-and-recovery.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| Authentication, ACLs, certificates, CRLs, OCSP or audit | [Security and audit](operations/security-and-audit.md) | [Network frontends](architecture/network-frontends.md) |
| Metrics, command statistics, latency, health or readiness | [Observability and health](operations/observability-and-health.md) | [Configuration and startup](operations/configuration-and-startup.md) |
| Redis/Valkey expectations or deployment claims | [Compatibility and production gaps](boundaries/compatibility-and-production-gaps.md) | [Client sessions and discovery](protocol/client-sessions-and-discovery.md) |
| Tests, protected CI, benchmarks, release or acceptance | [Testing and delivery](development/testing-and-delivery.md) | [Compatibility and production gaps](boundaries/compatibility-and-production-gaps.md) |
| Advisory collection, mixed-traffic or deployment comparisons | [Testing and delivery](development/testing-and-delivery.md) | [`docs/advisory-comparisons.md`](../docs/advisory-comparisons.md) |

The normal request path keeps connection-local policy separate from owner
execution: `Session` owns protocol and session state, while local or deferred
work reaches a data owner. Follow [request lifecycle](architecture/request-lifecycle.md)
and [ownership and sharding](architecture/ownership-and-sharding.md) for ordering,
mailbox admission and failure semantics.

```mermaid
sequenceDiagram
    participant Client
    participant Frontend
    participant Session
    participant Owner
    Client->>Frontend: RESP bytes
    Frontend->>Session: frame and connection policy
    Session->>Session: auth, transaction and command state
    alt connection-local command
        Session-->>Frontend: reply bytes
    else data command
        Session->>Owner: local or deferred execution
        Owner-->>Session: result and ordering signal
        Session-->>Frontend: encoded reply
    end
    Frontend-->>Client: RESP reply
```

This diagram shows the bounded request path; the owning pages define exact
command, ordering and failure rules.

## Safe change loop

1. **Find the state owner.** Read callers, callees and focused tests around the
   process, transport, session, owner, journal or release gate you will change.
2. **Record the boundary.** Before editing, note limits, wire formats, ordering,
   concurrency, persistence and failure semantics. Do not turn a local test into
   a broader compatibility claim.
3. **Test edges first.** Cover invalid arguments, fragmented input, limits, slow
   readers, persistence failures and shutdown paths as relevant. Use ephemeral
   ports and managed server handles; never use fixed sleeps for readiness.
4. **Widen validation deliberately.** During editing run a filtered locked,
   offline Cargo test or `make dev-check`; after a logical change run `make test`,
   then `make ci`. `make test` runs the full Cargo suite under worker modes `0`,
   `1` and `4`. `make check` adds formatting, all-target Clippy, the readiness-loop
   test, the constrained one-CPU path and opt-in Tokio coverage; `make ci` runs
   `check`, release smoke validation and the core benchmark. These are scoped
   evidence, not production approval. See [testing and delivery](development/testing-and-delivery.md).
5. **Run specialist proof where relevant.** Use `make command-matrix` for the
   advertised command surface, `make acceptance-check` for the acceptance
   registry and negative controls, `make test-storage-faults` for real storage
   faults (a privileged, bounded-tmpfs test), and `make restore-drill` for the
   measured backup/restore drill. `make release` builds release binaries;
   `make bench` is the broader local benchmark, while `make compare` adds the
   pinned Redis and Valkey comparison. Preserve raw failures, benchmark cohorts,
   environment metadata and exact candidate identity.

Protected delivery requires the live workflow contexts, benchmark thresholds and
policy checks; do not bypass gates, reuse historical passes or convert a CI pass,
local image or benchmark into a production claim. See [testing and delivery](development/testing-and-delivery.md)
and [repository controls](../AGENTS.md).

### Advisory comparisons are a separate evidence lane

Use `make advisory-test` for the offline harness checks, then `make advisory-compare`
with pinned Redis and Valkey builds for matched `collections`, `mixed` or
`deployment` cases. The harness records case setup, rotated-round medians, binary
identity, runner details and refusal reasons; missing capabilities are
`not-comparable`, while protocol/state errors or incomplete rounds invalidate the
run. The hosted workflow is manual-only on the standard `ubuntu-24.04` hosted runner;
it records the runner shape and tool/binary provenance, then uploads `report.json`,
`report.md` and `environment.txt` as a separate artifact. See
[`docs/advisory-comparisons.md`](../docs/advisory-comparisons.md) and [testing and
delivery](development/testing-and-delivery.md).

These comparisons are **advisory only**: they are not PR gates, release acceptance,
performance sign-offs or production evidence. Do not use an advisory result, a
benchmark or a CI pass to claim deployment readiness or compatibility beyond the
measured case.

## Readiness-loop maintenance

The ten-minute systemd timer is only a lightweight poller: it invokes the
oneshot `rillcache-pi-wake.service`, which runs the versioned
[`scripts/rillcache_pi_wake.py`](../scripts/rillcache_pi_wake.py). Maintain the
behaviour in that controller and the versioned
[`scripts/production-readiness-loop-prompt.md`](../scripts/production-readiness-loop-prompt.md),
not by editing timer activity as if it were acceptance evidence. The controller
checks the pinned tmux pane and process identity, a completed idle transcript turn
and an empty composer before sending input. It requires an explicit `WAITING` or
`CONTINUE` marker; missing markers continue rather than suppressing work.

When waiting, it fingerprints relevant GitHub state, coalesces changes for at
least one hour, and performs a 24-hour heartbeat. It fails closed when that state
cannot be read, honours `PAUSE-PI-WAKE`, and atomically stores only operational
wake state. Run `make test-readiness-loop` (or its underlying Python test) when
changing this path. Install and enable the packaged units only after verifying
the intended pane, transcript and process identity; a timer firing or a wake is
not readiness progress. The [controller design](../docs/readiness-loop-controller.md)
and [configuration and startup](operations/configuration-and-startup.md) are the
routing points for operational changes.

## Current security and readiness watch

Native TLS is TLS 1.3 only and remains a separate listener. The server supports
exact-name SNI, operator-triggered atomic certificate/OCSP/CA/CRL rotation and
verified client-certificate-to-ACL mapping. OCSP is **stapling**, not automatic
status fetching: `src/server/ocsp.rs` rejects unsuccessful, wrong-type, malformed,
revoked, unknown, future or stale responses, and
`src/server/ocsp/authentication.rs` binds an issuer-signed SHA-256 response to the
served leaf. `--tls-require-ocsp` makes a missing staple fail closed for the
default or SNI identity. See [security and audit](operations/security-and-audit.md),
[`docs/tls.md`](../docs/tls.md) and the focused [`tests/native_tls.rs`](../tests/native_tls.rs).
Human TLS interoperability/security acceptance remains open in S5; do not describe
native TLS as independently approved.

The readiness checklist currently records S5 (human TLS/security acceptance) and
V3 (human release acceptance) as open. The release acceptance contract requires
candidate-specific `profile`, `security`, `performance`, `recovery` and `release`
scopes; maintainers or independent reviewers may sign the first four and the
release owner signs `release`. CI, PR approval and machine checkers are supporting
evidence, not sign-off. Check the [acceptance runbook](../docs/production-readiness/acceptance-runbook.md),
[release acceptance registry](../docs/release-acceptance.md) and
[`docs/acceptance/findings.tsv`](../docs/acceptance/findings.tsv) for the current
candidate state. A passing preflight or `make acceptance-check` does not authorise
deployment.

## Compatibility and storage boundaries

Append-only mode is private RESP journal storage under `--dir`, with `always`,
`everysec` and `no` fsync policies, checksums and optional HMAC-SHA256
authentication. Replay accepts only a torn final group and rejects committed
corruption. Rewrite is cooperative or synchronous, not background or forked; the
backup tool supports offline verification, backup and restore. There is no RDB
format or Redis AOF interchange, replication/failover/cluster topology, or
restored stream consumer pending state. Journal append or sync failure must not
present later writes as durable. Route format and recovery changes to
[persistence and recovery](storage/persistence-and-recovery.md).

Compatibility is tested but bounded. Check the commands, protocol dialect and
client behaviour an application actually uses; do not generalise from one command
test. The declared profile excludes or bounds scripting/functions, modules,
multiple databases, serialization interchange, replication and cluster behaviour.
The canonical checklist remains **not production ready**: production claims also
depend on the declared profile, recovery and durability evidence, availability
boundaries, human security review, resource accounting, realistic performance/SLO
evidence and operational runbooks. Use [compatibility and production gaps](boundaries/compatibility-and-production-gaps.md)
for the evidence map, not this quickstart.

## Grounded claims

The navigation above is grounded in the current source and evidence at
[`Makefile`](../Makefile#L25-L127), [`AGENTS.md`](../AGENTS.md#L1-L25),
[`.github/pr-workflow-gates.json`](../.github/pr-workflow-gates.json#L2-L116),
[`.github/workflows/advisory-comparisons.yml`](../.github/workflows/advisory-comparisons.yml#L1-L106),
[`docs/advisory-comparisons.md`](../docs/advisory-comparisons.md#L1-L93),
[`scripts/advisory_comparison.py`](../scripts/advisory_comparison.py#L1-L35),
[`scripts/test_advisory_comparison.py`](../scripts/test_advisory_comparison.py#L1-L24),
[`tests/documentation.rs`](../tests/documentation.rs#L1-L39),
[`tests/report_workflow.rs`](../tests/report_workflow.rs#L1-L59),
[`README.md`](../README.md#L39-L50), [`docs/README.md`](../docs/README.md#L63-L78),
[`src/main.rs`](../src/main.rs#L31-L32), [`src/server.rs`](../src/server.rs#L191-L260),
[`src/session/mod.rs`](../src/session/mod.rs#L1-L68), [`src/engine.rs`](../src/engine.rs#L1-L70),
[`docs/readiness-loop-controller.md`](../docs/readiness-loop-controller.md#L3-L11),
[`scripts/rillcache_pi_wake.py`](../scripts/rillcache_pi_wake.py#L102-L243),
[`ops/systemd/rillcache-pi-wake.service`](../ops/systemd/rillcache-pi-wake.service#L1-L10),
[`ops/systemd/rillcache-pi-wake.timer`](../ops/systemd/rillcache-pi-wake.timer#L1-L11),
[`docs/production-readiness-gaps.md`](../docs/production-readiness-gaps.md#L62-L70),
[`docs/production-readiness/acceptance-runbook.md`](../docs/production-readiness/acceptance-runbook.md#L2-L24),
[`docs/release-acceptance.md`](../docs/release-acceptance.md#L7-L31),
[`docs/tls.md`](../docs/tls.md#L181-L230) and [`tests/native_tls.rs`](../tests/native_tls.rs#L1775-L1805).
These paths and tests are authoritative when this map conflicts with a generated
summary or an older design note.
