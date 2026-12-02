# Files

- [Network frontends](network-frontends.md) - Describes plaintext RESP, native TLS RESP, and loopback OpenMetrics listeners, including admission, socket ownership, bounded framing, deadlines, backpressure, and shutdown behaviour.
- [Ownership and sharding](ownership-and-sharding.md) - Defines Rillcache’s process-local storage ownership, seeded key placement, bounded owner mailboxes, deferred execution, cross-owner reservations, handoff boundaries, and fail-stop shutdown behavior.
- [Request lifecycle](request-lifecycle.md) - Trace a request from socket acceptance through bounded framing, session policy, owner execution, ordered replies, persistence and publication, and close or failure handling.
- [Runtime overview](runtime-overview.md) - Explains how the single-process server starts, selects an I/O and ownership topology, schedules bounded work, performs maintenance, and joins a signal- or deadline-driven shutdown. Clarifies that workers, owners, bridges, and mailboxes are in-process mechanisms rather than replicas.
