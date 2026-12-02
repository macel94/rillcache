---
type: operations
title: Security and audit
description: Authentication, ACL and certificate identity enforcement, secret-file custody, TLS 1.3 and OCSP rotation, and denial-audit collection in Rillcache. Separates fail-closed controls from best-effort or unaudited boundaries.
tags: [security, acl, tls, audit, authentication, authorisation]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T05:27:02.334Z
sources:
  - id: openwiki-source-f0f3eb987050f57075387e68
    resource: repo://docs/acceptance/findings.tsv
  - id: openwiki-source-b5cb75f58b84021d06bb81f9
    resource: repo://docs/acceptance/owner-acceptance-v1.0.0.md
  - id: openwiki-source-2ebd60ec7fcf22573068e5c5
    resource: repo://docs/acceptance/signoffs.tsv
  - id: openwiki-source-e4e448fbf8cfe93883826d18
    resource: repo://docs/production-profile.md
  - id: openwiki-source-5f1fe7e7f1592897b27425c0
    resource: repo://docs/release-acceptance.md
  - id: openwiki-source-7501e61db97f4591cd581692
    resource: repo://docs/security.md
  - id: openwiki-source-2e29c46aa9900102b40d2a9f
    resource: repo://docs/security/independent-review.md
  - id: openwiki-source-ac7cbaacb6b4f9b0c71806fd
    resource: repo://docs/tls.md
  - id: openwiki-source-f26413961a085fc9c6a23b4e
    resource: repo://scripts/security_review_probe.py
  - id: openwiki-source-72728abb32f3fcdc6deb8320
    resource: repo://src/bin/rillcache-audit-collector.rs
  - id: openwiki-source-06147ad000681154d8484755
    resource: repo://src/bin/rillcache-backup.rs
  - id: openwiki-source-ccfe8cc4504f25c304787a46
    resource: repo://src/engine.rs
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
  - id: openwiki-source-350cb0ce838ab0c30fe785a9
    resource: repo://src/engine/journal.rs
  - id: openwiki-source-b55a21a31ede1b56cd31a6a6
    resource: repo://src/main.rs
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-cee75ed2a6d71c1c027b379c
    resource: repo://src/server/ocsp.rs
  - id: openwiki-source-6547ad77aa21e207968c77ed
    resource: repo://src/server/ocsp/authentication.rs
  - id: openwiki-source-94bbce60fa0b6823c92fd093
    resource: repo://src/server/ocsp/fetch.rs
  - id: openwiki-source-70dd454adf079dd75231ba86
    resource: repo://src/server/ocsp/request.rs
  - id: openwiki-source-0f296229415aa5168299027b
    resource: repo://src/server/tls.rs
  - id: openwiki-source-4b50bebca60a7d5b99fbfd7d
    resource: repo://src/session/auth.rs
  - id: openwiki-source-24a66ac673c5f61cbcd03906
    resource: repo://src/session/dispatch.rs
  - id: openwiki-source-7961d265231bc3dc15731437
    resource: repo://src/session/transaction.rs
  - id: openwiki-source-1bca93a276db643453a5cd9c
    resource: repo://tests/acl.rs
  - id: openwiki-source-f8e7685994d44730b260ec4e
    resource: repo://tests/aof_auth.rs
  - id: openwiki-source-55203f84ed5452ea2d981756
    resource: repo://tests/audit_collector.rs
  - id: openwiki-source-3b0685ac45990a1e0c88c80c
    resource: repo://tests/audit_hmac.rs
  - id: openwiki-source-d94d0fbd74ba574577f3773a
    resource: repo://tests/audit_syslog.rs
  - id: openwiki-source-77e3273317a517c6d0e5297d
    resource: repo://tests/auth_failure_budget.rs
  - id: openwiki-source-e1a391159f9b6f34d210cd3d
    resource: repo://tests/auth.rs
  - id: openwiki-source-decd3d2436e24c1119cf9879
    resource: repo://tests/native_tls.rs
  - id: openwiki-source-1da14808bee51dea7172d5c5
    resource: repo://tests/secret_sources.rs
  - id: openwiki-source-dd0f2e18f85f0b69b20826c3
    resource: repo://tests/security_gate.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T05:27:02.334Z" }
---

# Security and audit

Rillcache supplies an authentication and authorisation boundary, not tenant
isolation or a complete security guarantee. Clients share a process, keyspace
and resource budget. TLS protects transport; the audit path is best-effort and
its HMAC authenticates individual lines rather than proving custody,
completeness, ordering or non-deletion. The published threat-model charter
records scope, but not an independent security verdict
([threat model](../../docs/security/threat-model.md#L1-L10), [review charter](../../docs/security/independent-review.md#L1-L18)).

## Authentication and fail-closed admission

`--requirepass` or `--requirepass-file` configures the implicit `default` user;
`--aclfile` selects multi-user ACL mode and is mutually exclusive with those
options. With neither configured, the default is an unauthenticated service;
operators must not expose the normal container default binding on
`0.0.0.0` without adding credentials and network policy ([security guidance](../../docs/security.md#L10-L47)).

When credentials are required, a connection remains unauthenticated until
`AUTH` or `HELLO ... AUTH` succeeds. Only authentication commands and `QUIT`
bypass the gate; all other commands return `NOAUTH` before store dispatch.
`HELLO AUTH` validates credentials before changing protocol, metadata or
authentication state. Unknown users, wrong passwords and disabled credentials
share `WRONGPASS`; password digests are compared in constant time. A `nopass`
ACL user accepts any supplied password. `CONFIG SET requirepass` changes future
authentication decisions but does not evict existing sessions; administrators
must explicitly close them when rotating credentials.

```mermaid
sequenceDiagram
    participant Client
    participant Session
    participant Guard as Auth and ACL
    participant Store
    Client->>Session: AUTH or HELLO AUTH
    Session->>Guard: verify credentials and budget
    alt rejected
        Guard-->>Session: WRONGPASS or throttled error
        Session-->>Client: no authenticated state
    else accepted
        Guard-->>Session: canonical ACL user
        Session-->>Client: OK
        Client->>Session: command
        Session->>Guard: check command keys and channels
        alt denied
            Guard-->>Session: NOPERM or NOAUTH
            Session->>Guard: best effort denial audit
        else allowed
            Session->>Store: dispatch
            Store-->>Client: command reply
        end
    end
```

*The diagram shows the admission and authorisation boundary; audit delivery is not a prerequisite for the command result.*

## Secret custody and startup configuration

`--requirepass-file` strips at most one trailing newline and rejects empty or
oversized input (the payload limit is 1,024 bytes). `--secure-secret-files` is
an opt-in Unix check: at startup it requires configured `requirepass` values to
be at least 16 bytes, and checks configured ACL, audit/AOF key and anchor,
TLS-private-key, reload-trigger and certificate-user-mapping paths for regular
owner-only files. The check does not make the audit output or certificate files
secret, and it fails closed on missing, non-regular or group/other-readable
paths. The standalone audit collector applies the same regular-file and
owner-only check to its HMAC key or keyring when that option is enabled
([collector key check](../../src/bin/rillcache-audit-collector.rs#L168-L234)). These
checks protect file custody only: secrets remain in process memory, and
compatibility password digests are unsalted SHA-256. Audit HMAC keys are
16–1,024 bytes. Configuration files are bounded and reject unknown or
unsupported directives; these are parser and operator safety limits, not a
policy or secret store ([security controls](../../docs/security.md#L1-L47), [password-file parsing](../../src/main.rs#L584-L604), [secret-path validation](../../src/server.rs#L635-L730), [audit key parsing](../../src/engine/audit.rs#L143-L178)).

## ACL evaluation, selectors and live changes

An ACL file must contain an enabled `default` user. Loading constructs a
replacement user map before publication. `ACL SETUSER` validates a clone before
commit, so a malformed change leaves the previous user unchanged. `ACL SAVE`
serialises password hashes, not plaintext passwords, through a mode-0600
replacement file and synchronisation steps.

Rules cover command/category grants and denials, literal `command|subcommand`
selectors, read/write key patterns (`~`, `%R~`, `%W~`, `%RW~`), channels and
parenthesised selector groups. The last matching command rule wins; a
subcommand rule does not grant its bare command. Key extraction is
command-specific, including mixed source/destination and read-modify-write
operations. Keyspace-wide commands require an all-key grant, preventing a
scoped user from enumerating or flushing keys outside its patterns. A selector's
command, key and channel permissions must come from the same permitting set.

ACL checks precede store dispatch. Disabled or deleted users are re-evaluated on
later commands, and `EXEC` re-authorises every queued command against the
current user, so revocation between `MULTI` and `EXEC` prevents dispatch.
`ACL DRYRUN` is read-only and does not record a denial. The bounded process-local
`ACL LOG` aggregates denial tuples and is an administrative view, not a complete
or replicated audit trail. ACL users may also have `maxconnections`; admission,
user switching and `RESET` reserve or release that per-user session capacity
atomically, but it is not a memory, CPU or per-command quota ([ACL contract](../../docs/security.md#L49-L170)).

## Failed-authentication budgets

The process-local budgets are independently disabled with zero:

- `--auth-failure-limit` counts consecutive failures on one connection (default
  10) and closes it at the limit; success and `RESET` clear that counter.
- `--auth-source-limit` counts failures by peer IP in the
  `--auth-source-window-ms` window (default 60,000 ms; default limit 0). The
  table holds 4,096 IPs; new sources after that share an overflow budget.
- `--auth-global-limit` counts failures across peers in this process (default 0)
  and locks the aggregate for the same window.

Successful authentication resets the source entry. The budgets are not
credential-aware, per-user, distributed or cross-process; NAT users may throttle
each other. They are throttles rather than an availability guarantee, and they
do not add delayed responses or cluster-wide lockout ([implementation](../../src/engine/auth_guard.rs#L1-L118), [focused tests](../../tests/auth_failure_budget.rs#L1-L220)).

## Denial audit, integrity and shipping

`--audit-log PATH` appends one bounded denial line containing timestamp, reason,
context, hex-encoded username and object, with an optional HMAC-SHA256. Subjects
are truncated and sanitised, so passwords and plaintext keys or channels are not
recorded. The local file is mode 0600, flushed per append, and rotates one
previous generation to `PATH.1` when the configured 1 KiB–1 GiB limit (default
8 MiB) would be exceeded. A failed runtime write or rotation does not change
the command result; `audit_log_write_failures` exposes failures in `INFO stats`.
This is not fsync-per-line durability, and failed records are not replayed.

`--audit-hmac-key-file` accepts 16–1,024 bytes after removing one trailing
newline. The server's keyring input is a bounded hex file with up to eight unique
keys; the first key is selected for signing. The standalone collector can verify
a line against any configured key, which supports overlap during operator key
replacement. Each line is independently authenticated; HMAC does not detect
file deletion, reordering or replay ([audit implementation](../../src/engine/audit.rs#L1-L224), [server key loading](../../src/server.rs#L842-L882), [collector verification](../../src/bin/rillcache-audit-collector.rs#L238-L301), [signed-line test](../../tests/audit_hmac.rs#L45-L134)).

`--audit-syslog IP:PORT` is best-effort UDP with a 100 ms write timeout. It can
lose, duplicate or reorder records and has no sender authentication or encrypted
transport. The server does not retry, apply backpressure, aggregate, federate or
wait for delivery; a failed sink does not alter the command result. The local
file is useful diagnostic evidence, but is not an independent custody chain or a
proof that records were delivered. The `rillcache-audit-collector` bounds
datagrams and output, optionally verifies a single key or keyring, drops
malformed or wrong-HMAC input, writes mode-0600 output and rotates one
generation. Bind it to loopback or a private network; collector HMAC verifies
content, not sender identity or transport security. For incident custody,
forward collector output to independently administered append-only storage,
alert on collector failure and missing expected traffic, and retain external
access logs and the authenticated journal as primary evidence
([UDP sink](../../src/engine/audit_syslog.rs#L1-L41), [collector](../../src/bin/rillcache-audit-collector.rs#L1-L301), [profile custody boundary](../../docs/production-profile.md#L130-L164), [shipping tests](../../tests/audit_syslog.rs#L45-L160), [collector failure test](../../tests/audit_collector.rs#L124-L170)).

## Authenticated AOF and rollback boundary

AOF authentication is a separate integrity boundary from client authentication.
When `--aof-hmac-key-file` is configured for an append-only journal, startup
loads the bounded key and authenticates journal records; a configured rollback
anchor is verified with the same key. A pre-existing unauthenticated journal is
not silently sealed: enabling authentication without `--aof-hmac-migrate` fails,
while the explicit migration path permits the transition and leaves subsequent
restarts enforcing the authenticated journal. Tampering or using the wrong key
fails startup; omitting AOF authentication remains an explicit compatibility
choice ([server setup](../../src/server.rs#L771-L890), [AOF authentication test](../../tests/aof_auth.rs#L115-L177)).

This protects journal integrity and rollback anchoring, not the confidentiality
of AOF contents. Keep the key and anchor outside the data directory, use the
strict secret-file policy where appropriate, and treat a successful bind as
separate from any independent review of the deployment.

`rillcache-backup` is a separate offline archive boundary. `create` takes the
journal ownership lock and therefore requires the source server to be stopped;
the versioned archive stores the RESP AOF byte stream with a length and CRC32.
`verify` and `restore` validate the archive and replay it in an isolated
temporary path; restore publishes only when the destination journal does not
already exist. CRC32 detects accidental corruption, not malicious modification.
Supplying `--aof-hmac-key-file` additionally verifies authenticated journal
records during verification or restore, while `anchor` requires that key and
exports an authenticated rollback anchor. This is quiescent backup, not online
backup, point-in-time recovery or confidentiality ([backup entrypoint](../../src/bin/rillcache-backup.rs#L1-L31), [archive verification](../../src/bin/rillcache-backup.rs#L390-L530), [journal authentication](../../src/engine/journal.rs#L1101-L1198)).

## Native TLS, client identity and OCSP

`--tls-bind` is a separate rustls listener. It negotiates TLS 1.3 only and
carries RESP directly with no HTTP ALPN; plaintext on `--bind` remains a
separate exposure. SNI mappings are exact-name, with no wildcard matching. If
mappings exist, an unknown name fails the handshake; with none, the default
identity serves every SNI name, and no SNI uses the default. Handshake, idle,
frame-assembly and write-stall deadlines bound slow peers, but do not provide
global resource or tenant isolation ([TLS configuration](../../docs/tls.md#L1-L91)).

With `--tls-client-ca-file`, the client must present a certificate chaining to
the configured CA. An optional DER CRL fails closed for revoked, unknown or
expired client status. A certificate is not automatically an ACL identity:
configured SHA-256 leaf fingerprints, inline or in the bounded mapping file,
must map to an enabled ACL user or the handshake is rejected before RESP. The
mapped identity is then subject to ordinary ACL rules; `AUTH` may switch users
and `RESET` returns to the certificate identity. Inline mappings are startup-only;
the file mapping is bounded to 4,096 records and is reloadable with a trigger
([certificate mapping and handshake](../../src/server/tls.rs#L261-L407)).

When an OCSP staple is configured, it is checked for successful basic-response
structure, `good` status, freshness and exact certificate binding. Requiring a
staple is itself opt-in (`--tls-require-ocsp`); TLS does not enable that policy by
default. The native validator verifies that the configured chain's issuer signs
the served leaf, that the response is signed by that issuer, and that exactly
one SHA-256 `certID` identifies the served leaf and issuer. Missing freshness,
revoked/unknown status, malformed responses, unsupported delegated responders
and wrong bindings reject the TLS generation. Clients must still independently
validate the TLS trust chain and status.

The staple file is a cache, not validation: loading or reloading a generation
runs the same bounded parser and issuer/signature/CertID checks, and certificate
selection refuses a staple outside its validated time window. OCSP fetching is
not enabled merely by enabling TLS. When explicitly configured for the default
identity, the refresher builds one unsigned, nonce-free SHA-256 request for the
configured leaf and issuer, contacts only the operator-supplied `http://` URL,
and passes the response back through the validator before publication. It does
not derive a responder from AIA, follow redirects or refresh SNI identities.

```mermaid
flowchart TD
    Cached["cached staple"] --> Check["bounded parse and freshness check"]
    Check -->|valid now| Serve["certificate selection may serve"]
    Check -->|expired or unusable| Fetch["optional bounded fetch"]
    Fetch --> Validate["same OCSP and issuer authentication"]
    Validate -->|accepted| Publish["atomic staple and trigger publication"]
    Validate -->|rejected or unavailable| Retain["retain prior generation"]
    Retain --> Expire["expired window rejects new handshakes"]
```

*The flow distinguishes cached bytes from the validation gate and the optional refresh path.*

The fetch path is deliberately bounded: the URL is capped at 2,048 bytes,
per-attempt connect/read/write timeouts are 100–10,000 ms, attempts are capped
at five with bounded backoff, and HTTP headers/body are capped before the DER
validator runs. A valid response is written to the OCSP file and a new reload
token is published using atomic rename; a failed fetch or invalid response
publishes nothing. Startup performs one refresh pass before building the TLS
generation, while the background loop checks every 30 seconds. On failure the
previous validated window remains active; once it expires, new handshakes fail
rather than silently serving an unvalidated or stale staple. Refresh outcomes
are exposed through fixed-cardinality counters and the staple expiry statistic
([OCSP policy](../../src/server/ocsp.rs#L57-L104), [OCSP authentication](../../src/server/ocsp/authentication.rs#L15-L83), [fetch bounds](../../src/server/ocsp/fetch.rs#L1-L130), [refresh publication](../../src/server/tls.rs#L151-L255)).

## Atomic TLS rotation

```mermaid
flowchart TD
    Trigger["reload trigger token changes"] --> Build["build TLS and identity generation"]
    Build --> Validate["validate certificates OCSP CRL and mappings"]
    Validate -->|valid| Publish["publish immutable generation"]
    Validate -->|invalid| Keep["retain active generation"]
    Publish --> New["new handshakes use it"]
    Keep --> Existing["service continues with old generation"]
```

*A reload publishes certificates, client policy, OCSP/CRL and certificate-user mappings as one generation.*

The trigger must change after files are staged. A candidate generation is
validated before publication; an invalid candidate records the changed token,
retains the active generation and is not retried until another token is
published. Established sessions retain their handshake-time identity and
policy; new handshakes use the active generation. Rotation is process-local,
not a distributed rollout or readiness guarantee ([reload path](../../src/server/tls.rs#L275-L318), [operational rotation](../../docs/tls.md#L144-L210)).

## Security exclusions and fail-closed boundaries

The standalone server deliberately does not expose scripting execution,
replication or failover, cluster routing, or module loading. The security gate
expects those entry points to return explicit errors and to leave data
untouched; adding one is treated as a security change requiring an
authentication/authorisation path and negative tests. This is an exclusion
boundary, not evidence that the missing features are safe to add
([security gate](../../tests/security_gate.rs#L1-L150)).

The implemented controls also have deliberately narrow scope: authentication
and ACLs do not provide tenant isolation, memory/CPU/per-command quotas, plugin
sandboxing, distributed lockout, or protection from a compromised process. TLS
is only the native listener; plaintext listeners and external TLS terminators
remain deployment boundaries. Audit records cover ACL denials rather than every
successful command, and UDP shipping is neither authenticated nor encrypted.

## Evidence, limitations and review boundary

Focused tests cover ACL command/key decisions and transaction revocation
(`tests/acl.rs`), authentication budgets (`tests/auth_failure_budget.rs`),
owner-only secret sources (`tests/secret_sources.rs`), authenticated journal
restart/migration and tamper rejection (`tests/aof_auth.rs`), signed records
(`tests/audit_hmac.rs`), UDP best-effort shipping (`tests/audit_syslog.rs`),
TLS 1.3, mTLS, SNI, OCSP, CRL and reload behaviour (`tests/native_tls.rs`),
and bounded OCSP fetching and stale-cache recovery (`tests/ocsp_fetch.rs`).
The dispatch path checks authentication and ACL authorization before command
execution and routes denials to the best-effort audit sinks
([dispatch gate](../../src/session/dispatch.rs#L141-L210), [denial recording](../../src/engine/acl_log.rs#L24-L59)).
Tests are repository evidence, not an independent security review.

Important residual boundaries are absent process/network tenant isolation,
limited resource quotas, no plugin sandbox, non-distributed lockout,
unauthenticated and unencrypted UDP shipping, and line-level rather than
full-chain audit integrity. Native TLS is an implemented transport, not an
independent approval of every deployment or of an external TLS terminator.

### Current acceptance disposition

The v1.0.0 maintainer decision records security acceptance of the published
threat model, automated review, findings and retest commands, and closes F-001
with the disposition `accepted-by-maintainer-2026-11-30`. This is a maintainer
risk decision, not a third-party review; the owner-acceptance record expressly
says that no independent security review, penetration test or external audit was
performed. The sign-off registry still shows the security row as `unassigned`
for candidate `b27da3441219514a2e9badb777be3dfbcd0904dd`, so do not describe that
registry row as an independent or candidate-matched signed review. The acceptance
policy permits either a named maintainer or independent reviewer, requires an
exact candidate SHA, review scope, resolvable evidence and closed findings, and
treats automated output as supporting evidence rather than human sign-off
([owner decision](../../docs/acceptance/owner-acceptance-v1.0.0.md#L1-L37), [findings](../../docs/acceptance/findings.tsv#L1-L4), [sign-off registry](../../docs/acceptance/signoffs.tsv#L1-L6), [policy](../../docs/release-acceptance.md#L1-L20)).

The repository security-review probe is evidence for a reviewer, not the review
itself. Whether a future candidate is accepted must be checked against its own
records; neither focused tests nor the probe establishes independent review,
completeness of audit evidence or deployment security.
