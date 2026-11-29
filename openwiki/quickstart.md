---
type: contributor quickstart
title: Rillcache wiki quickstart
description: A task-routing map for changing Rillcache safely, covering startup, request ownership, TLS, persistence, benchmarks, release acceptance and production boundaries. It points to focused wiki pages and the repository evidence that must be checked before a change is called ready.
tags: [quickstart, navigation, architecture, operations, delivery, compatibility]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T13:56:47.521Z
sources:
  - id: openwiki-source-a1df48dc3e1e0da5b9487e78
    resource: repo://.github/workflows/benchmarks.yml
  - id: openwiki-source-f317ee207e1653d2033c81a4
    resource: repo://CONTRIBUTING.md
  - id: openwiki-source-bb1ebe868e35e9e500714501
    resource: repo://Dockerfile
  - id: openwiki-source-b043a13fb5b305282e0ccf86
    resource: repo://docs/client-sessions.md
  - id: openwiki-source-491734283c0612f21b1858f0
    resource: repo://docs/compatibility.md
  - id: openwiki-source-37d619b6bb7c649a39dcca8f
    resource: repo://docs/containers.md
  - id: openwiki-source-1453aa758a930efe85c45f2d
    resource: repo://docs/getting-started.md
  - id: openwiki-source-0117ac68a72ed7ce495ae997
    resource: repo://docs/persistence.md
  - id: openwiki-source-e600869a83d04cf90374b713
    resource: repo://docs/pr-quality-gate.md
  - id: openwiki-source-c23acd0ff2503357d054416d
    resource: repo://docs/production-readiness-gaps.md
  - id: openwiki-source-5f1fe7e7f1592897b27425c0
    resource: repo://docs/release-acceptance.md
  - id: openwiki-source-0459bddad56312b433da4cce
    resource: repo://docs/release-lifecycle.md
  - id: openwiki-source-012f2c78e3b1446dfc35803f
    resource: repo://Makefile
  - id: openwiki-source-23775c3de52f3ab95a13cb8b
    resource: repo://README.md
  - id: openwiki-source-ccfe8cc4504f25c304787a46
    resource: repo://src/engine.rs
  - id: openwiki-source-b156f0c5004fc1ca4c6d7464
    resource: repo://src/engine/data.rs
  - id: openwiki-source-ed8bf05e307c6278442542c2
    resource: repo://src/lib.rs
  - id: openwiki-source-b55a21a31ede1b56cd31a6a6
    resource: repo://src/main.rs
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-bf6cda76234f60dd7eecaa7f
    resource: repo://src/session/mod.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T13:56:47.521Z" }
---

# Rillcache wiki quickstart

Rillcache is an early-stage, safe-Rust Redis-compatible server for development and
evaluation. It is **not production ready** and is not a drop-in Redis replacement.
Use this page as a routing map, not as a second implementation manual: find the
owning boundary, read its focused page and tests, then verify the exact behaviour
against the repository before changing it.

## Choose the right domain

| Task | Start here |
| --- | --- |
| Process startup, listeners, workers, signals, TLS or shutdown | [Runtime overview](architecture/runtime-overview.md) and [Configuration and startup](operations/configuration-and-startup.md) |
| Trace bytes to a reply, including admission and side effects | [Request lifecycle](architecture/request-lifecycle.md) |
| Change socket accept, TLS handshake/reload, OCSP or write stalls | [Network frontends](architecture/network-frontends.md) |
| Change the journal, replay, compaction, backup or recovery | [Persistence and recovery](storage/persistence-and-recovery.md) |
| Change authentication, ACLs, secret files, certificates or denial records | [Security and audit](operations/security-and-audit.md) |
| Change health probes, SLO evidence or operational signals | [Observability and health](operations/observability-and-health.md) |
| Run tests, benchmarks or delivery checks | [Testing and delivery](development/testing-and-delivery.md) |
| Decide whether a Redis feature or deployment claim is supported | [Compatibility and production boundaries](boundaries/compatibility-and-production-gaps.md) |

For command, session, data-model and ownership details, follow the links from the
request-lifecycle and runtime pages rather than duplicating those inventories here.

## The change loop

1. **Locate ownership.** Identify the process, transport, session, execution owner,
   journal or release gate that owns the behaviour. Read its callers, state owner
   and focused tests; do not infer ownership from a similarly named option.
2. **State the boundary.** Record binary data, limits, ordering, concurrency,
   failure and compatibility expectations before editing. A passing command test
   does not establish a production SLO or a Redis support claim.
3. **Make a small change and test its edges.** Add unit and wire-level coverage,
   including invalid arguments, limits, fragmented input, slow clients and
   failure paths where relevant. Use ephemeral ports and managed server handles;
   do not use fixed sleeps for readiness.
4. **Run evidence in widening circles.** Start with a focused test, then run the
   complete local matrix and the domain-specific durability, recovery, acceptance
   or benchmark checks. Preserve exact-head identity, raw cohorts and losses.
5. **Review delivery evidence.** A local pass, image, artifact or benchmark win is
   not by itself release acceptance or production readiness. Check the live policy,
   candidate commit, required workflows and acceptance registry before making a
   claim.

The repository requires branch-only work: keep `main` untouched, update it with
fast-forward-only pulls, and use the pinned offline toolchain. A useful editing
sequence is:

```sh
git fetch --prune origin
git status --short
git pull --ff-only
cargo fmt --all -- --check
make dev-check
make test
make ci
```

`make dev-check` is editing feedback. `make test` exercises the supported execution
modes; `make ci` adds constrained/async checks, release smoke and core benchmark
checks. Focused checks are not delivery evidence.

## Startup and operations map

The native binary starts on `127.0.0.1:6379`; authentication, TLS and persistence
are off by default. `--check-config` validates startup options without binding a
socket. A normal run constructs the server, installs signal supervision, reports
plain and optional TLS addresses, runs until a stop signal, then joins workers and
reports whether the enabled journal was flushed. See [configuration and
startup](operations/configuration-and-startup.md) for parsing, bounded config files,
validation ordering, secret handling, healthchecks and deployment entrypoints.

Current defaults include 128 clients, a 64 MiB key/value payload budget, 1 MiB bulk
and 2 MiB frame limits, a 30-second idle timeout, a 60-second incomplete-plaintext
frame deadline, a 30-second pending-write stall deadline and a 25-second shutdown
deadline. The payload budget is **not** an RSS or process-memory limit; metadata,
indexes, buffers, threads and sockets also consume memory. A declared memory bound
is a separate opt-in configuration. These defaults are defined by `Config::default`
and the startup documentation, not by container resource limits.

```sh
cargo run --locked --offline --release --bin rillcache
redis-cli -2 PING

# Validate configuration without binding a socket
rillcache --check-config --bind 127.0.0.1:6380

# Optional native TLS 1.3 and append-only persistence
rillcache --tls-bind 127.0.0.1:6381 --tls-cert-file server.pem --tls-key-file server.key
rillcache --appendonly yes --dir /data --appendfsync always
```

TLS is a distinct native TLS 1.3 listener. Certificate chains, keys, optional
OCSP staples, SNI identities, client CA/CRL checks, certificate-to-user mappings
and reload triggers have their own security and frontend boundaries; mount secret
files read-only and do not assume that enabling TLS makes plaintext safe to expose.

## Durability and recovery map

Append-only mode writes a private RESP command journal under `--dir`; `appendfsync`
is `always`, `everysec` or `no`. Authenticated journals use HMAC-SHA256 and an
anchor is required for authenticated rollback/truncation. Replay ignores only a
torn final group and fails on committed corruption. Append or sync failure is
surfaced and prevents later writes being presented as durable. Rewrite is
synchronous/cooperative rather than background or forked. `rillcache-backup`
provides offline verification, backup and restore.

The supported boundary remains narrower than a durable system of record: there is
no RDB format or Redis AOF interchange, no replication/failover/cluster topology,
and stream consumer pending state is not restored after restart. Run
`make test-storage-faults` for bounded ENOSPC/short-write/rewrite faults and
`make restore-drill` for the measured restore exercise when changing durability.
Route detailed format, ownership and failure semantics to [persistence and
recovery](storage/persistence-and-recovery.md).

## Benchmark, acceptance and release map

Use `make bench` for local microbenchmarks and `make compare` only with the pinned
competitor setup and retained environment metadata. The comparative workflow
first runs `make check`, measures each fsync policy and rewrite pause, then records
rotated-order cohorts for default, pipeline and separated server/client CPU
budgets. Its optional mixed-workload soak is manually dispatched and is evidence,
not a pull-request gate. Never select the fastest sample, discard losses or turn a
shared-runner comparison into a universal SLO.

For delivery, use `make command-matrix` and `make acceptance-check` where relevant.
The release cutter requires the exact candidate head, version and changelog,
release notes with compatibility and rollback limits, and the required workflow
state. Release acceptance is separate: the five scopes are profile, security,
performance, recovery and release; security requires an independent reviewer, and
unassigned or withheld rows do not count as acceptance. See [testing and
delivery](development/testing-and-delivery.md) and the repository's [release
acceptance](../docs/release-acceptance.md) and [release lifecycle](../docs/release-lifecycle.md).

## Compatibility and production boundary

The canonical checklist says **NOT PRODUCTION READY**. It still records gaps in
compatibility breadth, durability and recovery evidence, availability topology,
independent security review, resource accounting, realistic performance/SLO
evidence and operational runbooks. The current experimental `v0.1.0` release is
not production approval; `latest` and `main` container tags carry no stability
promise. Do not promote a benchmark result, passing CI run, container image or
published binary into a production claim. Use [Compatibility and production
boundaries](boundaries/compatibility-and-production-gaps.md) for the current
profile, exclusions and readiness checklist.
