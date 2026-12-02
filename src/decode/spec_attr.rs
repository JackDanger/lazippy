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
//!
//! Reopening condition 1 of receipt #10 additionally names a hypothesis
//! *class* to be measured: probability tables arranged position-major and
//! keyed by the walk's sub-row plus a prev-byte run pattern — under which a
//! literal's probability row could be frozen for a run of consecutive bits.
//! The `H81` block below measures that class on the same instrument
//! principles: the frozen row is read (replay-identical verify, I1 — the
//! probability-blind forms are receipted dead at 20.6% corruption), the
//! hypothetical rows are adapted with the production update equations over
//! the walk stream the production engine actually exercises, and the
//! committed depth per walk is the same leading ML-agreement measure as
//! model (b), read from the hypothetical row. Measurement only: nothing
//! here feeds production decode.

#![allow(dead_code)]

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

// ── H81: reopening condition 1's hypothesis class, measured ──────────────────
//
// Receipt #10 §8 (condition 1) names a hypothesis *class*: probability
// tables arranged position-major and keyed by the walk's sub-row plus a
// prev-byte run pattern — under which a literal's probability row could be
// frozen for a run of consecutive bits with commit depth E[K] ≥ ~4. Two
// arrangements of the class are replayed per normal walk, on the
// instrument's existing principles:
//
// - **H-A, the hypothesis model** (the class with minimal keys): the row
//   slot for walk level `j` is keyed by `(position bucket, prev-byte run
//   class)` — 8 × 5 slots, no sub-row.
// - **H-B, the condition-1 exact spec** ("position-majored tables keyed by
//   the sub-row + a prev-byte run pattern"): the row slot for walk level
//   `j` is keyed by `(position bucket, sub-row, prev-byte run class)` —
//   8 × 8 × 5 slots.
//
// The verify premise is the receipted one — the frozen row is read
// (replay-identical verify, I1; the probability-blind forms stay out,
// receipted dead at 20.6% step corruption) — and the measurement is what
// the named class would commit: per walk, K = the length of the leading
// run where the frozen row's maximum-likelihood path agrees with the true
// bits, the same commit-depth measure as model (b). The hypothetical rows
// adapt with the production update equations as the walk stream passes:
// the walk's visited slots are level-distinct (one per walk bit), each
// adapted exactly once with the true bit, so a slot never updates mid-walk
// and the I1 identity (frozen replay ≡ sequential) carries over to the
// gathered position-major row.
//
// Boundaries, stated honestly: this is a replay experiment over the
// production walk stream, not an alternative format — the parse (hence
// which bytes walk as literals, and in what order/contexts) is the
// production encoder's, and the hypothetical arrangement is simulated on
// the stream it produced. Matched-literal walks are excluded from both
// measurement and adaptation (the instrument's receipted boundary; their
// hypothesis model is reopening condition 2, a separate exercise).

/// The prev-byte run classes: the length of the trailing run of equal
/// bytes ending at the walk's previous byte, classes 1, 2, 3, 4, ≥5.
const H81_RUN_CLASSES: usize = 5;
/// The walk levels: the position buckets.
const H81_LEVELS: usize = WALK_BITS;
/// The production literal sub-coders at the receipted props (`lc = 3`,
/// `lp = 0`): the sub-row key is `prev_byte >> 5` (engine.rs
/// `decode_literal`). Larger-`lc` layouts clamp into these rows.
const H81_SUB_ROWS: usize = 8;

// H81 commit-length histograms (index = committed bits 0..=8), per model.
static H81_K_A: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];
static H81_K_B: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];
// H81 per-level ML-match rows (index = walk bit 0..7), per model.
static H81_A_MATCH: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
static H81_B_MATCH: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
// H81 run-class occupancy over the measured walks (index = class 0..=4).
static H81_CLASS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

/// The hypothetical rows, one gathered row per arrangement; every slot
/// starts at the band mid (the production `PROB_INIT` value).
struct H81Tables {
    /// H-A: `[level][run class]`.
    keyed: [[u16; H81_RUN_CLASSES]; H81_LEVELS],
    /// H-B: `[level][sub-row][run class]`.
    spec: [[[u16; H81_RUN_CLASSES]; H81_SUB_ROWS]; H81_LEVELS],
}

thread_local! {
    static H81: RefCell<H81Tables> = const {
        RefCell::new(H81Tables {
            keyed: [[PROB_MID_VALUE; H81_RUN_CLASSES]; H81_LEVELS],
            spec: [[[PROB_MID_VALUE; H81_RUN_CLASSES]; H81_SUB_ROWS]; H81_LEVELS],
        })
    };
}

/// The prev-byte run class for the H81 row keys: the length of the
/// trailing run of equal bytes ending at the walk's previous byte, capped
/// at 5 (so the class index is `run - 1` in `0..=4`). Reads the decoded
/// stream's tail — the previous byte and every byte before it that equals
/// it — which is the byte-identity context the run-pattern key carries
/// beyond the sub-row's top-lc bits. A stream-start walk (no previous
/// byte) counts as class 0, the same bucket as a non-repeating prev byte.
#[inline(always)]
pub fn run_class_of(stream: &[u8]) -> u8 {
    let n = stream.len();
    if n == 0 {
        return 0;
    }
    let last = stream[n - 1];
    let mut run = 1usize;
    let mut i = n - 1;
    while i > 0 && run < H81_RUN_CLASSES && stream[i - 1] == last {
        run += 1;
        i -= 1;
    }
    (run - 1) as u8
}

/// The production probability-update equations on a single slot: the LZMA
/// SDK's shift-5 rule exactly as `RangeDecoder::decode_bit` applies it
/// (`p += (2048 - p) >> 5` for a 0-bit, `p -= p >> 5` for a 1-bit);
/// asserted against the live coder in the tests.
#[inline(always)]
fn h81_adapt(prob: u16, bit: u8) -> u16 {
    let p = u32::from(prob);
    if bit == 0 {
        (p + ((MODEL_TOTAL - p) >> 5)) as u16
    } else {
        (p - (p >> 5)) as u16
    }
}

/// One walk against the H81 rows: measure both arrangements' commit
/// lengths (first ML disagreement with the true bit sequence) and adapt
/// the visited slots with the true bits — one slot per walk bit, once per
/// visit, so the frozen-row property holds for the walk's own replay.
/// Unconditional (as the counters are): `fold` calls it with the feature
/// on; without the feature it is dead code (`allow(dead_code)` at the top
/// of this module) and the H81 readers are the feature-gated example.
fn h81_walk(
    tables: &mut H81Tables,
    byte: u8,
    sub: usize,
    class: usize,
) -> (usize, usize, [bool; WALK_BITS], [bool; WALK_BITS]) {
    let mut k_a = WALK_BITS;
    let mut k_b = WALK_BITS;
    let mut a_match = [false; WALK_BITS];
    let mut b_match = [false; WALK_BITS];
    for j in 0..H81_LEVELS {
        let bit = (byte >> (7 - j)) & 1;

        // H-A: the hypothesis model's slot.
        let p_a = tables.keyed[j][class];
        let hit_a = (p_a >= PROB_MID_VALUE) == (bit == 0);
        a_match[j] = hit_a;
        if !hit_a && k_a == WALK_BITS {
            k_a = j;
        }
        tables.keyed[j][class] = h81_adapt(p_a, bit);

        // H-B: the exact spec's slot.
        let p_b = tables.spec[j][sub][class];
        let hit_b = (p_b >= PROB_MID_VALUE) == (bit == 0);
        b_match[j] = hit_b;
        if !hit_b && k_b == WALK_BITS {
            k_b = j;
        }
        tables.spec[j][sub][class] = h81_adapt(p_b, bit);
    }
    (k_a, k_b, a_match, b_match)
}

/// H81 measurement state (read-and-reset, the [`take_snapshot`] pattern).
#[derive(Default, Clone, Copy, Debug)]
pub struct H81Snapshot {
    pub k_a: [u64; 9],
    pub k_b: [u64; 9],
    pub a_match: [u64; 8],
    pub b_match: [u64; 8],
    /// Run-class occupancy over the measured walks (index = class 0..=4).
    pub class_of: [u64; 5],
}

/// Reset the hypothetical rows and counters: the rows re-adapt from the
/// band mid exactly once per measured body. Call before the decode whose
/// walks are to be measured; read after with [`h81_take_snapshot`].
pub fn h81_reset() {
    H81.with(|t| {
        let mut t = t.borrow_mut();
        for row in t.keyed.iter_mut() {
            row.fill(PROB_MID_VALUE);
        }
        for row in t.spec.iter_mut().flatten() {
            row.fill(PROB_MID_VALUE);
        }
    });
    for c in H81_K_A
        .iter()
        .chain(H81_K_B.iter())
        .chain(H81_A_MATCH.iter())
        .chain(H81_B_MATCH.iter())
        .chain(H81_CLASS.iter())
    {
        c.store(0, Ordering::Relaxed);
    }
}

/// Read and reset the H81 counters.
pub fn h81_take_snapshot() -> H81Snapshot {
    fn take<const N: usize>(arr: &[AtomicU64; N]) -> [u64; N] {
        std::array::from_fn(|i| arr[i].swap(0, Ordering::Relaxed))
    }
    H81Snapshot {
        k_a: take(&H81_K_A),
        k_b: take(&H81_K_B),
        a_match: take(&H81_A_MATCH),
        b_match: take(&H81_B_MATCH),
        class_of: take(&H81_CLASS),
    }
}

// ── C2: reopening condition 2's hypothesis lane, measured ────────────────────
//
// Receipt #10 §8 (condition 2) names the matched-literal lane: "a
// matched-literal hypothesis model covering its census share (9.0% of rc
// bits; 56–92% of walks where it is the dominant lane)". The walk the engine
// runs there (`decode_literal`'s `in_literal_state == false` branch) reuses
// the same `0x300` probability row the normal-literal walks read (the row's
// content is the same sub-row table, selected by the previous byte exactly
// as for normal literals), but indexes it match-biased: while the walk's
// bits still agree with the leading-run byte — the `dict.get_byte(reps[0])`
// probe read *before* the walk (decode-time dictionary state, not a
// hypothesis) — level `j` reads the slot `0x100 + 0x100·m_j + symbol_j`
// keyed by the run byte's bit `m_j`; after the first divergent bit the walk
// falls onto the normal tree slots `symbol_j` (the lower half the
// normal-lane walk would visit at the same levels) for the remainder. Both
// node chains visit each node at most once per walk, so the I1 frozen
// replay identity carries over verbatim (receipt #10 §3 already granted
// this lane "yes within the walk (I1 holds: node ids stay distinct)").
//
// The models replayed are the normal-lane pair, on the matched walk's own
// frozen row snapshot: row-ML (replay-identical verify, guess 0 iff
// `p >= 1024` at the true node) and the static zero-information form
// (all-mid degeneration; commit = the walk's leading zero bits — shaped by
// the byte alone, unchanged by the lane). Measurement only: feature-gated,
// nothing here feeds production decode; the verify is I1 per walk,
// machine-checked against the live `RangeDecoder` by the instrument's test.
//
// The leading run's own divergence profile is counted per level
// (`agree`: the walk's bit equals the run byte's bit) plus the leading
// agreement length (`lead`, the level at which the walk leaves the biased
// lanes) — the condition-2 receipt's "the leading run dominates as the
// divergence source" statistic: the biased-slot regime ends exactly where
// the new byte stops copying the run.

const C2_NODES: usize = 0x300; // the full literal row: normal nodes 1..=255, match-biased 0x100..0x2FF

// C2 commit-length histograms (index = committed bits 0..=8), per model.
static C2_K_ML: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];
static C2_K_STAT: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];
// Per-level rows (index = walk bit 0..7).
static C2_ML_MATCH: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
static C2_AGREE: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
// Leading agreement length histogram (index = level where the walk first
// disagrees with the run byte, 0..=8; 8 = the byte copies the run exactly).
static C2_LEAD: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];

/// Frozen matched-walk state captured by [`matched_begin`]: the full row
/// (both node halves) and the range-coder state at walk start, plus the
/// leading-run byte the walk is biased against.
pub struct MatchedWalkState {
    probs: Box<[u16; C2_NODES]>,
    code: u32,
    range: u32,
    match_byte: u8,
}

impl MatchedWalkState {
    fn capture(probs: &[u16], code: u32, range: u32, match_byte: u32) -> Self {
        let mut row = Box::new([0u16; C2_NODES]);
        row.copy_from_slice(&probs[..C2_NODES]);
        Self {
            probs: row,
            code,
            range,
            match_byte: match_byte as u8,
        }
    }
}

#[cfg(feature = "spec-attr")]
thread_local! {
    static INFLIGHT_MATCHED: RefCell<Option<MatchedWalkState>> = const {
        RefCell::new(None)
    };
}

/// Hook at matched-literal walk start: snapshot the frozen row (the full
/// `0x300` row — the walk reads both node halves) and the range-coder
/// state, plus the leading-run byte the engine probes at `reps[0]` before
/// the walk. No-op (optimized out) without the `spec-attr` feature.
#[inline(always)]
pub fn matched_begin(probs: &[u16], code: u32, range: u32, match_byte: u32) {
    #[cfg(feature = "spec-attr")]
    {
        INFLIGHT_MATCHED.with(|w| {
            *w.borrow_mut() = Some(MatchedWalkState::capture(probs, code, range, match_byte));
        });
    }
    #[cfg(not(feature = "spec-attr"))]
    {
        let _ = (probs, code, range, match_byte);
    }
}

/// Instrument telemetry for the matched lane (read-and-reset, the
/// [`take_snapshot`] pattern).
#[derive(Default, Clone, Copy, Debug)]
pub struct C2Snapshot {
    pub k_ml: [u64; 9],
    pub k_stat: [u64; 9],
    /// Per level: the row-ML guess matched the true bit (index = walk bit 0..7).
    pub ml_match: [u64; 8],
    /// Per level: the walk's bit equals the leading-run byte's bit.
    pub agree: [u64; 8],
    /// Leading agreement length histogram (index 0..=8; 8 = byte == run byte).
    pub lead: [u64; 9],
}

/// Reset the matched-lane counters (and drop any stale in-flight walk):
/// call before the decode whose matched walks are to be measured; read
/// after with [`c2_take_snapshot`].
pub fn c2_reset() {
    #[cfg(feature = "spec-attr")]
    INFLIGHT_MATCHED.with(|w| *w.borrow_mut() = None);
    for c in C2_K_ML
        .iter()
        .chain(C2_K_STAT.iter())
        .chain(C2_ML_MATCH.iter())
        .chain(C2_AGREE.iter())
        .chain(C2_LEAD.iter())
    {
        c.store(0, Ordering::Relaxed);
    }
}

/// Read and reset the matched-lane counters.
pub fn c2_take_snapshot() -> C2Snapshot {
    #[cfg(feature = "spec-attr")]
    INFLIGHT_MATCHED.with(|w| *w.borrow_mut() = None);
    fn take<const N: usize>(arr: &[AtomicU64; N]) -> [u64; N] {
        std::array::from_fn(|i| arr[i].swap(0, Ordering::Relaxed))
    }
    C2Snapshot {
        k_ml: take(&C2_K_ML),
        k_stat: take(&C2_K_STAT),
        ml_match: take(&C2_ML_MATCH),
        agree: take(&C2_AGREE),
        lead: take(&C2_LEAD),
    }
}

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
    /// The walk's sub-row key (engine `decode_literal`'s sub-coder index)
    /// and prev-byte run class — the H81 row keys' key fields, clamped
    /// into the H81 rows' dimensions (the receipted props keep both keys
    /// exact: 8 sub-rows at lc=3, 5 run classes).
    sub: usize,
    run: usize,
}

impl WalkState {
    fn capture(probs: &[u16], code: u32, range: u32, sub: usize, run: usize) -> Self {
        let mut row = Box::new([0u16; NODES]);
        row[1..NODES].copy_from_slice(&probs[1..NODES]);
        Self {
            probs: row,
            code,
            range,
            sub: sub.min(H81_SUB_ROWS - 1),
            run: run.min(H81_RUN_CLASSES - 1),
        }
    }
}

#[cfg(feature = "spec-attr")]
thread_local! {
    static INFLIGHT: RefCell<Option<WalkState>> = const { RefCell::new(None) };
}

/// Hook at normal-literal walk start: snapshot the frozen row and the
/// range-coder state, plus the H81 row keys (the sub-coder index and the
/// prev-byte run class of the walk about to run — both already computed
/// by the caller). No-op (optimized out) without the `spec-attr` feature.
#[inline(always)]
pub fn literal_begin(probs: &[u16], code: u32, range: u32, sub: usize, run_class: u8) {
    #[cfg(feature = "spec-attr")]
    {
        INFLIGHT.with(|w| {
            *w.borrow_mut() = Some(WalkState::capture(
                probs,
                code,
                range,
                sub,
                usize::from(run_class),
            ));
        });
    }
    #[cfg(not(feature = "spec-attr"))]
    {
        let _ = (probs, code, range, sub, run_class);
    }
}

/// Hook at literal walk end: fold the walk's models into the counters. A
/// call with no in-flight *normal* walk is a matched (rep-context) literal
/// walk: counted as such, and replayed against the row state its
/// [`matched_begin`] snapshot froze when the C2 instrument hooked it (the
/// condition-2 matched-lane measurement — without that hook, only the
/// count stands).
#[inline(always)]
pub fn literal_end(byte: u8) {
    #[cfg(feature = "spec-attr")]
    {
        let walk = INFLIGHT.with(|w| w.borrow_mut().take());
        match walk {
            Some(walk) => fold(&walk, byte),
            None => {
                MATCHED_LITERALS.fetch_add(1, Ordering::Relaxed);
                let matched = INFLIGHT_MATCHED.with(|w| w.borrow_mut().take());
                if let Some(walk) = matched {
                    fold_matched(&walk, byte);
                }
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

/// Full replay of one matched-literal walk: the true bit sequence with
/// per-step state plus the two model commit depths and per-level flags,
/// walking the engine's match-biased node chain over the frozen full row
/// (see the C2 block above for the chain's definition; the state evolution
/// mirrors `decode_bit` exactly as in [`replay`]).
#[derive(Clone, Debug)]
pub struct MatchedReplay {
    pub steps: [Step; WALK_BITS],
    /// Model (b) committed depth: first divergence of the row-ML hypothesis.
    pub k_ml: usize,
    /// Model (a) committed depth: leading zero bits of the true walk.
    pub k_stat: usize,
    /// Per level: the row-ML guess matched the true bit.
    pub ml_match: [bool; WALK_BITS],
}

/// Replay one matched walk against the frozen full-row snapshot. The node
/// chain and the (code, range) evolution mirror `decode_literal`'s matched
/// branch exactly: `match_byte` shifts a level ahead, `match_bit` is gated
/// by the still-agreeing `offset`, and the walk falls to the normal-tree
/// node ids from the first divergent bit on. Each visited node is distinct,
/// so the frozen row supplies every probability the walk reads (I1).
pub fn matched_replay(w: &MatchedWalkState, byte: u8) -> MatchedReplay {
    let mut steps = [Step {
        code: None,
        range: 0,
        bound: 0,
        prob: 0,
        node: 1,
        norm: false,
    }; WALK_BITS];
    let mut ml_match = [false; WALK_BITS];
    let mut k_ml = WALK_BITS;
    let mut k_stat = WALK_BITS;

    let mut symbol: u32 = 1;
    let mut offset: u32 = 0x100;
    let mut match_byte = u32::from(w.match_byte);
    let mut code = w.code;
    let mut range = w.range;
    let mut code_known = true;

    for j in 0..WALK_BITS {
        let bit = u32::from((byte >> (7 - j)) & 1);
        let norm = range < TOP_VALUE; // decode_bit's pull/normalize test
        if norm {
            range <<= 8; // push_byte's range shift; the byte itself is opaque
            code_known = false;
        }
        match_byte <<= 1;
        let match_bit = match_byte & offset;
        let node = (offset + match_bit + symbol) as usize;
        let prob = w.probs[node];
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
            node: node as u16,
            norm,
        };
        // The ML hypothesis is read at the true node while the commit holds.
        let h: u8 = if prob >= PROB_MID_VALUE { 0 } else { 1 };
        if h as u32 == bit {
            ml_match[j] = true;
        } else if k_ml == WALK_BITS {
            k_ml = j;
        }
        if bit == 1 && k_stat == WALK_BITS {
            k_stat = j;
        }
        // Node advance, offset decay and range update drive the next step
        // (truth-conditioned; identical to the engine's matched branch).
        offset &= 0u32.wrapping_sub(bit) ^ !match_bit;
        symbol = (symbol << 1) | bit;
        range = if bit == 0 { bound } else { range - bound };
    }
    MatchedReplay {
        steps,
        k_ml,
        k_stat,
        ml_match,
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

    // H81: the position-majored hypothesis-class rows ride every normal
    // walk (state reset per measured member via `h81_reset`, read via
    // `h81_take_snapshot` — the same read-and-reset pattern).
    H81.with(|t| {
        let (k_a, k_b, a_match, b_match) = h81_walk(&mut t.borrow_mut(), byte, w.sub, w.run);
        H81_K_A[k_a].fetch_add(1, Ordering::Relaxed);
        H81_K_B[k_b].fetch_add(1, Ordering::Relaxed);
        H81_CLASS[w.run].fetch_add(1, Ordering::Relaxed);
        for (j, hit) in a_match.iter().enumerate() {
            if *hit {
                H81_A_MATCH[j].fetch_add(1, Ordering::Relaxed);
            }
        }
        for (j, hit) in b_match.iter().enumerate() {
            if *hit {
                H81_B_MATCH[j].fetch_add(1, Ordering::Relaxed);
            }
        }
    });
}

/// The matched-lane fold (condition 2): replay the walk against its frozen
/// full-row snapshot and count the row-ML / static commit depths plus the
/// leading-run agreement profile. Rides the same read-and-reset pattern as
/// the H81 rows (`c2_reset` per measured body, `c2_take_snapshot` after).
fn fold_matched(w: &MatchedWalkState, byte: u8) {
    let r = matched_replay(w, byte);
    C2_K_ML[r.k_ml].fetch_add(1, Ordering::Relaxed);
    C2_K_STAT[r.k_stat].fetch_add(1, Ordering::Relaxed);
    let mb = u32::from(w.match_byte);
    let mut lead = WALK_BITS;
    for (j, hit) in r.ml_match.iter().enumerate() {
        if *hit {
            C2_ML_MATCH[j].fetch_add(1, Ordering::Relaxed);
        }
        let run_bit = (mb >> (7 - j)) & 1;
        let walk_bit = u32::from((byte >> (7 - j)) & 1);
        if run_bit == walk_bit {
            C2_AGREE[j].fetch_add(1, Ordering::Relaxed);
        } else if lead == WALK_BITS {
            lead = j;
        }
    }
    C2_LEAD[lead].fetch_add(1, Ordering::Relaxed);
}

// ── C3: reopening condition 3's match-path tree class, measured ──────────────
//
// Receipt #10 §8 (condition 3) names the last unmeasured class of the
// family's window: "an explicit extension of the legality matrix to the
// rep/len/dist trees (~34% of census rc bits) with the same I1/I2
// discipline". Receipt #12 handed the family off with both literal lanes
// measured (pooled 2.09 over 56.7% of rc bits) and this class open. The
// `C3` block below gives the match-path walks the same instrument the
// literal walks have: at every match-path tree walk the production engine
// now snapshots the frozen row (the tree's probability slice, whose nodes
// the walk reads — each node at most once per walk, exactly the I1
// premise) plus the range-coder state; at walk end it folds the true
// symbol through the row-ML / static model pair, replay-identically
// (`match_tree_replay`, the state-evolution mirror of `decode_bit`).
//
// The classes are the production walk units of the match path — one
// measurement per *tree walk*, receiving K = row-ML leading-agreement
// length (0..=n, the walk's decoded-bit width n):
//
// - `is_match` (1-bit decision):  K ∈ 0..=1, n = 1  (slot `SLOT_IS_MATCH`)
// - rep-decision chain (is_rep / is_rep0 / is_rep0_long / is_rep1 /
//   is_rep2): 1-bit decisions each, pooled (slot `SLOT_REP_DECISION`)
// - `len` choice[0] / choice[1]: 1-bit decisions; the low (3-bit), mid
//   (3-bit) and high (8-bit) alphabets: forward bit trees
// - `dist` slot tree (6-bit, forward), special footers (reverse trees,
//   1..=5 bits), align footer (4-bit reverse tree)
//
// Out of family (receipted, not measured here): the direct-distance bits —
// `decode_direct_bits` carries no probability row at all (they are the
// batched asm'd family of the asm-lane receipt; nothing to freeze, K
// undefined).
//
// Boundaries stated honestly: the window unit is one tree walk. An
// in-fork-chain window spanning two adjacent trees (e.g. is_match →
// is_rep, both read at the same `state` before any update) would need the
// hypothesis to model the branch BETWEEN the trees (its outcome selects
// which node chain comes next) — the same "row selection is
// data-dependent" shape I3 keeps out of the family one level of fork
// deeper. This instrument does not credit such spans, so the pooled
// arithmetic reads are the conservative (the mass is not granted any
// cross-tree depth); a condition-3 GO would have to carry that legality
// question itself. Measurement only: feature-gated, nothing here feeds
// production decode.

const C3_CLASSES: usize = 10;

/// The literal-vs-match decision bit (`is_match[state][pos_state]`).
pub const C3_IS_MATCH: usize = 0;
/// The rep-decision chain (`is_rep`/`is_rep0`/`is_rep0_long`/`is_rep1`/
/// `is_rep2`), the attr receipt's `SLOT_REP_DECISION` class.
pub const C3_REP_DECISION: usize = 1;
/// The length coder's first choice bit.
pub const C3_LEN_CHOICE0: usize = 2;
/// The length coder's second choice bit (only read on choice0 = 1).
pub const C3_LEN_CHOICE1: usize = 3;
/// The 3-bit low length alphabet tree.
pub const C3_LEN_LOW: usize = 4;
/// The 3-bit mid length alphabet tree.
pub const C3_LEN_MID: usize = 5;
/// The 8-bit high length alphabet tree.
pub const C3_LEN_HIGH: usize = 6;
/// The 6-bit distance slot tree.
pub const C3_DIST_SLOT: usize = 7;
/// The distance special footers: reverse trees of 1..=5 bits.
pub const C3_DIST_SPECIAL: usize = 8;
/// The 4-bit align footer (reverse tree).
pub const C3_DIST_ALIGN: usize = 9;

// C3 commit-length histograms (index = committed bits 0..=8; class-width
// maxima are 1,1,1,1,3,3,8,6,5,4 — the upper cells stay zero per class).
// Row-ML per class + the static zero-info degenerate pair.
static C3_WALKS: [AtomicU64; C3_CLASSES] = [const { AtomicU64::new(0) }; C3_CLASSES];
static C3_BITS: [AtomicU64; C3_CLASSES] = [const { AtomicU64::new(0) }; C3_CLASSES];
static C3_K_ML: [[AtomicU64; 9]; C3_CLASSES] =
    [const { [const { AtomicU64::new(0) }; 9] }; C3_CLASSES];
static C3_K_STAT: [[AtomicU64; 9]; C3_CLASSES] =
    [const { [const { AtomicU64::new(0) }; 9] }; C3_CLASSES];
// Per-level ML-match rows (index = walk bit; the class's own width caps it).
static C3_ML_MATCH: [[AtomicU64; 8]; C3_CLASSES] =
    [const { [const { AtomicU64::new(0) }; 8] }; C3_CLASSES];

/// Frozen match-path tree walk state captured by [`tree_begin`] /
/// [`bit_begin`]: the tree's probability slice (index = node id, `0`
/// unused padding for bit walks), the range-coder state at walk start, and
/// the walk's decoded-bit width + bit order.
pub struct MatchTreeWalkState {
    class: usize,
    /// The walk's decoded-bit width (`n`): 1 for the decision bits, 3/3/8
    /// for the length alphabets, 6 for the slot tree, 1..=5 for the
    /// special footers, 4 for align.
    bits: usize,
    /// Reverse-tree bit order: true when the walk maps walk bit `j` to
    /// symbol bit `j` (`decode_reverse_bit_tree`), false for forward
    /// trees (bit `n − 1 − j`, `decode_bit_tree`).
    reverse: bool,
    probs: Box<[u16]>,
    code: u32,
    range: u32,
}

impl MatchTreeWalkState {
    fn capture(
        class: usize,
        probs: &[u16],
        bits: usize,
        reverse: bool,
        code: u32,
        range: u32,
    ) -> Self {
        Self {
            class,
            bits,
            reverse,
            probs: probs.to_vec().into_boxed_slice(),
            code,
            range,
        }
    }
}

#[cfg(feature = "spec-attr")]
thread_local! {
    static INFLIGHT_TREE: RefCell<Option<MatchTreeWalkState>> = const {
        RefCell::new(None)
    };
}

/// Hook at a 1-bit decision walk start (a tree walk of width `n = 1` whose
/// row is the single probability slot the walk will read). No-op
/// (optimized out) without the `spec-attr` feature.
#[inline(always)]
pub fn bit_begin(class: usize, prob: u16, code: u32, range: u32) {
    #[cfg(feature = "spec-attr")]
    {
        INFLIGHT_TREE.with(|w| {
            *w.borrow_mut() = Some(MatchTreeWalkState::capture(
                class,
                &[0, prob],
                1,
                false,
                code,
                range,
            ));
        });
    }
    #[cfg(not(feature = "spec-attr"))]
    {
        let _ = (class, prob, code, range);
    }
}

/// Hook at a multi-bit tree walk start: snapshot the frozen tree row (the
/// probability slice the walk will read) and the range-coder state. No-op
/// without the feature.
#[inline(always)]
pub fn tree_begin(class: usize, probs: &[u16], reverse: bool, code: u32, range: u32) {
    #[cfg(feature = "spec-attr")]
    {
        debug_assert!(
            probs.len().is_power_of_two() && probs.len() >= 2,
            "tree rows are power-of-two wide"
        );
        let bits = log2_exact(probs.len());
        INFLIGHT_TREE.with(|w| {
            *w.borrow_mut() = Some(MatchTreeWalkState::capture(
                class, probs, bits, reverse, code, range,
            ));
        });
    }
    #[cfg(not(feature = "spec-attr"))]
    {
        let _ = (class, probs, reverse, code, range);
    }
}

/// Exact log2 of a power of two (the tree-row width → decoded-bit width):
/// for `n = 1 << k` the log2 is k, exactly `n`'s trailing-zero count.
#[cfg(feature = "spec-attr")]
fn log2_exact(n: usize) -> usize {
    let log = n.trailing_zeros() as usize;
    debug_assert_eq!(1usize << log, n, "tree rows are power-of-two wide");
    log
}

/// Hook at a 1-bit decision walk end: the true bit. Rides the same
/// read-and-reset pattern as the other instrument hooks; folds the
/// matching [`bit_begin`] snapshot. No-op without the feature.
#[inline(always)]
pub fn bit_end(bit: u32) {
    #[cfg(feature = "spec-attr")]
    {
        tree_end(bit);
    }
    #[cfg(not(feature = "spec-attr"))]
    {
        let _ = bit;
    }
}

/// Hook at a tree walk end: the decoded symbol (`decode_bit_tree`'s
/// returned value, `decode_reverse_bit_tree`'s result, or the 1-bit
/// decision's bit). Folds the matching begin-snapshot through the
/// replay-identical measurement. No-op without the feature.
#[inline(always)]
pub fn tree_end(value: u32) {
    #[cfg(feature = "spec-attr")]
    {
        let walk = INFLIGHT_TREE.with(|w| w.borrow_mut().take());
        if let Some(walk) = walk {
            c3_fold(&walk, value);
        }
    }
    #[cfg(not(feature = "spec-attr"))]
    {
        let _ = value;
    }
}

/// Full replay of one match-path tree walk: the true walk bits with
/// per-step state plus the two commit depths and per-level flags. The
/// state evolution mirrors `decode_bit` exactly (see [`replay`]); the bit
/// sequence is the tree walk's truth (its node chain is fixed by the
/// decoded symbol), pre-captured, so nothing depends on the pulled bytes.
///
/// Legality (I1, receipt-#10 wording extended one class over): each node
/// of the tree is visited at most once per walk, so the row frozen at walk
/// start supplies every probability the walk reads, and the frozen replay
/// reproduces the sequential decisions bit for bit — machine-checked
/// against the live `RangeDecoder` by the instrument's test.
#[derive(Clone, Debug)]
pub struct MatchTreeReplay {
    /// Per walk bit (`0..bits`); only the first `bits` steps stand.
    pub steps: [Step; WALK_BITS],
    /// The walk's decoded-bit width (`n`).
    pub bits: usize,
    /// Row-ML committed depth: first divergence of the frozen-row ML
    /// hypothesis (WALK_BITS = full commit).
    pub k_ml: usize,
    /// Static zero-info committed depth: leading zero bits of the walk.
    pub k_stat: usize,
    /// Per walk bit: the row-ML guess matched the true bit.
    pub ml_match: [bool; WALK_BITS],
}

pub fn match_tree_replay(w: &MatchTreeWalkState, value: u32) -> MatchTreeReplay {
    let mut steps = [Step {
        code: None,
        range: 0,
        bound: 0,
        prob: 0,
        node: 1,
        norm: false,
    }; WALK_BITS];
    let mut ml_match = [false; WALK_BITS];
    let mut k_ml = WALK_BITS;
    let mut k_stat = WALK_BITS;

    let mut node: u16 = 1;
    let mut code = w.code;
    let mut range = w.range;
    let mut code_known = true;

    for j in 0..w.bits {
        let bit = if w.reverse {
            (value >> j) & 1
        } else {
            (value >> (w.bits - 1 - j)) & 1
        };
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
        // The ML hypothesis is read at the true node while the commit
        // holds, so the guess below is the hypothesis the speculator
        // would have guessed there (the receipted model-(b) form).
        let hit = (prob >= PROB_MID_VALUE) == (bit == 0);
        if hit {
            ml_match[j] = true;
        } else if k_ml == WALK_BITS {
            k_ml = j;
        }
        // The static zero-information model degenerates to the all-mid
        // row: its commit length is the walk's leading zero bits.
        if bit == 0 {
            // the leading zero run continues
        } else if k_stat == WALK_BITS {
            k_stat = j;
        }
        // Node advance and range update drive the next step (truth-
        // conditioned; identical to the decoder's evolution).
        node = (node << 1) | bit as u16;
        range = if bit == 0 { bound } else { range - bound };
    }
    // Full-commit sentinel: WALK_BITS is the not-yet-diverged marker;
    // a walk narrower than 8 bits commits at most its own width.
    if k_ml == WALK_BITS {
        k_ml = w.bits;
    }
    if k_stat == WALK_BITS {
        k_stat = w.bits;
    }
    MatchTreeReplay {
        steps,
        bits: w.bits,
        k_ml,
        k_stat,
        ml_match,
    }
}

/// Placeholder no-op kept only to document that the static model's commit
/// length is the walk's leading zero bits (its first 1-bit) — see the
/// `k_stat` bookkeeping above; nothing to compute here.
fn k_stat_record() {}

/// The C3 fold: replay the walk against its frozen tree snapshot and count
/// the row-ML / static commit depths plus the per-level ML-match profile
/// and the walk's own decoded-bit mass (the class's weight-map cell).
fn c3_fold(w: &MatchTreeWalkState, value: u32) {
    let r = match_tree_replay(w, value);
    C3_WALKS[w.class].fetch_add(1, Ordering::Relaxed);
    C3_BITS[w.class].fetch_add(r.bits as u64, Ordering::Relaxed);
    C3_K_ML[w.class][r.k_ml].fetch_add(1, Ordering::Relaxed);
    C3_K_STAT[w.class][r.k_stat].fetch_add(1, Ordering::Relaxed);
    for j in 0..r.bits {
        if r.ml_match[j] {
            C3_ML_MATCH[w.class][j].fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Instrument telemetry for the match-path tree classes (read-and-reset,
/// the [`take_snapshot`] pattern).
#[derive(Default, Clone, Copy, Debug)]
pub struct C3Snapshot {
    /// Walks per class (the fold's `tree_end` unit).
    pub walks: [u64; C3_CLASSES],
    /// Decoded bits per class (Σ walks × the class's per-walk width).
    pub bits: [u64; C3_CLASSES],
    /// Row-ML commit-depth histograms per class (index = K; upper cells
    /// beyond a class's width stand zero).
    pub k_ml: [[u64; 9]; C3_CLASSES],
    /// Static zero-info commit-depth histograms per class.
    pub k_stat: [[u64; 9]; C3_CLASSES],
    /// Per-level ML-match rows per class (index = walk bit).
    pub ml_match: [[u64; 8]; C3_CLASSES],
}

/// Class count for the snapshot cross-checks (public: the example asserts
/// against the `decode-attr` slots with these dimensions).
pub const C3_CLASS_COUNT: usize = C3_CLASSES;

/// Reset the match-path tree counters (and drop any stale in-flight walk):
/// call before the decode whose tree walks are to be measured; read after
/// with [`c3_take_snapshot`].
pub fn c3_reset() {
    #[cfg(feature = "spec-attr")]
    INFLIGHT_TREE.with(|w| *w.borrow_mut() = None);
    for c in C3_WALKS
        .iter()
        .chain(C3_BITS.iter())
        .chain(C3_K_ML.iter().flatten())
        .chain(C3_K_STAT.iter().flatten())
        .chain(C3_ML_MATCH.iter().flatten())
    {
        c.store(0, Ordering::Relaxed);
    }
}

/// Read and reset the match-path tree counters.
pub fn c3_take_snapshot() -> C3Snapshot {
    #[cfg(feature = "spec-attr")]
    INFLIGHT_TREE.with(|w| *w.borrow_mut() = None);
    fn take<const N: usize>(arr: &[AtomicU64; N]) -> [u64; N] {
        std::array::from_fn(|i| arr[i].swap(0, Ordering::Relaxed))
    }
    C3Snapshot {
        walks: take(&C3_WALKS),
        bits: take(&C3_BITS),
        k_ml: C3_K_ML
            .iter()
            .map(take)
            .collect::<Vec<[u64; 9]>>()
            .try_into()
            .unwrap(),
        k_stat: C3_K_STAT
            .iter()
            .map(take)
            .collect::<Vec<[u64; 9]>>()
            .try_into()
            .unwrap(),
        ml_match: C3_ML_MATCH
            .iter()
            .map(take)
            .collect::<Vec<[u64; 8]>>()
            .try_into()
            .unwrap(),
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
                sub: 0,
                run: 0,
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
            sub: 0,
            run: 0,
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
            sub: 0,
            run: 0,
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
            sub: 0,
            run: 0,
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
        literal_begin(&row, 0, u32::MAX, 0, 0);
        literal_end(0x00);
        literal_begin(&row, u32::MAX, u32::MAX, 0, 0);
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

    /// The H81 rows adapt with the production update equations, asserted
    /// against the live coder: decode each bit through a real
    /// `RangeDecoder` (over the same initial values the encoder used) and
    /// require the resulting slot to equal `h81_adapt` on the pre-step
    /// value.
    #[test]
    fn h81_adaptation_matches_the_live_coder() {
        // Script: a random row that starts every walk fresh + random bit
        // sequences, encoded and decoded on the same initial values.
        let mut state: u64 = 0xBEAD_DEED_CAFE_F00D;
        let start = {
            let mut row = [0u16; NODES];
            for slot in row[1..NODES].iter_mut() {
                *slot = match next(&mut state) % 7 {
                    0 => PROB_MID_VALUE,
                    1 => 1800, // 0-heavy
                    2 => 256,  // 1-heavy
                    3 => 2047, // extreme 0-skew
                    4 => 1,    // extreme 1-skew
                    5 | 6 => (next(&mut state) % 2048) as u16,
                    _ => unreachable!(),
                };
            }
            row
        };

        // Pass 1: eight 8-bit walks (each resetting to node 1, a literal
        // walk's shape) encoded through the scripted row; the encoder-side
        // row adapts on every `encode_bit`.
        let mut row = start;
        let mut enc = RangeEncoder::new();
        let mut bits: Vec<u32> = Vec::new();
        let mut node = 1usize;
        for _ in 0..64 {
            let bit = next(&mut state) & 1;
            bits.push(bit);
            enc.encode_bit(&mut row[node], bit);
            node = (node << 1) | bit as usize;
            if node >= NODES {
                node = 1;
            }
        }
        enc.finish();
        let stream = enc.take_output();

        // Pass 2: decode the same walks through a fresh range coder over
        // the same initial row values and check the adaptation identity.
        let mut rc = RangeDecoder::new(&stream).unwrap();
        row.copy_from_slice(&start);
        let mut node = 1usize;
        for (j, expected) in bits.iter().enumerate() {
            let pre = row[node];
            let bit = rc.decode_bit(&mut row[node]);
            assert_eq!(bit, *expected, "decoded bit differs at step {j}");
            assert_eq!(
                row[node],
                h81_adapt(pre, bit as u8),
                "H81 adaptation differs from decode_bit's update at step {j}"
            );
            node = (node << 1) | bit as usize;
            if node >= NODES {
                node = 1;
            }
        }
    }

    /// The run class counts the trailing run of equal bytes, capped at
    /// the ≥5 bucket (indices `0..=4`).
    #[test]
    fn run_class_counts_the_trailing_equal_run() {
        assert_eq!(run_class_of(&[]), 0, "stream start: no previous byte");
        assert_eq!(run_class_of(b"A"), 0);
        assert_eq!(run_class_of(b"Ax"), 0, "fresh prev byte");
        assert_eq!(run_class_of(b"Axy"), 0);
        assert_eq!(
            run_class_of(b"ABAB"),
            0,
            "prev byte fresh (differs from its predecessor)"
        );
        assert_eq!(run_class_of(b"xyy"), 1, "one pair");
        assert_eq!(run_class_of(b"xyyy"), 2, "triple");
        assert_eq!(run_class_of(b"xyyyy"), 3, "quad");
        assert_eq!(run_class_of(b"xyyyyy"), 4, "≥5 bucket");
        assert_eq!(run_class_of(b"xxxxxxxxx"), 4, "capped at ≥5");
    }

    /// Per-walk freeze behavior: a mid row guesses 0 everywhere; the
    /// visited slots adapt with the true bits; a next walk's frozen-row
    /// ML guess follows the adapted values; and H-B's exact-spec keys
    /// separate across sub-rows while H-A shares them.
    #[test]
    fn h81_walk_freezes_then_adapts_the_row_slots() {
        let fresh = || H81Tables {
            keyed: [[PROB_MID_VALUE; H81_RUN_CLASSES]; H81_LEVELS],
            spec: [[[PROB_MID_VALUE; H81_RUN_CLASSES]; H81_SUB_ROWS]; H81_LEVELS],
        };

        // A mid row guesses 0 everywhere: an all-zero byte commits the
        // full walk on both arrangements, every level ML-matched.
        let mut tables = fresh();
        let (k_a, k_b, a_hit, b_hit) = h81_walk(&mut tables, 0x00, 0, 0);
        assert_eq!((k_a, k_b), (WALK_BITS, WALK_BITS));
        assert!(a_hit.iter().all(|h| *h) && b_hit.iter().all(|h| *h));

        // The 0-bits adapt the slots upward (still at or past the mid);
        // the first 1-bit is the then-standing divergence.
        let (k_a, k_b, a_hit, b_hit) = h81_walk(&mut tables, 0xFF, 0, 0);
        assert_eq!((k_a, k_b), (0, 0));
        assert!(!a_hit[0] && !b_hit[0]);

        // Those 1-bits pulled every slot under the mid: the all-zero walk
        // now diverges at bit 0 — the frozen-row guess flipped with the
        // adapted values, so the freeze is per-walk (the row is re-read
        // at every walk start).
        let (k_a, k_b, _, _) = h81_walk(&mut tables, 0x00, 0, 0);
        assert_eq!((k_a, k_b), (0, 0), "adaptation flipped the ML guess");

        // Sub-row key independence (H-B's exact spec): three 1-bit walks
        // on sub 0 pull its slots; sub 1's untouched mid row still
        // commits an all-zero walk — while H-A's shared slots flipped.
        let mut tables = fresh();
        for _ in 0..3 {
            h81_walk(&mut tables, 0xFF, 0, 0);
        }
        let (k_a, k_b, _, _) = h81_walk(&mut tables, 0x00, 1, 0);
        assert_eq!(k_a, 0, "H-A shares the slot across sub-rows");
        assert_eq!(k_b, WALK_BITS, "H-B keeps sub 1's own frozen row");
    }

    /// The H81 counters fold per walk and reset. Lower-bound assertions
    /// only: the counters are process-global (the `decode-attr` pattern)
    /// and fold under parallel engine-decode tests with the feature on —
    /// exact equality is the `spec_depth` single-process run's, as with
    /// the model-(a)/(b) slots.
    #[test]
    fn h81_counters_fold_and_reset() {
        let row = [PROB_MID_VALUE; NODES];
        h81_reset();
        literal_begin(&row, 0, u32::MAX, 0, 0);
        literal_end(0x00);
        literal_begin(&row, u32::MAX, u32::MAX, 0, 0);
        literal_end(0xFF);
        let snap = h81_take_snapshot();
        assert!(snap.k_a.iter().sum::<u64>() >= 2);
        assert!(snap.k_b.iter().sum::<u64>() >= 2);
        assert!(snap.k_a[8] >= 1, "0x00 commits all 8 bits on a mid row");
        assert!(snap.k_a[0] >= 1, "0xFF diverges at bit 0");
        assert!(snap.a_match[0] >= 1 && snap.b_match[0] >= 1);
        assert!(snap.class_of[0] >= 2, "both walks ran on the fresh class");
    }

    /// The matched-lane I1 identity, machine-checked on real range-coder
    /// streams: matched walks decoded sequentially by the actual
    /// `RangeDecoder` over the engine's match-biased node chain replay
    /// identically under the frozen full-row snapshot — same
    /// (code, range, bound, decision, node) per step, including mid-window
    /// normalization pulls — and both commit depths agree with independent
    /// recomputations from the frozen row.
    #[test]
    fn matched_replay_reproduces_sequential_decode() {
        // Script: (frozen full row, run byte, symbol) triples walked the
        // way the engine walks a matched literal.
        let mut script: Vec<(Vec<u16>, u8, u8)> = Vec::new();
        let mut enc = RangeEncoder::new();
        let mut state: u64 = 0xFEED_FACE_BEEF_F00D;
        // Encode one walk over the matched chain exactly as the engine
        // reads it (offset/match_bit evolve on the true symbol bits); the
        // row adapts on the encode side only — the script stores the frozen
        // pre-walk values.
        fn encode_matched_walk(enc: &mut RangeEncoder, row: &mut [u16], run: u8, sym: u8) {
            let mut symbol: u32 = 1;
            let mut offset: u32 = 0x100;
            let mut match_byte = u32::from(run);
            for j in 0..WALK_BITS {
                let bit = u32::from((sym >> (7 - j)) & 1);
                match_byte <<= 1;
                let match_bit = match_byte & offset;
                let node = (offset + match_bit + symbol) as usize;
                enc.encode_bit(&mut row[node], bit);
                offset &= 0u32.wrapping_sub(bit) ^ !match_bit;
                symbol = (symbol << 1) | bit;
            }
        }
        for _ in 0..256 {
            let mut row: Vec<u16> = vec![0; C2_NODES];
            for slot in row[1..C2_NODES].iter_mut() {
                *slot = match next(&mut state) % 5 {
                    0 => u32::from(PROB_MID_VALUE),
                    1 => 1800, // 0-heavy
                    2 => 256,  // 1-heavy
                    3 => 2047, // extreme 0-skew
                    _ => 1,    // extreme 1-skew
                } as u16;
            }
            let run = next(&mut state) as u8;
            let sym = match next(&mut state) % 6 {
                0 => run,  // full-copy walk: agrees through level 7
                1 => !run, // diverges at bit 0
                2 => 0xFF, // all-ones: extreme 1-skew territory
                _ => next(&mut state) as u8,
            };
            script.push((row.clone(), run, sym));
            encode_matched_walk(&mut enc, &mut row, run, sym);
        }
        // Deterministic commit-depth guards on top of the random script:
        // on a mid row every node guesses 0, so an all-zero byte commits
        // the full walk (k_ml = 8) and a leading-1 byte misses at bit 0
        // (k_ml = 0) — regardless of the run byte.
        for (run, sym) in [(0x0Fu8, 0x00u8), (0x0F, 0x80)] {
            let mut row: Vec<u16> = vec![PROB_MID_VALUE; C2_NODES];
            script.push((row.clone(), run, sym));
            encode_matched_walk(&mut enc, &mut row, run, sym);
        }
        enc.finish();
        let stream = enc.take_output();

        // Pass 1: sequential truth, logging the pre-decode_bit state per
        // bit (the same logging the normal-lane test does).
        let mut rc = RangeDecoder::new(&stream).unwrap();
        let mut log: Vec<Vec<(u32, u32, u32, u32)>> = Vec::new(); // (code, range, bit, node)
        for (row, run, _) in &script {
            let mut row = row.clone();
            let mut symbol: u32 = 1;
            let mut offset: u32 = 0x100;
            let mut match_byte = u32::from(*run);
            let mut steps = Vec::new();
            for _ in 0..8 {
                let pre = (rc.code(), rc.range());
                match_byte <<= 1;
                let match_bit = match_byte & offset;
                let node = (offset + match_bit + symbol) as usize;
                let bit = rc.decode_bit(&mut row[node]);
                symbol = (symbol << 1) | bit;
                offset &= 0u32.wrapping_sub(bit) ^ !match_bit;
                steps.push((pre.0, pre.1, bit, node as u32));
            }
            log.push(steps);
        }

        // Pass 2: the frozen replay — the per-walk start state comes from
        // the sequential pass's pre-bit-0 entry, exactly what the engine's
        // `matched_begin` hook reads in production.
        let mut replays = Vec::new();
        for (i, (row, run, sym)) in script.iter().enumerate() {
            let (start_code, start_range, _, _) = log[i][0];
            let walk = MatchedWalkState {
                probs: {
                    let mut b = Box::new([0u16; C2_NODES]);
                    b.copy_from_slice(row);
                    b
                },
                code: start_code,
                range: start_range,
                match_byte: *run,
            };
            let r = matched_replay(&walk, *sym);
            assert_eq!(r.k_stat, k_static_expect(*sym));
            assert_eq!(r.k_ml, matched_k_ml_expect(row, *sym, *run));
            for (j, s) in r.steps.iter().enumerate() {
                let (pre_code, pre_range, pre_bit, pre_node) = log[i][j];
                assert_eq!(
                    s.node as u32, pre_node,
                    "matched node chain differs at walk {i} step {j}"
                );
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
        // Fixture-quality guards: the script must exercise a mid-window
        // normalization pull, full-commit walks, and bit-0 divergence —
        // plus a walk that stays in the biased lanes the whole way.
        assert!(
            replays.iter().any(|r| r.steps.iter().any(|s| s.norm)),
            "fixture must exercise a mid-window normalization pull"
        );
        assert!(replays.iter().any(|r| r.k_ml == WALK_BITS));
        assert!(replays.iter().any(|r| r.k_ml == 0));
        assert!(
            replays
                .iter()
                .any(|r| r.steps.iter().all(|s| s.node >= 0x100)),
            "fixture must include a full-copy walk (biased lanes throughout)"
        );
    }

    /// Independent recomputes for the matched test above.
    fn matched_k_ml_expect(row: &[u16], sym: u8, run: u8) -> usize {
        let mut symbol: u32 = 1;
        let mut offset: u32 = 0x100;
        let mut match_byte = u32::from(run);
        for j in 0..WALK_BITS {
            let bit = u32::from((sym >> (7 - j)) & 1);
            match_byte <<= 1;
            let match_bit = match_byte & offset;
            let node = (offset + match_bit + symbol) as usize;
            if usize::from(row[node] < PROB_MID_VALUE) != bit as usize {
                return j;
            }
            offset &= 0u32.wrapping_sub(bit) ^ !match_bit;
            symbol = (symbol << 1) | bit;
        }
        WALK_BITS
    }

    /// The match-biased chain's shape on a mid row: while the walk's bits
    /// agree with the run byte it reads the biased slots
    /// `0x100 + 0x100·m_j + symbol_j`, at the first divergent bit it still
    /// reads the biased slot for that bit, and from the next level on it
    /// falls onto the normal-tree node ids (`symbol_j`, all below 0x100).
    #[test]
    fn matched_chain_walks_the_run_then_falls_to_the_normal_tree() {
        let row = [PROB_MID_VALUE; C2_NODES];
        // run 0x3F (0,0,1,1,1,1,1,1), byte 0x30 (0,0,1,1,0,0,0,0):
        // agrees on levels 0..3, diverges at level 4, and levels 5..7 run
        // on the normal tree.
        let walk = MatchedWalkState {
            probs: Box::new(row),
            // A mid row halves range per bit, so (code, range) = (MAX, MAX)
            // keeps `code >= range` (hence every 1-bit subtraction valid)
            // on any bit sequence — the synthetic-state consistency the
            // real coder always provides.
            code: u32::MAX,
            range: u32::MAX,
            match_byte: 0x3F,
        };
        let r = matched_replay(&walk, 0x30);
        let nodes: Vec<u16> = r.steps.iter().map(|s| s.node).collect();
        assert_eq!(
            nodes,
            vec![0x101, 0x102, 0x204, 0x209, 0x213, 0x026, 0x04C, 0x098],
            "levels 5..7 must sit on the normal tree (offset decayed)"
        );
        // Mid row: every node guesses 0; the first 1-bit (level 2) ends the
        // commit on both models.
        assert_eq!(r.k_ml, 2);
        assert_eq!(r.k_stat, 2);
        assert!(r.ml_match[0] && r.ml_match[1] && !r.ml_match[2]);
    }

    /// The matched-lane counters fold per walk and reset; a matched walk
    /// with the C2 hook folds into the c2 histograms AND still counts in
    /// `MATCHED_LITERALS` (the engine's walk-count gate stays exact); a
    /// matched walk without the hook only counts. Lower bounds only: the
    /// counters are process-global and fold under parallel engine-decode
    /// tests with the feature on (the `spec_depth` single-process run
    /// asserts the exact identity).
    #[test]
    fn c2_counters_fold_count_and_reset() {
        let row = [PROB_MID_VALUE; C2_NODES];
        c2_reset();
        // With the hook: folds into the histograms (level 4 disagreement
        // for 0x3F/0x30) and counts as a matched literal. The (MAX, MAX)
        // state keeps the synthetic walk arithmetically consistent.
        matched_begin(&row, u32::MAX, u32::MAX, 0x3F);
        literal_end(0x30);
        // Without the hook: counted only.
        literal_end(0x30);
        let snap_before = take_snapshot();
        let c2 = c2_take_snapshot();
        let folded: u64 = c2.k_ml.iter().sum();
        assert!(folded >= 1, "the hooked walk must fold");
        assert!(
            folded < snap_before.matched_literals,
            "the unhooked walk counts without folding"
        );
        assert!(c2.k_ml[2] >= 1, "0x30 on a mid row commits 2 bits");
        assert!(
            c2.k_stat[2] >= 1,
            "same leading zeros under the static model"
        );
        assert!(c2.lead[4] >= 1, "0x30 leaves the biased lanes at level 4");
        // Reset zeroes the histograms.
        c2_reset();
        let empty = c2_take_snapshot();
        assert_eq!(empty.k_ml.iter().sum::<u64>(), 0);
        assert_eq!(empty.lead.iter().sum::<u64>(), 0);
    }

    /// The condition-3 I1 identity, machine-checked on real range-coder
    /// streams: the match-path tree walks — forward trees (the length
    /// alphabets' and the dist-slot tree shape), reverse trees (the
    /// special/align footers), and the 1-bit decision walks — decoded
    /// sequentially by the actual `RangeDecoder` replay identically under
    /// the frozen tree snapshot: same (code, range, bound, decision, node)
    /// per step, including mid-window normalization pulls; and both commit
    /// depths agree with independent recomputations from the frozen row.
    #[test]
    fn match_tree_replay_reproduces_sequential_decode() {
        // Script: one entry per tree walk (row, width, reverse, symbol).
        let mut script: Vec<(Vec<u16>, usize, bool, u32)> = Vec::new();
        let mut enc = RangeEncoder::new();
        let mut state: u64 = 0x0DEF_ACED_5EED_C0DE;
        // The scripted walk's encoder mirror of the tree conventions.
        fn encode_tree_walk(
            enc: &mut RangeEncoder,
            row: &mut [u16],
            w: usize,
            reverse: bool,
            sym: u32,
        ) {
            let mut node = 1usize;
            for j in 0..w {
                let bit = if reverse {
                    (sym >> j) & 1
                } else {
                    (sym >> (w - 1 - j)) & 1
                };
                enc.encode_bit(&mut row[node], bit);
                node = (node << 1) | bit as usize;
            }
        }
        for _ in 0..256 {
            // Mixed widths and orders: 1-bit decisions, 3/6/8-bit forward
            // trees, 2/4-bit reverse trees.
            let (w, reverse) = match next(&mut state) % 6 {
                0 => (1, false),
                1 => (3, false),
                2 => (6, false),
                3 => (8, false),
                4 => (2, true),
                _ => (4, true),
            };
            let mut row: Vec<u16> = vec![0; 1usize << w];
            for slot in row[1..].iter_mut() {
                *slot = match next(&mut state) % 5 {
                    0 => u32::from(PROB_MID_VALUE),
                    1 => 1800, // 0-heavy: fast normalization on 1-bits
                    2 => 256,  // 1-heavy
                    3 => 2047, // extreme 0-skew
                    _ => 1,    // extreme 1-skew
                } as u16;
            }
            let sym = match next(&mut state) % 5 {
                0 => 0,
                1 => (1u32 << w) - 1, // all-ones
                2 => (1u32 << w) - 2, // diverges at bit 0 (forward)
                _ => next(&mut state) & ((1u32 << w) - 1),
            };
            script.push((row.clone(), w, reverse, sym));
            encode_tree_walk(&mut enc, &mut row, w, reverse, sym);
        }
        // Deterministic guards on mid rows: every node guesses 0, so an
        // all-zero forward symbol commits fully (k_ml = w) and a reverse
        // all-ones symbol misses at bit 0.
        for (w, reverse, sym) in [(3usize, false, 0u32), (2, true, 3)] {
            let row: Vec<u16> = vec![PROB_MID_VALUE; 1usize << w];
            script.push((row, w, reverse, sym));
            let mut row_enc = vec![PROB_MID_VALUE; 1usize << w];
            encode_tree_walk(&mut enc, &mut row_enc, w, reverse, sym);
        }
        enc.finish();
        let stream = enc.take_output();

        // Pass 1: sequential truth, logging the pre-decode_bit state per
        // step (the engine's begin-hook reads exactly these).
        let mut rc = RangeDecoder::new(&stream).unwrap();
        let mut log: Vec<Vec<(u32, u32, u32, u32)>> = Vec::new(); // (code, range, bit, node)
        for (row, w, reverse, sym) in &script {
            let mut row = row.clone();
            let mut node = 1usize;
            let mut steps = Vec::new();
            for _ in 0..*w {
                let pre = (rc.code(), rc.range());
                let pre_node = node as u32;
                let bit = rc.decode_bit(&mut row[node]);
                node = (node << 1) | bit as usize;
                steps.push((pre.0, pre.1, bit, pre_node));
                let _ = (reverse, sym);
            }
            log.push(steps);
        }

        // Pass 2: the frozen replay — the per-walk start state comes from
        // the sequential pass's pre-step-0 entry, exactly what
        // `tree_begin`/`bit_begin` capture in production.
        let mut replays = Vec::new();
        for (i, (row, w, reverse, sym)) in script.iter().enumerate() {
            let (start_code, start_range, _, _) = log[i][0];
            let walk = MatchTreeWalkState {
                class: 0,
                bits: *w,
                reverse: *reverse,
                probs: row.clone().into_boxed_slice(),
                code: start_code,
                range: start_range,
            };
            let r = match_tree_replay(&walk, *sym);
            // Independent recomputes: first ML divergence / first 1-bit.
            let mut node = 1usize;
            let mut expect_ml = *w;
            let mut expect_stat = *w;
            for j in 0..*w {
                let bit = if *reverse {
                    (sym >> j) & 1
                } else {
                    (sym >> (w - 1 - j)) & 1
                };
                if usize::from(row[node] < PROB_MID_VALUE) != bit as usize && expect_ml == *w {
                    expect_ml = j;
                }
                if bit == 1 && expect_stat == *w {
                    expect_stat = j;
                }
                node = (node << 1) | bit as usize;
            }
            assert_eq!(r.bits, *w, "replay width must equal the script width");
            assert_eq!(r.k_ml, expect_ml, "ML depth differs at walk {i}");
            assert_eq!(r.k_stat, expect_stat, "static depth differs at walk {i}");
            for (j, s) in r.steps[..*w].iter().enumerate() {
                let (pre_code, pre_range, pre_bit, pre_node) = log[i][j];
                assert_eq!(
                    s.node as u32, pre_node,
                    "tree node chain differs at walk {i} step {j}"
                );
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
        // Fixture-quality guards: the script must exercise a mid-window
        // normalization pull, a full commit, a bit-0 divergence, and walks
        // with observable codes throughout.
        assert!(
            replays
                .iter()
                .any(|r| r.steps[..r.bits].iter().any(|s| s.norm)),
            "fixture must exercise a mid-window normalization pull"
        );
        assert!(replays.iter().any(|r| r.k_ml == r.bits));
        assert!(replays.iter().any(|r| r.k_ml == 0));
        assert!(
            replays
                .iter()
                .any(|r| r.steps[..r.bits].iter().all(|s| s.code.is_some())),
            "fixture must include walks with observable codes throughout"
        );
    }

    /// The condition-3 counters fold per walk and reset; both hook flavors
    /// (the 1-bit decision pair and the tree pair) fold into the class's
    /// histograms AND the walk/bit cells (lower bounds only: the counters
    /// are process-global and fold under parallel engine-decode tests with
    /// the feature on — the `spec_depth` single-process run asserts the
    /// exact identity).
    #[test]
    fn c3_counters_fold_count_and_reset() {
        let mid3 = [PROB_MID_VALUE; 8];
        let midr4 = [PROB_MID_VALUE; 16];
        c3_reset();
        // A 1-bit decision walk: mid row guesses 0, the true bit is 1 —
        // the guess misses at level 0 (k_ml = 0) and the static
        // all-zero model also commits 0.
        bit_begin(C3_IS_MATCH, PROB_MID_VALUE, u32::MAX, u32::MAX);
        bit_end(1);
        // A forward 3-bit tree walk: mid row guesses 0 everywhere, the
        // symbol 0b000 commits fully on both models (k = 3).
        tree_begin(C3_LEN_LOW, &mid3, false, 0, u32::MAX);
        tree_end(0);
        // A reverse 2-bit tree walk: value 0b10 decodes bits (0 then 1) in
        // walk order — the second bit misses the all-0 guess (k = 1). The
        // (code, range) = (MAX, MAX) state keeps the synthetic walk
        // arithmetically consistent on any bit sequence.
        tree_begin(C3_DIST_ALIGN, &midr4, true, u32::MAX, u32::MAX);
        tree_end(0b1010);
        let snap = c3_take_snapshot();
        assert!(snap.walks[C3_IS_MATCH] >= 1, "the 1-bit walk must fold");
        assert!(
            snap.walks[C3_LEN_LOW] >= 1,
            "the forward tree walk must fold"
        );
        assert!(
            snap.walks[C3_DIST_ALIGN] >= 1,
            "the reverse tree walk must fold"
        );
        assert_eq!(snap.bits[C3_IS_MATCH], snap.walks[C3_IS_MATCH], "width 1");
        assert_eq!(snap.bits[C3_LEN_LOW], 3 * snap.walks[C3_LEN_LOW], "width 3");
        assert_eq!(
            snap.bits[C3_DIST_ALIGN],
            4 * snap.walks[C3_DIST_ALIGN],
            "width 4"
        );
        assert!(
            snap.k_ml[C3_IS_MATCH][0] >= 1,
            "the 1-guess miss lands at level 0"
        );
        assert!(
            snap.k_ml[C3_LEN_LOW][3] >= 1,
            "0b000 commits the full 3-bit tree"
        );
        assert!(
            snap.k_stat[C3_LEN_LOW][3] >= 1,
            "same leading zeros statically"
        );
        assert!(
            snap.k_ml[C3_DIST_ALIGN][1] >= 1,
            "the reverse walk's second bit misses"
        );
        // Reset zeroes walks, bits and histograms.
        c3_reset();
        let empty = c3_take_snapshot();
        assert_eq!(empty.walks.iter().sum::<u64>(), 0);
        assert_eq!(empty.bits.iter().sum::<u64>(), 0);
        assert_eq!(empty.k_ml.iter().flatten().sum::<u64>(), 0);
    }
}
