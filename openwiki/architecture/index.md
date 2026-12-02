# Files

- [Network frontends and connection workers](network-frontends.md) - Describes Rillcache's plaintext RESP, native TLS RESP, and loopback OpenMetrics listeners, including admission, readiness, handoff, bounded framing, deadlines, backpressure, and shutdown behaviour.
- [Ownership and sharding](ownership-and-sharding.md) - How Rillcache separates socket-worker progress from thread-confined mutable data, places keys in seeded partitions, bounds mailbox admission, coordinates cross-owner commands, preserves connection order, and fails closed.
- [Request lifecycle](request-lifecycle.md) - Trace a request from socket acceptance through bounded framing, session policy, owner execution, ordered replies, persistence and publication, and close or failure handling.
- [Runtime architecture overview](runtime-overview.md) - Explains how the single-process server starts, selects an I/O and ownership topology, schedules bounded work, performs maintenance, and joins a signal- or deadline-driven shutdown. Clarifies that workers, owners, bridges, and mailboxes are in-process mechanisms rather than replicas.
