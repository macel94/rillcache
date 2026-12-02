# Files

- [Network frontends](network-frontends.md) - Describes Rillcache's plaintext RESP, native TLS RESP, and loopback OpenMetrics listeners. Covers admission, transport loops, framing and deadline bounds, TLS policy, metrics isolation, and frontend-specific failures.
- [Ownership and sharding](ownership-and-sharding.md) - How Rillcache separates socket-worker progress from thread-confined mutable data, places keys in seeded partitions, bounds mailbox admission, coordinates cross-owner commands, preserves connection order, and fails closed.
- [Request lifecycle](request-lifecycle.md) - Trace a request from socket bytes through bounded RESP or inline parsing, session authorization and dispatch, owner execution or ordered deferred completion, reply conversion, persistence effects, and connection shutdown.
- [Runtime overview](runtime-overview.md) - Explains how the single-process server starts, selects an I/O and ownership topology, schedules bounded work, performs maintenance, and joins a signal- or deadline-driven shutdown. Clarifies that workers, owners, bridges, and mailboxes are in-process mechanisms rather than replicas.
