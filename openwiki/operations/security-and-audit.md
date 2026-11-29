---
type: operations
title: Security and audit
description: Authentication, ACL evaluation, failed-auth throttles, secret-file handling, native TLS/mTLS/SNI/OCSP reloads and denial-audit boundaries in Rillcache. This page documents implemented controls and explicit gaps; it is not a security review.
tags: [security, acl, tls, audit, authentication, authorization]
sources:
  - id: openwiki-source-7501e61db97f4591cd581692
    resource: repo://docs/security.md
  - id: openwiki-source-ac7cbaacb6b4f9b0c71806fd
    resource: repo://docs/tls.md
  - id: openwiki-source-72728abb32f3fcdc6deb8320
    resource: repo://src/bin/rillcache-audit-collector.rs
  - id: openwiki-source-dcedc59bb75342f3fd4dfb6b
    resource: repo://src/engine/acl_log.rs
  - id: openwiki-source-422879bcd26a517422fa714b
    resource: repo://src/engine/audit_syslog.rs
  - id: openwiki-source-eb3011597a053fe1616e8f54
    resource: repo://src/engine/audit.rs
  - id: openwiki-source-8979011e932b93615564a18e
    resource: repo://src/engine/auth_guard.rs
  - id: openwiki-source-68d897f0c4cc8d3306a79b58
    resource: repo://src/engine/auth.rs
  - id: openwiki-source-b55a21a31ede1b56cd31a6a6
    resource: repo://src/main.rs
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-0f296229415aa5168299027b
    resource: repo://src/server/tls.rs
  - id: openwiki-source-4b50bebca60a7d5b99fbfd7d
    resource: repo://src/session/auth.rs
  - id: openwiki-source-7961d265231bc3dc15731437
    resource: repo://src/session/transaction.rs
  - id: openwiki-source-3b0685ac45990a1e0c88c80c
    resource: repo://tests/audit_hmac.rs
  - id: openwiki-source-6b7442e82f79de85dc68b124
    resource: repo://tests/auth_source_limit.rs
verified:
  - by: openwiki/0.9.0
    at: 2026-11-29T13:56:47.521Z
generated: { by: "openwiki/0.9.0", at: "2026-11-29T13:56:47.521Z" }
---

# Security and audit

Rillcache has an authentication and authorisation boundary for private
deployments, but it is not tenant isolation and this page is not a completed
security review. Users share one process, keyspace and payload/resource limits.
The default binary binds loopback; container deployments commonly bind a
container interface, so authentication and network policy are required before
exposure to an untrusted network.

## Authentication and fail-closed gates

A process selects either `--requirepass`/`--requirepass-file` for the implicit
`default` user or `--aclfile` for multiple ACL users; the options are mutually
exclusive. Without either, the default user is enabled with `nopass`. Passwords
are retained as SHA-256 digests and compared with constant-time equality. A
wrong username, wrong password or disabled user produces the same
`WRONGPASS`; the default user's `nopass` state instead produces Redis's explicit
no-password configuration error. ACL `nopass` users other than `default` accept
any supplied password.

A required-auth connection starts unauthenticated. Only `AUTH`, `HELLO` (including
`HELLO ... AUTH ...`) and `QUIT` run; other commands are rejected with
`NOAUTH Authentication required.` before store dispatch. `HELLO AUTH` validates
credentials and options before changing protocol or session metadata, so a
failed negotiation leaves the existing state unchanged. Internal credential or
registry failures return an error rather than granting access.

`CONFIG SET requirepass <value>` changes the default password atomically; an empty
value disables it. `CONFIG GET requirepass`, debug output, startup messages,
errors, slowlog and MONITOR do not expose the secret. Rotation does not
retroactively deauthenticate established sessions; close those sessions
administratively (for example with `CLIENT KILL`) and reconnect them.

```mermaid
sequenceDiagram
    participant Client
    participant Session
    participant Guard as Auth and ACL
    participant Store
    Client->>Session: AUTH or HELLO AUTH
    Session->>Guard: verify credentials and limits
    alt rejected
        Guard-->>Session: WRONGPASS or throttled error
        Session-->>Client: no authenticated state
    else accepted
        Guard-->>Session: canonical ACL user
        Session-->>Client: OK
        Client->>Session: command
        Session->>Guard: authorise command, keys and channels
        alt denied
            Guard-->>Session: NOPERM or NOAUTH
            Session->>Guard: record denial
            Session-->>Client: denial reply
        else allowed
            Session->>Store: dispatch
            Store-->>Client: command reply
        end
    end
```

*The diagram shows the fail-closed authentication and authorisation path; denial logging is advisory to the command result.*

Secret files are an operator-custody boundary. `--requirepass-file` strips at
most one trailing newline and rejects empty or oversized input. With
`--secure-secret-files`, Unix startup validation requires configured credential,
ACL, audit/AOF key, TLS-key, reload-trigger and certificate-mapping paths to be
regular owner-only files; the standalone audit collector applies the same
regular-file and no-group/other-permissions check to HMAC key files. Secure mode
also requires a `requirepass` of at least 16 bytes when one is configured. These
checks protect filesystem access, not the secret once supplied to the process.
Prefer long random passwords; the compatibility SHA-256 digests are unsalted and
are not encryption at rest.

## ACL model and live evaluation

An ACL file must contain an enabled `default` user. It is limited to 4 MiB, 10,000
users, 1,024 rules per user and 1,024 key/channel patterns per user. Each user
line starts from a disabled, no-command, no-key user. The parser builds a
replacement map before publication, and `ACL SETUSER` clones and validates the
candidate before committing it, so a rejected update leaves the previous user
unchanged. `ACL SAVE` writes a mode-0600 temporary file, syncs it, renames it
into place and syncs the directory where supported; only password hashes, never
plaintext passwords, are saved.

Rules include ordered `+`/`-` command and category entries, literal
`command|subcommand` entries, read/write key patterns (`~`, `%R~`, `%W~`,
`%RW~`), channel patterns and parenthesised selector groups. The last matching
command rule wins; a subcommand rule does not grant its bare command. Selectors
are alternatives to root rules, but the command, key and channel decision must
come from the same permitting set. Categories are an approximation over the
published command table, not byte-for-byte Redis equivalence. Key extraction is
command-specific: mixed source/destination commands and read-modify-write
operations are checked per key, dynamic `SORT` lookups require all-key access,
and keyless keyspace-wide commands such as `KEYS`, `SCAN`, `DBSIZE`, `FLUSHDB`
and `FLUSHALL` require an appropriate all-key grant.

ACL checks happen before store dispatch. Denials distinguish command, key,
keyspace and channel failures and return `NOPERM`. Disabled or deleted users are
re-evaluated on subsequent commands. `MULTI` queues commands, but `EXEC`
re-authorises every queued command against the current user and ACL; a revocation
or disablement between queueing and execution therefore prevents the queued
transaction from running. `ACL DRYRUN` evaluates without executing or recording a
denial. `ACL LOG` is a bounded, process-local aggregate of recent denials, not a
complete audit trail.

## Failed-auth budgets

Three independent, process-local controls are available:

- `--auth-failure-limit N` (default 10; zero disables) counts failures on one
  connection and marks it for closure at the limit. Success and `RESET` clear
  the connection counter.
- `--auth-source-limit N` (default 0; zero disables) counts failures by peer IP
  in `--auth-source-window-ms` (default 60,000 ms), then locks that source for
  the window. The source map holds 4,096 IP entries; once full, new sources use
  an overflow budget rather than evicting tracked entries.
- `--auth-global-limit N` (default 0; zero disables) counts failures across
  peers in this process and locks the aggregate for the same window.

Successful authentication resets the source entry. These are not distributed,
credential-aware, per-user or cross-process limits; NAT users can throttle each
other and the bounded table has an overflow bucket. There is no delayed response
or global lockout. Use network controls and strong credentials as well.

## Denial audit and HMAC boundaries

`--audit-log PATH` appends one bounded line per denial:

```text
unix-ms reason context username-hex object-hex [hmac-sha256-hex]
```

Reasons and contexts are sanitised tokens; username and object fields are
hex-encoded and truncated, so passwords and plaintext key/channel values are not
written. The file is created mode-0600, flushed for each line and rotated one
generation to `PATH.1` when the configured bound would be exceeded. The bound is
1 KiB–1 GiB (default 8 MiB). Rotation and writes are best-effort: a runtime
failure leaves the denied command reply unchanged and increments
`audit_log_write_failures`; failed records are not replayed. This is not
fsync-per-line durability.

`--audit-hmac-key-file` accepts a 16–1,024-byte key after removing one trailing
newline. `--audit-hmac-keyring-file` accepts up to eight unique 16–1,024-byte
hex keys in a 64 KiB file; the first signs and all configured keys verify. HMAC
covers each line independently. It is not a hash chain and provides no detection
of deletion, reordering or replay, nor key IDs or automatic key rotation.

`--audit-syslog IP:PORT` sends the line as best-effort UDP with a 100 ms write
timeout. UDP may lose, duplicate or reorder data and does not authenticate the
sender or encrypt the transport. The separate `rillcache-audit-collector`
bounds datagram size, output size and optionally accepted datagrams; it drops
empty, oversized, non-UTF-8 or HMAC-invalid input, writes mode-0600 output and
rotates one generation. It authenticates line content when a shared key is
configured, not sender identity. Bind it to loopback or a private network.

## Native TLS, mTLS and reload lifecycle

`--tls-bind` starts a distinct native rustls listener; plaintext may still run on
`--bind`, so bind or firewall plaintext privately. The listener negotiates TLS
1.3 only, carries RESP directly and offers no HTTP ALPN. The server supports
exact-name SNI certificate mappings, with no wildcard matching; when SNI
mappings exist, an unknown name fails the handshake, while no-SNI uses the
default identity. With no SNI mappings, the default identity is used for any SNI
name. It can load operator-provided stapled OCSP bytes and an optional DER CRL;
CRL status is enforced for client certificates. Server-side OCSP structure,
status and freshness are checked, but OCSP signature and certificate-binding
verification remain client-side limitations.

With `--tls-client-ca-file`, client certificates are required. A certificate is
not automatically an ACL identity: SHA-256 leaf-certificate mappings
(`--tls-client-cert-user` or the bounded mapping file) require mTLS and must
identify an enabled ACL user, otherwise the handshake is rejected before RESP.
The mapped identity is then subject to ordinary ACL rules; `AUTH` can explicitly
switch users and `RESET` returns to the certificate identity.

TLS certificates, SNI/OCSP/CRL material and a reloadable certificate-user map
are rebuilt as one immutable generation when an operator changes the
`--tls-reload-trigger` token. Only the mapping-file form reloads; inline mappings
are startup-only. A failed candidate is rejected and the previous generation
remains active; established sessions retain their captured ACL identity, while
new handshakes use the new generation. Mapping files are bounded to 1 MiB and
4,096 records. Handshake, idle, frame-assembly and write-stall deadlines limit
slow TLS peers, but do not provide availability or resource isolation.

```sh
rillcache \
  --bind 127.0.0.1:6379 \
  --tls-bind 0.0.0.0:6380 \
  --tls-cert-file /etc/rillcache/server-chain.pem \
  --tls-key-file /etc/rillcache/server-key.pem \
  --tls-client-ca-file /etc/rillcache/client-ca.pem \
  --tls-reload-trigger /run/rillcache/tls.reload
```

## Security boundaries and operational tests

There is no process/network tenant isolation, separate keyspace, per-user memory
or CPU quota, or plugin sandbox. TLS protects transport, not durability. Audit
HMAC protects line authenticity, not completeness. The plaintext listener exists
alongside TLS unless operators bind it privately. No independent security review
or production-readiness conclusion should be inferred from the focused tests.

The relevant tests exercise signed bounded audit lines and secret/key validation
(`tests/audit_hmac.rs`), source and global auth budgets including `HELLO AUTH`
(`tests/auth_source_limit.rs`), TLS 1.3, mTLS, SNI, stapled OCSP, CRL, mapping and
reload behaviour (`tests/native_tls.rs`), ACL decisions and transaction
revocation (`tests/acl.rs`), and fail-closed security gates
(`tests/security_gate.rs`). These tests are evidence of specified behaviour, not
a substitute for an external security assessment.

For compatibility and unresolved production gaps, see
[compatibility and production gaps](../boundaries/compatibility-and-production-gaps.md).
