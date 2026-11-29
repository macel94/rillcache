# Files

- [Configuration and startup](configuration-and-startup.md) - Rillcache combines bounded startup configuration files with command-line overrides, validates the merged options before binding, and separates resource-open failures from option errors. This page covers limits, secrets, persistence, TLS, health probes and deployment shutdown behaviour.
- [Observability and health](observability-and-health.md) - Reference for the bounded INFO, command and latency accounting, slowlog, MONITOR, memory and persistence status surfaces, plus health-probe failure semantics. It distinguishes tested health and readiness behaviour from durability measurements, stated SLOs and performance evidence.
- [Security and audit](security-and-audit.md) - Authentication, ACL evaluation, failed-auth throttles, secret-file handling, native TLS/mTLS/SNI/OCSP reloads and denial-audit boundaries in Rillcache. This page documents implemented controls and explicit gaps; it is not a security review.
