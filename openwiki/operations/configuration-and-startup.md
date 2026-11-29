---
type: operations
title: Configuration and startup
description: Rillcache maps bounded configuration files and command-line options into a validated startup configuration, then opens authentication, persistence and TLS resources before serving. This page covers precedence, defaults, limits, secrets, health probes and fail-closed shutdown behaviour.
tags: [configuration, startup, cli, defaults, persistence, tls]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T16:32:45.362Z
sources:
  - id: openwiki-source-e201e686a785f09b6d899f0b
    resource: repo://compose.yaml
  - id: openwiki-source-4655d8a502a379ec34e5e1b1
    resource: repo://deploy/kubernetes.yaml
  - id: openwiki-source-bb1ebe868e35e9e500714501
    resource: repo://Dockerfile
  - id: openwiki-source-37d619b6bb7c649a39dcca8f
    resource: repo://docs/containers.md
  - id: openwiki-source-0117ac68a72ed7ce495ae997
    resource: repo://docs/persistence.md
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
  - id: openwiki-source-0f296229415aa5168299027b
    resource: repo://src/server/tls.rs
  - id: openwiki-source-9dc64221d59fdfd32e9041ef
    resource: repo://tests/config_schema.rs
  - id: openwiki-source-cbf7a56c4c66ae390b99fa5f
    resource: repo://tests/runtime_config.rs
  - id: openwiki-source-1da14808bee51dea7172d5c5
    resource: repo://tests/secret_sources.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-29T16:32:45.362Z" }
---

# Configuration and startup

Rillcache has two startup input layers: a bounded Rillcache configuration file and
command-line options. The file is deliberately not a `redis.conf` implementation.
An embedded caller can construct `Config` directly; the binary parses and validates
options before `Server::bind`, while credential, journal and certificate loading is
the subsequent resource-opening stage.

## Startup flow

```mermaid
flowchart TD
    A["CLI arguments"] --> B["Expand each config file at its position"]
    B --> C["Apply last value wins"]
    C --> D["Config validate"]
    D -->|"invalid options"| E["Exit 2 for check config or parse errors"]
    D -->|"valid options"| F["Open auth journal and TLS resources"]
    F -->|"open bind replay or integrity failure"| G["Exit 1"]
    F --> H["Bind listeners and serve"]
    H --> I["Signal or SHUTDOWN stops admission"]
    I --> J["Join workers and flush enabled journal"]
```

*The binary’s control flow from input expansion to serving and bounded shutdown.*

For normal operation, parser errors return status 2; validation and startup errors
return status 1. `--check-config` is recognised only as the first argument, validates
the merged startup options, and returns status 2 for failure without binding,
starting workers or opening journal and audit resources. It reads password files and,
when enabled, checks secret-file permissions. Its diagnostics do not echo
user-controlled values. `Server::bind` exposes the validation/resource boundary to
library callers as an `io::Error`.

The standalone binary and library defaults bind `127.0.0.1:6379`. The container
entrypoint prepends `--bind 0.0.0.0:6379`, while a later argument can override it;
Compose publishes only `127.0.0.1:6379`. The shipped deployment examples are
single-instance arrangements, not replication or failover topologies.

## Configuration files and precedence

`--config PATH` (also `-c`) reads at most 1 MiB per file and 4 MiB in total for one
invocation. A file must be UTF-8 and contain one directive and one value per line.
Blank lines and unquoted `#` comments are accepted, as are `directive value` and
`directive=value`. Single- and double-quoted values are supported. Names use the
long option spelling, with `_` equivalent to `-`; `maxmemory` aliases
`max-data-bytes` and `maxclients` aliases `max-clients`.

Unknown, multi-value and unsupported Redis directives fail closed rather than being
silently ignored. `config-version 1` is optional for backwards compatibility. If
present, it must be the first directive in that file and is checked independently
for every file. There is no include, live reload or `CONFIG REWRITE` of the startup
file.

Arguments are processed in order: a file is expanded where its `--config` occurs.
Consequently, later CLI options override earlier file values, but a later file can
override an earlier CLI option. For example:

```conf
config-version 1
bind 127.0.0.1:6379
maxclients 1024
max-data-bytes 268435456
appendonly yes
appendfilename appendonly.aof
appendfsync everysec
dir /var/lib/rillcache
requirepass-file /run/secrets/rillcache-password
```

```sh
rillcache --config /etc/rillcache/rillcache.conf --max-clients 2048
rillcache --check-config --config /etc/rillcache/rillcache.conf --max-clients 2048
```

The versioned-schema tests verify that valid files pass, future or misplaced version
markers and unknown directives fail, and a later CLI value is the value validated
by `--check-config` (`tests/config_schema.rs`).

## Defaults and bounds

| Setting | Default | Operational meaning |
| --- | --- | --- |
| Bind | `127.0.0.1:6379` | The container entrypoint changes this to `0.0.0.0:6379` |
| Max clients | 128 | Admission bound, not an operating-system file-descriptor limit |
| AUTH failures per connection | 10 | `0` disables this budget |
| AUTH source and global limits | 0 | Disabled by default |
| Source/global failure window | 60 s | Also the lockout duration |
| Idle timeout | 30 s | Socket inactivity |
| Frame assembly timeout | 60 s | `0` disables it |
| Write-stall timeout | 30 s | `0` disables the separate stall deadline |
| Max data bytes | 64 MiB | Logical key/value payload, not process RSS |
| Max request frame | 2 MiB | Configurable up to 512 MiB |
| Max bulk argument | 1 MiB | Must fit inside the frame |
| Max arguments | Derived | `Limits::argument_cap(max-frame-bytes)` |
| Shutdown deadline | 25 s | Configurable from 1 ms to 600 s |
| Worker mode | Readiness engine | Fixed workers are opt-in with `--threads` |
| Storage owners | One owner | Opt-in range is 1–64 |
| Socket workers | Owner-local reactor | Opt-in range is 1–16 |
| Append-only | Off | Default fsync policy is `everysec` |
| Journal basename | `appendonly.aof` | Basename inside `--dir` |
| Maxmemory policy | `noeviction` | Eviction is opt-in |
| TLS | Off | Configured listener is TLS 1.3 |
| Authentication | Off | `requirepass-file` or `aclfile` enables it |

The payload limit is not an RSS cap: maps, expiry indexes, allocator slack, stacks,
sockets and journal buffers also consume memory. Optional
`--memory-bound-bytes` and `--memory-bound-headroom-bytes` must be supplied together,
with positive headroom smaller than the bound. The declaration must fit a readable
cgroup limit and leave room beyond measured startup RSS. The derived payload budget
is the smaller of the configured payload limit and the bound less headroom and
baseline RSS; an unverifiable or unsafe declaration fails closed.

## Validation and resource failures

`Config::validate` checks ranges and relationships for worker and owner counts,
client and payload limits, frame and bulk limits, timeouts, authentication and
password size, audit paths and bounds, journal HMAC, migration and anchor
dependencies, journal basename and directory, and TLS listener, certificate, SNI
and client-certificate mappings. It rejects a fixed TLS/plaintext address collision
and validates strict secret-file metadata when `--secure-secret-files` is enabled.
It does not bind sockets or test ordinary server-resource availability.

Thus a busy address, unreadable ACL/certificate/key or journal, failed TLS
construction, journal ownership conflict, or replay/integrity failure is a
resource/startup failure after option validation, not a schema-validation success.
`Config` debug output redacts password bytes and the password-file path.

## Authentication and secret handling

`--requirepass` exposes the password in process arguments and shell history;
`--requirepass-file` is preferable. The file must contain 1–1024 bytes after
stripping at most one trailing LF or CRLF. An empty or oversized file is an error,
not a way to disable authentication. `--aclfile` loads Redis-style users and is
mutually exclusive with `requirepass`.

`--secure-secret-files` is off by default. On Unix it requires every configured
secret source to be a regular file with no group or other permissions. This covers
password and ACL files, audit and AOF keys and anchors, TLS private keys, reload
triggers, client-certificate mappings and SNI keys. It also requires a command-line
password of at least 16 bytes. Missing files, non-regular files and unsafe modes
fail during validation, before a listener binds; `tests/secret_sources.rs` exercises
the complete source set.

## TLS

TLS is an optional, distinct TLS 1.3 listener configured by `--tls-bind`, a
certificate chain and a private key. Client CA, CRL, exact SNI identities, OCSP and
certificate-to-ACL-user mappings are constrained options. A client mapping file
requires mTLS and a reload trigger; inline mappings and the mapping file cannot be
combined. SNI identities must be unique valid DNS names, with at most 128 entries.

The plaintext listener remains active when TLS is enabled, so it must be kept
private or disabled at the deployment boundary. When the reload-trigger token
changes, the server rebuilds and atomically publishes a new TLS identity and
client-mapping generation. A rejected reload retains the active generation.

## Persistence and journal ownership

```sh
rillcache --appendonly yes --dir /data --appendfilename appendonly.aof \
          --appendfsync everysec
```

Append-only persistence is startup-only. `--dir` must be nonempty and writable when
resources are opened; the basename cannot contain `/`, `\\`, `.` or `..`. Startup
claims a local advisory `<journal>.lock` containing the owner PID and kernel start
time. A live second owner fails, while a stale lock is reclaimed only when its owner
is demonstrably gone. This is not a shared-filesystem or distributed lease.

`--aof-hmac-key-file` enables an HMAC-SHA256 chain over journal transactions.
`--aof-hmac-migrate` is a one-time seal for an existing checksummed journal and
requires the key. A rollback anchor adds another startup integrity boundary.
Authentication, migration and anchor options require append-only mode and their
required dependencies; keep keys and anchors outside logs and redact them from
operational output.

Runtime configuration is narrower than startup configuration. `CONFIG SET` supports
the separately implemented mutable collection settings and validates and publishes
a batch atomically. `CONFIG GET` returns those settings; startup-only names such as
`appendfilename` are rejected and `CONFIG REWRITE` is unsupported. Journal,
listener, TLS and other startup directives therefore require a restart.

## Healthcheck and deployment lifecycle

```sh
rillcache --healthcheck 127.0.0.1:6379
```

The probe sends one RESP2 PING over plaintext by default, with one one-second
end-to-end deadline, and is quiet on success. It exits 0 only for the expected
PONG. Authentication rejection, denied PING, malformed or truncated replies,
timeouts and connection failures exit 1. Optional password/ACL-user authentication,
TLS CA verification, journal-status and payload-headroom checks make it stricter.
A one-byte write/sync/remove probe can additionally test the journal directory.
Missing healthcheck secrets and other file or argument errors exit 2. A full client
admission limit can also make a probe fail.

The Docker image is `scratch`, runs as UID/GID `65532:65532`, uses a shell-free
healthcheck and declares `STOPSIGNAL SIGTERM`. Compose uses a read-only root,
dropped capabilities and example 256 MiB/1 CPU limits. Kubernetes uses one Recreate
replica with startup/readiness exec probes and a ClusterIP service. These examples
do not provide replication, backup or a shared journal.

The standalone binary installs a portable signal supervisor: SIGINT and SIGTERM on
Unix, Ctrl-C on Windows. A signal stops admission and joins workers; the server
flushes an enabled journal on exit, while the supervisor forces termination if the
join exceeds `shutdown-deadline-ms`. Protocol `SHUTDOWN` requests the managed
server path too. The signal, runtime configuration, readiness and deployment
contracts are covered by `tests/server_signal_shutdown.rs`,
`tests/runtime_config.rs`, `tests/readiness.rs` and `tests/deployment_artifacts.rs`.

See [security and audit](security-and-audit.md), [persistence and recovery](../storage/persistence-and-recovery.md), and [observability and health](observability-and-health.md) for related operational details.
