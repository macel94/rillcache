---
type: operations
title: Configuration and startup
description: Rillcache parses a bounded startup schema, applies deterministic argument-order precedence, validates dependencies fail-closed, and only then opens persistence, TLS and listener resources. This page distinguishes configuration preflight, startup readiness, runtime mutability and application healthchecks.
tags: [configuration, startup, cli, persistence, healthcheck, tls]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T21:01:29.744Z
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
  - id: openwiki-source-a2e0fa8cf10aa5bb38d8c447
    resource: repo://src/engine/collection_config.rs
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
  - id: openwiki-source-cee75ed2a6d71c1c027b379c
    resource: repo://src/server/ocsp.rs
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
generated: { by: "openwiki/0.9.0", at: "2026-12-02T21:01:29.744Z" }
---

# Configuration and startup

Rillcache has one startup configuration model. The binary starts with `Config::default()`, expands each `--config`/`-c` file at the point where that option appears, applies values in argument order, validates the completed model, and only then constructs runtime state and listeners. `Server::bind` is the equivalent validation-and-resource boundary for library callers. The file format is a bounded Rillcache schema, not a complete `redis.conf` implementation. [`src/main.rs`](../../src/main.rs#L197-L240) [`src/server.rs`](../../src/server.rs#L833-L905)

## Parse, validate, bind and readiness

```mermaid
flowchart TD
    A["CLI arguments"] --> B["Expand each bounded config file in place"]
    B --> C["Last value in argument order wins"]
    C --> D["Parse startup options"]
    D -->|"parse or mode error"| E["Exit 2 with no listener"]
    D --> F["Config validation and memory bound resolution"]
    F -->|"invalid dependency or secret policy"| E
    F --> G["Load credentials ACL keys and journal"]
    G -->|"resource replay or TLS prerequisite fails"| H["Exit 1 and serve nothing"]
    G --> I["Bind plaintext metrics and optional TLS"]
    I -->|"bind failure"| H
    I --> J["Start workers and signal supervisor"]
    J --> K["Application is reachable for healthcheck"]
```

*This flow shows the normal run boundary: validation precedes resource loading, binding precedes readiness, and a healthcheck proves a reachable application endpoint rather than replication, fencing or durability.*

`--check-config` is a different path: it must be the first argument, parses the merged startup options, reads configured password-file inputs and runs `Config::validate`, but does not bind, start workers, open journal or audit files, or build ordinary TLS runtime state. Exit 0 means the option and prerequisite check passed; exit 2 means parsing or validation failed. It is not a port-availability, certificate-content, journal-replay or general startup-I/O test. Diagnostics deliberately avoid echoing user-controlled values and paths. [`src/main.rs`](../../src/main.rs#L615-L645) [`src/main.rs`](../../src/main.rs#L856-L919) [`tests/config_schema.rs`](../../tests/config_schema.rs#L29-L133)

A normal start returns exit 2 for malformed or unknown options and exit 1 for a validated configuration that cannot load required resources or bind. `Server::bind` validates before opening the data listener, then loads authentication and audit/AOF keys, verifies certificate-to-ACL mappings and constructs the journal. It binds the plaintext and metrics sockets, constructs TLS from its files and reload plan, and finally binds the optional TLS listener; any error returns the partially constructed listeners without starting service. Journal replay therefore completes before clients can be accepted; a failure does not expose a partially prepared server. [`src/server.rs`](../../src/server.rs#L468-L724) [`src/server.rs`](../../src/server.rs#L833-L1005) [`tests/config_schema.rs`](../../tests/config_schema.rs#L91-L133)

## Bounded configuration files and exact precedence

A file contains one directive and one value per non-blank, non-comment line. `directive value` and `directive=value` are accepted; long-option names may use `_` in place of `-`. Values may be unquoted single tokens, single-quoted literals, or double-quoted strings with only `\"`, `\\`, `\n`, `\r` and `\t` escapes. `config-version 1` is optional, but when present must be the first directive and a file containing only the marker is rejected. Files must be UTF-8, non-empty and no larger than 1 MiB; all files in one invocation share a 4 MiB byte budget and repeated paths count repeatedly. [`src/config_file.rs`](../../src/config_file.rs#L9-L116) [`src/config_file.rs`](../../src/config_file.rs#L119-L281)

The file grammar deliberately exposes a bounded subset of startup options rather than every CLI flag: for example, healthcheck, `--check-config`, `--help`, `--version`, and runtime-only options cannot be file directives, and directives absent from the parser's explicit supported list fail closed. In particular, the current file schema does not include `maintenance-interval-ms`, `shutdown-deadline-ms`, `write-stall-timeout-ms`, command budgets, or OCSP fetch controls even though the CLI supports them. Use the CLI for options that are not in that file schema; a file cannot silently stand in for the full `--help` surface. [`src/config_file.rs`](../../src/config_file.rs#L19-L70) [`src/config_file.rs`](../../src/config_file.rs#L119-L182) [`src/main.rs`](../../src/main.rs#L197-L240)

The precedence rule is **last value in the expanded argument stream wins**:

1. Start with `Config::default()`.
2. Process arguments from left to right.
3. When `--config PATH` occurs, parse and splice that file's generated options at that position.
4. Apply later options over earlier options, including repeated directives and later files.

Thus a CLI option before a file can be overridden by that file, while a CLI option after the file overrides it. `--config`, `--help`, `--version` and `--healthcheck` are forbidden inside files. Unknown directives, malformed values, unsupported schema versions, includes, multi-value lines, `CONFIG REWRITE` and live file reload fail closed rather than being ignored. `maxmemory` aliases `max-data-bytes`; `maxclients` aliases `max-clients`. `.env.example` is not a server configuration layer. [`src/main.rs`](../../src/main.rs#L197-L240) [`src/config_file.rs`](../../src/config_file.rs#L119-L182) [`docs/configuration.md`](../../docs/configuration.md#L102-L146)

Example shape (paths and credentials remain deployment-specific; the example is not a security recommendation):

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

## Defaults

The defaults below describe the standalone binary and library. Container packaging may append its own command-line options; for example, the image entrypoint selects `0.0.0.0:6379` rather than the standalone loopback default. Defaults are behaviour, not secure deployment recommendations. [`src/main.rs`](../../src/main.rs#L20-L100) [`src/server.rs`](../../src/server.rs#L390-L468) [`tests/config_schema.rs`](../../tests/config_schema.rs#L29-L98)

| Setting | Default | Operational meaning or bound |
| --- | --- | --- |
| `--bind` | `127.0.0.1:6379` | Plaintext listener; container entrypoint may override it |
| `--max-clients` | `128` | Application admission limit |
| `--max-data-bytes` | `67108864` (64 MiB) | Logical payload budget, not RSS or disk capacity |
| `--max-bulk-bytes` / `--max-frame-bytes` | `1048576` / `2097152` | Bulk must fit the frame; frame maximum is 512 MiB |
| `--idle-timeout-ms` | `30000` | Must be positive |
| `--maintenance-interval-ms` | `100` | Owner tick for expiry, eviction and journal synchronisation; must be 10 ms–600 s |
| `--frame-assembly-timeout-ms` | `60000` | `0` disables the incomplete-frame deadline |
| `--write-stall-timeout-ms` | `30000` | `0` disables the pending-write deadline |
| `--shutdown-deadline-ms` | `25000` | Must be 1 ms–600 s; expiry forces non-zero termination |
| `--threads` | platform readiness default | If set, 1–64 worker threads |
| `--storage-owners` | one local owner | If set, 1–64; not replication |
| `--socket-workers` | one owner-local reactor | If set, 1–16; does not add failover |
| `--io-mode` | `mio` | `tokio` is an opt-in plain-transport mode subject to compatibility conditions |
| `--appendonly` | `no` | Enables the local journal when set to `yes` |
| `--appendfsync` | `everysec` | Journal synchronisation policy |
| `--global-command-budget` / `--user-command-budget` | `0` / `0` (off) | Process and authenticated-user budgets; each is bounded to 1,000,000 |
| `--auth-failure-limit` | `10` | Per-connection failed-AUTH limit |
| `--auth-source-limit` / `--auth-global-limit` | `0` / `0` (off) | Source and process-wide lockout budgets |
| `--auth-source-window-ms` | `60000` | Shared source/global failure window |
| `--metrics-bind` | off | Optional loopback-only read-only OpenMetrics listener |
| `--tls-bind` | off | Requires certificate and key; must differ from plaintext |
| `--tls-handshake-timeout-ms` | `5000` | Bounded TLS handshake deadline |
| `--tls-ocsp-fetch-timeout-ms` / attempts | `2000` / `3` | Fetch bounds are 100–10,000 ms and 1–5 attempts |
| `--tls-ocsp-refresh-margin-seconds` | `300` | At most 86,400 seconds |
| `--memory-bound-bytes` / headroom | unset / unset | Must be supplied together when used |

`--io-mode tokio` is an opt-in transport choice, not a promise that every server configuration uses Tokio end to end. The plain Tokio transport is selected only on Unix when worker-thread count is left at its platform default and append-only storage, ACL-file loading, audit logging and audit syslog are all disabled; otherwise the server retains its readiness-based compatibility path. This is a local scheduling/transport decision, not replication or failover. [`src/server.rs`](../../src/server.rs#L851-L869) [`tests/readiness.rs`](../../tests/readiness.rs#L9-L25)

## Validation dependencies and fail-closed rules

`Config::validate` checks syntax-derived ranges and cross-option dependencies before ordinary runtime resources are opened. The high-impact relationships are:

| Configuration | Required relationship | Failure boundary |
| --- | --- | --- |
| Frame limits | Non-zero limits; bulk no larger than frame; frame no larger than 512 MiB | Option validation |
| Memory declaration | Bound and headroom together; both positive; headroom smaller; bound within readable cgroup limit; readable resident set | Option validation plus startup observation |
| Authentication | `requirepass` and `aclfile` are mutually exclusive; secure secret mode also checks file metadata and a command-line password length | Option validation / secret-policy check |
| AOF authentication | HMAC key, migration and anchor require `appendonly yes`; anchor requires the key; migration and anchor are mutually exclusive | Option validation, then journal load/replay |
| Metrics | Address must be loopback and distinct from other listeners | Option validation, then bind |
| TLS | TLS address requires certificate and key and must differ from plaintext; SNI identities must be valid and unique | Option validation, then certificate load/bind |
| mTLS mappings | Client CRL or inline certificate-user mappings require a client CA; mapping file additionally requires reload trigger and excludes inline mappings | Option validation, then mapping/auth load |
| OCSP | Fetch requires TLS, an OCSP file, a reload trigger, bounded `http://` URL, timeout and attempts; required OCSP needs a staple for default and every SNI identity | Option validation, then TLS construction |
| Persistence path | Journal filename is a basename, not `.`/`..` or a path; directory must be non-empty | Option validation, then journal open |

The memory declaration is a derived payload budget, not a hard kernel RSS cap: startup computes `min(max-data-bytes, bound - headroom - resident baseline)`. A missing observation, arithmetic underflow, cgroup violation or non-positive relationship rejects startup. Headroom covers non-payload process use; the cgroup limit remains the kernel backstop. [`src/memory_bound.rs`](../../src/memory_bound.rs#L2-L113) [`src/server.rs`](../../src/server.rs#L468-L559)

`--requirepass-file` accepts a bounded 1–1024-byte password and strips at most one trailing LF or CRLF. `--secure-secret-files` is opt-in: on Unix, checked sources must be regular files without group or other permission bits; a command-line password must be at least 16 bytes. The default policy is permissive. Missing, non-regular or permissive checked sources fail before listener binding. [`src/main.rs`](../../src/main.rs#L615-L645) [`src/server.rs`](../../src/server.rs#L637-L746) [`tests/secret_sources.rs`](../../tests/secret_sources.rs#L51-L126)

## Persistence and TLS startup boundaries

Append-only mode uses a basename-only `--appendfilename` within `--dir`, with `always`, `everysec` or `no` synchronisation. The journal claims a local advisory lock containing owner identity; a live second owner fails, while a demonstrably stale lock may be reclaimed. This coordinates one local writer, not a distributed lease. HMAC-SHA256 journal authentication, an optional read-only anchor and one-time migration are startup dependencies. Corrupt middle records, failed integrity checks and unsupported replay commands fail startup rather than serving a partial keyspace. [`src/server.rs`](../../src/server.rs#L530-L558) [`src/engine/journal.rs`](../../src/engine/journal.rs#L594-L710)

TLS is native TLS 1.3. Certificate/key pairs, SNI identities, client verification material and optional OCSP staples are loaded when the TLS acceptor is constructed. `--tls-require-ocsp` requires a usable staple for the default and every SNI identity. OCSP fetching is bounded and opt-in; the initial result must be usable before service starts. A later reload trigger publishes certificate, client-verification, OCSP and certificate-user state as one generation; failed refresh/reload retains the last valid generation, and established sessions retain their handshake-time identity. Listener addresses, authentication and other startup settings require restart. [`src/server/tls.rs`](../../src/server/tls.rs#L25-L103) [`src/server/tls.rs`](../../src/server/tls.rs#L245-L320) [`src/server/tls.rs`](../../src/server/tls.rs#L500-L570)

## Runtime settings versus startup settings

`CONFIG SET` is a separate, smaller surface. It validates the complete candidate batch before publishing it; an invalid value or startup-only name leaves the prior generation unchanged. The mutable surface includes selected payload, eviction, notification, client-limit, authentication, logging/latency, command-statistics and `appendfsync` settings; `appendonly`, `appendfilename`, listeners, TLS material, frame limits, ACL-file paths and other startup-resource settings require restart. Duplicate pairs in one command resolve to the last value held for that setting. `CONFIG REWRITE` and live configuration-file reload are unsupported. [`src/engine/collection_config.rs`](../../src/engine/collection_config.rs#L350-L540) [`tests/runtime_config.rs`](../../tests/runtime_config.rs#L105-L183)

Runtime mutability is therefore not a second startup precedence layer: it changes the live configuration generation only for the supported mutable subset. A file edit has no effect on a running process, and restarting reparses the original argument stream and files. A runtime `appendfsync` change can fail before the candidate is published when the journal policy update cannot be applied, so callers must treat `-ERR` as no successful configuration change. [`src/engine/collection_config.rs`](../../src/engine/collection_config.rs#L500-L540)

## Healthcheck, readiness and shutdown

```sh
rillcache --healthcheck 127.0.0.1:6379
```

Healthcheck mode is selected instead of normal startup. It connects with one end-to-end second deadline, optionally negotiates TLS 1.3 using `--healthcheck-tls-ca-file`, optionally authenticates from `--healthcheck-password-file` and `--healthcheck-user`, sends RESP2 `PING`, and requires `PONG`. Optional checks require reported healthy AOF status, minimum logical payload headroom, or a one-byte write/sync/remove probe (the write probe requires the AOF status check). `--healthcheck-server-name` requires the CA option. Invalid healthcheck arguments and missing probe secrets return exit 2; connection, authentication, timeout, protocol and status failures return exit 1. [`src/healthcheck.rs`](../../src/healthcheck.rs#L121-L236) [`src/main.rs`](../../src/main.rs#L87-L190)

Treat the checks as separate gates rather than one production-readiness verdict:

| Gate | What it establishes | What it does not establish |
| --- | --- | --- |
| `--check-config` | The merged startup arguments, ranges and checked secret-file policy are valid without starting the server | Socket availability, certificate parsing, journal replay, listener binding or protocol service |
| Startup readiness | `Server::bind` completed resource setup, the signal supervisor is ready, and the process has announced a listener | A successful client protocol exchange, replication, quorum or durable storage |
| Basic `--healthcheck` | A reachable endpoint completed optional TLS/authentication and RESP2 `PING`/`PONG` within one second | Journal integrity, a durable sync, capacity headroom or failover safety unless the corresponding optional checks are requested |
| AOF and write-probe checks | The endpoint reports the requested journal status and, when selected, the probe directory accepted one-byte write/sync/remove | That application writes are durably committed, that the journal is uncorrupted, or that recovery has been tested |

The AOF write probe is deliberately a filesystem smoke test, not a durability guarantee: it uses a temporary file in the supplied directory and removes it after `write_all` and `sync_all`. Even a passing probe therefore does not replace journal replay/recovery testing or an operational backup policy. [`src/healthcheck.rs`](../../src/healthcheck.rs#L174-L236)

Startup readiness is earlier and narrower than a healthcheck: after `Server::bind` and the signal supervisor are established, the process announces listening and accepts work. The readiness tests exercise reachable listeners and the configured transport; they do not turn readiness into a replication or durability guarantee. Route traffic away from a failing instance, restart it, and add it back only after the application probe passes. [`src/main.rs`](../../src/main.rs#L697-L876) [`tests/readiness.rs`](../../tests/readiness.rs#L1-L208)

On Unix, SIGINT/SIGTERM (or Ctrl-C on Windows) stops admission and waits for workers up to `--shutdown-deadline-ms`. Expiry forces non-zero termination; successful graceful shutdown joins workers and flushes an enabled journal. [`src/main.rs`](../../src/main.rs#L697-L876) [`src/server.rs`](../../src/server.rs#L1078-L1115)

## Container and orchestrator boundaries

The standalone default is loopback, but the image entrypoint appends `--bind 0.0.0.0:6379`; options supplied after the image command can override that value because argument order still controls precedence. The image healthcheck runs the external `--healthcheck` probe against `127.0.0.1:6379`. The Compose example publishes the port only on host loopback and uses a read-only, capability-dropped container; its optional journal requires an operator-provided writable volume. The Kubernetes manifest uses one replica with `Recreate`, a non-root read-only-rootfs container, and exec startup/readiness probes that run the same healthcheck. These artifacts are deployment-specific examples, not universally safe exposure or persistence advice. [`Dockerfile`](../../Dockerfile#L20-L31) [`compose.yaml`](../../compose.yaml#L2-L20) [`deploy/kubernetes.yaml`](../../deploy/kubernetes.yaml#L2-L61)

Configuration is not a high-availability control plane: `storage-owners`, `threads` and `socket-workers` describe local execution, not replication, quorum, fencing, election or failover. The single-node journal contract requires one writer per data directory and a filesystem that honours sync operations; recovery is a same-host restart or verified restore, never promotion of a second writer. See [security and audit](security-and-audit.md), [persistence and recovery](../storage/persistence-and-recovery.md), and [observability and health](observability-and-health.md).
