# Native TLS 1.3 with rustls

Rillcache has a native TLS 1.3 listener implemented with
[`rustls`](https://github.com/rustls/rustls) and its `ring` provider. There is no
OpenSSL, no cgo and no separate TLS sidecar. TLS is part of the server process and
uses the normal RESP session/worker path.

The repository dependency policy allows **rustls**, **Tokio** (with Mio as its
readiness backend) and **`core_affinity`**, plus the transitive crates required
to build them. The crates are vendored for offline builds. Application code
remains `unsafe_code = "forbid"`.

### rustls version and provider hold

`rustls` is pinned to exactly `0.23.47`. Upstream `0.23.48` deprecated
`rustls::crypto::ring::default_provider()` because *ring* does not implement
post-quantum key exchange, and `0.23.49` also deprecated the implicit-provider
builder constructors. In that release line the ring provider constructor is the
only public way to obtain ring-backed crypto, so moving the pin would require
either a suppressed deprecation or the `aws-lc-rs` provider (a new vendored
C/asm dependency).

The recorded [decision](security/rustls-crypto-provider.md) (issue #968) is
**option A: hold `0.23.47` with the ring provider**, with review date
**2027-03-15** and an advisory watch on rustls, RustSec and ring. Consequences of
the hold on this listener: the provider offers the TLS 1.3 suites
`AES_256_GCM_SHA384`, `AES_128_GCM_SHA256` and `CHACHA20_POLY1305_SHA256`, the
key-exchange groups `X25519`, `SECP256R1` and `SECP384R1`, and **no
post-quantum hybrid key exchange**. Adopting `aws-lc-rs` (which enables PQ
hybrid groups such as `X25519MLKEM768`) requires its own measured prototype and
owner approval, and changes the vendored dependency, licence and notice set.

The hold is an accepted exception in `scripts/dependency_freshness.py` (it
reports `ACCEPTED`, not unexplained lag, and fails when the lock drifts from the
pin or the review date passes) and is asserted by `tests/policy.rs`. Reopen the
hold immediately if an upstream advisory affects `0.23.47`. Every TLS
configuration here is built with `builder_with_provider`, so the
explicit-provider half of the migration is already in place.

## Protocol scope

- TLS **1.3 only** for the Rillcache listener. TLS 1.0, 1.1 and 1.2 handshakes
  are rejected.
- RESP is carried directly over TLS. **HTTP/1.1, HTTP/2 and HTTP/3 are not
  supported or negotiated.** HTTP/2 is an ALPN application protocol and HTTP/3 is
  QUIC over UDP; neither is a transport for Redis clients.
- The configured `--tls-cert-file`/`--tls-key-file` pair is the default when no
  additional SNI identities are configured. Optional exact-name SNI mappings
  select distinct certificate chains at startup. When mappings are configured,
  an unknown SNI name is rejected; there is no wildcard matching or fallback to
  the default identity for an unknown name. Optional operator-triggered atomic
  reload is available. A DER CRL can fail closed for verified client certificates. Native servers authenticate supported issuer-signed OCSP staples at load and reload and enforce their freshness at certificate selection (see [stapled status validation](#stapled-status-validation)). An opt-in bounded fetch keeps the default identity's staple current from one operator-configured responder (see [refreshing the default staple](#refreshing-the-default-staple)).
- Plaintext and TLS listeners can run together. Put the TLS listener on the
  exposed interface and bind the plaintext listener to loopback/private space, or
  firewall the plaintext port.

On Unix, a single-owner TLS server with the default in-memory configuration uses
Tokio's async TLS transport and executes sessions on the local data owner. This
does not change the default plaintext engine. Append-only persistence, ACL files,
audit sinks, worker pools, and multi-owner storage retain the compatibility TLS
path. This is a scheduling choice, not a throughput guarantee; benchmark results
must be established separately.

## Configuration

| Flag | Meaning |
| --- | --- |
| `--tls-bind ADDRESS` | Native TLS listener; must differ from `--bind` |
| `--tls-cert-file PATH` | PEM server certificate followed by intermediates |
| `--tls-key-file PATH` | Unencrypted PEM private key |
| `--tls-ocsp-file PATH` | Optional DER OCSP response stapled with the default identity; also the cache a fetch refreshes |
| `--tls-ocsp-fetch URL` | Opt-in periodic refresh of the default identity's staple from one `http://` responder; requires `--tls-ocsp-file` and `--tls-reload-trigger` |
| `--tls-ocsp-fetch-timeout-ms N` | Per-attempt connect/read/write deadline (default 2000; 100..=10000) |
| `--tls-ocsp-fetch-attempts N` | Attempts per refresh pass with bounded backoff (default 3; 1..=5) |
| `--tls-ocsp-refresh-margin-seconds N` | Fetch when the cached staple expires within this margin (default 300; max 86400) |
| `--tls-require-ocsp[=yes\|no]` | Require a provisioned OCSP response for the default and every SNI identity; CLI flag defaults to `yes` when present, setting defaults to off |
| `--tls-client-ca-file PATH` | Optional client CA; enables required mTLS |
| `--tls-client-crl-file PATH` | Optional DER CRL; requires the client CA and rejects revoked, unknown or expired client status |
| `--tls-client-cert-user SHA256=USER` | Repeatable startup-only SHA-256 leaf-certificate fingerprint to ACL username mapping; requires the client CA |
| `--tls-client-cert-users-file PATH` | Bounded UTF-8 `SHA256=ACL-USERNAME` map reloaded atomically with TLS files; requires client CA and reload trigger; mutually exclusive with inline mappings |
| `--tls-reload-trigger PATH` | Optional operator-controlled reload token file |
| `--tls-sni-cert-file NAME=PATH` | Repeatable exact SNI DNS name and PEM certificate chain |
| `--tls-sni-key-file NAME=PATH` | Repeatable matching SNI DNS name and PEM private key |
| `--tls-sni-ocsp-file NAME=PATH` | Optional DER response for that exact SNI identity |
| `--tls-handshake-timeout-ms N` | Handshake deadline in milliseconds (default 5000) |
| `--frame-assembly-timeout-ms N` | Deadline after incomplete RESP plaintext reaches the parser (default 60000; `0` disables) |
| `--write-stall-timeout-ms N` | Pending-reply write-stall deadline; TLS sockets close a non-draining reader after the same bound (default 30000; `0` disables) |

Example:

```sh
rillcache \
  --bind 127.0.0.1:6379 \
  --tls-bind 0.0.0.0:6380 \
  --tls-cert-file /etc/rillcache/server-chain.pem \
  --tls-key-file /etc/rillcache/server-key.pem \
  --tls-ocsp-file /etc/rillcache/server.ocsp.der \
  --tls-sni-cert-file cache.example.com=/etc/rillcache/cache-chain.pem \
  --tls-sni-key-file cache.example.com=/etc/rillcache/cache-key.pem \
  --tls-sni-ocsp-file cache.example.com=/etc/rillcache/cache.ocsp.der
```

The configured handshake timeout is one monotonic budget across the complete
initial TLS handshake. Every underlying socket read and write uses the remaining
time, including rustls handshake flights and partial record I/O; handshake
progress does not restart the budget. After successful completion, the handshake
deadline is cleared and the ordinary idle timeout applies.

After the TLS handshake, the configured idle timeout bounds the complete period
without application plaintext progress. The deadline is absolute across rustls'
underlying socket reads and is refreshed only when rustls delivers plaintext to
the RESP session; partial TLS records and complete control records that produce
no plaintext do not restart it. Receiving plaintext resumes the idle budget from
that progress. Short polling timeouts for subscriptions, monitoring, and blocked
or paused commands do not close a live session. An expired TLS idle or frame
budget is terminal, even for polling sessions. Incomplete RESP plaintext is
additionally covered by the configured frame-assembly deadline. These bounds do not establish a global connection or
resource budget, and other slow-client and O(N) gaps remain; this is not a
production-readiness claim.

Clients connect to the TLS port with their normal Redis TLS options, for example:

```sh
redis-cli --tls --cacert ca.pem -h cache.example.com -p 6380 PING
```

The certificate must be valid for the hostname clients use. A private CA is fine
as long as clients trust it.

## Mutual TLS

```sh
rillcache --tls-bind 0.0.0.0:6380 \
  --bind 127.0.0.1:6379 \
  --tls-cert-file server-chain.pem \
  --tls-key-file server-key.pem \
  --tls-client-ca-file client-ca.pem
```

With a client CA configured, every TLS client must present a certificate that
chains to it. Add `--tls-client-crl-file client-ca.crl.der` to require a signed,
applicable CRL for the presented chain. Unknown revocation status and CRLs past
`nextUpdate` fail the handshake; CRL distribution points are not fetched. The
file must contain one DER-encoded CRL no larger than 1 MiB. To map certificates to ACL identities, add one or more
`--tls-client-cert-user SHA256=USER` entries. The 64-hex-digit fingerprint is
SHA-256 over the leaf certificate's DER bytes (for example, compute it with
`openssl x509 -in client.pem -outform DER | sha256sum`). The mapped ACL user must
be enabled at startup. A verified but unmapped certificate is rejected before
RESP commands are served. The mapped user is authenticated for the connection,
and all its ACL command/key/channel restrictions still apply. `RESET` returns
to the certificate-mapped identity; `AUTH` may explicitly switch users.

Inline fingerprint mappings are startup-only. For rotation without restart,
configure `--tls-client-cert-users-file PATH` with both the client CA and
`--tls-reload-trigger PATH`; do not combine it with inline mappings. The file is
at most 1 MiB, contains up to 4096 UTF-8 records of `SHA256=ACL-USERNAME`, and
allows blank lines and full-line `#` comments. Fingerprints are SHA-256 over
verified leaf DER. Duplicate/invalid fingerprints, malformed records and users
that are missing or disabled reject the whole candidate generation. An empty
file intentionally maps no certificate and rejects every mTLS identity. With
`--secure-secret-files`, the file must be regular and owner-only.

After staging server/client certificate, CA/CRL, OCSP/SNI and mapping files,
atomically publish a new trigger token. The TLS configuration and mapping table
are validated and published together; every handshake uses one immutable
snapshot. Established sessions keep the ACL identity captured at handshake,
including after RESET; new handshakes use the new mapping. A failed candidate
retains the previous TLS and mapping generation. Inline mappings remain
supported for deployments that do not need mapping reload.

### Probing an mTLS listener

`--healthcheck` can present a paired PEM client certificate chain and private
key to an mTLS listener without opening a weaker second port:

```sh
rillcache --healthcheck 127.0.0.1:6380 \
  --healthcheck-tls-ca-file /run/secrets/ca.crt \
  --healthcheck-server-name localhost \
  --healthcheck-tls-cert-file /run/secrets/probe-client.crt \
  --healthcheck-tls-key-file /run/secrets/probe-client.key
```

`--healthcheck-tls-cert-file` and `--healthcheck-tls-key-file` must be given
together and require `--healthcheck-tls-ca-file`; they are rejected for
plaintext TCP and Unix-socket probes. Server CA and hostname/IP verification,
the shared one-second deadline and optional `--healthcheck-user` /
`--healthcheck-password-file` AUTH remain unchanged, and TLS probes never fall
back to plaintext. If the listener maps the probe certificate's SHA-256
fingerprint to an enabled ACL user with `+ping` (and `+info|persistence`,
`+info|memory` or `+info|replication` for opt-in status checks), no separate
password file is required; passing `--healthcheck-user` and
`--healthcheck-password-file` explicitly authenticates as that user after the
mTLS handshake.

Runnable local example with the test-only fixtures in `tests/fixtures/tls/` (do
not reuse test keys outside local tests):

```sh
printf 'user default on nopass -@all\nuser cert-probe on nopass -@all +ping\n' > /tmp/mtls-probe.acl
rillcache \
  --bind 127.0.0.1:6379 \
  --tls-bind 127.0.0.1:6380 \
  --tls-cert-file tests/fixtures/tls/server.crt \
  --tls-key-file tests/fixtures/tls/server.key \
  --tls-client-ca-file tests/fixtures/tls/ca.crt \
  --aclfile /tmp/mtls-probe.acl \
  --tls-client-cert-user c25150ac1267bf09e754f1c1ccbd783c6a49aaaab4c66fe1f0b2e2178bdd8e0c=cert-probe
```

In a second shell:

```sh
rillcache --healthcheck 127.0.0.1:6380 \
  --healthcheck-tls-ca-file tests/fixtures/tls/ca.crt \
  --healthcheck-server-name localhost \
  --healthcheck-tls-cert-file tests/fixtures/tls/client.crt \
  --healthcheck-tls-key-file tests/fixtures/tls/client.key
```

## Development certificate

The tests use committed, test-only certificates under
`tests/fixtures/tls/`. For local development they can be used directly:

```sh
rillcache \
  --bind 127.0.0.1:6379 \
  --tls-bind 127.0.0.1:6380 \
  --tls-cert-file tests/fixtures/tls/server.crt \
  --tls-key-file tests/fixtures/tls/server.key
```

For a deployment, generate certificates with your normal PKI. Do not reuse the
test keys.

## Operational limits

- TLS covers client listeners and opt-in outbound replica links configured with
  `--replica-tls-ca-file` (TLS 1.3, explicit PEM roots, verified server identity
  from `--replica-tls-server-name` or the `REPLICAOF` host, no plaintext
  fallback). Cluster links do not exist. Client certificates are not supported
  for outbound replica links.
- SNI mappings are startup-only, exact DNS names, bounded to 128 identities and
  require a matching certificate/key pair for each name. Duplicate, malformed,
  missing or mismatched identities fail startup. If mappings are configured,
  unknown SNI names abort the handshake; the default identity is used only when
  the ClientHello has no SNI. If no mappings are configured, the single default
  certificate preserves existing behavior for any SNI name.
- Optional certificate, client-CA/CRL and mapping rotation uses
  `--tls-reload-trigger PATH`. The trigger must exist at startup and contain a
  unique 1..=64-byte visible-ASCII token. Stage replacement files (each at most
  1 MiB) by atomic rename, then atomically replace the trigger with a new token.
  The next accepted TLS connection attempts one bounded reload of the default
  and every configured SNI identity, associated OCSP response files, the
  optional client CA and CRL, and (when configured) the client-certificate ACL
  mapping file. The TLS verifier, identities and map publish as one generation;
  each handshake uses one snapshot, while established sessions keep their
  handshake-time ACL identity. Each OCSP response follows only its configured
  certificate/key identity.
- If reload parsing, CA/CRL validation, mapped-user validation or a certificate/key
  match fails, the last valid TLS-and-mapping generation remains active and the
  error is written to stderr. That token is not retried; after fixing files,
  publish a different token. New handshakes continue using the last valid
  identities, client certificate policy, and stapled bytes while a bad
  generation is present. A valid replacement client CRL applies to new
  handshakes; it does not disconnect established sessions. A bad key
  for a single SNI name also prevents publication of the staged default identity.
  Verify the served identities after rotating. Reload is process-local, not a distributed
  rollout or readiness guarantee. With `--secure-secret-files`, the trigger
  and configured mapping file must also be owner-only (for example, mode 0600).
  Inline certificate mappings remain startup-only.
- OCSP files must be nonempty, no larger than 1 MiB, and have one bounded DER
  SEQUENCE envelope. Beyond framing, the server enforces the status and freshness
  policy described in [stapled status validation](#stapled-status-validation);
  a staple that fails it rejects the TLS generation, so a stale or unusable
  staple is never served. The server checks issuer authorization, the signed
  response and its exact certificate binding. It does not fetch status.
  Operators must obtain each response from a trusted PKI workflow or let the
  opt-in fetch below do it, keep it current, and renew/stage it with the matching
  certificate and key. Clients must request and independently validate stapled
  status according to their policy; clients may ignore a missing or unusable
  staple. Stapling is not a substitute for client-side CRL policy or an external
  TLS terminator's security review. Server-certificate CRL checking is
  unsupported and no point-in-time revocation state is retained.

### Stapled status validation

`src/server/ocsp.rs` parses the bounded DER subset of RFC 6960 that the server can
enforce without a new dependency, and rejects a staple at load or atomic reload
time when any of these hold:

- `OCSPResponse.responseStatus` is not `successful(0)`,
- the response type is not `id-pkix-ocsp-basic`,
- `producedAt` or any `thisUpdate` is in the future beyond a 300-second clock
  skew,
- any `SingleResponse` reports `revoked` or `unknown`,
- a `SingleResponse` carries no `nextUpdate` (freshness cannot be established),
- a `nextUpdate` is already in the past, or
- the structure is truncated, uses indefinite lengths, or has trailing bytes.

Rejection fails the generation: with `--tls-reload-trigger`, the previous valid
generation keeps serving instead of publishing unverifiable status, the same
fail-closed shape as an invalid SNI key. The unit tests in `src/server/ocsp.rs`
cover fresh/good acceptance, revoked, unknown, one-revoked-of-two, missing
`nextUpdate`, expired, future `thisUpdate`, future `producedAt`, non-successful
response status, wrong response type, empty response list, truncated input,
trailing bytes, indefinite lengths and a non-Zulu timestamp.

Native authentication accepts a narrow, fail-closed RFC 6960 profile:

- Each stapled PEM chain must start with the served leaf, then its immediate
  issuer, even when clients already trust that issuer. Rillcache matches the
  issuer name and verifies the leaf signature with that issuer's public key.
- The issuer itself must sign `ResponseData` and be identified by `byName`.
  The configured rustls provider verifies the original DER bytes. Certificates
  embedded in a response are not trusted to select or authorize the signer.
- Exactly one `SingleResponse` must identify the leaf: SHA-256 over the encoded
  issuer name and the issuer's public-key bits, plus the exact leaf serial.
- Delegated responders, `byKey` responder IDs, SHA-1 CertIDs and extensions
  (including nonce) are unsupported. Use an issuer-signed, nonce-free SHA-256
  answer, or a reviewed external terminator if your CA cannot supply this
  format. Never drop `--tls-require-ocsp` as a workaround for a required check.

This does not replace client-side TLS path validation and revocation policy.
For an OpenSSL interoperability drill with only the disposable fixture keys,
build the server and run `python3 scripts/ocsp_interop.py target/debug/rillcache`.
The drill uses OpenSSL to issue and independently verify both responses, checks
verified TLS PING for the correct staple, and rejects the other leaf's staple.

### Refreshing the default staple

`--tls-ocsp-fetch URL` opts the default identity into a bounded refresh loop. It
is the native answer to "revocation depends on operators rotating staples by
hand" and it reuses the validation above: a fetched response is accepted only if
the same load-time validator accepts it.

- **Request**: one unsigned RFC 6960 `OCSPRequest` with a single SHA-256 `CertID`
  built from the configured chain (issuer-name hash, issuer-key hash, leaf
  serial), no nonce, no requestor name and no extensions. The responder is never
  derived from the certificate or from `AIA`; only the operator's exact URL is
  contacted.
- **Transport**: `http://` only. `https://` is refused with an actionable error
  instead of being half-supported. No userinfo, query, fragment or redirect;
  connect/read/write deadlines per attempt; at most 5 attempts with bounded
  backoff; responses capped at 1 MiB and parsed as `Content-Length` or chunked.
- **Chain**: the certificate file must hold the served leaf followed by its
  issuer, as the staple validator requires. A leaf-only file fails startup with
  that reason.
- **Publication**: a validated response is written to `--tls-ocsp-file` and a new
  `--tls-reload-trigger` token is published immediately, both by atomic rename.
  The reload path then republishes the TLS generation; established sessions keep
  their handshake-time identities.
- **Refresh margin**: a pass keeps the cached staple while it is inside
  `--tls-ocsp-refresh-margin-seconds` of expiry, otherwise it fetches. The loop
  ticks every 30 seconds off the data path.
- **Failure is closed, not degraded**: a revoked, unknown, expired, malformed,
  oversized, timed-out or unreachable answer publishes nothing. The previous
  generation keeps its own window; once that window passes, certificate
  selection refuses new handshakes. Startup runs one pass before the generation
  is built, so a server that must serve a staple never starts on bytes it would
  refuse to publish.
- **SNI identities are not refreshed**: each SNI name has its own certificate and
  issuer, and guessing which responder belongs to which identity would be a
  second unreviewed policy. Keep those staples operator-provisioned, or run one
  reviewed terminator per identity.
- **Observability**: `INFO stats` and the metrics endpoint expose
  `ocsp_refresh_attempts`, `ocsp_refresh_successes`, `ocsp_refresh_failures` and
  `ocsp_staple_expires_at` with fixed cardinality; failures are also written to
  stderr.

The opt-in path does not authenticate the responder's identity beyond the issuer
signature over `ResponseData`, does not pin the responder URL to the certificate,
and keeps no historical revocation state. It is a bounded local fetch, not a
PKI-validated distribution service, and it does not replace the independent
review tracked as S5.

### Non-production rotation acceptance drill

Use a disposable instance and copies of the committed test-only fixtures, never
production keys. Start with `server.crt`/`server.key`, a unique generation token,
and (for mTLS) `ca.crt` plus `client-good.crl.der`. Record the served leaf SHA-256
fingerprint using `openssl s_client -connect 127.0.0.1:6380 -servername localhost
-showcerts </dev/null | openssl x509 -noout -fingerprint -sha256`. Replace the
certificate and key using staged files and atomic renames, publish a different
token by atomically renaming its staged file over the trigger, then reconnect and
verify the expected new fingerprint and a successful RESP PING. For the failure
case, stage a mismatched certificate/key pair and publish another unique token;
verify stderr reports rejection, the old fingerprint remains served, and an
existing connection still exchanges RESP. Restore a valid pair, advance the token
again, and verify recovery. The automated `tls_reload_trigger_rotates_new_handshakes_and_keeps_last_valid_config_on_failure` and client-CRL handshake tests cover the repeatable parts; this drill is not a production certification.

- At certificate selection, a configured staple outside its validated clock window rejects the new TLS handshake, even if it was fresh at load time. There is no downgrade to an unstapled certificate or another SNI identity. A failed reload retains the previous generation, but it cannot keep serving an expired staple. Established sessions are not disconnected. Use `--tls-require-ocsp` (startup file: `tls-require-ocsp yes`) to reject missing staple configuration for the default or any SNI identity. Without that option an identity configured without a staple remains supported.
- The operator refreshes authenticated staples before expiry, or opts into the bounded fetch for the default identity. SNI identity staples stay operator-managed. When using the external terminator alternative, it must validate and refresh status and prevent backend bypass. Native CRLs apply only to client certificates during mTLS.
- There is no ALPN or PROXY protocol.
- TLS connections use the per-client blocking worker path when the owner-local
  Tokio path is not eligible (persistence, ACL file, audit sink, an explicit
  worker pool, multi-owner storage or non-Unix). Otherwise they execute on the
  local data owner. The fixed worker-pool setting continues to govern plaintext
  connections; TLS connections are still bounded by the shared client limit.
- The owner-local async TLS path accepts up to 64 KiB of plaintext per write
  quantum and may retain one 64 KiB ciphertext buffer per connection. This
  coalesces large replies into maximum-size records and fewer socket writes
  while the write-stall deadline still sheds a non-draining reader.
- TLS adds encryption/decryption and handshake cost. It is not free throughput.
- This is transport encryption, not durability or availability.

## Tests

```sh
cargo test --locked --offline --lib handshake_deadline_shrinks_read_and_write_budgets
cargo test --locked --offline --test native_tls
cargo test --locked --offline --test healthcheck_mtls
cargo test --locked --offline --test ocsp_fetch
python3 scripts/ocsp_interop.py target/debug/rillcache
```

The executed result for the tested candidate is recorded in
[acceptance/ocsp-fetch-6c33042d](acceptance/ocsp-fetch-6c33042d.md).

`tests/ocsp_fetch.rs` starts the real server against a local responder serving
OpenSSL-produced responses: the fetched staple is published and stapled to a TLS
client in every worker mode, a stale cache is repaired, and revoked, unknown,
malformed and unreachable answers refuse startup. The stale-staple and
missing/expired rules stay covered by the validator unit tests in
`src/server/ocsp.rs`, because `openssl ocsp` refuses to mint an already-expired
response.

The tests cover TLS 1.3 RESP in all execution modes, plaintext coexistence, TLS
1.2 rejection, absent HTTP ALPN, required client certificates, exact SNI
certificate selection with and without mTLS, unknown-name handshake rejection,
atomic certificate rotation and invalid certificate-replacement retention,
valid/revoked/unknown/expired client CRLs, and verified client-certificate-to-ACL mapping with
unmapped-certificate rejection, atomic mapping reload, established-session identity
retention and failed-generation rollback. The native TLS tests exercise valid
stapling, missing/wrong issuers, invalid or unauthorized signatures, wrong-leaf
responses at startup and on atomic SNI reload, expired/missing status and
revoked or unknown status. OCSP unit tests cover structure and freshness,
including the handshake expiry boundary. The server does not fetch status.
