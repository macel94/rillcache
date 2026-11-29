# Files

- [Network frontends](network-frontends.md) - How Rillcache accepts plaintext RESP and native TLS connections, selects Unix Mio, opt-in Tokio or managed worker transports, hands sessions to the data owner, and bounds I/O and transport failures.
- [Ownership and sharding](ownership-and-sharding.md) - How Rillcache separates connection and socket-worker control from owner-local data, routes keys through fixed partitions, bounds owner mailboxes, and coordinates fenced multi-owner work and shutdown.
- [Request lifecycle](request-lifecycle.md) - Trace a Rillcache command from bounded socket input through RESP framing, session admission and authorisation, owner execution, journalling, reply adaptation and ordered socket flushing.
- [Runtime overview](runtime-overview.md) - Explains how Rillcache validates configuration, constructs listeners and owner-confined storage, selects transport and worker modes, supervises requests, and shuts down with persistence and drain guarantees.
