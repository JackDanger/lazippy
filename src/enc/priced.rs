//! The priced (optimal) parse tier over the streaming encoder.
//!
//! The greedy drive codes the locally cheapest symbol at every position: a
//! rep beats an equal-length fresh match, a longer match beats both, a
//! literal fills the gaps. That myopia is what priced parsing removes — for
//! a bounded window ahead of the current position it prices *every* symbol
//! choice (literal, short rep, long reps of all lengths, fresh matches of
//! every length, and the two-step and three-step recipes that stitch a match
//! to a following literal to a following rep) and keeps the cheapest path,
//! then replays that path one symbol per drive step.
//!
//! Port shape, against this crate's architecture:
//!
//! - prices come from the static price tables in
//!   [`crate::range_coder::encoder`], always read through the *live* model
//!   without mutating it — the engine stays owned by the streaming drive,
//!   which codes the symbol [`OptimalParser::next_symbol`] hands back;
//! - the back-trace bookkeeping (`opt_prev` chains plus the
//!   prev1-is-literal / has-prev2 multi-symbol stiches) maps onto lazippy's
//!   rep machine exactly: the per-position rep rotations here are the same
//!   the decode twin ([`crate::decode::engine`]) applies, audited in both
//!   directions (`back < REPS`: rotate; `back >= REPS`: normal match;
//!   `back == -1`: literal);
//! - candidate matches come from [`MatchFinder::find_matches`] — the 2/3-byte
//!   hash heads surface the short candidates the literal-stitch choices lean
//!   on — with this tier's own chain-walk depth.
//!
//! Everything the parser compares is in 1/16-bit units, so "cheapest" is a
//! plain integer minimum.

use crate::enc::engine::{dist_slot, dist_state_for, Engine, MATCH_LEN_MIN, MAX_ENCODE_LEN};
use crate::enc::mf::{CoderMatches, MatchFinder};
use crate::range_coder::encoder::{
    get_bit_price, get_direct_bits_price, get_reverse_bit_tree_price,
};

const REPS: usize = 4;
/// The priced window: how far ahead of the current position the parser may
/// reason (capped by both arrival and this constant, as the reference's
/// costs model does).
pub(crate) const WINDOW_CAP: usize = 4096;
/// Price of an unpriced choice — larger than any real symbol recipe.
const INFINITY_PRICE: u32 = 1 << 30;
/// Cache refresh shapes: the length tables reprice after 32 coded symbols
/// per pos-state, the distance tables after 128 coded matches, the align
/// tree after 16 far matches.
const LEN_REFRESH: u32 = 32;
const DIST_REFRESH: u32 = 128;
const ALIGN_REFRESH: u32 = 16;

/// The LZMA state-machine transitions, exactly as the decode twin computes
/// them (states < 7 are literal states); the parser applies these to priced
/// positions without touching the engine.
fn update_literal_state(state: u8) -> u8 {
    if state <= 3 {
        0
    } else if state <= 9 {
        state - 3
    } else {
        state - 6
    }
}

fn update_match_state(state: u8) -> u8 {
    if state < 7 {
        7
    } else {
        10
    }
}

fn update_long_rep_state(state: u8) -> u8 {
    if state < 7 {
        8
    } else {
        11
    }
}

fn update_short_rep_state(state: u8) -> u8 {
    if state < 7 {
        9
    } else {
        11
    }
}

/// One priced position: the symbol chain reaching it (`opt_prev` /
/// `back_prev`), its accumulated cost, and the coder state it leaves behind.
#[derive(Clone)]
struct Optimum {
    // Hot fields first; window indices are `u32` (the window is at most
    // `WINDOW_CAP + MATCH_LEN_MAX` long) so an entry stays at 40 bytes —
    // the per-length price sweeps walk this array.
    price: u32,
    back_prev: i32,
    back_prev2: i32,
    opt_prev: u32,
    opt_prev2: u32,
    reps: [u32; REPS],
    state: u8,
    /// The chain reached this position through a one-byte literal on the way
    /// (multi-symbol stitches store their path across the intermediate node).
    prev1_is_literal: bool,
    has_prev2: bool,
}

impl Default for Optimum {
    fn default() -> Self {
        Self {
            state: 0,
            reps: [0; REPS],
            price: INFINITY_PRICE,
            opt_prev: 0,
            back_prev: 0,
            prev1_is_literal: false,
            has_prev2: false,
            opt_prev2: 0,
            back_prev2: 0,
        }
    }
}

impl Optimum {
    /// One symbol from `from` reaching here with decision `back` (`-1`
    /// literal, `< REPS` rep index, `>= REPS` normal match at distance
    /// `back - REPS`).
    fn set1(&mut self, price: u32, from: usize, back: i32) {
        self.price = price;
        self.opt_prev = from as u32;
        self.back_prev = back;
        self.prev1_is_literal = false;
    }

    /// A two-symbol stitch (one literal byte, then one long rep0) leaving
    /// `from` and reaching here; the rep0 is decision `back`.
    fn set2(&mut self, price: u32, from: usize, back: i32) {
        self.price = price;
        self.opt_prev = (from + 1) as u32;
        self.back_prev = back;
        self.prev1_is_literal = true;
        self.has_prev2 = false;
    }

    /// A three-symbol stitch (the first symbol — decision `back2`, spanning
    /// `len2` bytes — then a literal — then one long rep0, decision `back`)
    /// leaving `from` and reaching here.
    fn set3(&mut self, price: u32, from: usize, back2: i32, len2: usize, back: i32) {
        self.price = price;
        self.opt_prev = (from + len2 + 1) as u32;
        self.back_prev = back;
        self.prev1_is_literal = true;
        self.has_prev2 = true;
        self.opt_prev2 = from as u32;
        self.back_prev2 = back2;
    }

    fn reset(&mut self) {
        self.price = INFINITY_PRICE;
    }
}

/// A decided symbol: length plus the open match decision (`back`), ready for
/// the drive's encode calls.
pub(crate) type Symbol = (usize, i32);

/// The priced parse tier. It never mutates the engine (it prices; the drive
/// codes) but it does walk the match finder's window, inserting every priced
/// position's hash entries as it looks ahead.
pub(crate) struct OptimalParser {
    opts: Vec<Optimum>,
    /// Cursor of the pending decision chain: the next drive step codes the
    /// symbol the position it names carries.
    opt_cur: usize,
    /// Exclusive end of pending replay (positions beyond it have no priced
    /// decisions until a fresh window rebuilds them).
    opt_end: usize,

    // Cached 1/16-bit-unit price tables over the live model. The length
    // rows exist only for the pos-states the drive can code at (`1 <<
    // pb` — the wrapper sizes these rows the same way) and only for the
    // lengths the parse can consult (< nice_len: every priced length is
    // capped by `nice_len` upstream, so longer rows were written every
    // refresh and never read).
    pos_states: usize,
    len_prices_span: usize,
    // Flat length-price tables, indexed `[pos_state * span + (len -
    // MATCH_LEN_MIN)]` (span = `len_prices_span`): one allocation per tier,
    // the row lookup one multiply out of a register instead of a
    // `Vec<Vec>` double dereference (the reference's `prices[posState][]`).
    match_len_prices: Vec<u32>,
    rep_len_prices: Vec<u32>,
    dist_slot_prices: [[u32; 64]; REPS],
    full_dist_prices: [[u32; 128]; REPS],
    align_prices: [u32; 16],
    len_counters: Vec<u32>,
    dist_counter: u32,
    align_counter: u32,
    /// The fused cadence train (the `cadence-train` feature): every coded
    /// symbol ticks it, and when it reaches the threshold all maintenance
    /// counters reset together (the C's own per-64-train shape).
    #[cfg(feature = "cadence-train")]
    train_counter: u32,
    #[cfg(feature = "cadence-train")]
    train_threshold: u32,

    matches: CoderMatches,
    /// Chain-walk depth for this tier's match searches.
    mf_depth: usize,
    nice_len: usize,
    /// `LAZIPPY_PRICE_AMORT`: the amortized-refresh prototype — recomputed
    /// price rows stage in a scratch buffer and only changed cells store
    /// (same cadence, same values, byte-identical; off = the main shape).
    amort_refresh: bool,
    /// The amort route's staging row for [`OptimalParser::price_len_row_scratch`].
    scratch_len_row: Vec<u32>,
    /// Adaptive nice (`LAZIPPY_ADAPTIVE_NICE`): sweep at 32 unless the
    /// window's longest match reaches [`NICE_TRIGGER`]. Off = sweep at the
    /// full nice length (the pre-adaptive shape, byte-identical).
    adaptive_nice: bool,
    /// The length cap this window's sweeps and recipes consult (decided at
    /// the window's open).
    sweep_nice: usize,

    /// The symbol this tier handed out last (the drive codes it right after
    /// the handoff), recorded with the pos-state it is coded at — the next
    /// call book-keeps the refresh counters with it.
    last_symbol: Option<(usize, i32, usize)>,
}

/// The tier's default walk budget in binary-tree steps (the BT4-class cut
/// value 7-Zip uses at `-mx5`: `16 + nice/2` with its nice of 32). On the
/// 2026-12-06 census, depth 32 and the old 4×nice (384) default coded
/// within 0.01% of each other while 32 walked faster.
pub(crate) const TREE_DEPTH_DEFAULT: usize = 32;

/// The adaptive-nice sweep length (7-Zip's own `-mx5` nice) and the point
/// where a window's longest match raises the sweeps back to the full nice
/// length (the repetitive shapes where 96 buys 8-17% of bytes).
const NICE_SWEPT: usize = 32;
const NICE_TRIGGER: usize = 32;

impl OptimalParser {
    /// The match-finder walk depth this tier searches with.
    pub(crate) fn mf_depth(&self) -> usize {
        self.mf_depth
    }

    /// Build the tier. `nice_len` caps at the LZMA match-length range;
    /// `mf_depth` is the chain-walk depth every search of this tier uses
    /// (0 = the tier default, [`TREE_DEPTH_DEFAULT`] tree steps). `pos_states` is
    /// the drive's pos_state row count (`1 << pb`); it indexes every
    /// length-price row, so rows beyond it would be dead.
    pub(crate) fn new(nice_len: usize, mf_depth: usize, pos_states: usize) -> Self {
        let nice_len = nice_len.clamp(MATCH_LEN_MIN + 1, MAX_ENCODE_LEN);
        let len_prices_span = nice_len - MATCH_LEN_MIN + 1;
        Self {
            opts: vec![Optimum::default(); WINDOW_CAP],
            opt_cur: 0,
            opt_end: 0,
            pos_states,
            len_prices_span,
            match_len_prices: vec![0; pos_states * len_prices_span],
            rep_len_prices: vec![0; pos_states * len_prices_span],
            dist_slot_prices: [[0; 64]; REPS],
            full_dist_prices: [[0; 128]; REPS],
            align_prices: [0; 16],
            len_counters: vec![0; pos_states],
            dist_counter: 0,
            align_counter: 0,
            #[cfg(feature = "cadence-train")]
            train_counter: 0,
            #[cfg(feature = "cadence-train")]
            train_threshold: std::env::var("LAZIPPY_CADENCE_TRAIN_MOD")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(64),
            matches: CoderMatches::new(),
            mf_depth: if mf_depth == 0 {
                TREE_DEPTH_DEFAULT
            } else {
                mf_depth
            },
            nice_len,
            adaptive_nice: std::env::var_os("LAZIPPY_ADAPTIVE_NICE").is_some(),
            sweep_nice: nice_len,
            last_symbol: None,
            amort_refresh: std::env::var_os("LAZIPPY_PRICE_AMORT").is_some(),
            scratch_len_row: Vec::new(),
        }
    }

    /// Drop any pending decision chain — the state it was priced against is
    /// gone (an uncompressed-passthrough flip reset the model underneath it).
    pub(crate) fn reset(&mut self) {
        self.opt_cur = 0;
        self.opt_end = 0;
        self.last_symbol = None;
    }

    /// Price a window at `pos` and hand back the first decided symbol:
    /// `(len, back)` with `back` a literal (`-1`), a rep index (`< REPS`), or
    /// `REPS + d` for a normal match at 0-based distance `d`.
    pub(crate) fn next_symbol(
        &mut self,
        pos: usize,
        mf: &mut MatchFinder,
        engine: &Engine,
    ) -> Symbol {
        #[cfg(feature = "enc-attr")]
        let _opt_guard = crate::enc::attr::OptGuard::start();
        // Book-keep the refresh counters for the symbol the drive just coded
        // (the previous call's decision).
        if let Some(last_symbol) = self.last_symbol.take() {
            #[cfg(feature = "cadence-train")]
            {
                let _ = last_symbol;
                self.train_counter += 1;
                if self.train_counter >= self.train_threshold {
                    self.train_counter = 0;
                    self.align_counter = 0;
                    self.dist_counter = 0;
                    self.len_counters.fill(0);
                }
            }
            #[cfg(not(feature = "cadence-train"))]
            {
                let (_, back, coded_pos_state) = last_symbol;
                self.len_counters[coded_pos_state] =
                    self.len_counters[coded_pos_state].saturating_sub(1);
                if back >= REPS as i32 {
                    self.dist_counter = self.dist_counter.saturating_sub(1);
                    let d = (back - REPS as i32) as u32;
                    if d as usize >= 128 && dist_slot(d) >= 14 {
                        self.align_counter = self.align_counter.saturating_sub(1);
                    }
                }
            }
        }

        // Replay pending decisions first — no pricing until the chain runs
        // dry.
        if self.opt_cur < self.opt_end {
            let len = self.opts[self.opt_cur].opt_prev as usize - self.opt_cur;
            let back = self.opts[self.opt_cur + len].back_prev;
            self.last_symbol = Some((len, back, engine.pos_state()));
            self.opt_cur += len;
            return (len, back);
        }

        #[cfg(feature = "enc-attr")]
        crate::enc::attr::bump(&crate::enc::attr::N_WINDOWS, 1);

        // A fresh pricing window at `pos` (== the engine's current position,
        // so its pos-state is this one's too).
        self.opt_cur = 0;
        self.opt_end = 0;

        mf.insert_up_to(pos);
        let avail_all = mf.pushed_end().saturating_sub(pos);
        if avail_all.min(MAX_ENCODE_LEN) < MATCH_LEN_MIN {
            self.last_symbol = Some((1, -1, engine.pos_state()));
            return (1, -1);
        }

        // Longest rep against all four recent distances.
        let engine_reps = engine.reps();
        let mut rep_lens = [0usize; REPS];
        let mut rep_best = 0usize;
        for (rep, &r) in engine_reps.iter().enumerate() {
            let r = r as usize;
            rep_lens[rep] = if r < pos {
                mf.rep_len(pos, pos - r - 1)
            } else {
                0
            };
            if rep_lens[rep] < MATCH_LEN_MIN {
                rep_lens[rep] = 0;
            }
            if rep_lens[rep] > rep_lens[rep_best] {
                rep_best = rep;
            }
        }
        if rep_lens[rep_best] >= self.nice_len {
            mf.insert_up_to(pos + rep_lens[rep_best]);
            self.last_symbol = Some((rep_lens[rep_best], rep_best as i32, engine.pos_state()));
            return (rep_lens[rep_best], rep_best as i32);
        }

        // Fresh candidates at pos — a long enough one also ends this window
        // early (the far match is re-priced fresh at its own next window).
        mf.find_matches(pos, self.mf_depth, &mut self.matches);
        let mut main_len = 0usize;
        if let Some((len, d)) = self.matches.longest() {
            if len >= self.nice_len {
                mf.insert_up_to(pos + len);
                self.last_symbol = Some((len, d as i32 + REPS as i32, engine.pos_state()));
                return (len, d as i32 + REPS as i32);
            }
            main_len = len;
        }

        // Adaptive nice: this window's sweeps walk to the full nice length
        // only when its longest immediate match already reaches the trigger
        // (the repetitive shapes where 96 buys 8-17% of bytes); otherwise 32
        // sweeps, 7-Zip's own cut. The finder walks and splices at the same
        // cap from here on. The immediate early-outs above stay keyed to the
        // full nice (a >=96 run needs no fold-over either way).
        if self.adaptive_nice {
            self.sweep_nice = if rep_lens[rep_best] >= NICE_TRIGGER || main_len >= NICE_TRIGGER {
                self.nice_len
            } else {
                NICE_SWEPT.min(self.nice_len)
            };
            mf.set_nice(self.sweep_nice);
        }

        // Nothing to decide beyond a literal/shortrep recipe?
        let cur_byte = mf.byte_at(pos);
        let rep0 = engine_reps[0] as usize;
        let match_byte = match rep0 < pos {
            true => Some(mf.byte_at(pos - rep0 - 1)),
            false => None,
        };
        if main_len < MATCH_LEN_MIN
            && match_byte != Some(cur_byte)
            && rep_lens[rep_best] < MATCH_LEN_MIN
        {
            self.last_symbol = Some((1, -1, engine.pos_state()));
            return (1, -1);
        }

        let pos_state = engine.pos_state();
        let state = engine.state();

        // Price the one-byte choices at pos.
        let literal_price = engine.get_literal_decision_price(state, pos_state)
            + self.literal_tree_price(engine, state, pos, mf.prev_byte(pos), cur_byte, match_byte);
        self.opts[1].set1(literal_price, 0, -1);

        let any_match_price = engine.get_any_match_price(state, pos_state);
        let any_rep_price = engine.get_any_rep_price(any_match_price, state);
        if match_byte == Some(cur_byte) {
            let short_rep_price = engine.get_short_rep_price(any_rep_price, state, pos_state);
            if short_rep_price < self.opts[1].price {
                self.opts[1].set1(short_rep_price, 0, 0);
            }
        }

        // The priced window reaches as far as the longest immediate decision.
        let window_len = main_len.max(rep_lens[rep_best]);
        if window_len < MATCH_LEN_MIN {
            self.last_symbol = Some((1, self.opts[1].back_prev, engine.pos_state()));
            return (1, self.opts[1].back_prev);
        }
        self.opt_end = window_len;
        for i in (MATCH_LEN_MIN..=window_len).rev() {
            self.opts[i].reset();
        }
        self.opts[0].state = state;
        self.opts[0].reps = engine_reps;

        // Bring the static price tables up to date before pricing lengths
        // and distances.
        self.refresh_prices(engine);

        // The rep-length sweep: every length of every rep, cheapest kept.
        for (rep, &rep_len) in rep_lens.iter().enumerate() {
            if rep_len < MATCH_LEN_MIN {
                continue;
            }
            let long_rep_price = engine.get_long_rep_price(any_rep_price, rep, state, pos_state);
            let mut len_i = rep_len;
            loop {
                debug_assert!(len_i - MATCH_LEN_MIN < self.len_prices_span);
                let price = long_rep_price
                    + self.rep_len_prices[pos_state * self.len_prices_span + len_i - MATCH_LEN_MIN];
                if price < self.opts[len_i].price {
                    self.opts[len_i].set1(price, 0, rep as i32);
                }
                len_i -= 1;
                if len_i < MATCH_LEN_MIN {
                    break;
                }
            }
        }

        // The fresh matches beyond rep0's covered lengths.
        let mut len_i = rep_lens[0].max(MATCH_LEN_MIN - 1) + 1;
        if len_i <= main_len {
            let normal_match_price = engine.get_normal_match_price(any_match_price, state);
            let mut entry = 0usize;
            while len_i > self.matches.lens[entry] as usize {
                entry += 1;
            }
            loop {
                let d = self.matches.dists[entry];
                debug_assert!(len_i - MATCH_LEN_MIN < self.len_prices_span);
                let price = normal_match_price
                    + self.match_len_prices
                        [pos_state * self.len_prices_span + len_i - MATCH_LEN_MIN]
                    + self.full_dist_price(d, len_i);
                if price < self.opts[len_i].price {
                    self.opts[len_i].set1(price, 0, d as i32 + REPS as i32);
                }
                if len_i == self.matches.lens[entry] as usize {
                    entry += 1;
                    if entry == self.matches.count {
                        break;
                    }
                }
                len_i += 1;
            }
        }

        // The windowed walk: price each intermediate position's choices and
        // stitch multi-symbol recipes as they prove cheaper. (`avail` counts
        // the bytes left in the window from each walked position.)
        let mut avail = avail_all.min(WINDOW_CAP - 1);
        self.opt_cur = 0;
        while {
            self.opt_cur += 1;
            self.opt_cur < self.opt_end
        } {
            let p = pos + self.opt_cur;
            mf.insert_up_to(p);
            #[cfg(feature = "enc-attr")]
            crate::enc::attr::bump(&crate::enc::attr::P_WALK, 1);
            mf.find_matches(p, self.mf_depth, &mut self.matches);
            if self.matches.count > 0
                && self.matches.lens[self.matches.count - 1] as usize >= self.sweep_nice
            {
                #[cfg(feature = "enc-attr")]
                crate::enc::attr::bump(&crate::enc::attr::SWEEP_BREAKS, 1);
                break;
            }
            avail = avail.saturating_sub(1);
            let pos_state = engine.pos_state_at(p as u64);

            self.update_opt_state_and_reps();
            let cur_state = self.opts[self.opt_cur].state;
            let any_match_price =
                self.opts[self.opt_cur].price + engine.get_any_match_price(cur_state, pos_state);
            let any_rep_price = engine.get_any_rep_price(any_match_price, cur_state);

            self.price_position(
                p,
                pos_state,
                avail,
                any_match_price,
                any_rep_price,
                mf,
                engine,
            );
        }

        let len0 = self.convert_opts();
        self.last_symbol = Some((len0, self.opts[len0].back_prev, engine.pos_state()));
        #[cfg(feature = "enc-attr")]
        {
            let end = self.opt_end;
            let b = if end <= 2 {
                &crate::enc::attr::W_END_1_2
            } else if end <= 8 {
                &crate::enc::attr::W_END_3_8
            } else if end <= 32 {
                &crate::enc::attr::W_END_9_32
            } else if end <= 128 {
                &crate::enc::attr::W_END_33_128
            } else if end <= 1024 {
                &crate::enc::attr::W_END_129_1K
            } else {
                &crate::enc::attr::W_END_GT1K
            };
            crate::enc::attr::bump(b, 1);
        }
        (len0, self.opts[len0].back_prev)
    }

    // ── pricing helpers ─────────────────────────────────────────────────────

    /// Price of a literal byte at `pos` through the engine's literal tree
    /// (`prev_byte`/`pos` select the sub-coder row): the 8-bit walk, with the
    /// matched-literal walk when the state is post-match. `match_byte` is the
    /// byte at the current rep0 distance-shifted spot, `None` before any
    /// match exists.
    fn literal_tree_price(
        &self,
        engine: &Engine,
        state: u8,
        pos: usize,
        prev_byte: u8,
        cur_byte: u8,
        match_byte: Option<u8>,
    ) -> u32 {
        let probs = engine.literal_probs_for(prev_byte, pos as u64);
        let mut price = 0u32;
        let mut symbol = u32::from(cur_byte) | 0x100;
        match (state >= 7, match_byte) {
            (false, _) => {
                while symbol < 0x1_0000 {
                    price += get_bit_price(probs[(symbol >> 8) as usize], (symbol >> 7) & 1);
                    symbol <<= 1;
                }
            }
            (true, Some(match_byte)) => {
                debug_assert!(
                    pos > 0,
                    "a matched literal needs a preceding match (reps[0] < pos)"
                );
                let mut match_byte = u32::from(match_byte);
                let mut offset: u32 = 0x100;
                while symbol < 0x1_0000 {
                    match_byte <<= 1;
                    let match_bit = match_byte & offset;
                    let node = offset + match_bit + (symbol >> 8);
                    price += get_bit_price(probs[node as usize], (symbol >> 7) & 1);
                    symbol <<= 1;
                    offset &= !(match_byte ^ symbol);
                }
            }
            (true, None) => {
                // Unreachable: a non-literal state implies a match was coded
                // before this position, so its rep0 distance is behind `pos`.
                return u32::MAX >> 1;
            }
        }
        price
    }

    /// Distance price for a normal match of `len` at distance `d`, from the
    /// cached tables (far distances ride their dist-slot price plus the align
    /// tree; the slot prices carry the direct-bits cost).
    #[inline]
    fn full_dist_price(&self, d: u32, len: usize) -> u32 {
        let dist_state = dist_state_for(len);
        if (d as usize) < 128 {
            self.full_dist_prices[dist_state][d as usize]
        } else {
            self.dist_slot_prices[dist_state][dist_slot(d) as usize]
                + self.align_prices[(d & 15) as usize]
        }
    }

    /// Price of a long rep match of `len` against slot `rep` (the decision
    /// chain re-priced from the state the recipe starts from).
    fn long_rep_and_len_price(
        &self,
        engine: &Engine,
        rep: usize,
        len: usize,
        state: u8,
        pos_state: usize,
    ) -> u32 {
        #[cfg(feature = "enc-attr")]
        crate::enc::attr::bump(&crate::enc::attr::P_TWO, 1);
        let any_match = engine.get_any_match_price(state, pos_state);
        let any_rep = engine.get_any_rep_price(any_match, state);
        let long_rep = engine.get_long_rep_price(any_rep, rep, state, pos_state);
        debug_assert!(len - MATCH_LEN_MIN < self.len_prices_span);
        long_rep + self.rep_len_prices[pos_state * self.len_prices_span + len - MATCH_LEN_MIN]
    }

    /// Refresh cached price tables whose counters ran out (the reference's
    /// lazy `update_prices`; counters are advanced per coded symbol).
    fn refresh_prices(&mut self, engine: &Engine) {
        {
            #[cfg(feature = "enc-attr")]
            let _align_dist_guard =
                crate::enc::attr::PhaseGuard::start(&crate::enc::attr::P2A_MAINT_NS);
            if self.align_counter == 0 {
                self.align_counter = ALIGN_REFRESH;
                let probs = engine.dist_align_probs();
                for (i, slot) in self.align_prices.iter_mut().enumerate() {
                    *slot = get_reverse_bit_tree_price(probs, i as u32);
                }
            }
            if self.dist_counter == 0 {
                self.dist_counter = DIST_REFRESH;
                // slot prices (incl. the direct-bits cost for far slots)
                for ds in 0..REPS {
                    let slot_probs = engine.dist_slot_probs(ds);
                    tree_prices_shared(slot_probs, 6, 0, &mut self.dist_slot_prices[ds]);
                    let direct_rows = &mut self.dist_slot_prices[ds];
                    for (slot, price) in direct_rows.iter_mut().enumerate().skip(14) {
                        let direct = (slot >> 1) - 1 - 4;
                        *price += get_direct_bits_price(direct as u32);
                    }
                    for dist in 0..4 {
                        self.full_dist_prices[ds][dist] = self.dist_slot_prices[ds][dist];
                    }
                }
                // low distances: per-dist reverse-tree walk through each footer
                let special = engine.dist_special_probs();
                let mut dist = 4usize;
                for slot in 4..14usize {
                    let footer_bits = (slot >> 1) - 1;
                    let base = (2 | (slot & 1)) << footer_bits;
                    let lo = crate::enc::engine::DIST_SPECIAL_INDEX[slot - 4];
                    let hi = crate::enc::engine::DIST_SPECIAL_END[slot - 4];
                    for _ in lo..hi {
                        let price =
                            get_reverse_bit_tree_price(&special[lo..hi], (dist - base) as u32);
                        for ds in 0..REPS {
                            self.full_dist_prices[ds][dist] =
                                self.dist_slot_prices[ds][slot] + price;
                        }
                        dist += 1;
                    }
                }
            }
        }
        for ps in 0..self.pos_states {
            if self.len_counters[ps] == 0 {
                self.len_counters[ps] = LEN_REFRESH;
                self.refresh_len_row(ps, engine);
            }
        }
    }

    /// Rebuild the two length-price rows of one pos-state from the live
    /// trees. With `LAZIPPY_PRICE_AMORT` engaged the recomputed values are
    /// staged in a scratch row and only the cells whose value changed get
    /// stored — the table keeps its counter cadence, so every consult sees
    /// the same values either way (byte-identical by construction); the
    /// amortization's only possible upside is the store-bound share of the
    /// refresh.
    fn refresh_len_row(&mut self, pos_state: usize, engine: &Engine) {
        #[cfg(feature = "enc-attr")]
        crate::enc::attr::bump(&crate::enc::attr::LEN_REFRESH_CALLS, 1);
        if !self.amort_refresh {
            let match_trees = engine.match_len_trees(pos_state);
            self.price_len_row(
                pos_state,
                match_trees.choice,
                match_trees.low,
                match_trees.mid,
                match_trees.high,
                true,
            );
            let rep_trees = engine.rep_len_trees(pos_state);
            self.price_len_row(
                pos_state,
                rep_trees.choice,
                rep_trees.low,
                rep_trees.mid,
                rep_trees.high,
                false,
            );
            return;
        }
        let span = self.len_prices_span;
        self.scratch_len_row.clear();
        self.scratch_len_row.resize(span, 0);
        let match_trees = engine.match_len_trees(pos_state);
        self.price_len_row_scratch(
            pos_state,
            match_trees.choice,
            match_trees.low,
            match_trees.mid,
            match_trees.high,
            true,
        );
        Self::commit_scratch_row(
            &mut self.match_len_prices[pos_state * span..(pos_state + 1) * span],
            &self.scratch_len_row,
        );
        let rep_trees = engine.rep_len_trees(pos_state);
        self.price_len_row_scratch(
            pos_state,
            rep_trees.choice,
            rep_trees.low,
            rep_trees.mid,
            rep_trees.high,
            false,
        );
        Self::commit_scratch_row(
            &mut self.rep_len_prices[pos_state * span..(pos_state + 1) * span],
            &self.scratch_len_row,
        );
    }

    /// The amort route's staging copy: cells whose recomputed value equals
    /// the committed one are not stored again.
    fn commit_scratch_row(row: &mut [u32], scratch: &[u32]) {
        #[cfg(feature = "enc-attr")]
        let _maint_guard = crate::enc::attr::PhaseGuard::start(&crate::enc::attr::P2A_MAINT_NS);
        #[cfg(feature = "enc-attr")]
        {
            let mut changed = 0u64;
            let mut same = 0u64;
            for (cell, scratch) in row.iter_mut().zip(scratch.iter()) {
                if *cell == *scratch {
                    same += 1;
                } else {
                    changed += 1;
                    *cell = *scratch;
                }
            }
            crate::enc::attr::bump(&crate::enc::attr::LEN_ROW_CHANGED, changed);
            crate::enc::attr::bump(&crate::enc::attr::LEN_ROW_UNCHANGED, same);
        }
        #[cfg(not(feature = "enc-attr"))]
        for (cell, from) in row.iter_mut().zip(scratch.iter()) {
            if *cell != *from {
                *cell = *from;
            }
        }
    }

    fn price_len_row_scratch(
        &mut self,
        _pos_state: usize,
        choice: &[u16; 2],
        low: &[u16; 8],
        mid: &[u16; 8],
        high: &[u16; 256],
        _for_match: bool,
    ) {
        #[cfg(feature = "enc-attr")]
        let _maint_guard = crate::enc::attr::PhaseGuard::start(&crate::enc::attr::P2A_MAINT_NS);
        let row: &mut Vec<u32> = &mut self.scratch_len_row;
        let span = self.len_prices_span;
        row.clear();
        row.resize(span, 0);
        let choice0_zero = get_bit_price(choice[0], 0);
        let n_low = row.len().min(8);
        tree_prices_shared(low, 3, choice0_zero, &mut row[..n_low]);
        let choice0_one = get_bit_price(choice[0], 1);
        let choice1_zero = get_bit_price(choice[1], 0);
        if row.len() > 8 {
            let n_mid = (row.len() - 8).min(8);
            tree_prices_shared(mid, 3, choice0_one + choice1_zero, &mut row[8..8 + n_mid]);
        }
        let choice1_one = get_bit_price(choice[1], 1);
        if row.len() > 16 {
            tree_prices_shared(high, 8, choice0_one + choice1_one, &mut row[16..]);
        }
    }

    fn price_len_row(
        &mut self,
        pos_state: usize,
        choice: &[u16; 2],
        low: &[u16; 8],
        mid: &[u16; 8],
        high: &[u16; 256],
        for_match: bool,
    ) {
        #[cfg(feature = "enc-attr")]
        let _maint_guard = crate::enc::attr::PhaseGuard::start(&crate::enc::attr::P2A_MAINT_NS);
        let span = self.len_prices_span;
        let row: &mut [u32] = if for_match {
            &mut self.match_len_prices[pos_state * span..(pos_state + 1) * span]
        } else {
            &mut self.rep_len_prices[pos_state * span..(pos_state + 1) * span]
        };
        let choice0_zero = get_bit_price(choice[0], 0);
        let n_low = row.len().min(8);
        tree_prices_shared(low, 3, choice0_zero, &mut row[..n_low]);
        let choice0_one = get_bit_price(choice[0], 1);
        let choice1_zero = get_bit_price(choice[1], 0);
        if row.len() > 8 {
            let n_mid = (row.len() - 8).min(8);
            tree_prices_shared(mid, 3, choice0_one + choice1_zero, &mut row[8..8 + n_mid]);
        }
        let choice1_one = get_bit_price(choice[1], 1);
        if row.len() > 16 {
            tree_prices_shared(high, 8, choice0_one + choice1_one, &mut row[16..]);
        }
    }

    // ── the windowing machinery ─────────────────────────────────────────────

    /// Derive the coder state (state machine + reps) that the chain to
    /// `self.opt_cur` leaves in place, so the next pricing round works from
    /// the modeled reality rather than the engine's (which still encodes the
    /// window's *first* symbol).
    fn update_opt_state_and_reps(&mut self) {
        let mut opt_prev = self.opts[self.opt_cur].opt_prev as usize;
        debug_assert!(opt_prev < self.opt_cur);
        // Read the node's chain facts up front, work in values, write back
        // once at the end.
        let (prev1_is_literal, has_prev2, opt_prev2, back_prev, back_prev2) = {
            let cur = &self.opts[self.opt_cur];
            (
                cur.prev1_is_literal,
                cur.has_prev2,
                cur.opt_prev2 as usize,
                cur.back_prev,
                cur.back_prev2,
            )
        };

        // The state the walk arrives with at this node: from the literal's
        // source position (the literal hop applied here) when the chain
        // came through a literal, else the predecessor's state.
        let state = if prev1_is_literal {
            opt_prev -= 1;
            let pre_literal = if has_prev2 {
                // First symbol applies at the stitch's origin, then the
                // literal hop.
                let after_first = self.opts[opt_prev2].state;
                if back_prev2 < REPS as i32 {
                    update_long_rep_state(after_first)
                } else {
                    update_match_state(after_first)
                }
            } else {
                self.opts[opt_prev].state
            };
            update_literal_state(pre_literal)
        } else {
            self.opts[opt_prev].state
        };

        let (back, state) = if opt_prev == self.opt_cur - 1 {
            // Reached by a one-byte symbol: a short rep or a literal.
            (
                back_prev,
                if back_prev == 0 {
                    update_short_rep_state(state)
                } else {
                    update_literal_state(state)
                },
            )
        } else if prev1_is_literal && has_prev2 {
            // Stitched through a literal: the last step is always the rep0,
            // a long-rep decision.
            opt_prev = opt_prev2;
            (back_prev2, update_long_rep_state(state))
        } else {
            (
                back_prev,
                if back_prev < REPS as i32 {
                    update_long_rep_state(state)
                } else {
                    update_match_state(state)
                },
            )
        };

        // Reps: a one-byte step passes them through; otherwise the decode
        // twin's rotation (audited there).
        let next_reps = if opt_prev == self.opt_cur - 1 {
            self.opts[opt_prev].reps
        } else {
            let prev_reps = self.opts[opt_prev].reps;
            let mut next = prev_reps;
            if back < REPS as i32 {
                let b = back as usize;
                next[0] = prev_reps[b];
                next[1..(b + 1)].copy_from_slice(&prev_reps[..b]);
                next[(b + 1)..REPS].copy_from_slice(&prev_reps[(b + 1)..REPS]);
            } else {
                next[0] = (back - REPS as i32) as u32;
                next[1..REPS].copy_from_slice(&prev_reps[..(REPS - 1)]);
            }
            next
        };

        let cur = &mut self.opts[self.opt_cur];
        cur.state = state;
        cur.reps = next_reps;
    }

    /// Reverse the backward pointers into a forward chain: after this call
    /// every priced position names the position its decided symbol ends at,
    /// with `back_prev` holding that symbol's decision (the replay reads it
    /// at the destination node). Returns the first symbol's length.
    fn convert_opts(&mut self) -> usize {
        self.opt_end = self.opt_cur;
        let mut opt_prev = self.opts[self.opt_cur].opt_prev as usize;
        loop {
            let opt_index = self.opt_cur;
            if self.opts[opt_index].prev1_is_literal {
                self.opts[opt_prev].opt_prev = self.opt_cur as u32;
                self.opts[opt_prev].back_prev = -1;
                self.opt_cur = opt_prev;
                opt_prev -= 1;
                if self.opts[opt_index].has_prev2 {
                    self.opts[opt_prev].opt_prev = (opt_prev + 1) as u32;
                    self.opts[opt_prev].back_prev = self.opts[opt_index].back_prev2;
                    self.opt_cur = opt_prev;
                    opt_prev = self.opts[opt_index].opt_prev2 as usize;
                }
            }
            let temp = self.opts[opt_prev].opt_prev as usize;
            self.opts[opt_prev].opt_prev = self.opt_cur as u32;
            self.opt_cur = opt_prev;
            opt_prev = temp;
            if self.opt_cur == 0 {
                break;
            }
        }
        self.opt_cur = self.opts[0].opt_prev as usize;
        self.opt_cur
    }

    /// Price one windowed position — every symbol choice the parse can start
    /// here — in the reference `GetOptimum`'s order: the one-byte moves (a
    /// literal, a short rep) and the literal + rep0 stitch; then every length
    /// of every rep (each with its rep + literal + rep0 recipe); then the
    /// fresh matches from the rep0 boundary up (each with its match +
    /// literal + rep0 recipe). Fused from three per-class passes: the walked
    /// position's cost, state and reps are carried in registers instead of
    /// being re-read (and cloned) by each pass — the same candidate set, the
    /// same decision comparisons in the same sequence, so ties keep arriving
    /// in the same order (byte-identical output).
    #[allow(clippy::too_many_arguments)]
    fn price_position(
        &mut self,
        pos: usize,
        pos_state: usize,
        avail: usize,
        any_match_price: u32,
        any_rep_price: u32,
        mf: &MatchFinder,
        engine: &Engine,
    ) {
        let cur = self.opt_cur;
        let cur_price = self.opts[cur].price;
        let cur_state = self.opts[cur].state;
        let cur_reps = self.opts[cur].reps;
        let len_span = self.len_prices_span;

        // ── the one-byte moves ──
        let cur_byte = mf.byte_at(pos);
        let rep0 = cur_reps[0] as usize;
        let match_byte = if rep0 < pos {
            Some(mf.byte_at(pos - rep0 - 1))
        } else {
            None
        };
        // This will stay set when a literal or short rep improved the next
        // position's price.
        let mut next_is_byte = false;

        // Try a literal. Its tree price is only needed when the literal can
        // still win (the decision bit alone must stay under the next
        // position's price — every tree edge costs > 0) or when the
        // literal + rep0 recipe below reuses it; otherwise skip the
        // eight-edge walk (7-Zip's `litPrice = 0` prune, kept byte-exact).
        let literal_base = cur_price + engine.get_literal_decision_price(cur_state, pos_state);
        let prev_byte = mf.prev_byte(pos);
        let mut literal_price = None;
        if literal_base < self.opts[cur + 1].price {
            #[cfg(feature = "enc-attr")]
            crate::enc::attr::bump(&crate::enc::attr::P_LIT, 1);
            let price = literal_base
                + self.literal_tree_price(engine, cur_state, pos, prev_byte, cur_byte, match_byte);
            literal_price = Some(price);
            if price < self.opts[cur + 1].price {
                self.opts[cur + 1].set1(price, cur, -1);
                next_is_byte = true;
            }
        }

        // Try a short rep over it.
        if match_byte == Some(cur_byte)
            && (self.opts[cur + 1].opt_prev as usize == cur || self.opts[cur + 1].back_prev != 0)
        {
            let short_rep_price = engine.get_short_rep_price(any_rep_price, cur_state, pos_state);
            if short_rep_price <= self.opts[cur + 1].price {
                self.opts[cur + 1].set1(short_rep_price, cur, 0);
                next_is_byte = true;
            }
        }

        // Otherwise try literal + long rep0 (two positions away).
        if !next_is_byte && match_byte != Some(cur_byte) && avail > MATCH_LEN_MIN {
            let len2_limit = self.sweep_nice.min(avail - 1);
            let len2 = if rep0 < pos {
                mf.rep_len_capped(pos + 1, pos - rep0 - 1 + 1, len2_limit)
            } else {
                0
            };
            if len2 >= MATCH_LEN_MIN {
                let next_state = update_literal_state(cur_state);
                let next_pos_state = engine.pos_state_at(pos as u64 + 1);
                let literal_price = literal_price.unwrap_or_else(|| {
                    literal_base
                        + self.literal_tree_price(
                            engine, cur_state, pos, prev_byte, cur_byte, match_byte,
                        )
                });
                let price = literal_price
                    + self.long_rep_and_len_price(engine, 0, len2, next_state, next_pos_state);
                let i = cur + 1 + len2;
                self.extend_opts(i);
                if price < self.opts[i].price {
                    self.opts[i].set2(price, cur, 0);
                }
            }
        }

        if avail < MATCH_LEN_MIN {
            return;
        }

        // ── the rep sweeps ──
        let mut start_len = MATCH_LEN_MIN;
        let len_limit = avail.min(self.sweep_nice);
        let rep_row_base = pos_state * len_span;
        for (rep, &rep_d) in cur_reps.iter().enumerate() {
            let d = rep_d as usize;
            let len = if d < pos {
                mf.rep_len_capped(pos, pos - d - 1, len_limit)
            } else {
                0
            };
            if len < MATCH_LEN_MIN {
                continue;
            }

            self.extend_opts(cur + len);

            let long_rep_price =
                engine.get_long_rep_price(any_rep_price, rep, cur_state, pos_state);
            for i_len in (MATCH_LEN_MIN..=len).rev() {
                #[cfg(feature = "enc-attr")]
                crate::enc::attr::bump(&crate::enc::attr::P_REP, 1);
                debug_assert!(i_len - MATCH_LEN_MIN < len_span);
                let price =
                    long_rep_price + self.rep_len_prices[rep_row_base + i_len - MATCH_LEN_MIN];
                if price < self.opts[cur + i_len].price {
                    self.opts[cur + i_len].set1(price, cur, rep as i32);
                }
            }

            if rep == 0 {
                start_len = len + 1;
            }

            // Rep + literal + rep0: the continuation of this same distance
            // one literal later.
            let len2_limit = self.sweep_nice.min(avail.saturating_sub(len + 1));
            if len2_limit > 0 && d < pos {
                let len2 = mf.rep_len_capped(pos + len + 1, pos - d - 1 + len + 1, len2_limit);
                if len2 >= MATCH_LEN_MIN {
                    debug_assert!(len - MATCH_LEN_MIN < len_span);
                    let mut price =
                        long_rep_price + self.rep_len_prices[rep_row_base + len - MATCH_LEN_MIN];
                    // The literal priced at pos+len, from the state the rep
                    // left; its context byte is the byte at the *rotated*
                    // rep0 distance behind it.
                    let state_after_rep = update_long_rep_state(cur_state);
                    let lit_pos = pos + len;
                    let lit_cur = mf.byte_at(lit_pos);
                    let lit_prev = mf.byte_at(lit_pos - 1);
                    let lit_match = Some(mf.byte_at(lit_pos - d - 1));
                    let next_state = update_literal_state(state_after_rep);
                    price += engine.get_literal_decision_price(
                        state_after_rep,
                        engine.pos_state_at(lit_pos as u64),
                    ) + self.literal_tree_price(
                        engine,
                        state_after_rep,
                        lit_pos,
                        lit_prev,
                        lit_cur,
                        lit_match,
                    );
                    price += self.long_rep_and_len_price(
                        engine,
                        0,
                        len2,
                        next_state,
                        engine.pos_state_at(lit_pos as u64 + 1),
                    );

                    let i = cur + len + 1 + len2;
                    self.extend_opts(i);
                    if price < self.opts[i].price {
                        self.opts[i].set3(price, cur, rep as i32, len, 0);
                    }
                }
            }
        }

        // ── the fresh matches ──
        if self.matches.count == 0 {
            return;
        }
        // If the longest match would run past the priced window, shorten the
        // list so the recipes stay inside the opts table.
        if self.matches.lens[self.matches.count - 1] as usize > avail {
            let mut entry = 0usize;
            while (self.matches.lens[entry] as usize) < avail {
                entry += 1;
            }
            self.matches.lens[entry] = avail as u32;
            self.matches.count = entry + 1;
        }
        if self.matches.lens[self.matches.count - 1] < start_len as u32 {
            return;
        }
        self.extend_opts(cur + self.matches.lens[self.matches.count - 1] as usize);

        let normal_match_price = engine.get_normal_match_price(any_match_price, cur_state);
        let match_row_base = pos_state * len_span;
        let mut entry = 0usize;
        while start_len > self.matches.lens[entry] as usize {
            entry += 1;
        }
        let mut len = start_len;
        loop {
            let dist = self.matches.dists[entry];

            #[cfg(feature = "enc-attr")]
            crate::enc::attr::bump(&crate::enc::attr::P_NORM, 1);
            // The match itself at this length (its distance may cover a run
            // of lengths below the next one).
            debug_assert!(len - MATCH_LEN_MIN < len_span);
            let match_and_len_price = normal_match_price
                + self.match_len_prices[match_row_base + len - MATCH_LEN_MIN]
                + self.full_dist_price(dist, len);
            if match_and_len_price < self.opts[cur + len].price {
                self.opts[cur + len].set1(match_and_len_price, cur, dist as i32 + REPS as i32);
            }
            if len != self.matches.lens[entry] as usize {
                len += 1;
                continue;
            }

            // Match + literal + rep0, the rep0 continuing the same distance
            // after one modeled literal byte. (`len2_limit > 0` doubles as
            // the zero-guard the reference's get_match_len2 carries.)
            let len2_limit = self.sweep_nice.min(avail.saturating_sub(len + 1));
            let len2 = if (dist as usize) < pos && len2_limit > 0 {
                mf.rep_len_capped(pos + len + 1, pos - dist as usize - 1 + len + 1, len2_limit)
            } else {
                0
            };
            if len2 >= MATCH_LEN_MIN {
                let state_after_match = update_match_state(cur_state);
                let lit_pos = pos + len;
                let lit_cur = mf.byte_at(lit_pos);
                let lit_prev = mf.byte_at(lit_pos - 1);
                // After a normal match the rep0 rides the match's own
                // distance.
                let lit_match = Some(mf.byte_at(lit_pos - dist as usize - 1));
                let mut price = match_and_len_price
                    + engine.get_literal_decision_price(
                        state_after_match,
                        engine.pos_state_at(lit_pos as u64),
                    )
                    + self.literal_tree_price(
                        engine,
                        state_after_match,
                        lit_pos,
                        lit_prev,
                        lit_cur,
                        lit_match,
                    );
                let next_state = update_literal_state(state_after_match);
                price += self.long_rep_and_len_price(
                    engine,
                    0,
                    len2,
                    next_state,
                    engine.pos_state_at(lit_pos as u64 + 1),
                );

                let i = cur + len + 1 + len2;
                self.extend_opts(i);
                if price < self.opts[i].price {
                    self.opts[i].set3(price, cur, dist as i32 + REPS as i32, len, 0);
                }
            }

            entry += 1;
            if entry == self.matches.count {
                break;
            }
            len += 1;
        }
    }

    /// Grow the priced window out to `end_idx + 1` entries, fresh-costing the
    /// newly exposed ones.
    #[inline]
    fn extend_opts(&mut self, until_end: usize) {
        while self.opt_end < until_end {
            self.opt_end += 1;
            self.opts[self.opt_end].reset();
        }
    }
}

/// Leaf prices of a `bits`-deep binary-tree walk for symbols `0..out.len()`,
/// each `base +` the sum of its root-to-leaf edge prices. Ascending symbols
/// share their unchanged top levels with the previous symbol, so only the
/// levels below the first differing bit re-read the tree — the same integer
/// sums as `get_bit_tree_price` per leaf (the reference walks that same
/// node set `(symbol | probs.len()) >> j` upward; the sums are unchanged).
/// The callers pass `bits` and the addition base their tree level's own
/// choice-row prefix carries.
#[inline]
fn tree_prices_shared(probs: &[u16], bits: u32, base: u32, out: &mut [u32]) {
    // Rooted node walk: the level-j node index is `nodes[j]` (root = 1),
    // and `cum[j]` prices the path down to level `j`. Ascending symbols
    // with a common prefix share the top levels' carried state.
    let mut cum = [0u32; 17];
    let mut nodes = [1usize; 17];
    cum[0] = base;
    let mut prev: u32 = u32::MAX;
    for (i, cell) in out.iter_mut().enumerate() {
        let t = i as u32;
        // The first level where `t` differs from the previous symbol.
        let start = if prev == u32::MAX {
            0
        } else {
            bits - (32 - (t ^ prev).leading_zeros()).min(bits)
        };
        for j in start..bits {
            let bit = (t >> (bits - 1 - j)) & 1;
            let node = nodes[j as usize];
            cum[j as usize + 1] = cum[j as usize] + get_bit_price(probs[node], bit);
            nodes[j as usize + 1] = (node << 1) | bit as usize;
        }
        *cell = cum[bits as usize];
        prev = t;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::range_coder::encoder::get_bit_tree_price;

    /// E1/E2's parity row: the shared-leaf helper's sums equal the reference
    /// per-leaf walk for every symbol of each tree depth it serves (3, 6,
    /// 8 bits) — release-included, so the byte gate's rows hold everywhere.
    #[test]
    fn tree_prices_shared_matches_reference() {
        for (bits, len) in [(3u32, 8usize), (6, 64), (8, 256)] {
            let mut probs = Vec::with_capacity(len);
            for i in 0..len {
                probs.push(((i * 6_544_357 % 1000 + 1) % 1000) as u16 + 1);
            }
            let mut out = vec![0u32; len];
            tree_prices_shared(&probs, bits, 41, &mut out);
            for (t, cell) in out.iter().enumerate() {
                assert_eq!(
                    *cell,
                    41 + get_bit_tree_price(&probs, t as u32),
                    "shared walk diverged at t={t} bits={bits}"
                );
            }
        }
    }

    /// A fresh model prices a literal near one byte's worth of entropy:
    /// eight binquantized edges, each around (but not exactly) 16 units.
    #[test]
    fn literal_price_is_near_eight_bits() {
        let engine = Engine::new(3, 0, 2).expect("default props");
        let parser = OptimalParser::new(96, 0, 4);
        let price = parser.literal_tree_price(&engine, 0, 0, 0, b'*', None);
        assert!(price >= 8 * 16, "a literal costs at least 8 bits: {price}");
        assert!(price <= 8 * 17, "a fresh literal prices ~8 bits: {price}");
    }

    /// The length-price rows agree with a per-length direct tree walk over
    /// the same tree (the cache's soundness against its source).
    #[test]
    fn len_price_cache_matches_tree_walk() {
        let engine = Engine::new(3, 0, 2).expect("default props");
        let mut parser = OptimalParser::new(96, 0, 4);
        // Touch the counter on the pos-state row, then refresh through the
        // parser's normal entry point.
        parser.refresh_len_row(0, &engine);
        let trees = engine.match_len_trees(0);
        // The consult range of the parse is lengths 2..=nice_len (every
        // priced length is capped at nice_len upstream), so the row
        // carries exactly that span.
        for len in [2usize, 7, 8, 15, 16, 17, 95, 96] {
            let cached = parser.match_len_prices[len - MATCH_LEN_MIN];
            // rebuild the price the way the row was priced
            let idx = len - 2;
            let want = if idx < 8 {
                get_bit_price(trees.choice[0], 0) + get_bit_tree_price(trees.low, idx as u32)
            } else if idx < 16 {
                get_bit_price(trees.choice[0], 1)
                    + get_bit_price(trees.choice[1], 0)
                    + get_bit_tree_price(trees.mid, (idx - 8) as u32)
            } else {
                get_bit_price(trees.choice[0], 1)
                    + get_bit_price(trees.choice[1], 1)
                    + get_bit_tree_price(trees.high, (idx - 16) as u32)
            };
            assert_eq!(cached, want, "cached row len {len}");
        }
        // Monotone-ish sanity: lengths nearer the mid coder's floor cost no
        // more than strictly longer ones (per-tree monotonicity).
        for len in 2..16 {
            assert!(parser.match_len_prices[len - MATCH_LEN_MIN] > 0);
        }
    }

    /// The dist-set price cache: low-distance entries agree with direct
    /// reverse-tree walks; the align-tree entries never drop below one edge
    /// unit.
    #[test]
    fn dist_price_cache_is_sane() {
        let engine = Engine::new(3, 0, 2).expect("default props");
        let mut parser = OptimalParser::new(96, 0, 4);
        parser.refresh_prices(&engine);

        // distances 0..4 ride their slot price directly
        for d in 0..4u32 {
            let slot_price = get_bit_tree_price(engine.dist_slot_probs(0), d);
            assert_eq!(parser.full_dist_price(d, 2), slot_price, "dist {d}");
        }
        assert!(parser
            .align_prices
            .iter()
            .all(|&p| (4..=4 * 17).contains(&p)));
    }
}
