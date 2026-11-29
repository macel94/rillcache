# Files

- [Network frontends](network-frontends.md) - How Rillcache accepts plaintext RESP and native TLS connections, chooses Mio, Tokio or managed worker execution, hands connections between reactors, bounds I/O, reloads TLS generations and shuts transport down without changing ownership or failure boundaries.
- [Ownership and sharding](ownership-and-sharding.md) - How Rillcache keeps mutable data on a single owner or an opt-in set of owners, routes keys through fixed partitions, bounds mailbox admission, coordinates fenced multi-owner work, and shuts down safely.
- [Request lifecycle](request-lifecycle.md) - Trace a request from bounded socket input and RESP parsing through session security, local or deferred owner execution, reply encoding, journalling and orderly close.
- [Runtime overview](runtime-overview.md) - Explains how Rillcache materialises configuration, binds listeners, selects transport and ownership modes, supervises the process, and performs bounded shutdown.
