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
    N_WINDOWS,
    W_END_1_2,
    W_END_3_8,
    W_END_9_32,
    W_END_33_128,
    W_END_129_1K,
    W_END_GT1K,
    SWEEP_BREAKS,
    LEN_REFRESH_CALLS,
    LEN_ROW_CHANGED,
    LEN_ROW_UNCHANGED,
    RC_BITS,
    RC_DIRECT_BITS,
    SHIFT_LOW,
    // Per-phase wall accumulators (the campaign's P1–P5 segments; ns by
    // CLOCK_MONOTONIC). P2 carries its two children the folklore row needs:
    // P2A = the price-table maintenance leaves, P2B = the priced parse's own
    // optimum-walk remainder (its total minus the explicit P1/P2A children
    // it wraps). P2B_CALLS sizes the mean per-event window of that
    // remainder.
    P1_WALK_NS,
    P2A_MAINT_NS,
    P2B_OPT_NS,
    P2B_CALLS,
    P3_EMIT_NS,
    P4_COPY_NS,
    P5_INIT_NS,
    // The walk-kind split (the H1 probe's per-position rows): the steps a
    // search walk visited vs the steps an insert-only walk visited.
    FIND_STEPS,
    INSERT_STEPS,
);

#[inline(always)]
pub(crate) fn bump(c: &AtomicU64, by: u64) {
    c.fetch_add(by, Relaxed);
}

/// Accumulate one phase's wall ns while alive (CLOCK_MONOTONIC, as the C
/// SDK side's harness uses): start in scope, drop adds the elapsed.
pub(crate) struct PhaseGuard {
    t0: std::time::Instant,
    phase: &'static AtomicU64,
}

impl PhaseGuard {
    pub(crate) fn start(phase: &'static AtomicU64) -> Self {
        Self {
            t0: std::time::Instant::now(),
            phase,
        }
    }
}

impl Drop for PhaseGuard {
    fn drop(&mut self) {
        bump(self.phase, self.t0.elapsed().as_nanos() as u64);
    }
}

/// The priced window's guard: its own elapsed minus the explicit P1/P2A
/// children measured inside it lands in P2B_OPT_NS (the per-event
/// remainder the folklore row asks about), per window.
pub(crate) struct OptGuard {
    t0: std::time::Instant,
    p1: u64,
    p2a: u64,
}

impl OptGuard {
    pub(crate) fn start() -> Self {
        Self {
            t0: std::time::Instant::now(),
            p1: P1_WALK_NS.load(Relaxed),
            p2a: P2A_MAINT_NS.load(Relaxed),
        }
    }
}

impl Drop for OptGuard {
    fn drop(&mut self) {
        let total = self.t0.elapsed().as_nanos() as u64;
        let d1 = P1_WALK_NS.load(Relaxed).saturating_sub(self.p1);
        let d2a = P2A_MAINT_NS.load(Relaxed).saturating_sub(self.p2a);
        P2B_OPT_NS.fetch_add(total.saturating_sub(d1).saturating_sub(d2a), Relaxed);
        P2B_CALLS.fetch_add(1, Relaxed);
    }
}
