# Files

- [Configuration and startup](configuration-and-startup.md) - Rillcache merges ordered command-line and bounded configuration-file inputs into a validated startup configuration, then opens authentication, persistence, audit and TLS resources before serving. This page defines precedence, defaults, limits, secret handling, deployment inputs, health probes and shutdown behaviour.
- [Observability and health](observability-and-health.md) - Reference for the bounded INFO, command and latency accounting, slowlog, MONITOR, memory and persistence status surfaces, plus health-probe failure semantics. It distinguishes tested health and readiness behaviour from durability measurements, stated SLOs and performance evidence.
- [Security and audit](security-and-audit.md) - Authentication, ACL and certificate identity enforcement, secret-file custody, TLS 1.3 and OCSP rotation, and denial-audit collection in Rillcache. Separates fail-closed controls from best-effort or unaudited boundaries.
