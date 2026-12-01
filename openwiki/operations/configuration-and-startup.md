---
type: operations
title: Configuration and startup
description: Rillcache merges ordered command-line arguments and bounded startup files, validates the result, and only then opens persistence, authentication, health, metrics and listener resources. This page records the supported inputs, safety constraints, single-node prerequisites and fail-closed recovery behaviour.
tags: [configuration, startup, cli, persistence, healthcheck, single-node]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-01T19:24:51.024Z
sources:
  - id: openwiki-source-5f5b95b3d6a215fa02ceb945
    resource: repo://.env.example
  - id: openwiki-source-e201e686a785f09b6d899f0b
    resource: repo://compose.yaml
  - id: openwiki-source-4655d8a502a379ec34e5e1b1
    resource: repo://deploy/kubernetes.yaml
  - id: openwiki-source-bb1ebe868e35e9e500714501
    resource: repo://Dockerfile
  - id: openwiki-source-305ffd806180900c66f1a2a1
    resource: repo://docs/availability.md
  - id: openwiki-source-f9a97df6afb4dd8c285f0b2c
    resource: repo://docs/configuration.md
  - id: openwiki-source-37d619b6bb7c649a39dcca8f
    resource: repo://docs/containers.md
  - id: openwiki-source-0117ac68a72ed7ce495ae997
    resource: repo://docs/persistence.md
  - id: openwiki-source-e4e448fbf8cfe93883826d18
    resource: repo://docs/production-profile.md
  - id: openwiki-source-fa043690383fe9ca182e8cdf
    resource: repo://docs/runbooks/single-node-recovery.md
  - id: openwiki-source-ac7cbaacb6b4f9b0c71806fd
    resource: repo://docs/tls.md
  - id: openwiki-source-ae8a355d88f50b3f18239449
    resource: repo://src/config_file.rs
  - id: openwiki-source-54ae9490b4898b60f93b0192
    resource: repo://src/engine/dispatch/admin.rs
  - id: openwiki-source-350cb0ce838ab0c30fe785a9
    resource: repo://src/engine/journal.rs
  - id: openwiki-source-a49be758573b96f47b54fa8f
    resource: repo://src/healthcheck.rs
  - id: openwiki-source-b55a21a31ede1b56cd31a6a6
    resource: repo://src/main.rs
  - id: openwiki-source-6e0f976f17448d8c76977167
    resource: repo://src/memory_bound.rs
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-b5d80c32e4037525d0580506
    resource: repo://src/server/metrics.rs
  - id: openwiki-source-0f296229415aa5168299027b
    resource: repo://src/server/tls.rs
  - id: openwiki-source-a39b84444fc0799fa9877689
    resource: repo://tests/cli.rs
  - id: openwiki-source-9dc64221d59fdfd32e9041ef
    resource: repo://tests/config_schema.rs
  - id: openwiki-source-80947940e183a54d01f593c5
    resource: repo://tests/readiness.rs
  - id: openwiki-source-cbf7a56c4c66ae390b99fa5f
    resource: repo://tests/runtime_config.rs
  - id: openwiki-source-1da14808bee51dea7172d5c5
    resource: repo://tests/secret_sources.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-01T19:24:51.024Z" }
---

# Configuration and startup

Rillcache has one startup configuration model. The binary begins with `Config::default()`, expands `--config` files at their position in the argument stream, applies later values over earlier ones, validates the merged result, and only then opens authentication, journal, audit, metrics and TLS resources. `Server::bind` is the same validation and resource-opening boundary for library callers. The file format is intentionally a bounded Rillcache schema, not a complete `redis.conf` implementation.

## Startup flow

```mermaid
flowchart TD
    A["CLI arguments"] --> B["Expand each --config at its position"]
    B --> C["Last value wins"]
    C --> D["Config::validate"]
    D -->|"invalid options"| E["Exit 2 without binding"]
    D -->|"valid options"| F["Open auth journal audit metrics and TLS"]
    F -->|"resource or integrity failure"| G["Exit 1"]
    F --> H["Bind listeners"]
    H --> I["Serve and publish readiness"]
    I --> J["Signal or SHUTDOWN stops admission"]
    J --> K["Join workers and flush enabled journal"]
```

*The input, validation, resource, readiness and shutdown path.*

`--check-config` must be the first argument. It parses the merged options, reads configured password files, runs `Config::validate` and exits 0 on success or 2 on failure without binding, starting workers or opening ordinary journal, audit or TLS runtime resources. It does not prove that ports, certificates, journal files or other runtime resources can be opened. Diagnostics deliberately avoid echoing user-controlled values and paths. [`src/main.rs`](../../src/main.rs#L821-L919), [`src/server.rs`](../../src/server.rs#L468-L724) and [`tests/config_schema.rs`](../../tests/config_schema.rs#L29-L132)

## Bounded startup files and precedence

`--config PATH` (or `-c PATH`) expands a file exactly where it occurs. A later CLI option overrides an earlier file value; a later file can override an earlier CLI option. Multiple files are applied in written order, and repeated settings are last-value-wins. There is no environment-variable configuration layer in the binary: `.env.example` is tooling, not server startup configuration.

Each file is limited to 1 MiB and all files in one invocation share a 4 MiB byte budget; repeated paths count each time. Input must be UTF-8. Each non-blank, non-comment line contains one directive and one value. `directive value` and `directive=value` are accepted; long-option names may use `_` instead of `-`. Double-quoted values support bounded `\"`, `\\`, `\n`, `\r` and `\t` escapes; single-quoted values are literal. `config-version 1` is optional for compatibility but, if present, must be the first directive. Empty, marker-only, oversized, malformed or unsupported files fail closed.

Unknown directives, duplicate-value forms, `include`, `CONFIG REWRITE`, live reload and unsupported Redis settings are rejected rather than ignored. `maxmemory` aliases `max-data-bytes` and `maxclients` aliases `max-clients`. Configuration files cannot contain `--config`, `--help`, `--version` or `--healthcheck`. [`src/config_file.rs`](../../src/config_file.rs#L9-L158) and [`tests/config_schema.rs`](../../tests/config_schema.rs#L91-L133)

Example shape (use deployment-managed paths and secrets):

```conf
config-version 1
bind 127.0.0.1:6379
max-clients 1024
max-data-bytes 268435456
appendonly yes
appendfsync everysec
dir /var/lib/rillcache
requirepass-file /run/secrets/rillcache-password
```

## Defaults and safety-critical flags

The standalone binary and library default to `127.0.0.1:6379`; the image entrypoint appends `--bind 0.0.0.0:6379`, so container exposure is different. Plaintext remains enabled when `--tls-bind` is configured. Important defaults are asserted by `tests/config_schema.rs`:

| Setting | Default | Safety constraint or meaning |
| --- | --- | --- |
| `--max-clients` | `128` | Admission bound, not an OS descriptor limit |
| `--max-data-bytes` | `67108864` (64 MiB) | Logical payload only, not RSS or disk capacity |
| `--max-bulk-bytes` / `--max-frame-bytes` | 1 MiB / 2 MiB | Bulk must fit the frame; frame is bounded to 512 MiB |
| `--idle-timeout-ms` | `30000` | Must be positive |
| `--frame-assembly-timeout-ms` | `60000` | `0` disables it on the CLI; otherwise 1 ms–600 s |
| `--write-stall-timeout-ms` | `30000` | `0` disables it on the CLI; otherwise 1 ms–600 s |
| `--shutdown-deadline-ms` | `25000` | 1 ms–600 s; expiry forces non-zero termination |
| `--threads N` | readiness engine | Opt-in range 1–64; cooperative workers, not an SLO |
| `--storage-owners N` | one owner | Opt-in range 1–64; ownership is local, not replication |
| `--socket-workers N` | one owner-local reactor | Opt-in range 1–16; does not add failover |
| `--appendonly yes` | `no` | Requires a usable local journal directory and one writer |
| `--appendfsync POLICY` | `everysec` | `always`, `everysec` or `no`; durability differs by policy |
| `--metrics-bind ADDRESS` | off | Optional read-only OpenMetrics listener; address must be loopback and distinct |
| `--tls-bind ADDRESS` | off | Requires certificate and key; must differ from plaintext |

`--memory-bound-bytes N` and `--memory-bound-headroom-bytes H` are a pair: both are required, `H` must be positive and smaller than `N`, and `N` must fit a readable cgroup limit. Startup derives a payload budget no greater than `--max-data-bytes` and fails closed if the bound cannot be verified. The bound is a declared RSS target, not a hard kernel cap. [`src/server.rs`](../../src/server.rs#L401-L560) and [`src/memory_bound.rs`](../../src/memory_bound.rs#L1-L180)

## Validation and fail-closed startup

`Config::validate` checks ranges and relationships for listeners, worker counts, clients, frames, timeouts, authentication, audit, memory bounds, journal dependencies, metrics loopback binding and TLS certificate/SNI/client-certificate mappings. It rejects a fixed TLS/plaintext address collision and, with `--secure-secret-files`, checks strict secret-file metadata. It does not bind sockets or prove that runtime resources are openable.

`Server::bind` then resolves the memory bound, loads authentication and HMAC keys, constructs journal and audit state, verifies certificate-to-ACL mappings, builds TLS and binds plaintext, metrics and TLS listeners. Thus an occupied address, unreadable or malformed credential/certificate/key/journal, failed TLS construction, journal ownership failure or replay/integrity failure is an exit-1 startup failure after option validation. No partially validated configuration is served. [`src/server.rs`](../../src/server.rs#L468-L724), [`src/server.rs`](../../src/server.rs#L827-L946)

`--requirepass-file` reads a bounded password file and strips at most one trailing LF or CRLF; the password must be 1–1024 bytes. `--requirepass` exposes the credential in process arguments. `--aclfile` is mutually exclusive with `--requirepass`. `--secure-secret-files` is Unix-only and requires checked secret sources to be regular files without group or other permission bits; strict mode also requires a command-line password of at least 16 bytes. The default is permissive, so enabling the flag is an explicit hardening policy. [`src/server.rs`](../../src/server.rs#L638-L740) and [`tests/secret_sources.rs`](../../tests/secret_sources.rs#L74-L126)

TLS is native TLS 1.3. `--tls-bind` requires `--tls-cert-file` and `--tls-key-file`; client CRL and certificate-user mappings require a client CA. A mapping file additionally requires `--tls-reload-trigger` and cannot be combined with inline mappings. TLS reload is limited to the bounded token-triggered TLS generation: it does not reload listeners, authentication, journal, audit, metrics or other startup directives. [`src/server/tls.rs`](../../src/server/tls.rs#L245-L320)

## Persistence and the single-node boundary

Append-only persistence uses `--appendonly yes`, `--dir PATH`, `--appendfilename NAME` and `--appendfsync POLICY`. The filename must be a basename: it cannot be empty, `.`, `..`, or contain `/` or `\\`. `--aof-hmac-key-file` and `--aof-anchor-file` require append-only mode; an anchor also requires the HMAC key. `--aof-hmac-migrate` requires the key, cannot be combined with an anchor, and is a one-time migration/seal path.

The journal claims a local advisory lock containing the owner PID and kernel start time. A live second owner fails; a stale lock is reclaimed only when the prior owner is demonstrably gone. This is deliberately not a distributed lease. Operators must use a local filesystem that honours `fsync`/`fdatasync`, exactly one writer, and a supervisor that never runs two replicas against one volume. Shared or network filesystems, live-writer snapshots and storage that acknowledges `fsync` before persistence are outside the documented contract. [`src/engine/journal.rs`](../../src/engine/journal.rs#L594-L665), [`docs/availability.md`](../../docs/availability.md#L20-L47), [`docs/runbooks/single-node-recovery.md`](../../docs/runbooks/single-node-recovery.md#L15-L31)

Configuration cannot supply replication, fencing, quorum, election, failover or split-brain avoidance, and no setting creates a service-level objective. `--storage-owners` is local execution parallelism, not replication; `--threads` and `--socket-workers` are scheduling choices, not availability guarantees. Recovery is a same-host restart or restore of a verified off-host archive, never promotion of a second writer. Treat the shipped Compose/container examples as single-process evaluation arrangements, not a production guarantee. The image uses a shell-free healthcheck; the Compose example publishes loopback-only, uses a read-only container filesystem and limits the container to 256 MiB and one CPU; the Kubernetes example uses a single `Recreate` replica with startup/readiness probes. [`Dockerfile`](../../Dockerfile#L16-L31), [`compose.yaml`](../../compose.yaml#L1-L20), [`deploy/kubernetes.yaml`](../../deploy/kubernetes.yaml#L8-L60), [`docs/availability.md`](../../docs/availability.md#L1-L15), [`docs/availability.md`](../../docs/availability.md#L100-L125) and [`docs/production-profile.md`](../../docs/production-profile.md#L1-L23)

## Runtime changes

`CONFIG SET` is a separate, smaller surface. It validates a complete candidate batch before publishing it; an invalid value or startup-only name rejects the batch and leaves the previous generation unchanged. Listener, TLS, journal, authentication and other startup directives require restart. `CONFIG REWRITE` and live configuration-file reload are unsupported. [`tests/runtime_config.rs`](../../tests/runtime_config.rs#L1-L183)

## Healthcheck and readiness

```sh
rillcache --healthcheck 127.0.0.1:6379
```

The probe connects with one end-to-end second deadline, optionally performs TLS 1.3 using `--healthcheck-tls-ca-file`, optionally authenticates using `--healthcheck-password-file` and `--healthcheck-user`, then sends RESP2 `PING`; exit 0 requires the expected `PONG`. `--healthcheck-server-name` requires the CA option. `--healthcheck-require-aof` adds journal-status validation; `--healthcheck-min-payload-headroom BYTES` checks logical headroom; `--healthcheck-aof-write-probe DIR` additionally writes, syncs and removes one byte and requires `--healthcheck-require-aof`. Authentication rejection, timeout, malformed reply and connection errors exit 1; invalid arguments or missing healthcheck secrets exit 2. [`src/healthcheck.rs`](../../src/healthcheck.rs#L121-L236) and [`src/main.rs`](../../src/main.rs#L87-L190)

Readiness must be routed operationally: remove a failing instance before restart and add it only after the probe passes. A healthy probe is an application reachability check, not replication, fencing, durability or an SLO. [`docs/availability.md`](../../docs/availability.md#L28-L47) and [`tests/readiness.rs`](../../tests/readiness.rs#L1-L208)

## Shutdown and recovery

SIGINT/SIGTERM on Unix and Ctrl-C on Windows stop admission and join workers. The `--shutdown-deadline-ms` bound controls the join; exceeding it forces non-zero termination. A successful graceful stop flushes an enabled journal, and protocol `SHUTDOWN` uses the managed path. Startup replays the journal before accepting clients: a complete verified prefix is served, a torn final transaction is discarded, while a corrupt middle record, checksum mismatch or unsupported replay command fails startup rather than silently loading partial state. [`src/main.rs`](../../src/main.rs#L671-L850), [`docs/availability.md`](../../docs/availability.md#L100-L125)

For recovery, restart on the same local volume only after confirming the old writer is stopped. For host loss, verify the newest off-host archive, restore into an empty directory, start the matching binary and route traffic only after health and keyspace checks pass. Never delete a journal or promote a replacement while the original may still run. [`docs/runbooks/single-node-recovery.md`](../../docs/runbooks/single-node-recovery.md#L33-L126)

The project remains **NOT PRODUCTION READY**. Configuration and health controls do not replace replication/failover, backup and recovery design, independent operational validation or a complete security review. See [security and audit](security-and-audit.md), [persistence and recovery](../storage/persistence-and-recovery.md), and [observability and health](observability-and-health.md).
