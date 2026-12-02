# Files

- [Network frontends](network-frontends.md) - Describes Rillcache's separate plaintext RESP, native TLS RESP, and loopback OpenMetrics listeners. Covers admission, bounded framing, deadlines, execution hand-offs, TLS policy, and frontend-specific failures.
- [Ownership and sharding](ownership-and-sharding.md) - How Rillcache separates socket-worker progress from thread-confined mutable data, places keys in seeded partitions, bounds mailbox admission, coordinates cross-owner commands, preserves connection order, and fails closed.
- [Request lifecycle](request-lifecycle.md) - Trace a request from socket acceptance through bounded framing, session policy, owner execution, ordered replies, persistence and publication, and close or failure handling.
- [Runtime overview](runtime-overview.md) - Explains how the single-process server starts, selects an I/O and ownership topology, schedules bounded work, performs maintenance, and joins a signal- or deadline-driven shutdown. Clarifies that workers, owners, bridges, and mailboxes are in-process mechanisms rather than replicas.
