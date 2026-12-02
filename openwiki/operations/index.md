# Files

- [Configuration and startup](configuration-and-startup.md) - Rillcache parses a bounded startup schema, applies deterministic argument-order precedence, validates dependencies fail-closed, and only then opens persistence, TLS and listener resources. This page distinguishes configuration preflight, startup readiness, runtime mutability and application healthchecks.
- [Observability and health](observability-and-health.md) - Reference for the bounded INFO, command and latency accounting, slowlog, MONITOR, memory and persistence status surfaces, plus health-probe failure semantics. It distinguishes tested health and readiness behaviour from durability measurements, stated SLOs and performance evidence.
- [Security and audit](security-and-audit.md) - Authentication, ACL evaluation, secret handling, TLS/mTLS/OCSP, rate limits, and denial-audit delivery in Rillcache. Distinguishes fail-closed admission and identity controls from best-effort audit and deployment boundaries.
