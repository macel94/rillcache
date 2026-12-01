---
type: operations
title: Configuration and startup
description: Rillcache merges ordered command-line and bounded configuration-file inputs into a validated startup configuration, then opens authentication, persistence, audit, metrics and TLS resources before serving. This page defines precedence, defaults, limits, secret handling, deployment inputs, health probes and shutdown behaviour.
tags: [configuration, startup, cli, defaults, persistence, tls]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-01T18:38:11.769Z
sources:
  - id: openwiki-source-5f5b95b3d6a215fa02ceb945
    resource: repo://.env.example
  - id: openwiki-source-e201e686a785f09b6d899f0b
    resource: repo://compose.yaml
  - id: openwiki-source-4655d8a502a379ec34e5e1b1
    resource: repo://deploy/kubernetes.yaml
  - id: openwiki-source-bb1ebe868e35e9e500714501
    resource: repo://Dockerfile
  - id: openwiki-source-f9a97df6afb4dd8c285f0b2c
    resource: repo://docs/configuration.md
  - id: openwiki-source-37d619b6bb7c649a39dcca8f
    resource: repo://docs/containers.md
  - id: openwiki-source-0117ac68a72ed7ce495ae997
    resource: repo://docs/persistence.md
  - id: openwiki-source-e4e448fbf8cfe93883826d18
    resource: repo://docs/production-profile.md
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
  - id: openwiki-source-cbf7a56c4c66ae390b99fa5f
    resource: repo://tests/runtime_config.rs
  - id: openwiki-source-1da14808bee51dea7172d5c5
    resource: repo://tests/secret_sources.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-01T18:38:11.769Z" }
---

# Configuration and startup

Rillcache has one startup configuration model. The binary starts with `Config::default()`, consumes arguments in order, validates the merged result, and only then opens authentication, journal, audit, metrics and TLS resources. Library callers can construct `Config` directly; `Server::bind` applies the same validation and resource-opening boundary. The supported file is deliberately a small Rillcache schema, not a complete `redis.conf` implementation.

## Startup flow

```mermaid
flowchart TD
    A["CLI arguments"] --> B["Expand each --config at its position"]
    B --> C["Last value wins"]
    C --> D["Config::validate"]
    D -->|"invalid options"| E["Exit 2 without binding"]
    D -->|"valid options"| F["Open auth journal audit metrics and TLS"]
    F -->|"resource or integrity failure"| G["Exit 1"]
    F --> H["Bind plaintext and optional metrics and TLS listeners"]
    H --> I["Serve and publish readiness"]
    I --> J["Signal or SHUTDOWN stops admission"]
    J --> K["Join workers and flush enabled journal"]
```

*The binary’s input, validation, resource and shutdown path.*

The CLI has help, version, healthcheck, check-config and run modes. Unknown or malformed options, missing values and malformed healthcheck addresses return status 2 before a server is started. `--check-config` is recognised only when it is the first argument: it parses the merged options (including any bounded configuration files), reads password-file values, runs `Config::validate` and returns status 2 on failure without binding or starting workers. With `--secure-secret-files`, validation may inspect secret-file metadata; the command still does not open listeners or ordinary journal, audit or TLS runtime resources. It therefore does not prove that those resources can be opened or that a port is available. Its diagnostics intentionally do not echo user-controlled arguments or paths. [`src/main.rs`](../../src/main.rs#L1-L190), [`src/main.rs`](../../src/main.rs#L821-L919), [`src/server.rs`](../../src/server.rs#L468-L724) and [`tests/config_schema.rs`](../../tests/config_schema.rs#L29-L132)

## Configuration files, precedence and deployment inputs

`--config PATH` (or `-c PATH`) expands a file exactly where it occurs in the argument stream. Later values override earlier values, so a CLI option after a file overrides that file, while a later file can override an earlier CLI option. Multiple files are applied in written order. There is no environment-variable configuration layer in the binary: `.env.example` is for optional local Copilot review tooling, not server startup configuration. Container and service-manager arguments are deployment inputs and follow the same CLI precedence rules.

Each file is capped at 1 MiB and all files in one invocation share a 4 MiB byte budget; repeated paths count each time. Files must be UTF-8 and contain one directive plus one value per line. Blank lines, unquoted `#` comments, `directive value`, `directive=value`, single quotes and double-quoted values with bounded escapes are supported. Directive names use long-option spelling with `_` equivalent to `-`; `maxmemory` aliases `max-data-bytes` and `maxclients` aliases `max-clients`.

`config-version 1` is optional for compatibility but, when present, must be the first directive in that file. A future, repeated or misplaced marker fails. Unknown directives, multi-value directives, `include`, `CONFIG REWRITE` and unsupported Redis settings fail closed. A marker-only or empty file is invalid. The parser does not perform live reload. [`src/config_file.rs`](../../src/config_file.rs#L9-L158) and [`tests/config_schema.rs`](../../tests/config_schema.rs#L91-L133)

Example shape (use deployment-managed paths and secrets; this is not a secret-bearing template):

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

The standalone binary and library default to the plaintext listener `127.0.0.1:6379`. The image entrypoint appends `--bind 0.0.0.0:6379`, so the container default is not loopback-only; a later `--bind` overrides it. Plaintext remains enabled when a TLS listener is configured. The shipped Compose example publishes host loopback, uses a read-only container filesystem, drops all capabilities, runs as the image’s non-root UID, limits the container to 256 MiB and one CPU, and stops after a five-second grace period. It is a single-process, single-host example with no replication, failover or shared journal; append-only data needs an explicitly mounted writable volume. [`Dockerfile`](../../Dockerfile#L17-L31), [`compose.yaml`](../../compose.yaml#L2-L20) and [`docs/getting-started.md`](../../docs/getting-started.md#L5-L43)

## Defaults and bounds

| Setting | Default | Important bound or meaning |
| --- | --- | --- |
| Bind | `127.0.0.1:6379` | The image entrypoint overrides this to `0.0.0.0:6379` |
| Max clients | `128` | Admission bound, not an OS file-descriptor limit |
| AUTH failures per connection | `10` | `0` disables this budget; source/global budgets default to `0` |
| Source/global failure window | `60000` ms | Also the lockout duration |
| Idle timeout | `30000` ms | Must be positive |
| Frame assembly timeout | `60000` ms | `0` on the CLI disables it |
| Write-stall timeout | `30000` ms | `0` on the CLI disables it |
| Max data bytes | `67108864` (64 MiB) | Key/value payload only, not RSS |
| Max bulk argument | `1048576` (1 MiB) | Must fit in the frame |
| Max request frame | `2097152` (2 MiB) | Validated up to 512 MiB |
| Max arguments | Derived | Follows `Limits::argument_cap(max-frame-bytes)` |
| Shutdown deadline | `25000` ms | Validated from 1 ms to 600 s |
| Worker threads | Readiness engine | `--threads` opt-in range is 1–64 |
| Storage owners | One owner | Opt-in range is 1–64 |
| Socket workers | Owner-local reactor | Opt-in range is 1–16 |
| Append-only journal | Off | `appendfsync` defaults to `everysec` |
| Journal basename | `appendonly.aof` | Must be a basename inside `--dir` |
| Maxmemory policy | `noeviction` | Eviction is opt-in |
| Metrics listener | Off | Optional OpenMetrics HTTP listener; loopback address required |
| TLS and authentication | Off | TLS is an optional TLS 1.3 listener; auth needs a password or ACL file |

The defaults are asserted against `Config::default()` by `tests/config_schema.rs`. `max-data-bytes` is not a process-memory limit: maps, expiry indexes, allocator overhead, stacks, sockets and journal buffers also consume memory. `--memory-bound-bytes` and `--memory-bound-headroom-bytes` must be supplied together; headroom must be positive and smaller than the bound, and the declaration must fit a readable cgroup limit. Startup derives a payload budget no greater than the configured payload limit and fails closed if the bound cannot be verified. [`src/server.rs`](../../src/server.rs#L401-L560), [`src/memory_bound.rs`](../../src/memory_bound.rs#L1-L180), [`tests/config_schema.rs`](../../tests/config_schema.rs#L35-L91)

## Validation versus startup failure

`Config::validate` checks ranges and relationships for listeners, worker counts, clients, payload/frame limits, timeouts, authentication and password size, audit settings, memory bounds, journal dependencies and basename, metrics loopback binding, and TLS certificate/SNI/client-certificate mappings. It rejects a non-distinct fixed TLS/plaintext address and, when enabled, checks strict secret-file metadata. It does not bind sockets or prove that ordinary server resources can be opened. `Server::bind` then resolves the memory bound, loads authentication and HMAC keys, constructs journal and audit state, verifies certificate-to-ACL mappings, builds the TLS acceptor, and binds plaintext, optional metrics and optional TLS listeners. Therefore an occupied address, unreadable or malformed credential/certificate/key/journal, failed TLS construction, journal ownership or replay/integrity failure is a startup failure after option validation. [`src/server.rs`](../../src/server.rs#L468-L724), [`src/server.rs`](../../src/server.rs#L827-L946)

Runtime configuration is a separate, smaller surface. `CONFIG SET` validates a complete candidate batch before publishing it; an invalid value or startup-only name rejects the batch and leaves the previous generation unchanged. `CONFIG GET` exposes the supported mutable collection settings. `CONFIG REWRITE` and changes to listeners, TLS, journal, authentication sources and other startup directives are unsupported and require restart. [`tests/runtime_config.rs`](../../tests/runtime_config.rs#L1-L183)

## Authentication, ACLs and bounded secret handling

`--requirepass` puts the credential in process arguments, whereas `--requirepass-file` reads a bounded file and strips at most one trailing LF or CRLF. The resulting password must be 1–1024 bytes; empty or oversized input is an error. `--aclfile` is mutually exclusive with `requirepass` and supplies Redis-style users and rules. Keep credentials out of shell history, configuration examples and logs. `Config` debug output redacts the password and password-file path.

`--secure-secret-files` is opt-in and Unix-only. It requires each configured secret source checked by the validator to be a regular file with no group or other permission bits. This includes password and ACL files, audit/AOF key and anchor files, TLS private keys, reload triggers, client-certificate mapping files and SNI private keys. Missing, non-regular or permissive files fail before a listener binds. In strict mode a command-line password must also be at least 16 bytes. The default remains permissive; strict mode changes the validation policy. [`src/server.rs`](../../src/server.rs#L638-L740) and [`tests/secret_sources.rs`](../../tests/secret_sources.rs#L74-L126)

## TLS listener and reload boundary

`--tls-bind` creates a distinct native TLS 1.3 listener and requires a certificate chain and private key. The plaintext listener remains the `--bind` listener. Optional client CA enables required mTLS; CRL, OCSP, exact DNS SNI identities and certificate-fingerprint-to-ACL-user mappings have explicit dependency checks. SNI is bounded to 128 unique identities. A mapping file requires the client CA and reload trigger and cannot be combined with inline mappings.

A reload trigger is an operator-controlled bounded token file. On a changed token the server rebuilds and publishes the TLS identities and client-certificate mapping as one generation. Existing sessions retain their handshake-time identity; a rejected candidate retains the last valid generation, although the rejected token is recorded so it is not retried until a different token is observed. The trigger is therefore a TLS-material reload boundary, not general configuration reload: listeners, authentication, journal, audit, metrics and other startup directives still require restart. [`src/server/tls.rs`](../../src/server/tls.rs#L245-L320), [`docs/tls.md`](../../docs/tls.md#L103-L140)

## Metrics, persistence and ownership

`--metrics-bind` enables a separate read-only OpenMetrics HTTP listener and is disabled by default. Its address must be loopback and must differ from the plaintext and TLS listeners. The listener is opened by `Server::bind`; enabling it also enables metric collection in the store. [`src/server.rs`](../../src/server.rs#L278-L289), [`src/server.rs`](../../src/server.rs#L916-L930), [`src/server/metrics.rs`](../../src/server/metrics.rs#L1-L40), [`tests/cli.rs`](../../tests/cli.rs#L1038-L1054)

Append-only persistence is startup configuration. With `--appendonly yes`, `--dir` must be usable when resources open and `--appendfilename` cannot contain `/`, `\\`, `.` or `..`. Startup claims a local advisory journal lock containing the owner PID and kernel start time; a live second owner fails, while a stale lock is reclaimable only when its owner is demonstrably gone. This is not a distributed lease or shared-filesystem coordination mechanism.

`--aof-hmac-key-file` enables an HMAC-SHA256 chain over journal transactions. `--aof-hmac-migrate` is a one-time migration/seal path for an existing checksummed journal, requires that key and cannot be combined with a rollback anchor; authenticated startup can instead verify an external rollback anchor. These options require append-only mode. Audit output is optional: denials can go to a bounded rotating file or best-effort UDP syslog, with an optional HMAC key or keyring. Keep all keys and anchors outside logs and redact them from operational output. [`src/engine/journal.rs`](../../src/engine/journal.rs#L164-L239), [`src/server.rs`](../../src/server.rs#L530-L558), [`src/server.rs`](../../src/server.rs#L866-L895)

## Healthcheck and lifecycle

```sh
rillcache --healthcheck 127.0.0.1:6379
```

The probe sends RESP2 `PING` with one end-to-end second deadline and exits 0 only for the expected `PONG`. Authentication, TLS CA verification, journal status, minimum logical payload headroom and a one-byte journal-directory write/sync/remove probe are optional stricter checks. Authentication rejection, denied or malformed/truncated replies, timeout and connection errors exit 1. Missing healthcheck secrets and invalid healthcheck arguments exit 2. The probe is plaintext unless `--healthcheck-tls-ca-file` is supplied; `--healthcheck-server-name` requires that CA option, and an ACL user requires the password-file option. [`src/healthcheck.rs`](../../src/healthcheck.rs#L121-L236) and [`src/main.rs`](../../src/main.rs#L87-L190)

Signals are supervised by the standalone binary: SIGINT/SIGTERM on Unix and Ctrl-C on Windows stop admission and join workers. The shutdown deadline bounds that join; exceeding it forces non-zero termination. A successful graceful stop flushes an enabled journal. Protocol `SHUTDOWN` uses the managed server path. [`src/main.rs`](../../src/main.rs#L671-L850)

The project remains **NOT PRODUCTION READY**. These configuration controls and deployment examples do not substitute for the open production-readiness gates, independent operational validation, replication/failover, backup and recovery design, or a complete security review. Treat the image and example manifests as evaluation/development arrangements, not a production guarantee. [`docs/production-profile.md`](../../docs/production-profile.md#L831-L849)

See [security and audit](security-and-audit.md), [persistence and recovery](../storage/persistence-and-recovery.md), and [observability and health](observability-and-health.md) for related operational guidance.
