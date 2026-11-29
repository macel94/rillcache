# Files

- [Network frontends](network-frontends.md) - How Rillcache accepts plaintext and TLS connections, schedules readiness work, migrates sessions to the data owner, and sheds work under backpressure or deadlines.
- [Ownership and sharding](ownership-and-sharding.md) - How Rillcache separates socket-worker control from thread-local storage ownership, routes keys to bounded owner mailboxes, and coordinates fenced multi-owner operations, blocking waits, batching and shutdown.
- [Request lifecycle](request-lifecycle.md) - Trace a Rillcache command from bounded socket input through RESP framing, session admission and authorisation, local or deferred execution, effect commit, reply conversion and ordered socket flushing.
- [Runtime overview](runtime-overview.md) - Explains how Rillcache starts, assigns work to reactors and storage owners, performs maintenance, and shuts down. Also covers the standalone audit collector and offline backup utility.
