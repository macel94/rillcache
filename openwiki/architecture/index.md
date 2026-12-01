# Files

- [Network frontends](network-frontends.md) - How Rillcache accepts plaintext RESP, optional native TLS RESP and loopback-only OpenMetrics connections. Describes admission, TLS validation and reload, bounded I/O, execution selection and hand-off into the session runtime.
- [Ownership and sharding](ownership-and-sharding.md) - How Rillcache assigns mutable data to thread-confined owners, routes keys through immutable partitions, bounds mailbox admission, coordinates cross-owner operations, and shuts down without losing admitted work.
- [Request lifecycle](request-lifecycle.md) - Trace a command from accepted socket bytes through bounded framing, RESP or inline parsing, session gates, owner execution, deferred and blocking replies, encoding, persistence and shutdown observability.
- [Runtime overview](runtime-overview.md) - Describes Rillcache’s single-process topology, bind-time startup and journal recovery, readiness signalling, transport selection, and bounded worker shutdown. Clarifies which transports are default or opt-in and where the single-node ownership boundary ends.
