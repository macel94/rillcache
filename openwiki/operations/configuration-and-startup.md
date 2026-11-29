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
  - id: openwiki-source-0541899300248196690b9ec6
    resource: repo://src/engine/administration.rs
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
  - id: openwiki-source-9dc64221d59fdfd32e9041ef
    resource: repo://tests/config_schema.rs
  - id: openwiki-source-cbf7a56c4c66ae390b99fa5f
    resource: repo://tests/runtime_config.rs
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T10:44:47.088Z
generated: { by: "openwiki/0.9.0", at: "2026-11-29T10:44:47.088Z" }
---

# Configuration and startup

Rillcache has two startup input layers: a bounded Rillcache configuration file and
long command-line options. The file is not a `redis.conf` implementation. An
embedded caller can construct `Config` directly. In every case, option validation
happens before a listener is bound; opening journals, credentials and certificates
is a later resource step.

## Startup flow

```mermaid
flowchart TD
    A["CLI arguments"] --> B["--config files expanded at their position"]
    B --> C["Last value wins"]
    C --> D["Config::validate"]
    D -->|invalid options| E["Exit 2 or library error"]
    D -->|valid options| F["Bind plaintext and optional TLS listeners"]
    F -->|resource open or replay failure| G["Exit 1"]
    F --> H["Start workers and signal supervisor"]
```

This flow shows parsing and precedence before validation, binding and runtime startup.

```sh
# Native binary
cargo run --locked --offline --release --bin rillcache

# Container
docker run --rm --init -p 127.0.0.1:6379:6379 \
  ghcr.io/macel94/rillcache:latest
```

The standalone binary and library defaults bind `127.0.0.1:6379`. The scratch
container entrypoint adds `--bind 0.0.0.0:6379`; later arguments can override it.
The example host publication remains loopback-only. Kubernetes and systemd
manifests are single-instance examples, not replication or failover topologies.

The CLI has finite help, version, healthcheck and run modes. Unknown or malformed
options return status 2. `--check-config` must be the first argument: it parses and
validates the merged startup options, reads configured password files and performs
secret-permission checks when requested, but does not bind, start workers or open
journal/audit resources. It prints no secret values or paths.

## Configuration files and precedence

`--config PATH` (also `-c`) reads at most 1 MiB per file and 4 MiB total per
invocation. Files must be UTF-8 and contain one directive plus one value per line;
blank lines and unquoted `#` comments are allowed, as are `directive value` and
`directive=value`. Values may be quoted. Names use the long option spelling,
with `_` equivalent to `-`; `maxmemory` aliases `max-data-bytes` and `maxclients`
aliases `max-clients`. Unknown, multi-value or unsupported Redis directives fail
closed. `config-version 1` is optional for backwards compatibility, but if used
must be the first directive and is checked independently in every file.

Arguments are processed in order. A file is expanded at the position of its
`--config` option, so later CLI options override earlier file values, while a file
listed later can override an earlier CLI option. Multiple files and duplicate
settings follow the same last-value-wins rule. There is no include, live reload or
`CONFIG REWRITE`; the startup file is read-only once the process runs.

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
| Max arguments | 1024 | Per request |
| Shutdown deadline | 25 s | Configurable up to 600 s |
| Worker mode | Mio readiness | Tokio is explicit |
| Socket/storage workers | 1 by default | Socket workers 1–16; owners 1–64 |
| Append-only | Off | `everysec` when enabled |
| Journal basename | `appendonly.aof` | Basename inside `--dir` |
| Maxmemory policy | `noeviction` | Eviction is opt-in |
| TLS | Off | TLS 1.3 when configured |
| Authentication | Off | Password or ACL file enables it |

The payload limit is deliberately not an RSS cap: maps, expiry indexes, allocator
slack, stacks, sockets and journal buffers also consume memory. Optional
`--memory-bound-bytes` and `--memory-bound-headroom-bytes` must be supplied
 together, with positive headroom smaller than the bound. The bound must fit a
readable cgroup limit and leave room beyond the measured startup resident set;
otherwise startup fails closed. The derived payload budget is the smaller of the
configured payload limit and bound minus headroom and baseline RSS.

## Validation before bind

`Config::validate` checks relationships and ranges including worker, owner and
socket-worker counts; non-zero clients, payload and timeouts; frame/bulk limits;
authentication and password size; audit paths and bounds; journal HMAC, migration
and rollback-anchor dependencies; journal basename and directory; TLS listener,
certificate/key, SNI and client-certificate mapping rules; and strict secret-file
metadata when `--secure-secret-files` is enabled. It also rejects a fixed TLS and
plaintext address collision. It does not bind sockets or test whether ordinary
server resources can be opened.

Validation errors make the binary exit 1 during an ordinary run (and status 2 for
`--check-config` or parser errors). A library caller receives an `io::Error` from
`Server::bind`. By contrast, a busy bind address, unreadable certificate/ACL/journal
or replay corruption is a resource/startup failure after validation and exits 1.
`Config` debug output redacts password bytes and the password-file path.

## Authentication and TLS

`--requirepass` is visible in process arguments and shell history; prefer
`--requirepass-file`, which must contain 1–1024 bytes after stripping at most one
trailing LF or CRLF. `--aclfile` loads Redis-style users and is mutually exclusive
with `requirepass`. `--secure-secret-files` additionally requires regular
owner-only secret files on Unix and a command-line password of at least 16 bytes.

TLS is an optional distinct TLS 1.3 listener configured by `--tls-bind`, certificate
and private-key paths. Client CA, CRL, exact SNI identities, OCSP and certificate-
to-ACL-user mappings are additional constrained options. The plaintext listener
remains active when TLS is enabled, so keep it private or disable exposure at the
deployment boundary.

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

The current command implementation does **not** implement runtime `CONFIG SET`
settings: `CONFIG GET` returns no settings, `CONFIG SET` rejects options, and
`CONFIG REWRITE` is explicitly unsupported. `appendonly`, `appendfilename` and all
other startup directives therefore require a restart. Do not confuse this with
file reload.

## Healthcheck and deployment entrypoints

```sh
rillcache --healthcheck 127.0.0.1:6379
```

The probe uses one RESP2 PING over plaintext by default, with one one-second
end-to-end socket deadline, and is quiet on success. It exits 0 only for the
expected PONG; rejected authentication, denied PING, malformed/truncated replies,
timeouts and connection failures exit 1. Optional password/ACL-user authentication,
TLS CA verification, journal-status and payload-headroom checks make the probe
stricter without weakening it. File/argument errors such as a missing healthcheck
secret exit 2. A full client admission limit can make a probe fail.

The Docker image is `scratch`, runs as UID/GID `65532:65532`, sets a shell-free
healthcheck and `STOPSIGNAL SIGTERM`, and defaults its internal bind to
`0.0.0.0:6379`. Compose publishes only `127.0.0.1:6379`, uses a read-only root,
and sets example 256 MiB/1 CPU limits. Kubernetes uses one Recreate replica with
startup/readiness exec probes and a ClusterIP service. The systemd unit runs one
persistent instance with ACL auth, append-only `always`, strict secret files and
an explicit 35-second stop timeout.

The standalone binary installs a portable signal supervisor (SIGINT/SIGTERM on
Unix, Ctrl-C on Windows). A signal stops admission, joins workers and flushes an
enabled journal up to `shutdown-deadline-ms`; forced termination is used if the
join exceeds that deadline. Protocol `SHUTDOWN` also requests the managed path.

See [security and audit](security-and-audit.md), [persistence and recovery](../storage/persistence-and-recovery.md), and [observability and health](observability-and-health.md) for related operational details.
