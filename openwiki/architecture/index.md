# Files

- [Network frontends](network-frontends.md) - How Rillcache accepts plaintext RESP, optional native TLS RESP and loopback-only OpenMetrics connections. Describes admission, TLS validation and reload, bounded I/O, OCSP refresh and execution hand-off into the session runtime.
- [Ownership and sharding](ownership-and-sharding.md) - How Rillcache assigns mutable data to thread-confined owners, routes keys through immutable partitions, bounds mailbox admission, coordinates cross-owner operations, restores connection order, and shuts down or fails safely.
- [Request lifecycle](request-lifecycle.md) - Trace a command from accepted socket bytes through bounded framing, RESP or inline parsing, session gates, owner execution, deferred and blocking replies, encoding, persistence and shutdown observability.
- [Runtime overview](runtime-overview.md) - Explains the single-process runtime’s startup, listener and owner topology, scheduling modes, readiness boundary, shared services, and bounded shutdown. Distinguishes socket workers, storage owners, bridges, and compatibility paths from replication or failover.
