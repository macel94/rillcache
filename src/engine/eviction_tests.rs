use super::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

struct TestClock(AtomicI64);
impl Clock for TestClock {
    fn now_ms(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

fn call(store: &ShardExecutor, args: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    assert_eq!(store.execute(args, &mut out), Action::Continue);
    out
}

fn store_with_policy(maximum: usize, policy: EvictionPolicy) -> (ShardExecutor, Arc<TestClock>) {
    let clock = Arc::new(TestClock(AtomicI64::new(1000)));
    let store = ShardExecutor::with_clock(maximum, clock.clone());
    assert!(store.set_eviction_policy(policy));
    (store, clock)
}

#[test]
fn noeviction_keeps_the_atomic_oom_contract() {
    let (store, _) = store_with_policy(10, EvictionPolicy::NoEviction);
    assert_eq!(call(&store, &[b"SET", b"a", b"1234"]), b"+OK\r\n");
    assert_eq!(call(&store, &[b"SET", b"b", b"1234"]), b"+OK\r\n");
    assert_eq!(call(&store, &[b"DBSIZE"]), b":2\r\n");
    assert!(call(&store, &[b"SET", b"c", b"v"]).starts_with(b"-OOM"));
    assert_eq!(call(&store, &[b"DBSIZE"]), b":2\r\n");
    assert_eq!(store.stats().evicted_keys, 0);
}

#[test]
fn allkeys_random_evicts_only_after_reaping_and_succeeds() {
    let (store, _) = store_with_policy(10, EvictionPolicy::AllKeysRandom);
    assert_eq!(call(&store, &[b"SET", b"a", b"1234"]), b"+OK\r\n");
    assert_eq!(call(&store, &[b"SET", b"b", b"1234"]), b"+OK\r\n");
    assert_eq!(call(&store, &[b"SET", b"c", b"v"]), b"+OK\r\n");
    assert_eq!(call(&store, &[b"DBSIZE"]), b":2\r\n");
    assert_eq!(call(&store, &[b"GET", b"c"]), b"$1\r\nv\r\n");
    assert_eq!(store.stats().evicted_keys, 1);
    let survivors = [
        call(&store, &[b"EXISTS", b"a"]),
        call(&store, &[b"EXISTS", b"b"]),
    ]
    .iter()
    .filter(|reply| reply.as_slice() == b":0\r\n")
    .count();
    assert_eq!(survivors, 1);
}

#[test]
fn volatile_policies_do_not_delete_persistent_keys() {
    let (store, _) = store_with_policy(10, EvictionPolicy::VolatileRandom);
    assert_eq!(call(&store, &[b"SET", b"a", b"1234"]), b"+OK\r\n");
    assert_eq!(call(&store, &[b"SET", b"b", b"1234"]), b"+OK\r\n");
    assert!(call(&store, &[b"SET", b"c", b"v"]).starts_with(b"-OOM"));
    assert_eq!(store.stats().evicted_keys, 0);

    let (store, _) = store_with_policy(10, EvictionPolicy::VolatileRandom);
    assert_eq!(
        call(&store, &[b"SET", b"a", b"1234", b"PX", b"10000"]),
        b"+OK\r\n"
    );
    assert_eq!(call(&store, &[b"SET", b"b", b"1234"]), b"+OK\r\n");
    assert_eq!(call(&store, &[b"SET", b"c", b"v"]), b"+OK\r\n");
    assert_eq!(call(&store, &[b"EXISTS", b"a"]), b":0\r\n");
    assert_eq!(call(&store, &[b"EXISTS", b"b"]), b":1\r\n");
    assert_eq!(store.stats().evicted_keys, 1);
}

#[test]
fn volatile_ttl_and_lru_choose_their_documented_candidates() {
    let (store, _clock) = store_with_policy(15, EvictionPolicy::VolatileTtl);
    for (key, ttl) in [
        (b"a".as_slice(), b"1000".as_slice()),
        (b"b", b"5000"),
        (b"c", b"2000"),
    ] {
        assert_eq!(
            call(&store, &[b"SET", key, b"value", b"PX", ttl]),
            b"+OK\r\n"
        );
    }
    assert_eq!(call(&store, &[b"SET", b"d", b"value"]), b"+OK\r\n");
    assert_eq!(call(&store, &[b"EXISTS", b"a"]), b":0\r\n");
    assert_eq!(call(&store, &[b"EXISTS", b"b"]), b":1\r\n");

    let (store, clock) = store_with_policy(10, EvictionPolicy::AllKeysLru);
    assert_eq!(call(&store, &[b"SET", b"a", b"1234"]), b"+OK\r\n");
    clock.0.store(2000, Ordering::SeqCst);
    assert_eq!(call(&store, &[b"SET", b"b", b"1234"]), b"+OK\r\n");
    clock.0.store(3000, Ordering::SeqCst);
    assert_eq!(call(&store, &[b"SET", b"c", b"v"]), b"+OK\r\n");
    assert_eq!(call(&store, &[b"EXISTS", b"a"]), b":0\r\n");
    assert_eq!(call(&store, &[b"EXISTS", b"b"]), b":1\r\n");
    assert_eq!(call(&store, &[b"EXISTS", b"c"]), b":1\r\n");
}

#[test]
fn lfu_policy_names_parse_and_report_through_config_and_info() {
    for policy in [
        EvictionPolicy::NoEviction,
        EvictionPolicy::AllKeysRandom,
        EvictionPolicy::AllKeysLru,
        EvictionPolicy::VolatileRandom,
        EvictionPolicy::VolatileLru,
        EvictionPolicy::VolatileTtl,
        EvictionPolicy::AllKeysLfu,
        EvictionPolicy::VolatileLfu,
    ] {
        assert_eq!(EvictionPolicy::parse(policy.name()), Some(policy));
    }
    assert!(EvictionPolicy::AllKeysLfu.lfu());
    assert!(EvictionPolicy::VolatileLfu.lfu());
    assert!(EvictionPolicy::VolatileLfu.volatile());
    assert!(!EvictionPolicy::AllKeysLfu.volatile());
    assert!(!EvictionPolicy::AllKeysLru.lfu());
    assert_eq!(
        EvictionPolicy::parse("allkeys-lfu"),
        Some(EvictionPolicy::AllKeysLfu)
    );
    assert_eq!(
        EvictionPolicy::parse("volatile-lfu"),
        Some(EvictionPolicy::VolatileLfu)
    );
    assert_eq!(EvictionPolicy::parse("allkeys-lfu-x"), None);

    let store = ShardExecutor::new(1024);
    assert_eq!(
        call(
            &store,
            &[b"CONFIG", b"SET", b"maxmemory-policy", b"allkeys-lfu"]
        ),
        b"+OK\r\n"
    );
    assert_eq!(
        call(&store, &[b"CONFIG", b"GET", b"maxmemory-policy"]),
        b"*2\r\n$16\r\nmaxmemory-policy\r\n$11\r\nallkeys-lfu\r\n"
    );
    let info = String::from_utf8_lossy(&call(&store, &[b"INFO", b"memory"])).into_owned();
    assert!(info.contains("maxmemory_policy:allkeys-lfu\r\n"), "{info}");
    assert!(
        call(
            &store,
            &[b"CONFIG", b"SET", b"maxmemory-policy", b"allkeys-bogus"]
        )
        .starts_with(b"-ERR")
    );
    assert_eq!(
        call(
            &store,
            &[b"CONFIG", b"SET", b"maxmemory-policy", b"volatile-lfu"]
        ),
        b"+OK\r\n"
    );
    let info = String::from_utf8_lossy(&call(&store, &[b"INFO", b"memory"])).into_owned();
    assert!(info.contains("maxmemory_policy:volatile-lfu\r\n"), "{info}");
}

#[test]
fn lfu_counter_probability_saturation_and_decay_are_redis_compatible() {
    use crate::engine::eviction::{LFU_INIT_VAL, LFU_UNSET_MINUTE};
    // At or below the initial value the increment probability is 1.
    assert_eq!(super::eviction::lfu_log_incr(0, u64::MAX), 1);
    assert_eq!(super::eviction::lfu_log_incr(4, u64::MAX), 5);
    assert_eq!(super::eviction::lfu_log_incr(LFU_INIT_VAL, u64::MAX), 6);
    // Above the initial value the increment is probabilistic; the highest
    // random value never increments and the lowest always does.
    assert_eq!(super::eviction::lfu_log_incr(6, 0), 7);
    assert_eq!(super::eviction::lfu_log_incr(6, u64::MAX), 6);
    assert_eq!(super::eviction::lfu_log_incr(20, 0), 21);
    assert_eq!(super::eviction::lfu_log_incr(20, u64::MAX), 20);
    // Saturated values never wrap.
    assert_eq!(super::eviction::lfu_log_incr(u8::MAX, 0), u8::MAX);
    assert_eq!(super::eviction::lfu_log_incr(u8::MAX, u64::MAX), u8::MAX);

    // Deterministic probability check: at counter 6 the probability is
    // 1/((6-5)*10+1) = 1/11, so 2200 draws at that fixed counter increment
    // about 200 times. The deterministic PRNG makes the count reproducible.
    let increments = (0..2200u64)
        .filter(|sequence| {
            super::eviction::lfu_log_incr(6, super::eviction::lfu_random(*sequence)) == 7
        })
        .count();
    assert!(
        (150..=250).contains(&increments),
        "expected roughly 200 of 2200 increments at counter 6, got {increments}"
    );
    let replay = (0..2200u64)
        .filter(|sequence| {
            super::eviction::lfu_log_incr(6, super::eviction::lfu_random(*sequence)) == 7
        })
        .count();
    assert_eq!(increments, replay);
    // Counter growth is logarithmic and saturates at 255 without wrapping.
    let mut counter = 6u8;
    for _ in 0..5_000 {
        counter = super::eviction::lfu_log_incr(counter, 0);
    }
    assert_eq!(counter, u8::MAX);

    // Decay is one decrement per minute without access and never underflows.
    assert_eq!(super::eviction::lfu_minutes(0), 0);
    assert_eq!(super::eviction::lfu_minutes(60_000), 1);
    assert_eq!(super::eviction::lfu_minutes(59_999), 0);
    assert_eq!(super::eviction::lfu_decayed(10, 100, 105), 5);
    assert_eq!(super::eviction::lfu_decayed(1, 100, 105), 0);
    assert_eq!(super::eviction::lfu_decayed(255, 0, 10_000), 0);
    assert_eq!(
        super::eviction::lfu_effective(0, LFU_UNSET_MINUTE, 50),
        LFU_INIT_VAL
    );
    assert_eq!(super::eviction::lfu_effective(9, 50, 52), 7);
}

#[test]
fn lfu_reads_increment_writes_reset_and_object_freq_reports() {
    let (store, clock) = store_with_policy(1024, EvictionPolicy::AllKeysLfu);
    let freq = |key: &[u8]| call(&store, &[b"OBJECT", b"FREQ", key]);
    let as_int = |reply: &[u8]| -> i64 {
        std::str::from_utf8(&reply[1..reply.len() - 2])
            .unwrap()
            .parse()
            .unwrap()
    };

    assert_eq!(call(&store, &[b"SET", b"k", b"v"]), b"+OK\r\n");
    assert_eq!(freq(b"k"), b":5\r\n", "a write initializes to LFU_INIT_VAL");
    assert_eq!(call(&store, &[b"GET", b"k"]), b"$1\r\nv\r\n");
    assert_eq!(freq(b"k"), b":6\r\n", "the first read increments with p=1");
    // Reads of existing keys only increase (never wrap or reset).
    let mut previous = 6i64;
    for _ in 0..40 {
        assert_eq!(call(&store, &[b"GET", b"k"]), b"$1\r\nv\r\n");
        let value = as_int(&freq(b"k"));
        assert!(value >= previous && value > 0, "{value} after {previous}");
        previous = value;
    }
    // One command increments each named key at most once.
    let before = as_int(&freq(b"k"));
    assert!(call(&store, &[b"MGET", b"k", b"k", b"k"]).starts_with(b"*3\r\n"));
    let after = as_int(&freq(b"k"));
    assert!(after - before <= 1, "{before} -> {after}");
    // Metadata-only lookups do not refresh the counter.
    assert_eq!(call(&store, &[b"EXISTS", b"k"]), b":1\r\n");
    assert_eq!(call(&store, &[b"TYPE", b"k"]), b"+string\r\n");
    assert_eq!(call(&store, &[b"TTL", b"k"]), b":-1\r\n");
    assert_eq!(as_int(&freq(b"k")), after);
    // A write resets the counter to the documented initial value.
    assert_eq!(call(&store, &[b"SET", b"k", b"v2"]), b"+OK\r\n");
    assert_eq!(freq(b"k"), b":5\r\n");
    assert_eq!(call(&store, &[b"APPEND", b"k", b"!"]), b":3\r\n");
    assert_eq!(freq(b"k"), b":5\r\n");
    assert_eq!(call(&store, &[b"GET", b"k"]), b"$3\r\nv2!\r\n");
    assert_eq!(freq(b"k"), b":6\r\n");
    // Missing keys return the documented null reply, not a fabricated 0.
    assert_eq!(freq(b"missing"), b"$-1\r\n");
    // Unknown OBJECT FREQ forms keep the existing syntax/arity behavior.
    assert!(call(&store, &[b"OBJECT", b"FREQ"]).starts_with(b"-ERR"));
    assert!(
        call(&store, &[b"OBJECT", b"FREQ", b"k", b"extra"]).starts_with(b"-ERR unknown subcommand")
    );

    // Decay: two minutes without access lower the counter by two.
    clock.0.store(1000 + 120_000, Ordering::SeqCst);
    assert_eq!(freq(b"k"), b":4\r\n");
    // A read after decay increments from the decayed value (below INIT: p=1).
    assert_eq!(call(&store, &[b"GET", b"k"]), b"$3\r\nv2!\r\n");
    assert_eq!(freq(b"k"), b":5\r\n");
    // Long idle time saturates at zero rather than wrapping.
    clock.0.store(1000 + 10_000 * 60_000, Ordering::SeqCst);
    assert_eq!(freq(b"k"), b":0\r\n");
    assert_eq!(call(&store, &[b"GET", b"k"]), b"$3\r\nv2!\r\n");
    assert_eq!(freq(b"k"), b":1\r\n");

    // TTL-only commands leave the counter untouched.
    assert_eq!(call(&store, &[b"SET", b"t", b"v"]), b"+OK\r\n");
    assert_eq!(call(&store, &[b"GET", b"t"]), b"$1\r\nv\r\n");
    assert_eq!(freq(b"t"), b":6\r\n");
    assert_eq!(call(&store, &[b"PEXPIRE", b"t", b"600000"]), b":1\r\n");
    assert_eq!(freq(b"t"), b":6\r\n");
    assert_eq!(call(&store, &[b"PERSIST", b"t"]), b":1\r\n");
    assert_eq!(freq(b"t"), b":6\r\n");

    // CONFIG RESETSTAT resets statistics only, never LFU counters.
    assert_eq!(call(&store, &[b"CONFIG", b"RESETSTAT"]), b"+OK\r\n");
    assert_eq!(freq(b"t"), b":6\r\n");

    // Deleting and re-creating a key starts from the initial value again.
    assert_eq!(call(&store, &[b"DEL", b"t"]), b":1\r\n");
    assert_eq!(call(&store, &[b"SET", b"t", b"v"]), b"+OK\r\n");
    assert_eq!(freq(b"t"), b":5\r\n");

    // COPY resets the destination counter; RENAME resets the destination and
    // leaves no counter at the old name.
    assert_eq!(call(&store, &[b"SET", b"src", b"v"]), b"+OK\r\n");
    for _ in 0..8 {
        assert_eq!(call(&store, &[b"GET", b"src"]), b"$1\r\nv\r\n");
    }
    assert!(as_int(&freq(b"src")) > 5);
    assert_eq!(call(&store, &[b"COPY", b"src", b"dst"]), b":1\r\n");
    assert_eq!(freq(b"dst"), b":5\r\n");
    assert_eq!(call(&store, &[b"RENAME", b"src", b"moved"]), b"+OK\r\n");
    // RENAME is a write to the destination, so it resets the counter there and
    // leaves no counter at the old name.
    assert_eq!(freq(b"src"), b"$-1\r\n");
    assert_eq!(freq(b"moved"), b":5\r\n");
}

#[test]
fn lfu_evicts_lowest_frequency_with_a_deterministic_tie_break() {
    // Budget 64 holds three 17-byte entries; a fourth evicts the oldest tie.
    let (store, _clock) = store_with_policy(64, EvictionPolicy::AllKeysLfu);
    for (key, value) in [
        (b"a".as_slice(), b"1111111111111111".as_slice()),
        (b"b", b"2222222222222222"),
        (b"c", b"3333333333333333"),
    ] {
        assert_eq!(call(&store, &[b"SET", key, value]), b"+OK\r\n", "{key:?}");
    }
    // All three start at frequency 5; the oldest mutation is the loser.
    assert_eq!(
        call(&store, &[b"SET", b"d", b"4444444444444444"]),
        b"+OK\r\n"
    );
    assert_eq!(call(&store, &[b"EXISTS", b"a"]), b":0\r\n");
    assert_eq!(call(&store, &[b"EXISTS", b"d"]), b":1\r\n");
    assert_eq!(call(&store, &[b"EXISTS", b"b"]), b":1\r\n");
    assert_eq!(call(&store, &[b"EXISTS", b"c"]), b":1\r\n");

    // Raise "b" above the others; the next write evicts "c" (lowest), never
    // the key being written.
    for _ in 0..200 {
        assert_eq!(
            call(&store, &[b"GET", b"b"]),
            b"$16\r\n2222222222222222\r\n"
        );
    }
    assert_ne!(call(&store, &[b"OBJECT", b"FREQ", b"b"]), b":5\r\n");
    assert_eq!(
        call(&store, &[b"SET", b"e", b"5555555555555555"]),
        b"+OK\r\n"
    );
    assert_eq!(call(&store, &[b"EXISTS", b"b"]), b":1\r\n");
    assert_eq!(call(&store, &[b"EXISTS", b"e"]), b":1\r\n");
    assert_eq!(call(&store, &[b"EXISTS", b"c"]), b":0\r\n");

    // volatile-lfu never deletes persistent keys and stops at OOM when only
    // persistent keys are eligible.
    let (store, _clock) = store_with_policy(40, EvictionPolicy::VolatileLfu);
    assert_eq!(
        call(&store, &[b"SET", b"p1", b"1111111111111111"]),
        b"+OK\r\n"
    );
    assert_eq!(
        call(&store, &[b"SET", b"p2", b"2222222222222222"]),
        b"+OK\r\n"
    );
    assert!(call(&store, &[b"SET", b"p3", b"3333333333333333"]).starts_with(b"-OOM"));
    assert_eq!(call(&store, &[b"DBSIZE"]), b":2\r\n");
    assert_eq!(store.stats().evicted_keys, 0);

    // With volatile keys present, the lowest-frequency volatile key is evicted
    // and persistent keys are never candidates.
    let (store, _clock) = store_with_policy(60, EvictionPolicy::VolatileLfu);
    assert_eq!(
        call(&store, &[b"SET", b"p", b"1111111111111111"]),
        b"+OK\r\n"
    );
    assert_eq!(
        call(
            &store,
            &[b"SET", b"v1", b"2222222222222222", b"PX", b"600000"]
        ),
        b"+OK\r\n"
    );
    assert_eq!(
        call(
            &store,
            &[b"SET", b"v2", b"3333333333333333", b"PX", b"600000"]
        ),
        b"+OK\r\n"
    );
    // Refresh v1 so v2 is the lower-frequency volatile candidate.
    for _ in 0..200 {
        assert_eq!(
            call(&store, &[b"GET", b"v1"]),
            b"$16\r\n2222222222222222\r\n"
        );
    }
    assert_eq!(
        call(
            &store,
            &[b"SET", b"v3", b"4444444444444444", b"PX", b"600000"]
        ),
        b"+OK\r\n"
    );
    assert_eq!(call(&store, &[b"EXISTS", b"p"]), b":1\r\n");
    assert_eq!(call(&store, &[b"EXISTS", b"v2"]), b":0\r\n");
    assert_eq!(call(&store, &[b"EXISTS", b"v1"]), b":1\r\n");
    assert_eq!(call(&store, &[b"EXISTS", b"v3"]), b":1\r\n");
}

#[test]
fn lfu_eviction_uses_decayed_frequency_and_runtime_switching_warms_up() {
    // Without decay, the low-frequency key loses; after enough idle time the
    // stored frequencies decay to zero and the mutation-recency tie-break wins.
    for idle_minutes in [0u64, 100] {
        // Budget 40 holds two 17-byte entries; a third evicts one of them.
        let (store, clock) = store_with_policy(40, EvictionPolicy::AllKeysLfu);
        assert_eq!(
            call(&store, &[b"SET", b"hot", b"1111111111111111"]),
            b"+OK\r\n"
        );
        assert_eq!(
            call(&store, &[b"SET", b"cold", b"2222222222222222"]),
            b"+OK\r\n"
        );
        for _ in 0..100 {
            assert_eq!(
                call(&store, &[b"GET", b"hot"]),
                b"$16\r\n1111111111111111\r\n"
            );
        }
        if idle_minutes > 0 {
            clock
                .0
                .store(1000 + idle_minutes as i64 * 60_000, Ordering::SeqCst);
        }
        assert_eq!(
            call(&store, &[b"SET", b"new", b"3333333333333333"]),
            b"+OK\r\n"
        );
        if idle_minutes == 0 {
            assert_eq!(call(&store, &[b"EXISTS", b"cold"]), b":0\r\n");
            assert_eq!(call(&store, &[b"EXISTS", b"hot"]), b":1\r\n");
        } else {
            // Both frequencies decayed to zero, so the oldest mutation ("hot")
            // is now the tie-break loser even though its stored counter was high.
            assert_eq!(call(&store, &[b"EXISTS", b"hot"]), b":0\r\n");
            assert_eq!(call(&store, &[b"EXISTS", b"cold"]), b":1\r\n");
        }
        assert_eq!(call(&store, &[b"EXISTS", b"new"]), b":1\r\n");
    }

    // Switching to LFU at runtime treats existing keys as initialized at
    // LFU_INIT_VAL without any keyspace sweep, survives switching away and back,
    // and keeps OBJECT FREQ errors accurate for non-LFU policies.
    let (store, _clock) = store_with_policy(1024, EvictionPolicy::AllKeysLru);
    assert_eq!(call(&store, &[b"SET", b"k", b"v"]), b"+OK\r\n");
    assert!(call(&store, &[b"GET", b"k"]).starts_with(b"$1"));
    let not_selected = call(&store, &[b"OBJECT", b"FREQ", b"k"]);
    assert!(
        String::from_utf8_lossy(&not_selected).contains("An LFU maxmemory policy is not selected"),
        "{}",
        String::from_utf8_lossy(&not_selected)
    );
    assert_eq!(
        call(
            &store,
            &[b"CONFIG", b"SET", b"maxmemory-policy", b"allkeys-lfu"]
        ),
        b"+OK\r\n"
    );
    assert_eq!(call(&store, &[b"OBJECT", b"FREQ", b"k"]), b":5\r\n");
    assert_eq!(call(&store, &[b"GET", b"k"]), b"$1\r\nv\r\n");
    assert_eq!(call(&store, &[b"OBJECT", b"FREQ", b"k"]), b":6\r\n");
    assert_eq!(
        call(
            &store,
            &[b"CONFIG", b"SET", b"maxmemory-policy", b"allkeys-lru"]
        ),
        b"+OK\r\n"
    );
    assert!(call(&store, &[b"OBJECT", b"FREQ", b"k"]).starts_with(b"-ERR"));
    assert_eq!(call(&store, &[b"GET", b"k"]), b"$1\r\nv\r\n");
    assert_eq!(
        call(
            &store,
            &[b"CONFIG", b"SET", b"maxmemory-policy", b"volatile-lfu"]
        ),
        b"+OK\r\n"
    );
    // The counter survived the round trip through LRU unchanged.
    assert_eq!(call(&store, &[b"OBJECT", b"FREQ", b"k"]), b":6\r\n");
}

#[test]
fn lfu_beats_lru_hit_rate_on_a_bounded_skewed_workload() {
    // Deterministic Zipf-like cache mix: 600 keys, a budget holding about 150,
    // 30,000 accesses where a miss loads the key (GET then SET). This pins
    // eviction quality (hit rate), not throughput.
    fn zipf_cdf(keys: usize, exponent: f64) -> Vec<f64> {
        let mut total = 0.0f64;
        let mut cdf = Vec::with_capacity(keys);
        for rank in 0..keys {
            total += 1.0 / ((rank as f64 + 1.0).powf(exponent));
            cdf.push(total);
        }
        for value in &mut cdf {
            *value /= total;
        }
        cdf
    }
    fn sample(cdf: &[f64], uniform: f64) -> usize {
        cdf.partition_point(|entry| *entry < uniform)
            .min(cdf.len() - 1)
    }
    fn hit_rate(policy: EvictionPolicy) -> u64 {
        let (store, _clock) = store_with_policy(3_200, policy);
        let keys: Vec<Vec<u8>> = (0..600)
            .map(|index| format!("k{index:04}").into_bytes())
            .collect();
        let cdf = zipf_cdf(keys.len(), 1.1);
        let value = b"0123456789abcdef";
        let mut hits = 0u64;
        let mut state = 0x1234_5678_9abc_def0u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state >> 11
        };
        for _ in 0..30_000u32 {
            let uniform = (next() % 1_000_000) as f64 / 1_000_000.0;
            let key = &keys[sample(&cdf, uniform)];
            let reply = call(&store, &[b"GET", key.as_slice()]);
            if reply == b"$16\r\n0123456789abcdef\r\n" {
                hits += 1;
            } else {
                assert_eq!(call(&store, &[b"SET", key.as_slice(), value]), b"+OK\r\n");
            }
        }
        let dbsize = call(&store, &[b"DBSIZE"]);
        let keys_held: usize = std::str::from_utf8(&dbsize[1..dbsize.len() - 2])
            .unwrap()
            .parse()
            .unwrap();
        assert!((140..=160).contains(&keys_held), "{keys_held}");
        hits
    }
    let lru_hits = hit_rate(EvictionPolicy::AllKeysLru);
    let lfu_hits = hit_rate(EvictionPolicy::AllKeysLfu);
    // Recorded in docs/eviction.md: LFU must beat the mutation-order LRU
    // approximation on this workload by a wide margin.
    assert!(
        lfu_hits > lru_hits + lru_hits / 10,
        "lfu {lfu_hits} vs lru {lru_hits}"
    );
}
