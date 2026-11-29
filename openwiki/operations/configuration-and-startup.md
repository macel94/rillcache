---
type: operations
title: Configuration and startup
description: Rillcache combines bounded startup configuration files with command-line overrides, validates the merged options before binding, and separates resource-open failures from option errors. This page covers limits, secrets, persistence, TLS, health probes and deployment shutdown behaviour.
tags: [configuration, startup, cli, defaults, persistence, tls]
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
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T13:56:47.521Z
generated: { by: "openwiki/0.9.0", at: "2026-11-29T13:56:47.521Z" }
---

# Configuration and startup

Rillcache has two startup input layers: a bounded Rillcache configuration file and
long command-line options. The file is not a `redis.conf` implementation. An
embedded caller can construct `Config` directly. For the binary, parsing and
configuration validation precede `Server::bind`; loading credentials, keys,
journals and certificates is a subsequent resource step.

## Startup flow

<!-- openwiki: mermaid parse failed and this diagram was converted to a text fence so it does not break rendering. Fix the diagram source and restore the mermaid fence. Parser error: Heuristic: a semicolon inside a label breaks rendering; rephrase the label. -->
```text
flowchart TD
    A["CLI arguments"] --> B["Expand --config at its position"]
    B --> C["Apply last-value-wins precedence"]
    C --> D["Config::validate"]
    D -->|"invalid options"| E["Exit 2 for check-config or parse errors; otherwise exit 1"]
    D -->|"valid options"| F["Load auth, journal and TLS resources"]
    F -->|"open, bind or replay failure"| G["Exit 1"]
    F --> H["Bind listeners and start workers"]
    H --> I["Signal or SHUTDOWN stops admission and flushes AOF"]
```

This is the binary path; `Server::bind` exposes the validation/resource boundary to
library callers, while `Server::run_until` owns serving and final journal flushing.

```sh
cargo run --locked --offline --release --bin rillcache

docker run --rm --init -p 127.0.0.1:6379:6379 \
  ghcr.io/macel94/rillcache:latest
```

The standalone binary and library defaults bind `127.0.0.1:6379`. The scratch
container entrypoint prepends `--bind 0.0.0.0:6379`; later arguments can override
it. Compose publishes only `127.0.0.1:6379`. Kubernetes and systemd manifests are
single-instance examples, not replication or failover topologies.

The CLI supports help, version, healthcheck, `--check-config` and the normal run
mode. Unknown or malformed options, missing values and malformed healthcheck
addresses return status 2. `--check-config` is recognised only when it is the
first argument; it parses and validates the merged startup options, reads password
files while parsing and performs secret-permission checks when enabled, but does
not bind, start workers or open journal/audit resources. Its diagnostic is generic
and does not echo user-controlled values.

## Configuration files and precedence

`--config PATH` (also `-c`) reads at most 1 MiB per file and 4 MiB in total per
invocation. Files must be UTF-8 and contain one directive and one value per line;
blank lines and unquoted `#` comments are allowed, as are `directive value` and
`directive=value`. Single- and double-quoted values are supported. Names use the
long option spelling, with `_` equivalent to `-`; `maxmemory` aliases
`max-data-bytes` and `maxclients` aliases `max-clients`. Unknown, multi-value or
unsupported Redis directives fail closed.

`config-version 1` is optional for backwards compatibility. If present, it must
be the first directive in that file and is checked independently for every file.
Arguments are processed in order: a file is expanded where its `--config` occurs,
so later CLI options override earlier file values, while a later file can override
an earlier CLI option. There is no include, live reload or `CONFIG REWRITE` of the
startup file.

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

## Defaults and resource limits

| Setting | Default | Notes |
| --- | --- | --- |
| Bind | `127.0.0.1:6379` | Container entrypoint overrides the internal bind |
| Max clients | 128 | Admission bound, not an FD limit |
| Idle timeout | 30 s | Socket inactivity |
| Max data bytes | 64 MiB | Logical key/value payload, not RSS |
| Max request frame | 2 MiB | Configurable up to 512 MiB |
| Max bulk argument | 1 MiB | Must fit inside the frame |
| Max arguments | 1024 | Per request; derived from the frame cap |
| Shutdown deadline | 25 s | Configurable up to 600 s |
| Worker mode | Mio readiness | Tokio is explicit and conditional |
| Socket/storage workers | 1 by default | Socket workers 1–16; owners 1–64 |
| Append-only | Off | `everysec` when enabled |
| Journal basename | `appendonly.aof` | Basename inside `--dir` |
| Maxmemory policy | `noeviction` | Eviction is opt-in |
| TLS | Off | TLS 1.3 when configured |
| Authentication | Off | Password or ACL file enables it |

The payload limit is not an RSS cap: maps, expiry indexes, allocator slack, stacks,
sockets and journal buffers also consume memory. Optional
`--memory-bound-bytes` and `--memory-bound-headroom-bytes` must be supplied
together, with positive headroom smaller than the bound. The declaration must fit
a readable cgroup limit and leave room beyond measured startup RSS; otherwise
startup fails closed. The derived payload budget is the smaller of the configured
payload limit and the bound less headroom and baseline RSS.

## Validation and resource failures

`Config::validate` checks relationships and ranges for worker and owner counts,
client and payload limits, frame/bulk limits, timeouts, authentication and
password size, audit paths and bounds, journal HMAC/migration/anchor dependencies,
journal basename and directory, TLS listener/certificate/key/SNI/client-certificate
mappings, and strict secret-file metadata when `--secure-secret-files` is enabled.
It also rejects a fixed TLS/plaintext address collision. It does not bind sockets
or test ordinary server-resource availability.

For an ordinary run, parser errors return 2 and validation or startup errors return
1. `--check-config` returns 2 for invalid merged options. A library caller receives
the `io::Error` from `Server::bind`. A busy address, unreadable ACL/certificate/key
or journal, failed TLS construction, or replay/integrity failure is therefore a
resource/startup failure after option validation, not a configuration-schema
success. `Config` debug output redacts password bytes and the password-file path.

## Authentication and TLS

`--requirepass` is visible in process arguments and shell history; prefer
`--requirepass-file`, which must contain 1–1024 bytes after stripping at most one
trailing LF or CRLF. `--aclfile` loads Redis-style users and is mutually exclusive
with `requirepass`. `--secure-secret-files` additionally requires regular owner-only
secret files on Unix and a command-line password of at least 16 bytes.

TLS is an optional distinct TLS 1.3 listener configured by `--tls-bind`, certificate
and private-key paths. Client CA, CRL, exact SNI identities, OCSP and
certificate-to-ACL-user mappings are constrained options. A reload trigger can
atomically replace the active TLS identity and client mapping generation when its
bounded token changes; a rejected reload retains the active generation. The
plaintext listener remains active when TLS is enabled, so keep it private or disable
exposure at the deployment boundary.

## Persistence and journal ownership

```sh
rillcache --appendonly yes --dir /data --appendfilename appendonly.aof \
          --appendfsync everysec
```

Append-only persistence is startup-only. `--dir` must be nonempty and writable at
resource-open time; the basename cannot contain `/`, `\\`, `.` or `..`. The journal
is opened with restrictive permissions on Unix. Startup claims a local advisory
`<journal>.lock` containing the owner PID and kernel start time. A live second owner
fails, while a stale lock is reclaimed only when the owner is demonstrably gone;
it is not a shared-filesystem or distributed lease.

`--aof-hmac-key-file` enables an HMAC-SHA256 chain over journal transactions.
`--aof-hmac-migrate` is a one-time seal for an existing checksummed journal and
requires the key; rollback anchors add another startup integrity boundary. Keep
keys and anchors outside logs and redact them from operational output.

Runtime configuration is narrower than startup configuration. `CONFIG SET` supports
the separately implemented mutable collection settings and applies a valid batch
atomically; startup-only names such as `appendfilename` are rejected. `CONFIG GET`
returns the supported mutable settings, while `CONFIG REWRITE` remains unsupported.
Journal, listener, TLS and other startup directives therefore require a restart.

## Healthcheck and deployment entrypoints

```sh
rillcache --healthcheck 127.0.0.1:6379
```

The probe uses one RESP2 PING over plaintext by default, with one one-second
end-to-end deadline, and is quiet on success. It exits 0 only for the expected
PONG; rejected authentication, denied PING, malformed/truncated replies, timeouts
and connection failures exit 1. Optional password/ACL-user authentication, TLS CA
verification, journal-status and payload-headroom checks make it stricter. A
one-byte write/sync/remove probe can additionally test the journal directory. File
or argument errors such as a missing healthcheck secret exit 2, and a full client
admission limit can make a probe fail.

The Docker image is `scratch`, runs as UID/GID `65532:65532`, sets a shell-free
healthcheck and `STOPSIGNAL SIGTERM`, and defaults its internal bind to
`0.0.0.0:6379`. Compose uses a read-only root, dropped capabilities and example
256 MiB/1 CPU limits. Kubernetes uses one Recreate replica with startup/readiness
exec probes, a ClusterIP service and opt-in same-namespace ingress. The systemd
unit runs one persistent instance with ACL auth, append-only `always`, strict
secret files and a 35-second stop timeout.

The standalone binary installs a portable signal supervisor (SIGINT/SIGTERM on
Unix, Ctrl-C on Windows). A signal stops admission, joins workers and flushes an
enabled journal up to `shutdown-deadline-ms`; forced termination is used if the
join exceeds that deadline. Protocol `SHUTDOWN` also requests the managed path.

See [security and audit](security-and-audit.md), [persistence and recovery](../storage/persistence-and-recovery.md), and [observability and health](observability-and-health.md) for related operational details.
