Test-only TLS material for the native rustls integration. These keys are public
and must never be used outside tests. `alternate.crt`/`alternate.key` provide a
second CA-signed `alt.test` identity for exact SNI-selection, mTLS and rotation tests.

`untrusted-ca.crt` is an unrelated self-signed CA certificate used only to prove
that outbound replication TLS rejects a chain not anchored in the configured
trust roots; its private key is intentionally not stored in the repository.
