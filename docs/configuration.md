# Startup configuration

Rillcache starts from command-line flags. `--config PATH` (or `-c PATH`) also
reads a bounded startup file, which is useful for containers and service
managers that prefer an immutable file over a long argument list.

This is a **Rillcache startup file**, not a complete `redis.conf`
implementation. Unknown directives, multiple values for one directive,
includes, `save` policies, replication, modules, `daemonize` and the rest of the
upstream configuration language fail closed before the listener binds. A future
profile decision can extend the schema; silently ignoring a directive is not
allowed.

## Syntax

- One directive and one value per line. To declare the startup file schema
  explicitly, put `config-version 1` as the first directive after any blank
  lines and comments. This is file metadata, not a CLI option. A later or
  repeated marker or an unsupported version rejects the file. Files without
  the marker retain the original version 1 syntax. A marker alone is not a
  configuration file; include at least one startup setting.
- Blank lines and lines whose first unquoted character is `#` are comments.
- `directive value` and `directive=value` are both accepted.
- Directive names are the long option names without `--`; `_` and `-` are
  equivalent. For example, `max-clients` and `max_clients` select the same
  setting.
- `maxmemory` is an alias for `max-data-bytes`, and `maxclients` is an alias for
  `max-clients`. At runtime, exact `CONFIG GET max-data-bytes` returns the
  current logical payload budget under `maxmemory`. The startup name is not
  listed by wildcard queries; use `CONFIG SET maxmemory` to change the budget.
- `auth-failure-limit`, `auth-source-limit`, `auth-global-limit` and
  `auth-source-window-ms` configure the bounded authentication budgets described
  in [security](security.md); the global budget is process-local and disabled by
  default.
- Values may be unquoted (one token), double-quoted with `\"`, `\\`, `\n`, `\r`
  and `\t` escapes, or single-quoted literally.
- `secure-secret-files yes` opts into owner-only secret-file checks on Unix;
  `secure-secret-files no` disables that optional policy (the default). Both
  values follow file/CLI precedence. On the CLI use `--secure-secret-files=yes`
  or `--secure-secret-files=no`; the existing bare flag means `yes`.
- `aof-hmac-migrate` accepts `yes` (request migration) or `no` (no request;
  does not cancel an earlier request).
- `masterauth`/`masterauth-file` and `masteruser` configure the outbound
  replica `AUTH` used by `REPLICAOF` (see [replication](replication.md)). Prefer
  the file form; the password is never logged. `masteruser` requires
  `masterauth`. They are startup-only because there is no `CONFIG SET` for
  credentials.
- `replica-tls-ca-file PATH` enables TLS 1.3 for outbound replica connections
  using the bounded PEM trust-root bundle (max 1 MiB, 1..=128 certificates); it
  is startup-only and plaintext remains the default. `replica-tls-server-name
  NAME` overrides the verified certificate identity for all replica links
  (default: the `REPLICAOF` host). A server name requires the CA file, and an
  invalid CA file or name fails `--check-config` and startup.
- `replica-snapshot-max-bytes` declares the maximum encoded snapshot transfer
  (1 MiB..=1 GiB). The default is derived: four times the payload budget plus
  16 MiB, capped at 1 GiB. The replica re-validates the same bound while staging.
- `unixsocket PATH` adds an optional plaintext Unix-domain socket listener beside
  the TCP listener (Unix only). It never replaces `bind`, the default bind
  behavior is unchanged when the directive is absent, and the path must not
  already exist: an existing file, directory, live socket or stale socket is
  refused rather than unlinked. The socket file this process creates is removed
  on shutdown or startup failure. `unixsocketperm MODE` sets its exact octal
  mode (default `0700`; `000`..=`777`). Every accepted Unix client uses the same
  authentication, ACL, command, expiry, eviction, journal and shutdown path as a
  TCP client, counts against `max-clients`, appears in `CLIENT LIST` with
  `addr=<path>:0`/`laddr=<path>:0`, and can be closed with `CLIENT KILL`.
  `--unixsocket` is not available with `--storage-owners` greater than 1 (it
  fails startup); abstract sockets, systemd socket activation, TLS over a Unix
  socket and multiple socket paths are excluded. See
  [getting started](getting-started.md#connect-over-a-unix-domain-socket).
- `--healthcheck-unixsocket PATH` performs the same read-only PING/AUTH/headroom/
  journal-status probe as `--healthcheck IP:PORT` over a Unix socket with the
  one-second deadline, and exits 0/1. It accepts the same `--healthcheck-*`
  trailing options except the TLS options, which are rejected for a Unix socket.
- `--healthcheck-tls-cert-file PATH` and `--healthcheck-tls-key-file PATH`
  present a paired PEM client certificate chain (max 1 MiB, 16 certificates) and
  private key (max 64 KiB, one key) on `--healthcheck IP:PORT` probes using
  `--healthcheck-tls-ca-file`. Partial pairs, mismatched keys, invalid material,
  plaintext probes and Unix-socket probes fail closed with redacted errors.
  Server CA/name verification, the one-second deadline and optional AUTH remain
  active. See [probing an mTLS listener](tls.md#probing-an-mtls-listener).
- `--healthcheck-require-replica` makes either probe query `INFO replication`
  after PING and require exactly one `role:slave`, `master_sync_in_progress:0`
  and `master_link_status:up`; missing, duplicate, malformed or denied status
  fails closed with a fixed diagnostic. Grant a named probe user `+ping` and
  `+info|replication` (or `+info`), plus `+info|persistence` when
  `--healthcheck-require-aof` is also set. The default PING-only probe is
  unchanged; link `up` does not mean zero lag or read-your-writes and is not a
  restart trigger. See [replica readiness](replication.md#replica-readiness-probe).
- `dbfilename` selects the RDB snapshot basename inside `dir` (default
  `dump.rdb`); `SAVE`/`BGSAVE` write that file. It is startup-only at runtime.
  See [persistence](persistence.md#standard-rdb-snapshot-export).
- `aof-anchor-file` names the read-only external rollback anchor created by
  `rillcache-backup anchor`; it requires `appendonly yes` and
  `aof-hmac-key-file`, and a start fails closed when the journal is shorter than
  the anchored boundary or its chain tag differs. See
  [persistence](persistence.md#rollback-and-truncation-anchor).
- The file must be valid UTF-8 and at most 1 MiB. The reader stops after at
  most 1 MiB plus one byte and rejects oversized input before parsing any
  directives. All file arguments in one invocation share a 4 MiB total budget;
  repeated paths count each time. Each read stops after at most the smaller of
  the per-file limit and remaining total budget, plus one overflow byte. These
  are byte limits, not I/O timeouts. An empty file is an error.

```conf
# /etc/rillcache/rillcache.conf
config-version 1
bind 127.0.0.1:6379
maxclients 1024
max-data-bytes 268435456
appendonly yes
appendfilename appendonly.aof
appendfsync everysec
dir /var/lib/rillcache
dbfilename dump.rdb
requirepass-file /run/secrets/rillcache-password
unixsocket /run/rillcache/rillcache.sock
unixsocketperm 0660
```

```sh
rillcache --config /etc/rillcache/rillcache.conf --max-clients 2048
```

## Defaults and mutability

The enforced defaults below are the same values `Config::default()` uses; a test
(`tests/config_schema.rs`) fails when this table and the code drift apart. The
full directive list, including TLS, audit, journal-key and healthcheck options,
is in `rillcache --help`.

| Directive | Default | Runtime mutability |
| --- | --- | --- |
| `max-clients` | `128` | mutable (`CONFIG SET maxclients`) |
| `max-data-bytes` | `67108864` (64 MiB) | mutable (`CONFIG SET maxmemory`) |
| `memory-bound-bytes` | unset | startup-only |
| `memory-bound-headroom-bytes` | unset | startup-only |
| `appendfsync` | `everysec` | mutable (`CONFIG SET appendfsync`) |
| `dbfilename` | `dump.rdb` | startup-only |
| `max-bulk-bytes` | `1048576` (1 MiB) | startup-only |
| `max-frame-bytes` | `2097152` (2 MiB) | startup-only |
| `idle-timeout-ms` | `30000` | startup-only |
| `frame-assembly-timeout-ms` | `60000` | startup-only |
| `write-stall-timeout-ms` | `30000` | startup-only |
| `global-command-budget` | `0` (off) | startup-only |
| `user-command-budget` | `0` (off) | startup-only |
| `maintenance-interval-ms` | `100` | startup-only; owner tick for expiry, eviction and journal sync (10..=600000) |
| `shutdown-deadline-ms` | `25000` | startup-only |
| `auth-failure-limit` | `10` | startup-only |
| `auth-source-limit` | `0` (off) | startup-only |
| `auth-global-limit` | `0` (off) | startup-only |
| `auth-source-window-ms` | `60000` | startup-only |
| `appendonly` | `no` | startup-only |
| `storage-owners` | one owner | startup-only |
| `masterauth` | unset | startup-only |
| `masteruser` | unset | startup-only |
| `replica-tls-ca-file` | unset | startup-only; outbound replica TLS 1.3 trust roots |
| `replica-tls-server-name` | unset | startup-only; defaults to the `REPLICAOF` host |
| `replica-snapshot-max-bytes` | `0` (derive 4× payload + 16 MiB) | startup-only |
| `unixsocket` | unset | startup-only |
| `unixsocketperm` | `0700` | startup-only |

The optional resident-memory bound is a pair: `memory-bound-bytes` and
`memory-bound-headroom-bytes` must be given together, the headroom must be
positive and smaller than the bound, and the bound must fit inside a readable
cgroup limit. Startup fails closed otherwise and the derived payload budget caps
`max-data-bytes`; see
[the memory bound](production-profile.md#resident-memory-bound-and-headroom-guidance).

Mutability here means "changeable at runtime through `CONFIG SET`". That
command validates every pair before publishing and the documented mutable subset
is listed in [the profile](production-profile.md#runtime-configuration-changes);
all other directives are startup-only and rejected at runtime. The schema is
versioned by `config-version 1`, validated before the listener binds, and
precedence is last-wins in argument order (see below). The overload and
slow-client thresholds (`max-frame-bytes`, `idle-timeout-ms`,
`frame-assembly-timeout-ms`, `write-stall-timeout-ms`, the command budgets and
the auth-failure limits) and their shedding behavior are documented in the
[overload policy](overload-policy.md).

## Order and precedence

Directives are processed at the position of the `--config` flag. Later CLI
options therefore override earlier file directives, and a file listed after a
CLI option overrides that option. Multiple `--config` files are applied in the
order written. Each file is checked for its own version marker, independently
of the other files. Duplicate settings follow the same last-value-wins rule.

All values pass through the normal startup validation and bind checks after the
full argument list is assembled. For example, the effective `bind` and
`tls-bind` must not both name the same fixed address, but a later override of
either can resolve a conflict. A missing, unreadable, oversized, non-UTF-8,
unknown or malformed file fails startup with a line-numbered error before the
listener binds.

`--config`, `--help`, `--version` and `--healthcheck` are not allowed inside a
file. `CONFIG REWRITE`, live file reload, includes, multi-value directives and
the upstream `redis.conf` schema are not implemented.

## Validate before startup

```sh
rillcache --check-config --config /etc/rillcache/rillcache.conf --max-clients 2048
```

Put `--check-config` first and then pass the same startup arguments you intend
to use. It checks the merged options with the same startup option validator,
including Unix secret-file permissions when `--secure-secret-files` is set.
It reads the configuration and any configured password file but does not bind
listeners, start workers or open journal or audit files. It does not validate
ACL, TLS or HMAC file contents, port availability, or startup I/O. Exit 0 means
the option check passed; exit 2 means invalid startup options. Failure output
omits argument values and file paths so it can be retained without logging
credentials. This does not change the configuration of a running server.

## Secrets

`requirepass` stores the password in the file and in process arguments if used
on the command line. Prefer `requirepass-file` with restrictive file
permissions, or an ACL file. Configuration errors name the line and directive,
not the supplied value.

Startup configuration changes require a restart in this phase. For runtime
`CONFIG SET`, startup-only journal options reject the entire command. A failed
[`appendfsync` policy transition](persistence.md#runtime-configuration-visibility)
also leaves the other settings in that command unchanged. This is not live
configuration-file reload or a guarantee of atomic visibility to concurrent
clients. Further work is tracked in the [production readiness gaps](production-readiness-gaps.md).
