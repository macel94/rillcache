# Files

- [Data model and expiry](data-model-and-expiry.md) - Owner-local entries share one keyspace and account for key and payload bytes. Covers absolute key and field TTLs, lazy and maintenance expiry, atomic admission, eviction, lifecycle notifications and WATCH or journal invariants.
- [Persistence and recovery](persistence-and-recovery.md) - How Rillcache’s append-only journal records and authenticates mutations, acknowledges fsync policies, rewrites cooperatively, and supports tested offline recovery with explicit durability exclusions.
