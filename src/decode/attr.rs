//! Decode attribution counters (feature-gated: `decode-attr`).
//!
//! Counting is event-level (per symbol / per tree walk), never per output
//! byte, so the counts are exact while the added cost stays negligible
//! relative to the decode itself. Every range-decoder bit call is accounted
//! to the class at its call site (incl. tree-walk widths), so the rc stays
//! untouched.
//!
//! The counters are call-count proxies, not cycles: relative per-byte
//! frequencies and instruction-shape deltas (from objdump) are the
//! attribution, so no timing granularity is claimed.

#![allow(dead_code)]

use std::sync::atomic::{AtomicU64, Ordering};

// Class slot indices (stable, array-backed).
pub const SLOT_IS_MATCH: usize = 0; // literal-vs-match decision bit
pub const SLOT_LIT_NORMAL: usize = 1; // bits in a normal literal tree walk
pub const SLOT_LIT_MATCHED: usize = 2; // bits in a matched (rep-context) literal walk
pub const SLOT_REP_DECISION: usize = 3; // is_rep / is_rep0 / is_rep0_long / is_rep1 / is_rep2 bits
pub const SLOT_LEN_LOW: usize = 4; // choice0 bit + low tree bits
pub const SLOT_LEN_MID: usize = 5; // choice0 + choice1 + mid tree bits
pub const SLOT_LEN_HIGH: usize = 6; // choice0 + choice1 + high tree bits
pub const SLOT_DIST_SLOT: usize = 7; // dist slot tree bits
pub const SLOT_DIST_SPECIAL: usize = 8; // reverse-tree special slot bits
pub const SLOT_DIST_DIRECT: usize = 9; // probability-free direct bits
pub const SLOT_DIST_ALIGN: usize = 10; // align reverse tree bits
pub const SLOT_SYM_LITERAL: usize = 11; // literal symbols
pub const SLOT_SYM_MATCH: usize = 12; // simple matches
pub const SLOT_SYM_REP_MATCH: usize = 13; // rep matches
pub const SLOT_SYM_SHORT_REP: usize = 14; // 1-byte short reps
pub const SLOT_SYM_HIGH_LEN: usize = 15; // matches taking the high length tree
pub const SLOT_DICT_LIT_WRITE: usize = 16; // bytes written as literals
pub const SLOT_DICT_MATCH_BYTES: usize = 17; // bytes copied by matched repeat
pub const SLOT_DICT_GET_BYTE: usize = 18; // window lookups (incl. matched-literal probe)
pub const SLOT_HIGH_LEN_PAYLOAD: usize = 19; // bytes produced via high-tree lengths

const SLOTS: usize = 20;

/// Public alias for the counter-array length (in-process cross-checks).
pub const SLOT_COUNT: usize = SLOTS;

static CLASS_TOTALS: [AtomicU64; SLOTS] = [const { AtomicU64::new(0) }; SLOTS];

/// No-op (optimized out) when the `decode-attr` feature is off.
#[inline(always)]
pub fn bump(_slot: usize, _n: u64) {
    #[cfg(feature = "decode-attr")]
    {
        CLASS_TOTALS[_slot].fetch_add(_n, Ordering::Relaxed);
    }
    #[cfg(not(feature = "decode-attr"))]
    {
        let _ = (_slot, _n);
    }
}

// Whitebox taps: one uncontended `fetch_add` per hot-loop hit, each site
// selected at compile time with `--cfg lazippy_tap_<site>`. The added cost
// per hit is (to first order) the same everywhere, so the bench delta vs
// baseline divided by the hit count is a per-class marginal-cost probe.
// Zero instructions when the cfg is not set.
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
pub mod tap {
    use std::sync::atomic::AtomicU64;
    #[cfg(any(lazippy_tap_bits, lazippy_tap_sym, lazippy_tap_push, lazippy_tap_match))]
    use std::sync::atomic::Ordering;

    pub static TAP_BIT_LIT: AtomicU64 = AtomicU64::new(0);
    pub static TAP_SYM: AtomicU64 = AtomicU64::new(0);
    pub static TAP_PUSH: AtomicU64 = AtomicU64::new(0);
    pub static TAP_MATCH: AtomicU64 = AtomicU64::new(0);

    /// Per bit of the normal (non-matched) literal tree walk.
    #[inline(always)]
    pub fn bit_lit() {
        #[cfg(lazippy_tap_bits)]
        TAP_BIT_LIT.fetch_add(1, Ordering::Relaxed);
    }

    /// Per decoded symbol (top of the decode_exact / decode_to_marker loop).
    #[inline(always)]
    pub fn sym() {
        #[cfg(lazippy_tap_sym)]
        TAP_SYM.fetch_add(1, Ordering::Relaxed);
    }

    /// Per literal write into the dictionary (dict.push_literal).
    #[inline(always)]
    pub fn push() {
        #[cfg(lazippy_tap_push)]
        TAP_PUSH.fetch_add(1, Ordering::Relaxed);
    }

    /// Per match symbol (decode_match head — excludes rep matches).
    #[inline(always)]
    pub fn match_path() {
        #[cfg(lazippy_tap_match)]
        TAP_MATCH.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
pub mod tap {
    #[inline(always)]
    pub fn bit_lit() {}
    #[inline(always)]
    pub fn sym() {}
    #[inline(always)]
    pub fn push() {}
    #[inline(always)]
    pub fn match_path() {}
}

const NAMES: [&str; SLOTS] = [
    "is_match decision bit",
    "literal bits (normal)",
    "literal bits (matched)",
    "rep decision bits",
    "len bits (low)",
    "len bits (mid)",
    "len bits (high)",
    "dist slot bits",
    "dist special bits",
    "dist direct bits",
    "dist align bits",
    "symbols: literal",
    "symbols: match",
    "symbols: rep match",
    "symbols: short rep",
    "symbols: high len tree",
    "dict: literal writes",
    "dict: match bytes",
    "dict: get_byte",
    "high-len match bytes",
];

/// Read-and-reset per-class totals, for in-process cross-checks (the
/// `spec_depth` example diffs its own accounting against the engine's).
pub fn snapshot() -> [u64; SLOT_COUNT] {
    let mut out = [0u64; SLOT_COUNT];
    for (o, c) in out.iter_mut().zip(CLASS_TOTALS.iter()) {
        *o = c.swap(0, Ordering::Relaxed);
    }
    out
}

/// Per-class totals for one decode run (called once, after the decode).
pub fn report(total_bytes: u64) {
    let rc_bits = (0..=10)
        .map(|i| CLASS_TOTALS[i].load(Ordering::Relaxed))
        .sum::<u64>();

    eprintln!("── decode attribution (per 64 output bytes) ──");
    eprintln!("{:<28} {:>12} {:>10}", "class", "count", "per 64B");
    for (i, name) in NAMES.iter().enumerate() {
        let n = CLASS_TOTALS[i].load(Ordering::Relaxed);
        if n == 0 {
            continue;
        }
        let per = (n as f64 * 64.0 / total_bytes.max(1) as f64).round() as u64;
        eprintln!("{:<28} {:>12} {:>10}", name, n, per);
    }
    eprintln!("{:<28} {:>12}", "total rc bits", rc_bits);

    // Reset so a second decode in-process reports itself.
    for c in CLASS_TOTALS.iter() {
        c.store(0, Ordering::Relaxed);
    }
}
