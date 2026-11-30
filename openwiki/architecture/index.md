# Files

- [Network frontends](network-frontends.md) - How Rillcache accepts plaintext RESP and native TLS connections, chooses Mio, Tokio or managed worker execution, hands connections between reactors, bounds I/O, reloads TLS generations and shuts transport down without changing ownership or failure boundaries.
- [Ownership and sharding](ownership-and-sharding.md) - How Rillcache assigns mutable data to thread-confined owners, routes keys through immutable partitions, bounds mailbox admission, coordinates multi-key fences, and hands sockets back safely during shutdown.
- [Request lifecycle](request-lifecycle.md) - Trace a command from accepted socket bytes through bounded framing, RESP parsing, session gates, owner execution, reply conversion, notifications and append-only persistence.
- [Runtime overview](runtime-overview.md) - Explains how Rillcache materialises configuration, binds listeners, selects transport and ownership modes, supervises the process, and performs bounded shutdown.
