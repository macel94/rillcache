//! Bounded payload-budget eviction policies.
//!
//! The budget remains key and value bytes, not RSS. Eviction is attempted only
//! after atomic admission would otherwise fail, never for a noeviction policy, and
//! uses bounded candidate scans. LRU is approximated by mutation time because reads
//! do not take the store write lock. The LFU policies (`allkeys-lfu`,
//! `volatile-lfu`) use a per-entry 8-bit logarithmic access-frequency counter that
//! is only maintained while an LFU policy is active.

/// Redis-compatible eight-bit LFU counter constants. They are fixed for this
/// increment and documented in `docs/eviction.md` (no runtime `CONFIG SET`).
pub(crate) const LFU_INIT_VAL: u8 = 5;
/// `lfu-log-factor`: increment probability is `1 / ((counter - 5) * 10 + 1)`.
pub(crate) const LFU_LOG_FACTOR: u64 = 10;
/// `lfu-decay-time`: the counter decreases by one per minute without access.
pub(crate) const LFU_DECAY_MINUTES: u32 = 1;
/// Sentinel stored in `Entry::lfu_minute` until a key's counter is first touched.
/// Converting to or from an LFU policy therefore needs no keyspace sweep.
pub(crate) const LFU_UNSET_MINUTE: u32 = u32::MAX;

/// Convert milliseconds since the Unix epoch into LFU minutes.
pub(crate) fn lfu_minutes(now_ms: i64) -> u32 {
    let minutes = now_ms.max(0) / 60_000;
    u32::try_from(minutes).unwrap_or(u32::MAX - 1)
}

/// Effective counter after lazy decay: one decrement per `LFU_DECAY_MINUTES`
/// minutes since the counter was last refreshed, saturating at zero.
pub(crate) fn lfu_decayed(freq: u8, minute: u32, now_minute: u32) -> u8 {
    let elapsed = now_minute.saturating_sub(minute);
    let decrements = elapsed / LFU_DECAY_MINUTES.max(1);
    freq.saturating_sub(u8::try_from(decrements.min(u32::from(u8::MAX))).unwrap_or(u8::MAX))
}

/// Effective counter of an entry, treating an unset counter as `LFU_INIT_VAL`.
pub(crate) fn lfu_effective(freq: u8, minute: u32, now_minute: u32) -> u8 {
    if minute == LFU_UNSET_MINUTE {
        LFU_INIT_VAL
    } else {
        lfu_decayed(freq, minute, now_minute)
    }
}

/// Redis-style probabilistic increment. `random` is uniform over `0..=u64::MAX`;
/// a counter at or below `LFU_INIT_VAL` always increments, and each further step
/// has probability `1 / ((counter - LFU_INIT_VAL) * LFU_LOG_FACTOR + 1)`.
pub(crate) fn lfu_log_incr(counter: u8, random: u64) -> u8 {
    if counter == u8::MAX {
        return u8::MAX;
    }
    let base = u64::from(counter.saturating_sub(LFU_INIT_VAL));
    let denominator = u128::from(base.saturating_mul(LFU_LOG_FACTOR).saturating_add(1));
    let threshold = (u128::from(u64::MAX) + 1) / denominator;
    if u128::from(random) < threshold {
        counter + 1
    } else {
        counter
    }
}

/// Deterministic splitmix64 stream used for the LFU increment decision.
/// Deterministic (not OS-random) so tests and replays of the same access
/// sequence observe the same counter progression.
pub(crate) fn lfu_random(sequence: u64) -> u64 {
    let mut z = sequence
        .wrapping_add(0x9e37_79b9_7f4a_7c15)
        .wrapping_add(0x51ed_270b_6f5b_41c3);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EvictionPolicy {
    #[default]
    NoEviction,
    AllKeysRandom,
    AllKeysLru,
    VolatileRandom,
    VolatileLru,
    VolatileTtl,
    AllKeysLfu,
    VolatileLfu,
}

impl EvictionPolicy {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "noeviction" => Some(Self::NoEviction),
            "allkeys-random" => Some(Self::AllKeysRandom),
            "allkeys-lru" => Some(Self::AllKeysLru),
            "volatile-random" => Some(Self::VolatileRandom),
            "volatile-lru" => Some(Self::VolatileLru),
            "volatile-ttl" => Some(Self::VolatileTtl),
            "allkeys-lfu" => Some(Self::AllKeysLfu),
            "volatile-lfu" => Some(Self::VolatileLfu),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::NoEviction => "noeviction",
            Self::AllKeysRandom => "allkeys-random",
            Self::AllKeysLru => "allkeys-lru",
            Self::VolatileRandom => "volatile-random",
            Self::VolatileLru => "volatile-lru",
            Self::VolatileTtl => "volatile-ttl",
            Self::AllKeysLfu => "allkeys-lfu",
            Self::VolatileLfu => "volatile-lfu",
        }
    }

    /// Whether this policy selects eviction candidates by access frequency.
    pub fn lfu(self) -> bool {
        matches!(self, Self::AllKeysLfu | Self::VolatileLfu)
    }

    pub fn volatile(self) -> bool {
        matches!(
            self,
            Self::VolatileRandom | Self::VolatileLru | Self::VolatileTtl | Self::VolatileLfu
        )
    }
}
