---
type: operations
title: Security and audit
description: Authentication, ACL evaluation, secret handling, TLS/mTLS/OCSP, rate limits, and denial-audit delivery in Rillcache. Distinguishes fail-closed admission and identity controls from best-effort audit and deployment boundaries.
tags: [security, acl, tls, audit, authentication, authorisation]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T21:01:29.744Z
sources:
  - id: openwiki-source-e4e448fbf8cfe93883826d18
    resource: repo://docs/production-profile.md
  - id: openwiki-source-7501e61db97f4591cd581692
    resource: repo://docs/security.md
  - id: openwiki-source-ac7cbaacb6b4f9b0c71806fd
    resource: repo://docs/tls.md
  - id: openwiki-source-3a44815832a872f4778f822b
    resource: repo://SECURITY.md
  - id: openwiki-source-72728abb32f3fcdc6deb8320
    resource: repo://src/bin/rillcache-audit-collector.rs
  - id: openwiki-source-ae8a355d88f50b3f18239449
    resource: repo://src/config_file.rs
  - id: openwiki-source-ccfe8cc4504f25c304787a46
    resource: repo://src/engine.rs
  - id: openwiki-source-dcedc59bb75342f3fd4dfb6b
    resource: repo://src/engine/acl_log.rs
  - id: openwiki-source-ab0eb3572cefec10a67873d6
    resource: repo://src/engine/admission_tests.rs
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
  - id: openwiki-source-398af0f08423ef84077edcbb
    resource: repo://src/session/command.rs
  - id: openwiki-source-24a66ac673c5f61cbcd03906
    resource: repo://src/session/dispatch.rs
  - id: openwiki-source-bf6cda76234f60dd7eecaa7f
    resource: repo://src/session/mod.rs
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
  - id: openwiki-source-b9bccb809e1a8146262c6ff3
    resource: repo://tests/ocsp_fetch.rs
  - id: openwiki-source-1da14808bee51dea7172d5c5
    resource: repo://tests/secret_sources.rs
  - id: openwiki-source-dd0f2e18f85f0b69b20826c3
    resource: repo://tests/security_gate.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T21:01:29.744Z" }
---

# Security and audit

Rillcache provides an authentication and authorisation boundary, not tenant isolation or a complete security guarantee. Clients share one process, keyspace, and resource budget. TLS protects transport; denial auditing is best-effort and its HMAC authenticates individual lines, not custody, completeness, ordering, or non-deletion. Tests and repository review tooling are implementation evidence, not independent production certification.

## Reporting a vulnerability

Do not disclose suspected vulnerabilities in public issues, discussions, or pull requests. Use GitHub's private vulnerability reporting form; if it is unavailable, contact the repository owner privately and request a secure channel. Reports should identify the affected commit or image digest, deployment mode, impact, and a minimal reproduction, with credentials and production data redacted. The repository's response targets are best-effort rather than an SLA, and the project has not declared a stable supported-version policy ([security policy](../../SECURITY.md#L1-L17)).

## Authentication and admission

`--requirepass` or `--requirepass-file` configures the implicit `default` user. `--aclfile` selects multi-user ACL mode and is mutually exclusive with those options. With neither configured, the default user is effectively unauthenticated; keep the plaintext listener on loopback/private space or add credentials and network policy before exposing it ([security guidance](../../docs/security.md#L10-L47)).

When authentication is required, a session remains unauthenticated until `AUTH` or `HELLO ... AUTH` succeeds. `AUTH`, `HELLO`, `QUIT`, and `RESET` bypass the authentication gate; other commands return `NOAUTH` before store dispatch. `HELLO AUTH` validates credentials before changing protocol, metadata, or authentication state. `RESET` is a session-control escape, not a data or administrative authorization grant. Unknown users, wrong passwords, and disabled credentials share `WRONGPASS`; password digests are compared in constant time. A `nopass` ACL user accepts any supplied password. `CONFIG SET requirepass` changes future authentication decisions but does not deauthenticate existing sessions, so rotate credentials and explicitly close sessions when revoking access.

```mermaid
sequenceDiagram
    participant Client
    participant Session
    participant Guard as Auth and ACL
    participant Store
    Client->>Session: AUTH or HELLO AUTH
    Session->>Guard: verify credentials and budgets
    alt rejected
        Guard-->>Session: WRONGPASS or throttled error
        Session-->>Client: unauthenticated state
    else accepted
        Guard-->>Session: ACL identity
        Session-->>Client: OK
        Client->>Session: command
        Session->>Guard: authenticate and authorize
        alt denied
            Guard-->>Session: NOAUTH or NOPERM
            Session->>Guard: best-effort denial audit
        else allowed
            Session->>Store: dispatch
            Store-->>Client: reply
        end
    end
```

*This sequence shows that audit delivery is not a prerequisite for returning the command result.*

## ACL evaluation and live changes

An ACL file must contain an enabled `default` user. Loading parses a replacement user map before publication; a rejected file leaves the previous rules active. `ACL SETUSER` validates a clone before commit. `ACL SAVE` writes password hashes, not plaintext passwords, through a mode-0600 replacement file. ACL files are bounded to 4 MiB, 10,000 users, 1,024 rules per user, and 1,024 key/channel patterns per user ([ACL implementation](../../src/engine/auth.rs), [ACL tests](../../tests/acl.rs)).

Rules support ordered command/category and literal `command|subcommand` grants or denials, selectors, read/write key patterns (`~`, `%R~`, `%W~`, `%RW~`), and channel patterns. The last matching command rule wins; a subcommand rule does not grant its parent command. Key extraction is command-specific, including mixed source/destination and read-modify-write operations. Keyspace-wide commands require an all-key grant, preventing scoped users from enumerating or flushing keys outside their patterns. A selector’s command, key, and channel permissions come from the same permitting set. This is the published command table, not full Redis ACL semantics.

Authorization runs before store access. Disabled or deleted users are re-evaluated on later commands, and `EXEC` re-authorises every queued command against the current ACL, so revocation between `MULTI` and `EXEC` prevents queued writes. `ACL DRYRUN` is read-only and does not record a denial. `ACL LOG` is a bounded, process-local aggregation of denial tuples, not a complete or replicated audit trail. The optional `maxconnections` cap reserves and releases authenticated-user session capacity atomically, but does not cap memory, CPU, or per-command work ([dispatch gate](../../src/session/dispatch.rs#L141-L210), [transaction checks](../../src/session/transaction.rs), [ACL contract](../../docs/security.md#L49-L170)).

## Secret handling

`--requirepass-file` strips at most one trailing newline and rejects empty or oversized input; the payload limit is 1,024 bytes. `--secure-secret-files` is an opt-in Unix custody check. It requires inline `requirepass` values to be at least 16 bytes and checks configured ACL, audit/AOF key and anchor, TLS-private-key, reload-trigger, and certificate-user-mapping paths for regular files without group/other permission bits. The collector applies the same check to its HMAC key or keyring. These checks do not prove file ownership, entropy, secret-manager custody, or automatic rotation; secrets remain in process memory, and compatibility password hashes are unsalted SHA-256 ([secret validation](../../src/server.rs#L635-L730), [password parsing](../../src/main.rs#L584-L604), [collector check](../../src/bin/rillcache-audit-collector.rs#L168-L234)).

Prefer a read-only owner-only secret mount and `--requirepass-file` or `--aclfile` over putting a password in process arguments. Audit HMAC keys are 16–1,024 bytes. A keyring has at most eight unique hexadecimal keys: the first signs and the collector may verify against any configured key, allowing overlap during operator rotation. This is key-file custody, not HSM/KMS integration or hot reload.

## Failed-authentication budgets

The process-local budgets are independently disabled with zero:

- `--auth-failure-limit` counts consecutive failures on one connection (default 10), closes the connection at the limit, and is cleared by success or `RESET`.
- `--auth-source-limit` counts failures by peer IP in `--auth-source-window-ms` (default 60,000 ms; default limit 0). The table holds 4,096 IPs. Once full, new sources share an overflow budget rather than evicting tracked entries.
- `--auth-global-limit` counts failed credentials across peers in this process (default 0) and locks the aggregate for the same window. A successful login does not reset this global budget.

A successful login resets its tracked source entry, but these controls are not credential-aware, per-user, distributed, or cross-process. NAT users can throttle one another, and a reconnecting client can be throttled by the source/global budgets. They are throttles, not an availability guarantee, and do not add delayed responses or username lockout ([guard](../../src/engine/auth_guard.rs#L1-L165), [budget tests](../../tests/auth_failure_budget.rs#L1-L220)).

## Command-rate admission

Separate fixed one-second command budgets protect execution capacity rather than credentials. `--global-command-budget` limits all admitted commands in the process, while `--user-command-budget` gives each authenticated username an independent allowance; zero disables either dimension, and both default to off. Admission is checked before command execution. A user rejection does not consume a global slot; a globally rejected command is reported as `-ERR overload: global command budget exhausted` (or the corresponding user error), increments `command_budget_rejections`, and is not executed or observed. `AUTH`, `HELLO`, and `QUIT` bypass this admission so an exhausted budget cannot lock out the handshake or connection exit. Windows reset at the next wall-clock second rather than sliding, and the limits are process-local rather than distributed quotas ([budget admission](../../src/engine.rs#L836-L890), [session gate](../../src/session/mod.rs#L240-L270), [budget tests](../../src/engine/admission_tests.rs#L16-L99)).

These budgets are distinct from `maxclients`, ACL `maxconnections`, failed-authentication budgets, and memory/CPU controls: they shed command work, but do not provide tenant isolation or guarantee fairness under every workload.

## Denial audit and shipping

`--audit-log PATH` appends one bounded denial line containing timestamp, reason, context, and truncated hex-encoded username/object fields. Subjects are sanitised and bounded, so passwords and plaintext keys or channels are not written. The local file is mode 0600, flushed per append, and rotates one previous generation to `PATH.1` when the configured 1 KiB–1 GiB limit (default 8 MiB) would be exceeded. A failed runtime write or rotation does not alter the command result; `audit_log_write_failures` exposes failures, and failed records are not replayed. A rotation rename succeeds before the active file is reopened; if reopening fails, a later write retries the active open without appending to `PATH.1` ([audit implementation](../../src/engine/audit.rs#L1-L111), [denial recording](../../src/engine/acl_log.rs#L24-L61)).

With `--audit-hmac-key-file`, the server appends a lowercase HMAC-SHA256 over the exact line body. HMAC authenticates each line independently; it does not detect deletion, reordering, replay, or unauthorised custody changes. The standalone collector can verify a single key or keyring, drops malformed or wrong-HMAC datagrams, bounds datagrams and output, writes mode-0600 output, and rotates one generation. Verification does not authenticate the sender or encrypt UDP ([HMAC code](../../src/engine/audit.rs#L143-L224), [collector](../../src/bin/rillcache-audit-collector.rs#L238-L301), [HMAC tests](../../tests/audit_hmac.rs#L45-L134)).

`--audit-syslog IP:PORT` is best-effort UDP with a 100 ms write timeout. The server does not retry, apply backpressure, deduplicate, or wait for delivery. Packets may be lost, duplicated, reordered, spoofed, or observed on the network; failures increment `audit_syslog_write_failures` but do not fail commands ([UDP sink](../../src/engine/audit_syslog.rs#L1-L41), [shipping tests](../../tests/audit_syslog.rs#L45-L160)). Treat the local file as diagnostic evidence, not a custody chain. For incident evidence, bind the collector to loopback/private space, alert on collector failure and missing expected traffic, and forward output to independently administered append-only storage.

## Native TLS, mTLS, and certificate identity

`--tls-bind` is a separate rustls listener. It negotiates TLS 1.3 only and carries RESP directly; plaintext on `--bind` remains a separate deployment boundary. Exact-name SNI mappings have no wildcard matching. With mappings, an unknown name fails the handshake; without mappings, the default identity serves every SNI name. Handshake, idle, frame-assembly, and write-stall deadlines bound slow peers, although they do not provide tenant or global resource isolation ([TLS configuration](../../docs/tls.md#L1-L95)).

With `--tls-client-ca-file`, every client must present a certificate chaining to that CA. An optional DER CRL requires the client CA and fails closed for revoked, unknown, or expired client status; CRL distribution points are not fetched. A certificate is not automatically an ACL identity: configured SHA-256 leaf fingerprints, inline or in the bounded mapping file, must map to an enabled ACL user or the handshake is rejected before RESP. The mapping file is capped at 1 MiB and 4,096 entries, rejects duplicate fingerprints, and is revalidated against the current enabled ACL users when a TLS generation is built. The mapped identity then follows ordinary ACL rules; `AUTH` may switch users and `RESET` returns to the certificate identity ([mTLS identity](../../docs/tls.md#L96-L146), [TLS implementation](../../src/server/tls.rs#L513-L637)).

```mermaid
sequenceDiagram
    participant Client
    participant TLS
    participant Identity as Certificate map
    participant Session
    participant ACL
    Client->>TLS: TLS 1.3 ClientHello and certificate
    TLS->>TLS: verify chain, CRL, SNI, and OCSP policy
    TLS->>Identity: resolve leaf SHA-256 fingerprint
    alt unmapped or disabled user
        Identity-->>TLS: reject handshake
    else enabled user
        Identity-->>Session: certificate ACL identity
        Client->>Session: RESP command or AUTH
        Session->>ACL: evaluate current user rules
        ACL-->>Session: allow or NOPERM
    end
```

*Transport identity is admitted before RESP; command authorisation remains an ACL decision.*

## OCSP and atomic TLS rotation

When a staple is present, the native validator requires a successful basic response, good and fresh status, issuer authorisation/signature, and exactly one SHA-256 CertID binding to the served leaf and issuer. Malformed, revoked, unknown, missing-freshness, or expired responses fail closed. `--tls-require-ocsp` is opt-in; clients must still independently validate the TLS chain and status ([OCSP validator](../../src/server/ocsp.rs#L1-L121), [authentication](../../src/server/ocsp/authentication.rs#L15-L83)).

The optional refresher serves only the default identity. It creates one bounded unsigned, nonce-free SHA-256 request, contacts only the operator-configured `http://` URL, uses bounded attempts/timeouts and response size, validates the response with the same validator, and atomically publishes the cache and reload trigger. A failed refresh publishes nothing; startup fails if configured fetching cannot produce a usable staple, while runtime failure retains the prior generation until its validity window expires. After expiry, new handshakes fail rather than serving an unvalidated staple ([fetch bounds](../../src/server/ocsp/fetch.rs#L1-L130), [refresh publication](../../src/server/tls.rs#L151-L318)).

```mermaid
flowchart TD
    Trigger["reload trigger changes"] --> Build["build candidate TLS generation"]
    Build --> Validate["validate certs, OCSP, CRL, and mappings"]
    Validate -->|valid| Publish["publish immutable generation"]
    Validate -->|invalid| Keep["retain active generation"]
    Publish --> New["new handshakes use it"]
    Keep --> Existing["established sessions continue"]
```

*A reload is one publication boundary for certificates, client policy, status, and reloadable certificate mappings.*

A changed reload token causes one bounded candidate build. Invalid candidates retain the active generation and are not retried until another token is published. Established sessions retain handshake-time identity and policy; new handshakes use the active generation. Rotation is process-local, not a distributed rollout or readiness guarantee ([reload path](../../src/server/tls.rs#L513-L571), [rotation tests](../../tests/native_tls.rs#L470-L550)).

## Other integrity and exclusion boundaries

AOF authentication is separate from client authentication. With `--aof-hmac-key-file`, startup authenticates journal records and an optional rollback anchor; enabling it on an existing unauthenticated journal requires explicit `--aof-hmac-migrate`, and tampering or a wrong key fails startup ([AOF setup](../../src/server.rs#L801-L920), [AOF tests](../../tests/aof_auth.rs#L115-L177)). This protects journal integrity, not confidentiality. Scripting, replication/failover, cluster routing, and module loading remain explicit security-gate errors; enabling such a feature would require a new authentication path, resource bounds, audit/observability, and negative tests ([security gate](../../tests/security_gate.rs#L1-L150)).

## Configuration and fail-closed boundaries

The startup-file parser is deliberately narrower than a general Redis configuration: it accepts one directive and one value per line, caps each file at 1 MiB and the aggregate at 4 MiB, rejects unknown or multi-value directives, and does not silently ignore unsupported settings. `Server::bind` validates the resulting configuration and loads authentication, TLS certificate-user mappings, audit keys, and journal authentication before accepting clients; a failed validation or load aborts startup rather than starting with a weaker interpretation ([bounded configuration parser](../../src/config_file.rs#L1-L165), [startup security loading](../../src/server.rs#L781-L944)).

This produces three deliberately different failure classes:

- **Fail-closed admission and identity:** unauthenticated or unauthorised commands are stopped before store dispatch; invalid ACL/TLS/OCSP/journal-authentication inputs reject startup or a new handshake. Existing TLS sessions retain the generation and identity selected at handshake, while a failed reload retains the active generation.
- **Bounded protection:** authentication budgets, command budgets, file sizes, ACL cardinalities, TLS deadlines, OCSP attempts and response sizes bound particular resources. They are process-local controls, not fairness, tenant isolation or a guarantee against exhaustion.
- **Best-effort evidence:** ACL denial aggregation, local audit writes after a denial, and UDP syslog shipping do not determine whether the command is rejected or allowed. Their failures are counted and surfaced, but are not retried into a durable custody chain.

## Operational limits and evidence

Authentication and ACLs do not provide tenant isolation, memory/CPU/per-command quotas, plugin sandboxing, distributed lockout, or protection from a compromised process. TLS covers only the native listener; external terminators and plaintext listeners remain deployment boundaries. Audit records cover denials rather than every successful command, and UDP shipping is neither authenticated nor encrypted.

Focused tests cover ACL decisions and transaction revocation ([`tests/acl.rs`](../../tests/acl.rs#L1-L220)), authentication budgets ([`tests/auth_failure_budget.rs`](../../tests/auth_failure_budget.rs#L1-L147)), secret-file permissions ([`tests/secret_sources.rs`](../../tests/secret_sources.rs#L1-L220)), authenticated journals ([`tests/aof_auth.rs`](../../tests/aof_auth.rs#L115-L177)), signed records ([`tests/audit_hmac.rs`](../../tests/audit_hmac.rs#L45-L134)), UDP shipping ([`tests/audit_syslog.rs`](../../tests/audit_syslog.rs#L45-L160)), TLS/mTLS/SNI/CRL/OCSP and reload ([`tests/native_tls.rs`](../../tests/native_tls.rs#L1-L550)), and bounded OCSP fetching ([`tests/ocsp_fetch.rs`](../../tests/ocsp_fetch.rs#L1-L220)). The excluded-feature gate also verifies that scripting, replication, cluster routing and module loading fail explicitly without touching state ([`tests/security_gate.rs`](../../tests/security_gate.rs#L1-L150)). These tests are repository evidence, not an independent security review. The v1.0.0 acceptance record is a maintainer risk decision and explicitly does not claim a third-party review ([owner acceptance](../../docs/acceptance/owner-acceptance-v1.0.0.md#L1-L37), [sign-off registry](../../docs/acceptance/signoffs.tsv#L1-L6)).
