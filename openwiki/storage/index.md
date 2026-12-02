# Files

- [Data model, expiry, memory, and eviction](data-model-and-expiry.md) - Owner-local entries share one keyspace and account for key and logical payload bytes. Covers collection representations, absolute key and field TTLs, bounded expiry maintenance, payload admission, memory-bound derivation, eviction, lifecycle notifications, and WATCH or journal invariants.
- [Persistence and recovery](persistence-and-recovery.md) - How Rillcache’s append-only journal records and authenticates mutations, acknowledges fsync policies, rewrites cooperatively, and supports tested offline recovery with explicit durability exclusions.
