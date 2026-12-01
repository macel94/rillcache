# Acceptance record: OCSP fetch, validation and fail-closed publication (issue #869)

**Candidate:** branch head after `6c33042d` (`feat(tls): fetch, validate and publish
the default identity's OCSP staple`) on `main` `3dd5eb31`.
**Executed:** 2026-12-01 on the development host (Linux x86_64, kernel 6.12.118)
with pinned OpenSSL `3.5.9 29 Sep 2026`.
**Scope:** the native bounded fetch path for the default TLS identity only. SNI
identity staples stay operator-provisioned; delegated responders, nonce or
extension carry-over, `https://` responders and any PKI distribution service are
not claimed.

## What was executed

| Command | Result |
| --- | --- |
| `cargo test --locked --offline --test ocsp_fetch` | 4 passed: fetched staple published and served to a TLS client in worker modes `0`, `1`, `4`; stale cache repaired; revoked, unknown, malformed and unreachable answers refuse startup; configuration guards reject a missing staple file, a missing reload trigger and an `https://` responder |
| `cargo test --locked --offline --lib ocsp` | 28 passed: DER request building, URL/transport policy, and the existing staple-validation cases (status, freshness, issuer signature, SHA-256 CertID binding) |
| `cargo test --locked --offline --lib ocsp_refresh` | 1 passed: a failed refresh pass leaves the published staple and reload token untouched |
| `cargo test --locked --offline --lib` | 502 passed, 1 ignored |
| `python3 scripts/ocsp_interop.py target/debug/rillcache` | `PASS: OpenSSL-verified staple for the served leaf; TLS PING returned PONG` / `PASS: issuer-signed OpenSSL staple for the other leaf was rejected` / `PASS: fetched staple validated, published, served and trigger advanced` / `PASS: revoked fetched response refused startup (fail closed)` |
| `make ci` | formatting, Clippy, the three worker-mode test passes, constrained and async modes, smoke and release benchmark smoke all pass |

The interop drill uses real OpenSSL-generated responses for the committed
disposable fixture CA and leaf. Responses are produced with `-sha256 -no_nonce`
because the native profile requires a SHA-256 CertID and rejects response
extensions; without those flags OpenSSL emits a SHA-1 CertID with a nonce, which
the validator refuses by design.

## Observed behaviour

- **Publication**: a validated response is written to `--tls-ocsp-file` and a new
  `--tls-reload-trigger` token follows, both by atomic rename. The TLS client
  receives the exact fetched bytes as its staple, and the trigger no longer
  carries its seed value.
- **Startup**: with fetching configured, one pass runs before the TLS generation
  is built. A stale or absent cache is repaired from the responder; a revoked,
  unknown, malformed or unreachable answer aborts startup with the responder's
  reason, and no staple file is published.
- **Steady state**: a pass keeps the cached staple while it is inside the refresh
  margin; otherwise it fetches and republishes. A rejected pass publishes
  nothing, so the previous generation keeps its own window and certificate
  selection refuses new handshakes once that window passes.

## Limits of this record

- `openssl ocsp` cannot mint an already-expired response (it rejects non-positive
  `-ndays`/`-nmin`), so the expired-staple rule is covered by the validator's
  existing unit test (`expired_next_update_is_rejected`) and by the shared
  selection-time freshness gate in `tests/native_tls.rs`, not by a generated
  response in this drill.
- The 30-second refresh tick is exercised by the unit-level failure test and by
  the documented contract; the recorded drills prove startup publication and
  steady-state validation, not a multi-hour soak of the loop.
- The responder's identity is authenticated only through the issuer signature over
  `ResponseData`; its URL is operator-configured, not pinned to the certificate,
  and no revocation history is retained. `https://` responders and SNI identity
  refresh are excluded, and this work adds no new independent security review.
