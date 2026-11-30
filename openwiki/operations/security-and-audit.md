---
type: operations
title: Security and audit
description: Authentication, ACL enforcement, failure budgets, secret custody, native TLS and client-certificate controls, and denial-audit custody in Rillcache. Distinguishes implemented controls and evidence from known limitations and the outstanding independent review.
tags: [security, acl, tls, audit, authentication, authorisation]
verified:
  - by: openwiki/0.9.0
    at: 2026-11-30T08:08:42.578Z
sources:
  - id: openwiki-source-f0f3eb987050f57075387e68
    resource: repo://docs/acceptance/findings.tsv
  - id: openwiki-source-2ebd60ec7fcf22573068e5c5
    resource: repo://docs/acceptance/signoffs.tsv
  - id: openwiki-source-5f1fe7e7f1592897b27425c0
    resource: repo://docs/release-acceptance.md
  - id: openwiki-source-2e29c46aa9900102b40d2a9f
    resource: repo://docs/security/independent-review.md
  - id: openwiki-source-fe3b2704e0fc84c0566a1b10
    resource: repo://scripts/check_acceptance.py
  - id: openwiki-source-f26413961a085fc9c6a23b4e
    resource: repo://scripts/security_review_probe.py
  - id: openwiki-source-72728abb32f3fcdc6deb8320
    resource: repo://src/bin/rillcache-audit-collector.rs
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
  - id: openwiki-source-b55a21a31ede1b56cd31a6a6
    resource: repo://src/main.rs
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-cee75ed2a6d71c1c027b379c
    resource: repo://src/server/ocsp.rs
  - id: openwiki-source-6547ad77aa21e207968c77ed
    resource: repo://src/server/ocsp/authentication.rs
  - id: openwiki-source-0f296229415aa5168299027b
    resource: repo://src/server/tls.rs
  - id: openwiki-source-4b50bebca60a7d5b99fbfd7d
    resource: repo://src/session/auth.rs
  - id: openwiki-source-7961d265231bc3dc15731437
    resource: repo://src/session/transaction.rs
  - id: openwiki-source-1bca93a276db643453a5cd9c
    resource: repo://tests/acl.rs
  - id: openwiki-source-3b0685ac45990a1e0c88c80c
    resource: repo://tests/audit_hmac.rs
  - id: openwiki-source-77e3273317a517c6d0e5297d
    resource: repo://tests/auth_failure_budget.rs
  - id: openwiki-source-decd3d2436e24c1119cf9879
    resource: repo://tests/native_tls.rs
generated: { by: "openwiki/0.9.0", at: "2026-11-30T08:08:42.578Z" }
---

# Security and audit

Rillcache provides an authentication and authorisation boundary, not tenant
isolation or a complete security guarantee. Clients share one process, keyspace
and resource budget; TLS protects transport, while audit HMAC protects line
authenticity rather than completeness. The project threat model is scoped, but the published charter records no
independent verdict ([threat model](../../docs/security/threat-model.md#L1-L10),
[review charter](../../docs/security/independent-review.md#L1-L18)).

## Authentication and fail-closed gates

`--requirepass`/`--requirepass-file` configure the implicit `default` user;
`--aclfile` selects multi-user ACL mode, and the modes are mutually exclusive.
With neither configured, `default` remains enabled with `nopass`. The normal
default listener is loopback, but an operator binding it beyond loopback must
supply network policy and credentials; container defaults can expose a listener
on `0.0.0.0` ([security guidance](../../docs/security.md#L14-L33)).

When authentication is required, a connection is unauthenticated until `AUTH`
or `HELLO ... AUTH` succeeds. Only authentication-related commands and `QUIT`
bypass the gate; other commands receive `NOAUTH` before store dispatch.
`HELLO AUTH` validates credentials before committing protocol or session changes.
Unknown, wrong and disabled credentials use the same `WRONGPASS`; password
digests are compared in constant time. An ACL user with `nopass` accepts any
supplied password ([authentication contract](../../docs/security.md#L22-L47)).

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

*This shows the admission and authorisation boundary; an audit write failure does not change the command result.*

## Secrets and configuration custody

`--requirepass-file` removes at most one trailing newline and rejects empty or
oversized input. `--secure-secret-files` is an opt-in Unix startup check: the
configured credential, ACL, audit/AOF key, TLS, reload-trigger and certificate
mapping paths must be regular owner-only files. A configured `requirepass` must
also meet the configured minimum length (currently 16 bytes). These checks
protect filesystem custody only: secrets remain in process memory and the
compatibility password digests are unsalted SHA-256. The audit HMAC key is
bounded to 16–1,024 bytes ([key parsing](../../src/engine/audit.rs#L143-L178)).

The bounded configuration parser rejects unknown or unsupported directives and
caps each file at 1 MiB and the aggregate at 4 MiB. This is an operator-safety
boundary, not a policy or secret store.

## ACL evaluation and live changes

An ACL file must contain an enabled `default` user. Loads build a replacement
map before publication; `ACL SETUSER` validates a clone before commit, so a bad
change leaves the previous user in place. `ACL SAVE` writes hashes rather than
plaintext passwords through a mode-0600 temporary file, sync/rename and
(directory sync where supported).

Rules are ordered command/category or literal `command|subcommand` entries,
read/write key patterns (`~`, `%R~`, `%W~`, `%RW~`), channel patterns and
parenthesised selector groups. The last matching command rule wins, and a
subcommand rule does not grant the bare command. Key extraction is
command-specific, including mixed source/destination and read-modify-write
operations; keyspace-wide commands require an appropriate all-key grant. A
selector's command, key and channel permissions must come from the same
permitting set ([ACL profile and limits](../../docs/security.md#L75-L132)).

ACL checks precede store dispatch. Disabled or deleted users are re-evaluated on
later commands. `EXEC` re-authorises every queued command against the current
user, so revocation between `MULTI` and `EXEC` prevents dispatch. `ACL DRYRUN`
does not execute or record a denial. `ACL LOG` is a bounded process-local
aggregate, not a complete audit trail.

## Failed-authentication budgets

The three process-local limits are independently disabled with zero:

- `--auth-failure-limit` counts consecutive failures on one connection (default
  10) and closes it at the limit; success and `RESET` clear that counter.
- `--auth-source-limit` counts failures by peer IP in the
  `--auth-source-window-ms` window (default 60,000 ms; default limit 0). Its
  table holds 4,096 IPs; once full, new IPs share an overflow budget rather than
  evicting tracked entries.
- `--auth-global-limit` counts failures across peers in this process (default 0)
  and locks the aggregate for the same window.

Successful authentication resets the source entry. These controls are not
credential-aware, per-user, distributed or cross-process; NAT users may throttle
each other, and there is no delayed response or cluster-wide lockout. They are
throttles, not an availability guarantee ([implementation](../../src/engine/auth_guard.rs#L1-L118)).

## Denial audit and HMAC

`--audit-log PATH` appends bounded denial lines in the form
`unix-ms reason context username-hex object-hex [hmac-sha256-hex]`. Reasons and
contexts are sanitised; subjects are truncated and hex encoded, so passwords and
plaintext keys/channels are not recorded. The file is mode 0600, flushed per
append and rotated once to `PATH.1` when the configured 1 KiB–1 GiB bound
(default 8 MiB) would be exceeded. Runtime rotation/write failures leave the
command result unchanged and increment the visible write-failure counter; this
is not fsync-per-line durability ([audit path](../../src/engine/acl_log.rs#L24-L61)).

`--audit-hmac-key-file` accepts a 16–1,024-byte key after one trailing newline is
removed. A keyring is a 64 KiB hex file with up to eight unique keys; the first
signs and all configured keys verify. Each line is independently HMAC-SHA256
protected: this authenticates content but does not detect deletion, reordering
or replay ([keyring and verification](../../src/engine/audit.rs#L163-L224)).

`--audit-syslog IP:PORT` uses best-effort UDP with a 100 ms write timeout. It can
lose, duplicate or reorder records and does not authenticate the sender or
encrypt transport; the local file remains the authoritative custody path
([UDP sink](../../src/engine/audit_syslog.rs#L1-L41)). The
`rillcache-audit-collector` bounds datagrams and output, optionally verifies
line HMACs, drops malformed input, writes mode-0600 output and rotates one
generation. Use loopback or a private network for the sink.

## Native TLS, client certificates and reloads

`--tls-bind` is a separate rustls listener. It negotiates TLS 1.3 only and
carries RESP directly with no HTTP ALPN; plaintext on `--bind` remains a
separate exposure. SNI mappings are exact-name, with no wildcard matching. If
mappings exist, an unknown name fails the handshake; with none, the default
identity serves every SNI name, and no SNI uses the default ([TLS builder](../../src/server/tls.rs#L1-L111)).

Stapled OCSP is checked for successful basic-response structure, `good` status
and freshness; missing freshness, revoked/unknown status and malformed
responses reject the identity. The native validator also verifies that the
configured chain signs the served leaf, that the response is signed by that
issuer, and that its SHA-256 `certID` identifies the served leaf and issuer.
Clients still independently validate the TLS trust chain and status, and an
independently operated terminator is outside this server-side check
([OCSP validation](../../src/server/ocsp.rs#L57-L104), [OCSP authentication](../../src/server/ocsp/authentication.rs#L15-L83)). An optional DER CRL is enforced for client certificates.

`--tls-client-ca-file` requires a client certificate. A certificate is not itself
an ACL identity: configured SHA-256 leaf fingerprints (inline or in the bounded
mapping file) must map to an enabled ACL user, otherwise the handshake is
rejected before RESP. The mapped user is then subject to ordinary ACL rules;
`AUTH` may switch users and `RESET` returns to the certificate identity. Mapping
material is bounded to 4,096 records and is validated before publication
([certificate mapping and handshake](../../src/server/tls.rs#L261-L407)).

```mermaid
flowchart TD
    Trigger["reload trigger token changes"] --> Build["build TLS and identity generation"]
    Build --> Validate["validate certificates OCSP CRL and mappings"]
    Validate -->|valid| Publish["publish immutable generation"]
    Validate -->|invalid| Keep["retain active generation"]
    Publish --> New["new handshakes use it"]
    Keep --> Existing["service continues with old generation"]
```

*Reload is atomic at generation publication: established sessions retain their captured identity, while new handshakes use the active generation.*

The trigger rebuilds certificate, SNI, OCSP/CRL and reloadable certificate-user
mapping material together. Invalid material leaves the active generation in
place; a changed trigger token is recorded even when its generation is rejected
([reload path](../../src/server/tls.rs#L275-L318)). Handshake, idle, frame-
assembly and write-stall deadlines constrain slow peers but do not provide
 tenant or resource isolation.

```sh
rillcache \
  --bind 127.0.0.1:6379 \
  --tls-bind 0.0.0.0:6380 \
  --tls-cert-file /etc/rillcache/server-chain.pem \
  --tls-key-file /etc/rillcache/server-key.pem \
  --tls-client-ca-file /etc/rillcache/client-ca.pem \
  --tls-reload-trigger /run/rillcache/tls.reload
```

## Implemented controls, limitations and review boundary

Implemented controls include fail-closed authentication and ACL dispatch,
bounded failure budgets, owner-only secret-file checks, TLS 1.3/mTLS/SNI/OCSP/CRL
validation, and local HMAC-protected denial records. Focused tests cover ACL
command/key decisions and transaction revocation (`tests/acl.rs`), authentication
budgets (`tests/auth_failure_budget.rs`), signed records and keyring rotation
(`tests/audit_hmac.rs`, `tests/audit_keyring.rs`), and TLS 1.3, mTLS, SNI, OCSP,
CRL and reload behaviour (`tests/native_tls.rs`). Tests are project evidence,
not a security sign-off.

Known limitations include no process/network tenant isolation, per-user memory
or CPU quota, plugin sandbox, distributed lockout, authenticated/encrypted
syslog transport, deletion-proof audit custody, OCSP signature/certID binding
in the native server validator, and an implicit no-password default when the
operator configures nothing. The threat model also records residual risks for
resource enforcement and host custody.

The repository's `scripts/security_review_probe.py` is project evidence for an
independent reviewer, not the review itself. The charter publishes fourteen
cases; the current probe runs twelve and reports two documented skips: P-10
needs privileged OOM drills on dedicated hardware and P-13 needs an offline
vendored-tree rebuild. Its output is therefore not a human verdict, and the
reviewer's appointment and signature remain outstanding
([review charter](../../docs/security/independent-review.md#L1-L38),
[probe](../../scripts/security_review_probe.py#L1-L45)).

Release acceptance is a separate candidate-scoped decision. The checker requires
an exact candidate SHA, a named reviewer, review scope, resolvable evidence and
closed findings for a signed row; open security findings block security
acceptance. The current registry leaves `security` unassigned and the findings
log keeps F-001 open, so the historical profile and release rows do not sign a
current release candidate ([release policy](../../docs/release-acceptance.md#L1-L20),
[acceptance checker](../../scripts/check_acceptance.py#L1-L22),
[current findings](../../docs/acceptance/findings.tsv#L1-L4),
[sign-off registry](../../docs/acceptance/signoffs.tsv#L1-L6)). No page or test
should therefore claim that Rillcache has completed an independent review or
received security release acceptance.
