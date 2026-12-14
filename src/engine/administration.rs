use super::process_memory;
use super::*;

impl ShardExecutor {
    pub(super) fn execute_admin(&self, args: &[&[u8]], out: &mut Vec<u8>) -> bool {
        let Some(command) = args.first() else {
            return false;
        };
        if command.first().is_some_and(|byte| {
            byte.eq_ignore_ascii_case(&b't') || byte.eq_ignore_ascii_case(&b'o')
        }) && self.execute_introspection(args, out)
        {
            return true;
        }
        if command.eq_ignore_ascii_case(b"FLUSHDB") || command.eq_ignore_ascii_case(b"FLUSHALL") {
            if args.len() > 2 || args.get(1).is_some_and(|arg| !flush_mode(arg)) {
                out.extend_from_slice(b"-ERR syntax error\r\n");
            } else if let Ok(mut data) = self.data.try_borrow_mut() {
                data.flush();
                out.extend_from_slice(b"+OK\r\n");
            } else {
                internal_error(out);
            }
            return true;
        }
        if command.eq_ignore_ascii_case(b"SHUTDOWN") {
            self.shutdown_command(args, out);
            return true;
        }
        if command.eq_ignore_ascii_case(b"CONFIG") {
            config(self, args, out);
            return true;
        }
        if self.execute_rdb(args, out) {
            return true;
        }
        if self.execute_slowlog(args, out) || self.execute_latency(args, out) {
            return true;
        }
        if command.eq_ignore_ascii_case(b"SCRIPT") || command.eq_ignore_ascii_case(b"FUNCTION") {
            let name = if command.eq_ignore_ascii_case(b"SCRIPT") {
                "script"
            } else {
                "function"
            };
            let valid = args
                .get(1)
                .is_some_and(|sub| sub.eq_ignore_ascii_case(b"FLUSH"))
                && args.len() <= 3
                && args.get(2).is_none_or(|arg| flush_mode(arg));
            if valid {
                // No script/function registry or execution capability exists in this server.
                out.extend_from_slice(b"+OK\r\n");
            } else if args.get(1).is_none() {
                arity(name, out);
            } else {
                out.extend_from_slice(b"-ERR unsupported subcommand or syntax error\r\n");
            }
            return true;
        }
        if command.eq_ignore_ascii_case(b"MEMORY") {
            self.memory(args, out);
            return true;
        }
        if command.eq_ignore_ascii_case(b"BGREWRITEAOF") {
            if args.len() != 1 {
                arity("bgrewriteaof", out);
            } else {
                match self.rewrite_journal() {
                    Ok(_) => {
                        out.extend_from_slice(b"+Background append only file rewriting started\r\n")
                    }
                    Err(()) => out.extend_from_slice(
                        b"-ERR append-only journal is not enabled or cannot be rewritten\r\n",
                    ),
                }
            }
            return true;
        }
        false
    }

    fn memory(&self, args: &[&[u8]], out: &mut Vec<u8>) {
        let Some(subcommand) = args.get(1) else {
            out.extend_from_slice(b"-ERR unsupported MEMORY subcommand\r\n");
            return;
        };
        if subcommand.eq_ignore_ascii_case(b"USAGE") {
            if args.len() != 3 {
                arity("memory|usage", out);
                return;
            }
            let Ok(mut data) = self.data.try_borrow_mut() else {
                internal_error(out);
                return;
            };
            let now = self.now(&data);
            data.expire_key(args[2], now);
            if let Some(entry) = data.entries.get(args[2]) {
                // Deterministic logical estimate, not allocator/RSS data.
                let header = if usize::BITS == 64 { 16usize } else { 12usize };
                let value_bytes = Some(entry.payload_len());
                if let Some(size) = value_bytes.and_then(|value_bytes| {
                    header
                        .checked_add(args[2].len())
                        .and_then(|n| n.checked_add(value_bytes))
                }) {
                    let _ = write!(out, ":{size}\r\n");
                } else {
                    out.extend_from_slice(b"-ERR memory size overflow\r\n");
                }
            } else {
                data.record_key_miss(args[2]);
                out.extend_from_slice(b"$-1\r\n");
            }
        } else if subcommand.eq_ignore_ascii_case(b"STATS") {
            if args.len() != 2 {
                arity("memory|stats", out);
                return;
            }
            self.memory_stats(out);
        } else if subcommand.eq_ignore_ascii_case(b"DOCTOR") {
            if args.len() != 2 {
                arity("memory|doctor", out);
                return;
            }
            self.memory_doctor(out);
        } else if subcommand.eq_ignore_ascii_case(b"HELP") {
            if args.len() != 2 {
                arity("memory|help", out);
                return;
            }
            const HELP: &[&[u8]] = &[
                b"DOCTOR",
                b"    Return a human-readable payload report.",
                b"HELP",
                b"    Show this help.",
                b"STATS",
                b"    Return payload accounting metrics.",
                b"USAGE <key>",
                b"    Estimate the payload bytes used by a key.",
            ];
            let _ = write!(out, "*{}\r\n", HELP.len());
            for line in HELP {
                encode_bulk(Some(line), out);
            }
        } else if subcommand.eq_ignore_ascii_case(b"MALLOC-STATS") {
            if args.len() != 2 {
                arity("memory|malloc-stats", out);
                return;
            }
            encode_bulk(
                Some(
                    b"# rillcache uses the Rust system allocator; allocator-internal statistics are unavailable. Use MEMORY STATS and INFO memory for payload, RSS and cgroup observability.\n",
                ),
                out,
            );
        } else if subcommand.eq_ignore_ascii_case(b"PURGE") {
            if args.len() != 2 {
                arity("memory|purge", out);
                return;
            }
            // Freeing is managed by the platform allocator; there is no
            // rillcache-owned pool to force-purge.
            out.extend_from_slice(b"+OK\r\n");
        } else {
            out.extend_from_slice(b"-ERR unsupported MEMORY subcommand\r\n");
        }
    }

    fn memory_snapshot(&self) -> Option<MemorySnapshot> {
        let data = self.data.try_borrow().ok()?;
        let now = self.now(&data);
        let mut keys = 0usize;
        let mut expires = 0usize;
        for entry in data.entries.values() {
            if entry.alive(now) {
                keys += 1;
                if entry.expires.is_some() {
                    expires += 1;
                }
            }
        }
        Some(MemorySnapshot {
            payload: data.payload_bytes,
            peak: data.peak_payload_bytes(),
            keys,
            expires,
            limit: self.payload_limit(),
            policy: data.eviction,
            resident_bytes: process_memory::snapshot().map(|memory| memory.resident_bytes),
            cgroup_memory: process_memory::cgroup_snapshot(),
        })
    }

    fn memory_stats(&self, out: &mut Vec<u8>) {
        let Some(snapshot) = self.memory_snapshot() else {
            internal_error(out);
            return;
        };
        let percentage = memory_percentage(snapshot.payload, snapshot.limit);
        let resident = snapshot.resident_bytes;
        let cgroup_fields = if snapshot.cgroup_memory.is_some() {
            10
        } else {
            0
        };
        let _ = write!(out, "*{}\r\n", 20 + cgroup_fields);
        encode_bulk(Some(b"peak.allocated"), out);
        let _ = write!(out, ":{}\r\n", snapshot.peak);
        encode_bulk(Some(b"total.allocated"), out);
        let _ = write!(out, ":{}\r\n", snapshot.payload);
        encode_bulk(Some(b"keys.count"), out);
        let _ = write!(out, ":{}\r\n", snapshot.keys);
        encode_bulk(Some(b"dataset.bytes"), out);
        let _ = write!(out, ":{}\r\n", snapshot.payload);
        encode_bulk(Some(b"dataset.percentage"), out);
        encode_bulk(Some(format!("{percentage:.2}").as_bytes()), out);
        encode_bulk(Some(b"used_memory_rss"), out);
        let _ = write!(out, ":{}\r\n", resident.unwrap_or(0));
        encode_bulk(Some(b"used_memory_rss_human"), out);
        encode_bulk(
            Some(
                resident
                    .map(process_memory::human_bytes)
                    .unwrap_or_else(|| "0B".to_owned())
                    .as_bytes(),
            ),
            out,
        );
        encode_bulk(Some(b"rillcache.payload.limit_bytes"), out);
        let _ = write!(out, ":{}\r\n", snapshot.limit);
        encode_bulk(Some(b"rillcache.payload.scope"), out);
        encode_bulk(Some(MEMORY_SCOPE), out);
        encode_bulk(Some(b"rillcache.rss.scope"), out);
        encode_bulk(
            Some(if resident.is_some() {
                RSS_SCOPE
            } else {
                RSS_UNAVAILABLE
            }),
            out,
        );
        if let Some(cgroup) = snapshot.cgroup_memory {
            encode_bulk(Some(b"used_memory_cgroup"), out);
            let _ = write!(out, ":{}\r\n", cgroup.current_bytes);
            encode_bulk(Some(b"used_memory_cgroup_human"), out);
            encode_bulk(
                Some(process_memory::human_bytes(cgroup.current_bytes).as_bytes()),
                out,
            );
            encode_bulk(Some(b"max_memory_cgroup"), out);
            let _ = write!(
                out,
                ":{}\r\n",
                cgroup.limit_bytes.map_or(-1, |value| value as i64)
            );
            encode_bulk(Some(b"max_memory_cgroup_human"), out);
            encode_bulk(
                Some(
                    cgroup
                        .limit_bytes
                        .map(process_memory::human_bytes)
                        .unwrap_or_else(|| "unlimited".to_owned())
                        .as_bytes(),
                ),
                out,
            );
            encode_bulk(Some(b"rillcache.cgroup.scope"), out);
            encode_bulk(Some(b"cgroup_current_and_limit_not_enforced"), out);
        }
    }

    fn memory_doctor(&self, out: &mut Vec<u8>) {
        let Some(snapshot) = self.memory_snapshot() else {
            internal_error(out);
            return;
        };
        let percentage = memory_percentage(snapshot.payload, snapshot.limit);
        let rss = match snapshot.resident_bytes {
            Some(bytes) => format!(
                "Process RSS is {} ({} bytes); it includes allocator, thread, socket and shared pages and is observational, not enforced.",
                process_memory::human_bytes(bytes),
                bytes
            ),
            None => "Process RSS is unavailable on this platform.".to_owned(),
        };
        let scope = format!("{MEMORY_SCOPE_SENTENCE} {rss}");
        let text = if snapshot.keys == 0 && snapshot.payload == 0 {
            format!("Rillcache payload is empty: 0 bytes across 0 live keys. {scope}")
        } else if percentage >= 90.0 && snapshot.policy == EvictionPolicy::NoEviction {
            format!(
                "Payload pressure is high: {} bytes across {} live keys ({percentage:.1}% of the {} byte limit) with noeviction; new writes may fail with OOM. {scope}",
                snapshot.payload, snapshot.keys, snapshot.limit
            )
        } else if percentage >= 75.0 {
            format!(
                "Payload is using {:.1} of the {} byte limit across {} live keys. Monitor growth; {scope}",
                percentage, snapshot.limit, snapshot.keys
            )
        } else {
            format!(
                "Payload is using {:.1} of the {} byte limit across {} live keys ({} with a deadline); no payload pressure detected. {scope}",
                percentage, snapshot.limit, snapshot.keys, snapshot.expires
            )
        };
        encode_bulk(Some(text.as_bytes()), out);
    }
}

struct MemorySnapshot {
    payload: usize,
    peak: usize,
    keys: usize,
    expires: usize,
    limit: usize,
    policy: EvictionPolicy,
    resident_bytes: Option<u64>,
    cgroup_memory: Option<process_memory::CgroupMemory>,
}

const MEMORY_SCOPE: &[u8] = b"key_and_value_bytes_not_RSS";
const MEMORY_SCOPE_SENTENCE: &str = "This report uses key and value payload accounting; allocator, index, thread and socket memory are excluded.";
const RSS_SCOPE: &[u8] = b"process_resident_set_includes_shared_and_allocator_pages_not_payload";
const RSS_UNAVAILABLE: &[u8] = b"unavailable_on_this_platform";

fn memory_percentage(payload: usize, limit: usize) -> f64 {
    if limit == 0 {
        return 0.0;
    }
    payload as f64 * 100.0 / limit as f64
}

fn flush_mode(arg: &[u8]) -> bool {
    arg.eq_ignore_ascii_case(b"SYNC") || arg.eq_ignore_ascii_case(b"ASYNC")
}

impl ShardExecutor {
    /// Parse SHUTDOWN, force a journal flush and, on success, request stop.
    /// Returns without a success reply; the session closes the caller.
    pub(crate) fn shutdown_command(&self, args: &[&[u8]], out: &mut Vec<u8>) {
        let mut nosave = false;
        let mut save = false;
        let mut abort = false;
        for argument in &args[1..] {
            if argument.eq_ignore_ascii_case(b"NOSAVE") {
                nosave = true;
            } else if argument.eq_ignore_ascii_case(b"SAVE") {
                save = true;
            } else if argument.eq_ignore_ascii_case(b"NOW")
                || argument.eq_ignore_ascii_case(b"FORCE")
            {
                // Shutdown is immediate in this server; these modifiers are no-ops.
            } else if argument.eq_ignore_ascii_case(b"ABORT") {
                abort = true;
            } else {
                out.extend_from_slice(b"-ERR syntax error\r\n");
                return;
            }
        }
        if (abort && (nosave || save || args.len() > 2)) || (nosave && save) {
            out.extend_from_slice(b"-ERR syntax error\r\n");
            return;
        }
        if abort {
            out.extend_from_slice(b"-ERR No shutdown in progress.\r\n");
            return;
        }
        if save && !self.shutdown_save_rdb(out) {
            return;
        }
        if self.journal_flush().is_err() {
            out.extend_from_slice(b"-ERR append-only journal sync failed\r\n");
            return;
        }
        self.request_shutdown();
    }
}

fn config(store: &ShardExecutor, args: &[&[u8]], out: &mut Vec<u8>) {
    let Some(sub) = args.get(1) else {
        arity("config", out);
        return;
    };
    if sub.eq_ignore_ascii_case(b"GET") {
        if args.len() != 3 {
            arity("config|get", out);
            return;
        }
        // No Redis CONFIG runtime settings are implemented.
        out.extend_from_slice(b"*0\r\n");
    } else if sub.eq_ignore_ascii_case(b"SET") {
        if args.len() < 4 || !args.len().is_multiple_of(2) {
            out.extend_from_slice(b"-ERR syntax error\r\n");
        } else {
            out.extend_from_slice(b"-ERR CONFIG SET option is unsupported\r\n");
        }
    } else if sub.eq_ignore_ascii_case(b"RESETSTAT") {
        if args.len() != 2 {
            arity("config|resetstat", out);
        } else if store.reset_stats() {
            out.extend_from_slice(b"+OK\r\n");
        } else {
            internal_error(out);
        }
    } else if sub.eq_ignore_ascii_case(b"REWRITE") {
        if args.len() != 2 {
            arity("config|rewrite", out);
        } else {
            out.extend_from_slice(
                b"-ERR CONFIG REWRITE is not supported; startup configuration is read-only\r\n",
            );
        }
    } else {
        out.extend_from_slice(b"-ERR unsupported CONFIG subcommand\r\n");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(store: &ShardExecutor, args: &[&[u8]]) -> Vec<u8> {
        let mut out = Vec::new();
        assert_eq!(store.execute(args, &mut out), Action::Continue);
        out
    }

    #[test]
    fn flush_is_atomic_and_clears_payload_and_expiry_index() {
        let store = ShardExecutor::new(100);
        assert_eq!(
            run(&store, &[b"SET", b"one", b"v", b"PX", b"50000"]),
            b"+OK\r\n"
        );
        assert_eq!(
            run(&store, &[b"SET", b"two", b"binary\0", b"EX", b"50"]),
            b"+OK\r\n"
        );
        assert_eq!(run(&store, &[b"FLUSHDB", b"ASYNC"]), b"+OK\r\n");
        assert_eq!(run(&store, &[b"DBSIZE"]), b":0\r\n");
        let data = store.data.try_borrow().unwrap();
        assert_eq!(data.payload_bytes, 0);
        assert!(data.entries.is_empty());
        assert!(data.expirations.is_empty());
        drop(data);
        assert_eq!(run(&store, &[b"SET", b"after", b"flush"]), b"+OK\r\n");
        assert_eq!(run(&store, &[b"FLUSHALL"]), b"+OK\r\n");
        assert_eq!(run(&store, &[b"DBSIZE"]), b":0\r\n");
    }

    #[test]
    fn malformed_flush_preserves_state_and_registry_flush_arity_is_strict() {
        let store = ShardExecutor::new(100);
        run(&store, &[b"SET", b"k", b"v"]);
        for args in [
            &[b"FLUSHDB".as_slice(), b"BAD"][..],
            &[b"FLUSHALL".as_slice(), b"SYNC", b"ASYNC"][..],
        ] {
            assert_eq!(run(&store, args), b"-ERR syntax error\r\n");
            assert_eq!(run(&store, &[b"GET", b"k"]), b"$1\r\nv\r\n");
        }
        assert_eq!(run(&store, &[b"SCRIPT", b"FLUSH", b"SYNC"]), b"+OK\r\n");
        assert_eq!(run(&store, &[b"FUNCTION", b"FLUSH", b"ASYNC"]), b"+OK\r\n");
        assert!(run(&store, &[b"SCRIPT", b"FLUSH", b"BAD"]).starts_with(b"-ERR"));
        assert!(run(&store, &[b"FUNCTION", b"LOAD"]).starts_with(b"-ERR"));
    }

    #[test]
    fn config_and_memory_responses_are_honest_and_memory_accounts_expiry() {
        let store = ShardExecutor::new(100);
        assert_eq!(
            run(&store, &[b"CONFIG", b"GET", b"unsupported-setting"]),
            b"*0\r\n"
        );
        assert_eq!(
            run(&store, &[b"CONFIG", b"GET", b"set-max-intset-entries"]),
            b"*2\r\n$22\r\nset-max-intset-entries\r\n$3\r\n512\r\n"
        );
        assert!(run(&store, &[b"CONFIG", b"SET", b"maxmemory", b"0"]).starts_with(b"-ERR"));
        assert_eq!(run(&store, &[b"CONFIG", b"RESETSTAT"]), b"+OK\r\n");
        let info = run(&store, &[b"INFO", b"server"]);
        let bits = format!("arch_bits:{}\r", usize::BITS);
        assert!(info.windows(bits.len()).any(|part| part == bits.as_bytes()));
        assert!(
            info.windows(b"mem_allocator:system\r".len())
                .any(|part| part == b"mem_allocator:system\r")
        );
        assert_eq!(run(&store, &[b"MEMORY", b"USAGE", b"missing"]), b"$-1\r\n");
        run(&store, &[b"SET", b"key", b"value"]);
        assert_eq!(
            run(&store, &[b"MEMORY", b"USAGE", b"key"]),
            format!(":{}\r\n", usize::BITS as usize / 4 + 8).as_bytes()
        );
        assert_eq!(
            run(&store, &[b"MEMORY", b"USAGE", b"key", b"SAMPLES", b"0"]),
            b"-ERR wrong number of arguments for 'memory|usage' command\r\n"
        );
    }

    #[test]
    fn memory_stats_and_doctor_report_payload_high_water() {
        let store = ShardExecutor::new(100);
        let empty = run(&store, &[b"MEMORY", b"DOCTOR"]);
        assert!(
            empty
                .windows(b"payload is empty".len())
                .any(|part| part == b"payload is empty")
        );
        let empty_stats = run(&store, &[b"MEMORY", b"STATS"]);
        for field in [
            b"peak.allocated".as_slice(),
            b"total.allocated",
            b"keys.count",
            b"dataset.bytes",
            b"dataset.percentage",
            b"used_memory_rss",
            b"used_memory_rss_human",
            b"rillcache.payload.limit_bytes",
            b"rillcache.payload.scope",
            b"rillcache.rss.scope",
        ] {
            assert!(
                empty_stats.windows(field.len()).any(|part| part == field),
                "missing {field:?}"
            );
        }
        if empty_stats
            .windows(b"used_memory_cgroup".len())
            .any(|part| part == b"used_memory_cgroup")
        {
            for field in [
                b"used_memory_cgroup_human".as_slice(),
                b"max_memory_cgroup",
                b"max_memory_cgroup_human",
                b"rillcache.cgroup.scope",
            ] {
                assert!(
                    empty_stats.windows(field.len()).any(|part| part == field),
                    "missing {field:?}"
                );
            }
        }
        let value = vec![b'v'; 90];
        assert_eq!(run(&store, &[b"SET", b"key", &value]), b"+OK\r\n");
        assert_eq!(run(&store, &[b"DEL", b"key"]), b":1\r\n");
        {
            let data = store.data.try_borrow().unwrap();
            assert_eq!(data.payload_bytes, 0);
            assert!(data.peak_payload_bytes() > 0);
        }
        let stats = run(&store, &[b"MEMORY", b"STATS"]);
        let text = String::from_utf8_lossy(&stats);
        let header = if process_memory::cgroup_snapshot().is_some() {
            "*30\r\n"
        } else {
            "*20\r\n"
        };
        assert!(text.starts_with(header), "{text}");
        assert!(text.contains("$14\r\npeak.allocated\r\n:"), "{text}");
        assert!(text.contains("$15\r\ntotal.allocated\r\n:0\r\n"), "{text}");
        assert!(text.contains("key_and_value_bytes_not_RSS"), "{text}");

        assert_eq!(run(&store, &[b"SET", b"key", &value]), b"+OK\r\n");
        let doctor = run(&store, &[b"MEMORY", b"DOCTOR"]);
        let text = String::from_utf8_lossy(&doctor);
        assert!(text.contains("Payload pressure is high"), "{text}");
        assert!(text.contains("Process RSS is"), "{text}");
        let help = run(&store, &[b"MEMORY", b"HELP"]);
        assert!(help.windows(b"STATS".len()).any(|part| part == b"STATS"));
        assert!(run(&store, &[b"MEMORY", b"STATS", b"extra"]).starts_with(b"-ERR"));
    }

    #[test]
    fn memory_purge_and_malloc_stats_state_the_allocator_boundary() {
        let store = ShardExecutor::new(1024);
        assert_eq!(run(&store, &[b"MEMORY", b"PURGE"]), b"+OK\r\n");
        let stats = run(&store, &[b"MEMORY", b"MALLOC-STATS"]);
        assert!(stats.starts_with(b"$"));
        assert!(
            stats
                .windows(b"system allocator".len())
                .any(|part| part == b"system allocator")
        );
        assert!(run(&store, &[b"MEMORY", b"PURGE", b"extra"]).starts_with(b"-ERR wrong number"));
        assert!(
            run(&store, &[b"MEMORY", b"MALLOC-STATS", b"extra"]).starts_with(b"-ERR wrong number")
        );
    }
}
