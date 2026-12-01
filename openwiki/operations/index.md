# Files

- [Configuration and startup](configuration-and-startup.md) - Rillcache merges ordered command-line arguments and bounded startup files, validates the result, and only then opens persistence, authentication, health, metrics and listener resources. This page records the supported inputs, safety constraints, single-node prerequisites and fail-closed recovery behaviour.
- [Observability and health](observability-and-health.md) - Reference for the bounded INFO, command and latency accounting, slowlog, MONITOR, memory and persistence status surfaces, plus health-probe failure semantics. It distinguishes tested health and readiness behaviour from durability measurements, stated SLOs and performance evidence.
- [Security and audit](security-and-audit.md) - Authentication, ACL and certificate identity enforcement, secret-file custody, TLS 1.3 and OCSP rotation, and denial-audit collection in Rillcache. Separates fail-closed controls from best-effort or unaudited boundaries.
