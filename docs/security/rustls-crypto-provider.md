# Decision record: rustls `CryptoProvider` after the ring deprecation

- **Issue:** [#968](https://github.com/macel94/rillcache/issues/968)
- **Status:** proposed for owner approval (merging the PR that adds this record
  records the decision); the owner-level dependency-policy choice is not made by
  an agent
- **Decision date:** 2026-12-14
- **Review date:** 2027-03-15
- **Pinned dependency:** `rustls 0.23.47` (vendored, reviewed exception)
- **Provider:** `rustls::crypto::ring::default_provider()` wrapped in `Arc`
- **Scope:** TLS library selection only; no engine, wire or certificate change

## Decision

**Option A — hold `rustls 0.23.47` with the `ring` provider until the review
date**, and monitor upstream security advisories. The hold is recorded as an
accepted, expiring exception in the dependency-freshness report
(`scripts/dependency_freshness.py`) and is asserted by `tests/policy.rs`, so it
cannot decay into unexplained lag or drift.

This keeps the reviewed dependency, licence and notice set unchanged. Options B
(`aws-lc-rs`), C (a scoped deprecation allowance on `0.23.49`) and D (vendoring a
minimal ring provider) are rejected for this decision; see below.

## Verified facts (2026-12-14)

| Item | Value |
| --- | --- |
| `Cargo.toml` pin | `rustls = "=0.23.47"`, `default-features = false`, features `ring`, `std`, `tls12` |
| Locked TLS crates | `rustls 0.23.47`, `ring 0.17.14`, `rustls-webpki 0.103.17`, `rustls-pki-types 1.16.0` |
| Upstream stable | `rustls 0.23.49` (published 2026-12-11); `0.23.48` published 2026-12-03 |
| 0.23.48 change that blocks the bump | `rustls::crypto::ring::default_provider()` is `#[deprecated(since = "0.23.48", note = "no support for post-quantum algorithms")]` |
| 0.23.49 change that also blocks it | implicit-provider constructors (`builder()`, `builder_with_protocol_versions()`) are `#[deprecated(since = "0.23.49", note = "use builder_with_provider() instead")]` |
| ring provider surface | `Ring`, its `SecureRandom`/`KeyProvider` impls and the supported-signature set are private; the deprecated constructor is the only public way to obtain a ring-backed provider |
| Provider construction in this tree | all three sites already use `Arc::new(rustls::crypto::ring::default_provider())` with `builder_with_provider` (`src/server/tls.rs`), so only the provider constructor itself is affected |
| Protocol pin | `with_protocol_versions(&[&rustls::version::TLS13])`; no TLS 1.2 or QUIC, no 0-RTT/early data |
| Security releases | 0.23.47 already contains the GHSA-2mjx-qc3c-rqvc `EndOfEarlyData` fix and the QUIC ticket fix; 0.23.48/0.23.49 are feature/reprioritisation/deprecation releases with no listed security fix |
| `aws-lc-rs` (option B) | latest stable `1.20.0`, licence `ISC AND (Apache-2.0 OR ISC)`, MSRV 1.71, needs `aws-lc-sys` with a C/asm (cmake/nasm) build |
| Clippy gate | `-D warnings`: the deprecation is a hard error, so the pin cannot move without choosing an option |

## TLS 1.3 surface kept by this decision

Negotiated with the ring provider's defaults; the server pins TLS 1.3 only:

- **Cipher suites:** `TLS13_AES_256_GCM_SHA384`, `TLS13_AES_128_GCM_SHA256`,
  `TLS13_CHACHA20_POLY1305_SHA256`.
- **Key exchange:** `X25519`, `SECP256R1`, `SECP384R1`.
- **Post-quantum hybrid key exchange:** **not offered** (ring has no PQ
  algorithm; this is the reason upstream deprecated the ring constructor).
- **Certificates:** ECDSA (P-256/P-384) and RSA signing keys as before; native
  TLS 1.3 listener, OCSP stapling/fetch, SNI identities, client certificates and
  CRL handling are unchanged.

## Options evaluated

| Option | Outcome | Reason |
| --- | --- | --- |
| **A. Hold `0.23.47` (ring)** | **Chosen (hold with expiry)** | No PQ key exchange and no 0.23.48/0.23.49 features (server key-exchange preference, P-384 reprioritisation, ticket-rotation API), but no listed security fix is missed and the reviewed dependency, licence and notice set stays unchanged. Expires at the review date and on any advisory that affects `0.23.47`/ring. |
| B. Adopt `aws-lc-rs` | Rejected for now | Would add `aws-lc-rs 1.20.0` and the `aws-lc-sys` C/asm build (cmake/nasm, a new toolchain surface and a much larger vendored tree) and change the reviewed dependency/licence/notice set; it is the path that enables PQ hybrid key exchange (`X25519MLKEM768` and related groups). Needs its own owner-approved prototype PR with the vendored package count, licence diff, build-time and release-archive deltas measured. |
| C. Scoped deprecation allowance on `0.23.49` | Rejected | Would keep a deprecated provider API on the TLS path and require a suppression the dependency policy currently forbids; it buys only the non-security 0.23.48/0.23.49 features. Reconsider only if a security fix lands in the 0.23.4x line and B is still not approved. |
| D. Vendor a minimal ring provider | Not viable | Required provider internals are private; a reimplementation would be unreviewed crypto code. |

## Licensing and notices

Option A changes nothing: `rustls` (Apache-2.0 OR ISC OR MIT), `ring` (Apache-2.0
AND ISC) and their notice/NOTICE texts remain as recorded in
[release licensing](../release-licensing.md). Option B would require a new
licence/notice entry for `aws-lc-rs`/`aws-lc-sys` and their build dependencies
before it could be vendored.

## Advisory watch and reopening triggers

Sources watched:

- rustls GitHub security advisories: <https://github.com/rustls/rustls/security/advisories>
- rustls releases (security and deprecation changes): <https://github.com/rustls/rustls/releases>
- RustSec advisory database for `rustls`, `ring` and `rustls-webpki`: <https://rustsec.org/advisories/>
- ring advisories: <https://github.com/briansmith/ring/security/advisories>
- Crates.io metadata consumed by the weekly
  [dependency-freshness workflow](../../.github/workflows/dependency-freshness.yml)
  (`scripts/dependency_freshness.py --check`), which now reports `rustls` as
  `ACCEPTED` (pinned hold) instead of `BEHIND`

Reopen this decision immediately when any of these holds:

1. an advisory is published that affects `rustls` `<= 0.23.47`, `ring 0.17.x`,
   `rustls-webpki 0.103.x` or `rustls-pki-types 1.x`;
2. upstream ships a `0.23.x` security fix or a required feature that this pin
   blocks;
3. the review date (**2027-03-15**) passes — `tests/policy.rs` fails from that
   date until the record and the freshness exception are updated;
4. the project adopts a policy requiring post-quantum hybrid key exchange on
   the listener (which is option B).

Reopening does not authorize a bump by itself: the owner still chooses between
A (renew the hold with a new review date), B (measured `aws-lc-rs` prototype)
and C (scoped allowance), and updates this record, `CONTRIBUTING.md`,
`docs/tls.md`, `docs/release-licensing.md`, the freshness exception and the
policy test in one change.

## Enforcement

- `scripts/dependency_freshness.py` carries
  `ACCEPTED_PINS["rustls"] = {pin: 0.23.47, review: 2027-03-15, issue: 968}`.
  Rows whose locked version equals the accepted pin render as `ACCEPTED`
  instead of `BEHIND`, `--strict` does not fail for them, and `--check` fails if
  the exception becomes stale (the lock no longer matches the accepted pin, or
  the review date has passed).
- `tests/policy.rs` asserts that `Cargo.toml` pins exactly `=0.23.47` with the
  `ring` feature, that `Cargo.lock` locks `rustls 0.23.47`, that this record
  names the pin, the provider and the same review date as the freshness
  exception, and that the review date is still in the future.
- `CONTRIBUTING.md`, `docs/tls.md` and `docs/release-licensing.md` point here,
  and no source file suppresses the deprecation.
