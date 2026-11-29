---
type: contributor quickstart
title: Rillcache wiki quickstart
description: A task-oriented route through Rillcache's request path, ownership model, storage invariants, sessions, operations and compatibility boundaries. It also gives safe local build, test, refresh and delivery-audit commands.
tags: [quickstart, navigation, architecture, operations, compatibility]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T10:44:47.088Z
sources:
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
generated: { by: "openwiki/0.9.0", at: "2026-11-29T10:44:47.088Z" }
---

# Rillcache wiki quickstart

Rillcache is an early-stage, safe-Rust Redis-compatible server for development and
evaluation. This page is the map for coding agents: identify the owning boundary,
read the focused page and tests, then verify the exact behaviour against the
repository before changing it.

## Choose the right domain

| Task | Start here |
| --- | --- |
| Process startup, listeners, reactors, owners or shutdown | [Runtime overview](architecture/runtime-overview.md) and [Network frontends](architecture/network-frontends.md) |
| Trace bytes to a reply, including admission and side effects | [Request lifecycle](architecture/request-lifecycle.md) |
| Change sharding, mailboxes, owner execution or cross-owner work | [Ownership and sharding](architecture/ownership-and-sharding.md) |
| Change keys, TTLs, expiry, eviction, payload or WATCH versions | [Data model and expiry](storage/data-model-and-expiry.md) |
| Change the journal, replay, compaction, backup or recovery | [Persistence and recovery](storage/persistence-and-recovery.md) |
| Change RESP, HELLO, CLIENT, AUTH or session-local state | [Client sessions and discovery](protocol/client-sessions-and-discovery.md) |
| Change MULTI/EXEC, WATCH, blocking or pub/sub | [Transactions, blocking and pub/sub](features/transactions-blocking-and-pubsub.md) |
| Add or alter a command or data type | [Data types and commands](features/data-types-and-commands.md) |
| Change startup flags, limits, TLS or health probes | [Configuration and startup](operations/configuration-and-startup.md) |
| Change INFO, metrics, slowlog or readiness | [Observability and health](operations/observability-and-health.md) |
| Change authentication, ACLs, TLS or denial records | [Security and audit](operations/security-and-audit.md) |
| Run tests, benchmarks or prepare a PR | [Testing and delivery](development/testing-and-delivery.md) |
| Decide whether a Redis feature is actually supported | [Compatibility and production gaps](boundaries/compatibility-and-production-gaps.md) |

## Request and ownership mental model

A socket starts a connection-local session in RESP2. The session applies protocol,
authentication, ACL, transaction, pause, blocking and subscription rules before
routing a command. The normal store is owner-thread-confined: `ShardExecutor`
contains `Data`, and `Data` owns entries, payload totals, expiry indexes,
per-key versions and bounded lifecycle/rewrite queues. Optional multi-owner mode
routes work explicitly; extra socket workers do not themselves partition the
keyspace. Replies are converted back to the negotiated protocol and queued for
the client only after the relevant execution and side effects have completed.

```mermaid
sequenceDiagram
    participant Socket as Socket or reactor
    participant Session as Session
    participant Router as Router and owner
    participant Data as Owner-local Data
    participant Effects as Journal and notifications
    Socket->>Session: RESP or inline bytes
    Session->>Session: admission, auth and session gates
    Session->>Router: local or deferred command
    Router->>Data: execute one command turn
    Data-->>Router: result and lifecycle changes
    Router->>Effects: append and publish effects
    Effects-->>Session: converted reply or deferred completion
    Session-->>Socket: ordered RESP reply
```

*The diagram shows the normal command path; blocking, pause and multi-owner
commands add deferral and wake-up edges rather than bypassing session state.*

The important invariants when changing this path are: binary-safe bytes; atomic
failure for a command; bounded request, reply, queue and payload accounting; owner
thread confinement; stable WATCH/version invalidation; and joined shutdown. Read
callers and focused tests before moving a state owner across a thread.

## Storage and persistence boundaries

The in-memory default is volatile. `--appendonly yes` enables a private RESP command
journal in `--dir`; `appendfsync` is `always`, `everysec` (the default) or `no`.
Mutation capture preserves command order and stores final key state, TTL deadlines
and stream-group records in the supported subset. Checksummed segments use CRC32;
optional HMAC-SHA256 authenticates the journal chain, and a local ownership lock
prevents two processes from appending to the same journal. Rewrite is cooperative
or synchronous rather than background/forked. `rillcache-backup` supports offline
verification, backup and restore.

Replay verifies complete groups, discards only a torn final group and fails on
committed corruption. An append or sync failure is surfaced, latches the journal
failed and prevents later writes being presented as durable. The current documented
boundary is deliberately narrower than a durable system of record: there is no RDB
format or Redis AOF interchange, no background rewrite, no shared-filesystem lease,
and stream consumer pending state is not restored after restart. Treat `always`,
`everysec` and `no` as different acknowledgement contracts, not interchangeable
safety levels. See [persistence and recovery](storage/persistence-and-recovery.md)
and the repository's [persistence profile](../docs/persistence.md).

## Protocol, sessions and operations

RESP2 is the starting mode; `HELLO 2` and `HELLO 3` negotiate a documented,
bounded RESP3 subset. Session state includes connection ID, client name and library
metadata, protocol and reply mode, authentication, `MULTI`/`WATCH`, subscriptions,
blocking and pause state. Only database 0 exists. Discovery describes the advertised
registry, but a command-family entry does not promise every Redis option or
subcommand.

The standalone and library default is `127.0.0.1:6379`, with authentication,
TLS and persistence off. The container entrypoint deliberately overrides this to
`0.0.0.0:6379`; examples publish the host port on `127.0.0.1` only. Keep the
plaintext listener private when adding TLS, mount secrets read-only and remember
that payload limits are not RSS limits.

Useful local start-up examples:

```sh
cargo run --locked --offline --release --bin rillcache
redis-cli -2 PING

# Optional persistence and an offline backup of a stopped instance
rillcache --appendonly yes --dir /data --appendfsync always
rillcache-backup create --dir /data --output /backups/rillcache.rcb

# Validate configuration without binding a socket
rillcache --check-config --bind 127.0.0.1:6380
```

For deployment-specific flags and health checks, use [configuration and startup](operations/configuration-and-startup.md), not assumptions from a local run.

## Safe change, test and refresh loop

Work on a branch and keep the head current without rewriting someone else's work:

```sh
git fetch --prune origin
git status --short
git pull --ff-only
cargo fmt --all -- --check
make dev-check
make test
make ci
```

`make dev-check` is editing feedback; `make test` covers the supported execution
modes and suites; `make ci` adds constrained/release smoke and core benchmark
checks. Focused Rust checks are useful while editing, for example:

```sh
cargo test --locked --offline --lib FILTER
cargo test --locked --offline --test TARGET FILTER
make command-matrix
make acceptance-check
```

Use `make test-storage-faults` and `make restore-drill` when changing durability,
and `make container-smoke` only when container tooling is deliberately available.
Do not call a focused pass delivery evidence. Preserve exact-head provenance,
complete benchmark cohorts and losing rows; never select the fastest sample or
relax a gate. The complete workflow and benchmark commands are in [testing and
delivery](development/testing-and-delivery.md).

## Compatibility and proof boundary

The repository explicitly says Rillcache is not a drop-in Redis replacement and is
not production ready. The canonical gap checklist still covers, among other gaps,
RDB/interoperable persistence, replication, failover and clustering, scripting and
modules, the bounded RESP3/client-library surface, independent security review,
resource and durability evidence, and realistic production performance evidence.
A passing command test or benchmark subset cannot remove those boundaries.

Protected delivery is stricter than a local pass: the PR policy requires 14
app-pinned contexts, the original 20-case Valkey gate and the separate official
four-CPU Valkey gate. That four-CPU job also retains ten same-setup Dragonfly
comparisons, but Dragonfly is diagnostic and its wins are not a merge criterion.
Audit the actual protected head and live rules rather than trusting a copied report:

```sh
python3 scripts/pr-performance-gate.py --self-test
python3 scripts/test-pr-policy.py
python3 -m unittest scripts.test_pr_gate_policy -v
python3 scripts/pr_gate_policy.py --live
python3 scripts/test-multicpu-performance.py
python3 scripts/test-dragonfly-performance.py
```

These checks validate policy and archived evidence offline; comparative performance
itself is Actions-only. Before claiming delivery, inspect the exact-head Actions
checks and compare live enforcement with the tracked workflow inventory. Never
turn a benchmark win, container image or published artifact into a production
readiness claim.
