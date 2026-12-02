# Files

- [Network frontends](network-frontends.md) - How Rillcache accepts plaintext RESP, optional native TLS RESP and loopback-only OpenMetrics connections. Describes admission, TLS validation and reload, bounded I/O, OCSP refresh and execution hand-off into the session runtime.
- [Ownership and sharding](ownership-and-sharding.md) - How Rillcache assigns mutable data to thread-confined owners, routes keys through immutable partitions, bounds mailbox admission, coordinates cross-owner operations, restores connection order, and shuts down or fails safely.
- [Request lifecycle](request-lifecycle.md) - Trace a request from socket bytes through bounded RESP or inline parsing, session authorization and dispatch, owner execution or ordered deferred completion, reply conversion, persistence effects, and connection shutdown.
- [Runtime overview](runtime-overview.md) - Explains the single-process runtime’s startup, listener and owner topology, scheduling modes, shared services, maintenance work, and joined shutdown. Distinguishes default readiness I/O, opt-in Tokio, fixed workers, and multi-owner execution without implying replication or CPU guarantees.
