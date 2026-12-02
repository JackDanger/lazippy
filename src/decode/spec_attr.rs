//! Speculative multi-bit decode measurement (feature `spec-attr`).
//!
//! Measurement instrument for the `decode-redesign` family's named candidate
//! — speculative multi-bit decode against the current probability row (the
//! arithmetic-coder speculative family from the JPEG2000/JBIG literature).
//!
//! The hooks ride the *normal-literal* tree walk of the production decoder:
//! at walk start they snapshot the frozen probability subtree (nodes
//! `1..=255` of the `0x300` row, exactly the values the walk will read —
//! each node is visited at most once per walk) plus the exact range-coder
//! state; at walk end they get the decoded byte. The walk's true bit
//! sequence is the byte's bits, so everything else is post-processing: no
//! instrumentation inside the range coder, no per-bit production hooks, and
//! zero cost when the feature is off (the hooks compile to empty functions,
//! the established `decode-attr` pattern).
//!
//! Three hypothesis models are replayed per walk (full definitions in
//! `study/decode-redesign-msd.md`):
//!
//! - **(a) static / zero-information hypothesis** — the "whole row equals
//!   the band" guess: every node treated as the mid value (`2048/2 = 1024`),
//!   whose degenerate maximum-likelihood path is the all-zero walk.
//!   Verification is the true-arithmetic replay, so the committed depth is
//!   the literal walk's count of leading zero bits.
//! - **(b) row-informed ML hypothesis** (the candidate's own regime, the
//!   "dot-product" idealization) — the guess walks the frozen row's
//!   maximum-likelihood path: at node `n`, guess `0` iff `probs[n] >= 1024`
//!   (as in the LZMA SDK the stored probability models P(bit = 0), so a
//!   high value pins the bit to 0; ties at exactly 1024 go to 0, the
//!   weakly-wider half). With the replay-identical verify the commit length
//!   is the ML path's match length against the true walk.
//! - **(c) adversarial hypothesis** — divergence at bit 0 by construction
//!   (commit length 0, rollback probability 1). A null control for the
//!   rollback-penalty term, reported as a constant rather than counted.
//!
//! The legality premise the instrument evidences on real data, with its
//! machine-checked form in the tests
//! (`frozen_replay_reproduces_sequential_decode`): while the hypothesis has
//! not yet diverged, replaying the arithmetic with the frozen row reproduces
//! the sequential range-coder decisions bit for bit. The update equations
//! are local to (code, range), the probability the true walk reads at each
//! node equals the frozen snapshot value, and serving the pulled byte only
//! feeds the compare — so a verify-then-commit protocol catches the first
//! hypothesis error exactly at the first mispriced bit, never before,
//! never after.

#![allow(dead_code)]

#[cfg(feature = "spec-attr")]
use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};

const WALK_BITS: usize = 8;
const NODES: usize = 256; // 8-bit tree: node ids 1..=255
const TOP_VALUE: u32 = 0x0100_0000;
const MODEL_TOTAL: u32 = 1 << 11;

/// Probability at or above which the ML guess is the 0 branch (`p` models
/// P(bit = 0); at the mid value the two halves tie and 0 wins the wider,
/// necessarily-at-least-as-large lower interval).
pub const PROB_MID_VALUE: u16 = (MODEL_TOTAL / 2) as u16;

// Commit-length histograms (index = committed bits 0..=8), per model.
static K_STATIC: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];
static K_ML: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];

// Per-level rows (index = walk bit 0..7).
static ML_MATCH: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
static TRUE_ZERO: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
static MARGIN_TIGHT: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
/// Node-probability distribution at the walked nodes, per level (buckets:
/// <256, 256-511, 512-1023, ==1024, 1025-1535, >=1536).
static PROB_BUCKETS: [[AtomicU64; 6]; 8] = [const { [const { AtomicU64::new(0) }; 6] }; 8];

// Decision-band shape: |code_in - bound| / range at steps with observable
// code (buckets: ==0, <0.005, <0.02, <0.1, <0.25, >=0.25).
static MARGIN_BUCKETS: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
static MARGIN_STEPS: AtomicU64 = AtomicU64::new(0);
static MARGIN_SKIPPED: AtomicU64 = AtomicU64::new(0);

// Probability-blind ("mid-band") geometry test at the true state: how often
// `code >= (range >> 11) << 10` disagrees with the true bit — the corruption
// rate a verify that never reads the row would suffer.
static MID_STEPS: AtomicU64 = AtomicU64::new(0);
static MID_MISMATCH: AtomicU64 = AtomicU64::new(0);

// Window and normalization bookkeeping.
static NORMAL_LITERALS: AtomicU64 = AtomicU64::new(0);
static MATCHED_LITERALS: AtomicU64 = AtomicU64::new(0);
static NORM_WINDOWS: AtomicU64 = AtomicU64::new(0);
static NORM_STEPS: AtomicU64 = AtomicU64::new(0);

/// Instrument telemetry: the folded measurement state returned by
/// [`take_snapshot`] (read-and-reset, the `decode-attr` pattern).
#[derive(Default, Clone, Copy, Debug)]
pub struct SpecSnapshot {
    pub k_static: [u64; 9],
    pub k_ml: [u64; 9],
    pub ml_match: [u64; 8],
    pub true_zero: [u64; 8],
    pub margin_tight: [u64; 8],
    pub prob_buckets: [[u64; 6]; 8],
    pub margin_buckets: [u64; 6],
    pub margin_steps: u64,
    pub margin_skipped: u64,
    pub mid_steps: u64,
    pub mid_mismatch: u64,
    pub normal_literals: u64,
    pub matched_literals: u64,
    pub norm_windows: u64,
    pub norm_steps: u64,
}

impl SpecSnapshot {
    /// Committed bits across all walks under model (a).
    pub fn committed_bits_static(&self) -> u64 {
        self.k_static
            .iter()
            .enumerate()
            .map(|(k, n)| (k as u64) * n)
            .sum()
    }

    /// Committed bits across all walks under model (b).
    pub fn committed_bits_ml(&self) -> u64 {
        self.k_ml
            .iter()
            .enumerate()
            .map(|(k, n)| (k as u64) * n)
            .sum()
    }
}

/// Frozen per-walk state captured by [`literal_begin`].
pub struct WalkState {
    /// Tree nodes `1..=255` as of walk start (values the walk will read;
    /// node 0 is unused padding so indices are node ids).
    probs: Box<[u16; NODES]>,
    code: u32,
    range: u32,
}

impl WalkState {
    fn capture(probs: &[u16], code: u32, range: u32) -> Self {
        let mut row = Box::new([0u16; NODES]);
        row[1..NODES].copy_from_slice(&probs[1..NODES]);
        Self {
            probs: row,
            code,
            range,
        }
    }
}

#[cfg(feature = "spec-attr")]
thread_local! {
    static INFLIGHT: RefCell<Option<WalkState>> = const { RefCell::new(None) };
}

/// Hook at normal-literal walk start: snapshot the frozen row and the
/// range-coder state. No-op (optimized out) without the `spec-attr` feature.
#[inline(always)]
pub fn literal_begin(probs: &[u16], code: u32, range: u32) {
    #[cfg(feature = "spec-attr")]
    {
        INFLIGHT.with(|w| {
            *w.borrow_mut() = Some(WalkState::capture(probs, code, range));
        });
    }
    #[cfg(not(feature = "spec-attr"))]
    {
        let _ = (probs, code, range);
    }
}

/// Hook at literal walk end: fold the walk's models into the counters. A
/// call with no in-flight walk is a matched (rep-context) literal walk —
/// counted as such, not replayed (instrument boundary: the matched walk
/// interlaces the match-byte context into the tree, its hypothesis model is
/// a separate exercise).
#[inline(always)]
pub fn literal_end(byte: u8) {
    #[cfg(feature = "spec-attr")]
    {
        let walk = INFLIGHT.with(|w| w.borrow_mut().take());
        match walk {
            Some(walk) => fold(&walk, byte),
            None => {
                MATCHED_LITERALS.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    #[cfg(not(feature = "spec-attr"))]
    {
        let _ = byte;
    }
}

// ── The replayed walk (pure; machine-checked against the real rc) ────────────

/// One replayed range-coder step, mirroring `decode_bit` on the frozen row:
/// the normalization test, the bound, the true decision, and the updates.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    /// Code input to the decision compare, when observable. A normalization
    /// inside the window serves a byte the instrument cannot see, so from
    /// the first in-window pull on this becomes `None` (the range chain
    /// stays exact; only code-side stats drop out).
    pub code: Option<u32>,
    /// Range input to the bound (post-normalization when one fired here).
    pub range: u32,
    /// The decoded bound with the frozen probability.
    pub bound: u32,
    /// Frozen probability the true walk read (as of walk start).
    pub prob: u16,
    /// Tree node id (index into the frozen row).
    pub node: u16,
    /// Whether a byte pull (normalization) happened before this bit.
    pub norm: bool,
}

/// Full replay of one literal walk: the true bit sequence with per-step
/// state, plus the two model commit lengths and per-level flags.
#[derive(Clone, Debug)]
pub struct Replay {
    pub steps: [Step; WALK_BITS],
    /// Model (a) committed depth: leading zero bits of the true walk.
    pub k_static: usize,
    /// Model (b) committed depth: first divergence of the row-ML hypothesis.
    pub k_ml: usize,
    /// Per level: the row-ML guess matched the true bit.
    pub ml_match: [bool; WALK_BITS],
    /// Per level: the true bit is 0.
    pub true_zero: [bool; WALK_BITS],
}

/// Replay one literal walk against the frozen snapshot. The state evolution
/// mirrors `decode_bit` exactly: normalization test first, then bound,
/// decision, and the same updates. The decision sequence is the walk's truth
/// (the walk's bits are the decoded byte's bits), pre-captured, so nothing
/// depends on the pulled bytes; the replayed code that is still observable
/// stays bit-identical to the decoder's, which is the test-asserted form of
/// the replay identity.
pub fn replay(w: &WalkState, byte: u8) -> Replay {
    let mut steps = [Step {
        code: None,
        range: 0,
        bound: 0,
        prob: 0,
        node: 1,
        norm: false,
    }; WALK_BITS];
    let mut ml_match = [false; WALK_BITS];
    let mut true_zero = [false; WALK_BITS];
    let mut k_static = WALK_BITS;
    let mut k_ml = WALK_BITS;

    let mut node: u16 = 1;
    let mut code = w.code;
    let mut range = w.range;
    let mut code_known = true;

    for j in 0..WALK_BITS {
        let bit = (byte >> (7 - j)) & 1;
        let norm = range < TOP_VALUE; // decode_bit's pull/normalize test
        if norm {
            range <<= 8; // push_byte's range shift; the byte itself is opaque
            code_known = false;
        }
        let prob = w.probs[node as usize];
        let bound = (range >> 11) * u32::from(prob);
        let code_in = if code_known { Some(code) } else { None };
        if code_known && bit == 1 {
            code -= bound; // decode_bit's `code -= bound & mask(default)`
        }
        steps[j] = Step {
            code: code_in,
            range,
            bound,
            prob,
            node,
            norm,
        };
        // Model rows. The ML hypothesis is read at the true node while the
        // commit holds, so `h` below is the hypothesis the speculator would
        // have guessed there.
        let h: u8 = if prob >= PROB_MID_VALUE { 0 } else { 1 };
        if h == bit {
            ml_match[j] = true;
        } else if k_ml == WALK_BITS {
            k_ml = j;
        }
        if bit == 0 {
            true_zero[j] = true;
        } else if k_static == WALK_BITS {
            k_static = j;
        }
        // Node advance and range update drive the next step (truth-
        // conditioned; identical to the decoder's evolution).
        node = (node << 1) | u16::from(bit);
        range = if bit == 0 { bound } else { range - bound };
    }
    Replay {
        steps,
        k_static,
        k_ml,
        ml_match,
        true_zero,
    }
}

fn prob_bucket(p: u16) -> usize {
    if p < 256 {
        0
    } else if p < 512 {
        1
    } else if p < 1024 {
        2
    } else if p == PROB_MID_VALUE {
        3
    } else if p < 1536 {
        4
    } else {
        5
    }
}

fn margin_bucket(m: f64) -> usize {
    if m == 0.0 {
        0
    } else if m < 0.005 {
        1
    } else if m < 0.02 {
        2
    } else if m < 0.1 {
        3
    } else if m < 0.25 {
        4
    } else {
        5
    }
}

fn fold(w: &WalkState, byte: u8) {
    let r = replay(w, byte);
    NORMAL_LITERALS.fetch_add(1, Ordering::Relaxed);
    K_STATIC[r.k_static].fetch_add(1, Ordering::Relaxed);
    K_ML[r.k_ml].fetch_add(1, Ordering::Relaxed);
    let mut pulled = false;
    for (j, s) in r.steps.iter().enumerate() {
        if s.norm {
            pulled = true;
            NORM_STEPS.fetch_add(1, Ordering::Relaxed);
        }
        if r.ml_match[j] {
            ML_MATCH[j].fetch_add(1, Ordering::Relaxed);
        }
        if r.true_zero[j] {
            TRUE_ZERO[j].fetch_add(1, Ordering::Relaxed);
        }
        PROB_BUCKETS[j][prob_bucket(s.prob)].fetch_add(1, Ordering::Relaxed);
        let bit_is_1 = !r.true_zero[j];
        match s.code {
            Some(code) => {
                let m = (code as i64 - s.bound as i64).unsigned_abs() as f64 / s.range as f64;
                MARGIN_BUCKETS[margin_bucket(m)].fetch_add(1, Ordering::Relaxed);
                MARGIN_STEPS.fetch_add(1, Ordering::Relaxed);
                if m < 0.02 {
                    MARGIN_TIGHT[j].fetch_add(1, Ordering::Relaxed);
                }
                // Probability-blind geometry test at the true state.
                if (code >= ((s.range >> 11) * u32::from(PROB_MID_VALUE))) != bit_is_1 {
                    MID_MISMATCH.fetch_add(1, Ordering::Relaxed);
                }
                MID_STEPS.fetch_add(1, Ordering::Relaxed);
            }
            None => {
                MARGIN_SKIPPED.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    if pulled {
        NORM_WINDOWS.fetch_add(1, Ordering::Relaxed);
    }
}

/// Read and reset the folded counters (the `decode-attr` pattern: one
/// snapshot after the decode, then zeros for the following run).
pub fn take_snapshot() -> SpecSnapshot {
    fn take(a: &AtomicU64) -> u64 {
        a.swap(0, Ordering::Relaxed)
    }
    fn take_a<const N: usize>(arr: &[AtomicU64; N]) -> [u64; N] {
        let mut out = [0; N];
        for (o, a) in out.iter_mut().zip(arr.iter()) {
            *o = take(a);
        }
        out
    }
    SpecSnapshot {
        k_static: take_a(&K_STATIC),
        k_ml: take_a(&K_ML),
        ml_match: take_a(&ML_MATCH),
        true_zero: take_a(&TRUE_ZERO),
        margin_tight: take_a(&MARGIN_TIGHT),
        prob_buckets: PROB_BUCKETS
            .iter()
            .map(take_a)
            .collect::<Vec<[u64; 6]>>()
            .try_into()
            .unwrap(),
        margin_buckets: take_a(&MARGIN_BUCKETS),
        margin_steps: take(&MARGIN_STEPS),
        margin_skipped: take(&MARGIN_SKIPPED),
        mid_steps: take(&MID_STEPS),
        mid_mismatch: take(&MID_MISMATCH),
        normal_literals: take(&NORMAL_LITERALS),
        matched_literals: take(&MATCHED_LITERALS),
        norm_windows: take(&NORM_WINDOWS),
        norm_steps: take(&NORM_STEPS),
    }
}

#[cfg(all(test, feature = "spec-attr"))]
mod tests {
    use super::*;
    use crate::range_coder::decoder::RangeDecoder;
    use crate::range_coder::encoder::RangeEncoder;

    fn next(state: &mut u64) -> u32 {
        *state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (*state >> 33) as u32
    }

    /// The legality identity, machine-checked on real range-coder streams:
    /// for walks decoded sequentially by the actual `RangeDecoder`, the
    /// frozen-row replay reproduces the same decisions with the same
    /// observable (code, range) at every step — including walks that pull a
    /// byte mid-window — and both model depths agree with independent
    /// recomputations from the frozen row.
    #[test]
    fn frozen_replay_reproduces_sequential_decode() {
        // Script: (frozen row, symbol) pairs encoded as literal-tree walks.
        let mut script: Vec<(Vec<u16>, u8)> = Vec::new();
        let mut enc = RangeEncoder::new();
        let mut state: u64 = 0x1234_5678_9ABC_DEF0;
        for _ in 0..256 {
            let mut row: Vec<u16> = vec![0; NODES];
            for slot in row[1..NODES].iter_mut() {
                *slot = match next(&mut state) % 5 {
                    0 => u32::from(PROB_MID_VALUE),
                    1 => 1800, // 0-heavy: fast normalization on 1-bits
                    2 => 256,  // 1-heavy
                    3 => 2047, // extreme 0-skew
                    _ => 1,    // extreme 1-skew
                } as u16;
            }
            let sym = match next(&mut state) % 6 {
                0 => 0x00,
                1 => 0xFF,
                2 => 0x20,
                _ => next(&mut state) as u8,
            };
            script.push((row.clone(), sym));
            let mut node = 1u32;
            for j in 0..8 {
                let bit = (sym >> (7 - j)) & 1;
                enc.encode_bit(&mut row[node as usize], u32::from(bit));
                node = (node << 1) | u32::from(bit);
            }
        }
        enc.finish();
        let stream = enc.take_output();

        // Pass 1: sequential truth; log the pre-decode_bit state per bit.
        let mut rc = RangeDecoder::new(&stream).unwrap();
        let mut log: Vec<Vec<(u32, u32, u32)>> = Vec::new(); // (code, range, bit)
        for (row, _) in &script {
            let mut row = row.clone();
            let mut node = 1usize;
            let mut steps = Vec::new();
            for _ in 0..8 {
                let pre = (rc.code(), rc.range());
                let bit = rc.decode_bit(&mut row[node]);
                steps.push((pre.0, pre.1, bit));
                node = (node << 1) | bit as usize;
            }
            log.push(steps);
        }

        // Pass 2: the frozen replay — the per-walk start state comes from
        // the sequential pass's pre-bit-0 entry, exactly what the engine's
        // literal_begin hook would read in production (a fresh decoder's
        // initial state would be wrong: it never advances).
        let mut replays = Vec::new();
        for (i, (row, sym)) in script.iter().enumerate() {
            let (start_code, start_range, _) = log[i][0];
            let walk = WalkState {
                probs: {
                    let mut b = Box::new([0u16; NODES]);
                    b.copy_from_slice(row);
                    b
                },
                code: start_code,
                range: start_range,
            };
            let r = replay(&walk, *sym);
            assert_eq!(r.k_static, k_static_expect(*sym));
            assert_eq!(r.k_ml, k_ml_expect(row, *sym));
            for (j, s) in r.steps.iter().enumerate() {
                let (pre_code, pre_range, pre_bit) = log[i][j];
                assert_eq!(
                    s.norm,
                    pre_range < TOP_VALUE,
                    "normalization test diverged at walk {i} step {j}"
                );
                if s.norm {
                    assert_eq!(
                        s.range,
                        pre_range << 8,
                        "replayed normalization differs at walk {i} step {j}"
                    );
                } else {
                    assert_eq!(
                        s.range, pre_range,
                        "replayed range differs at walk {i} step {j}"
                    );
                }
                assert_eq!(
                    s.bound,
                    (s.range >> 11) * u32::from(row[s.node as usize]),
                    "frozen bound differs at walk {i} step {j}"
                );
                // The code drops out of observability exactly from the first
                // in-window pull on; before that it must equal the decoder's.
                assert_eq!(
                    s.code.is_some(),
                    !r.steps[..=j].iter().any(|t| t.norm),
                    "code observability boundary is wrong at walk {i} step {j}"
                );
                if let Some(c) = s.code {
                    assert_eq!(c, pre_code, "replayed code differs at walk {i} step {j}");
                    assert_eq!(
                        (c >= s.bound) as u32,
                        pre_bit,
                        "replayed decision diverged at walk {i} step {j}"
                    );
                }
            }
            replays.push(r);
        }
        // Fixture-quality guards: the script must actually exercise
        // in-window normalization pulls and keep code observable somewhere.
        assert!(
            replays.iter().any(|r| r.steps.iter().any(|s| s.norm)),
            "fixture must exercise a mid-window normalization pull"
        );
        assert!(
            replays
                .iter()
                .any(|r| r.steps.iter().all(|s| s.code.is_some())),
            "fixture must include walks with observable codes throughout"
        );
    }

    /// Independent model-(a) recomputation: leading zero bits.
    fn k_static_expect(sym: u8) -> usize {
        (0..WALK_BITS)
            .take_while(|&j| (sym >> (7 - j)) & 1 == 0)
            .count()
    }

    /// Independent model-(b) recomputation: walk the frozen row, first ML
    /// guess that misses the truth.
    fn k_ml_expect(row: &[u16], sym: u8) -> usize {
        let mut node = 1usize;
        for j in 0..WALK_BITS {
            let h = usize::from(row[node] < PROB_MID_VALUE);
            if h != ((sym >> (7 - j)) & 1) as usize {
                return j;
            }
            node = (node << 1) | ((sym >> (7 - j)) & 1) as usize;
        }
        WALK_BITS
    }

    /// A mid-value row makes the probability-blind mid-band test exact, and
    /// the static zero-hypothesis then commits the byte's leading zeros.
    #[test]
    fn mid_row_makes_the_static_hypotheses_exact() {
        let row = [PROB_MID_VALUE; NODES];
        let walk = WalkState {
            probs: Box::new(row),
            code: 0,
            range: u32::MAX,
        };

        let r = replay(&walk, 0x00);
        assert_eq!(r.k_static, 8);
        assert_eq!(r.k_ml, 8);
        for s in &r.steps {
            assert!(
                !s.norm,
                "a mid row halves range: eight bits stop short of one"
            );
            let d = (s.code.unwrap() >= ((s.range >> 11) * u32::from(PROB_MID_VALUE))) as u32;
            assert_eq!(d, 0, "the mid-band test must equal the true decision here");
        }
    }

    /// Skew decides the ML hypothesis: the first skew-conflicting bit ends
    /// the commitment here without ever leaving the all-zero truth path.
    #[test]
    fn ml_hypothesis_follows_the_row_skew() {
        let mut row = [PROB_MID_VALUE; NODES];
        row[1] = 1800; // node 1: skew far to the 0 side
        row[2] = 512; // node "0 then 0": skew to the 1 side
        let walk = WalkState {
            probs: Box::new(row),
            code: 0,
            range: u32::MAX,
        };
        let r = replay(&walk, 0x00);
        assert_eq!(r.k_ml, 1);
        assert_eq!(r.k_static, 8);
        assert!(r.ml_match[0]);
        assert!(!r.ml_match[1]);
    }

    /// Adversarial shape: divergence at bit 0 is constructible — the
    /// model-(c) null control (rollback fires every time). The synthetic
    /// state is arithmetically consistent (an all-zero byte against
    /// `code = 0`); the 1-skew row simply guesses 1 where the truth is 0.
    #[test]
    fn adversarial_divergence_lands_at_bit_zero() {
        let mut row = [PROB_MID_VALUE; NODES];
        row[1] = 1; // node 1: extreme 1-skew
        let walk = WalkState {
            probs: Box::new(row),
            code: 0,
            range: u32::MAX,
        };
        let r = replay(&walk, 0x00);
        assert_eq!(r.k_ml, 0, "the row's 1-guess misses the true 0 at bit 0");
        assert_eq!(
            r.k_static, 8,
            "the zero-hypothesis gobbles an all-zero byte"
        );
    }

    /// The snapshot folds and resets the counters. Lower-bound assertions
    /// only: the counters are process-global (the `decode-attr` pattern),
    /// so when this battery runs concurrently with the engine decode tests
    /// under the same feature they fold into the same slots — exact
    /// equality is asserted instead by the `spec_depth` example's
    /// differential gate, on a controlled single-process run.
    #[test]
    fn snapshot_histograms_fold_to_the_walk_count() {
        let row = [PROB_MID_VALUE; NODES];
        // Arithmetically consistent synthetic walks: an all-zero byte on
        // code 0, and an all-ones byte on code u32::MAX (bound <= code
        // holds at every mid-row node both ways).
        literal_begin(&row, 0, u32::MAX);
        literal_end(0x00);
        literal_begin(&row, u32::MAX, u32::MAX);
        literal_end(0xFF);
        literal_end(0x00); // no in-flight: a matched walk
        let snap = take_snapshot();
        assert!(snap.k_static.iter().sum::<u64>() >= 2);
        assert!(snap.k_ml.iter().sum::<u64>() >= 2);
        assert!(snap.normal_literals >= 2);
        assert!(snap.matched_literals >= 1);
        assert!(snap.k_static[8] >= 1, "0x00 commits all 8 bits");
        assert!(snap.k_static[0] >= 1, "0xFF diverges at bit 0");
    }
}
