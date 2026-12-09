//! Encode attribution counters (`enc-attr` feature; measurement-only).
//!
//! The encode-side twin of `decode/attr.rs`: relaxed global counters bumped
//! from the match finder's walk and the range coder's emit loop, so the
//! encode census (`examples/encode_census.rs`) can name per-class event rows
//! — chain steps per position, the false-candidate (hash-collision) share,
//! compare bytes, range-coder bits and `shift_low` emits — next to the
//! perf-sampled instruction rows. Compiled out entirely without the feature.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

macro_rules! counters {
    ($($name:ident),* $(,)?) => {
        $(pub(crate) static $name: AtomicU64 = AtomicU64::new(0);)*
        /// Zero every counter.
        pub fn reset() { $($name.store(0, Relaxed);)* }
        /// Print every counter, per input byte, for one census member.
        pub fn print(member: &str, unpacked: usize) {
            let n = unpacked.max(1) as f64;
            $(
                let v = $name.load(Relaxed);
                eprintln!("[enc-attr] {member}\t{:<16}\t{v}\t{:.3}/B", stringify!($name), v as f64 / n);
            )*
        }
    };
}

counters!(
    FIND_CALLS,
    FM_CALLS,
    FM_STEPS,
    FM_COMPARES,
    CHAIN_STEPS,
    BYTE0_REJECTS,
    PREFIX_REJECTS,
    COMPARE_BYTES,
    DEPTH_EXHAUSTED,
    P_WALK,
    P_LIT,
    P_REP,
    P_NORM,
    P_TWO,
    LEN_REFRESH_CALLS,
    LEN_ROW_CHANGED,
    LEN_ROW_UNCHANGED,
    RC_BITS,
    RC_DIRECT_BITS,
    SHIFT_LOW,
);

#[inline(always)]
pub(crate) fn bump(c: &AtomicU64, by: u64) {
    c.fetch_add(by, Relaxed);
}
