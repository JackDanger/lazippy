//! Native LZMA decode engine: the state machine, literal decoder, match
//! decoder, and length/position decoders that together replace the
//! `lzma-rust2` decode wrapper (Phase 2).
//!
//! Probability-update rules, state transitions, and distance math are ported
//! one-to-one from the proven reference decoder semantics (the `lzma-rust2`
//! /LZMA SDK rules 7zippy has oracle-tested since Phase 1), while the hot
//! path reads a raw byte slice and fills an exact-capacity output vector —
//! no `Read`/`Write` trait layer, no generic plumbing.

use super::attr;
use super::dict::{Dict, RingWindow, Window};
use super::spec_attr;
use crate::error::{LazippyError, LazippyResult};
use crate::range_coder::decoder::RangeDecoder;
use crate::range_coder::decoder::PROB_INIT;

pub(crate) const STATES: usize = 12;
const LIT_STATES: u8 = 7;
pub(crate) const POS_STATES_MAX: usize = 16;
const LOW_SYMBOLS: usize = 1 << 3;
const MID_SYMBOLS: usize = 1 << 3;
const HIGH_SYMBOLS: usize = 1 << 8;
pub(crate) const MATCH_LEN_MIN: usize = 2;
const DIST_STATES: usize = 4;
const DIST_SLOTS: usize = 64;
const DIST_MODEL_START: usize = 4;
const DIST_MODEL_END: usize = 14;
pub(crate) const ALIGN_BITS: usize = 4;
const REPS: usize = 4;

/// `DIST_SPECIAL_INDEX[i]` / `DIST_SPECIAL_END[i]` give the reverse-tree
/// probability range that models slot `DIST_MODEL_START + i`.
const DIST_SPECIAL_INDEX: [usize; 10] = [0, 2, 4, 8, 12, 20, 28, 44, 60, 92];
const DIST_SPECIAL_END: [usize; 10] = [2, 4, 8, 12, 20, 28, 44, 60, 92, 124];

/// The decoder state: probability models, the LZMA state machine, and the
/// most-recent match distances.
pub(crate) struct Engine {
    lc_bits: u8,
    lp_mask: u32,
    pos_mask: u32,
    /// Monotonic decode position (never wrapped) for context models.
    global_pos: u64,

    state: u8,
    reps: [u32; REPS],
    end_marker: bool,
    /// Debug-only: set by decode_exact when tracing.
    target_len: Option<usize>,

    is_match: [[u16; POS_STATES_MAX]; STATES],
    is_rep: [u16; STATES],
    is_rep0: [u16; STATES],
    is_rep1: [u16; STATES],
    is_rep2: [u16; STATES],
    is_rep0_long: [[u16; POS_STATES_MAX]; STATES],
    dist_slots: [[u16; DIST_SLOTS]; DIST_STATES],
    /// The distance-footer reverse trees (`124` live slots), padded to
    /// `256` so the fan-out walk's discarded last-level child loads stay in
    /// bounds without a per-slot special case.
    dist_special: [u16; 256],
    dist_align: [u16; 1 << ALIGN_BITS],

    len: LengthCoder,
    rep_len: LengthCoder,
    /// One fixed-size sub-coder row per `(lc, lp)` literal context; indexing
    /// a `[u16; 0x300]` row keeps the tree walks' bounds checks constant.
    /// Rows are padded from `0x300` to a power-of-two stride, so the hot
    /// path's row base sits at a pure shift of the sub-coder index.
    literal_probs: Box<[[u16; 0x400]]>,

    /// Precomputed literal-context constant, `8 - lc_bits`: with `lp == 0`
    /// (the common preset) the sub-coder index needs no mask arithmetic on
    /// the decode position at all.
    literal_sub_stride: u32,
}

impl Engine {
    pub(crate) fn new(lc: u32, lp: u32, pb: u32) -> LazippyResult<Self> {
        if lc > 8 || lp > 4 || pb > 4 {
            return Err(LazippyError::invalid_header(format!(
                "invalid LZMA props lc={lc} lp={lp} pb={pb}"
            )));
        }
        Ok(Self {
            lc_bits: lc as u8,
            lp_mask: (1u32 << lp).wrapping_sub(1),
            pos_mask: (1u32 << pb).wrapping_sub(1),
            global_pos: 0,
            state: 0,
            reps: [0; REPS],
            end_marker: false,
            target_len: None,
            is_match: fresh2(),
            is_rep: fresh(),
            is_rep0: fresh(),
            is_rep1: fresh(),
            is_rep2: fresh(),
            is_rep0_long: fresh2(),
            dist_slots: fresh2(),
            dist_special: fresh(),
            dist_align: fresh(),
            len: LengthCoder::new(),
            rep_len: LengthCoder::new(),
            literal_probs: vec![[PROB_INIT; 0x400]; 1usize << (lc + lp)].into_boxed_slice(),
            literal_sub_stride: 8 - lc,
        })
    }

    fn state_is_literal(&self) -> bool {
        self.state < LIT_STATES
    }

    /// Sync the literal-context position with the walker's window position
    /// (LZMA2 dict resets, uncompressed chunks, and fresh props engines).
    pub(crate) fn set_window_pos(&mut self, pos: usize) {
        self.global_pos = pos as u64;
    }

    /// Reset the whole probability model, state and reps — the LZMA2
    /// "reset state" chunk semantics (probability tables are re-initialized
    /// in place; allocations are reused).
    pub(crate) fn reset(&mut self) {
        self.state = 0;
        self.reps = [0; REPS];
        self.end_marker = false;
        for probs in self.is_match.iter_mut().flat_map(|row| row.iter_mut()) {
            *probs = PROB_INIT;
        }
        for probs in self
            .is_rep
            .iter_mut()
            .chain(self.is_rep0.iter_mut())
            .chain(self.is_rep1.iter_mut())
            .chain(self.is_rep2.iter_mut())
        {
            *probs = PROB_INIT;
        }
        for row in self.is_rep0_long.iter_mut() {
            for p in row.iter_mut() {
                *p = PROB_INIT;
            }
        }
        for row in self.dist_slots.iter_mut() {
            for p in row.iter_mut() {
                *p = PROB_INIT;
            }
        }
        self.dist_special = fresh();
        self.dist_align = fresh();
        self.len.reset();
        self.rep_len.reset();
        for row in self.literal_probs.iter_mut() {
            for p in row.iter_mut() {
                *p = PROB_INIT;
            }
        }
    }

    fn update_literal_state(&mut self) {
        self.state = if self.state <= 3 {
            0
        } else if self.state <= 9 {
            self.state - 3
        } else {
            self.state - 6
        };
    }

    fn update_match_state(&mut self) {
        self.state = if self.state < LIT_STATES { 7 } else { 10 };
    }

    fn update_long_rep_state(&mut self) {
        self.state = if self.state < LIT_STATES { 8 } else { 11 };
    }

    fn update_short_rep_state(&mut self) {
        self.state = if self.state < LIT_STATES { 9 } else { 11 };
    }

    /// Decode exactly `target_len` bytes into `out` (an explicit-size LZMA
    /// stream, as stored by 7z folders).
    ///
    /// # Errors
    /// [`LazippyError::RangeCoder`] for distance corruption, and
    /// [`LazippyError::Truncated`]-style errors bubble from the range coder
    /// for truncated streams.
    #[cfg_attr(not(feature = "ring-window"), allow(dead_code))] // ring A/B + tests
    pub(crate) fn decode_exact(
        &mut self,
        rc: &mut RangeDecoder,
        dict: &mut Dict,
        out: &mut Vec<u8>,
        target_len: usize,
    ) -> LazippyResult<()> {
        self.decode_exact_in(rc, &mut RingWindow { dict, out }, target_len)
    }

    /// [`Self::decode_exact`] over any [`Window`] — the ring dictionary
    /// (`RingWindow`) or the output-backed one (`FlatWindow`, where the
    /// decoded output *is* the dictionary and every byte is written once).
    pub(crate) fn decode_exact_in<W: Window>(
        &mut self,
        rc: &mut RangeDecoder,
        win: &mut W,
        target_len: usize,
    ) -> LazippyResult<()> {
        // Run the walk on a frame-local copy of the coder so its
        // `range`/`code`/`pos` live in registers across symbols instead of
        // round-tripping through the caller's struct (a store-to-load
        // forward on the bit chain at every walk boundary).
        let mut local = rc.local_copy();
        let result = self.decode_exact_walk(&mut local, win, target_len);
        *rc = local;
        result
    }

    #[inline(always)]
    fn decode_exact_walk<W: Window>(
        &mut self,
        rc: &mut RangeDecoder,
        win: &mut W,
        target_len: usize,
    ) -> LazippyResult<()> {
        self.target_len = Some(target_len);
        while win.out_len() < target_len {
            if self.end_marker {
                return Err(LazippyError::range_coder(
                    "end-of-stream marker before the declared size",
                ));
            }
            win.ensure_room();
            let pos_state = (self.global_pos & self.pos_mask as u64) as usize;
            let is_match_slot = &mut self.is_match[self.state as usize][pos_state];
            // Spec-redesign opening condition 3 instrument (no-op without
            // `spec-attr`): the 1-bit decision walk's frozen slot + rc
            // state snapshot, folded by the matching `bit_end` below.
            spec_attr::bit_begin(
                spec_attr::C3_IS_MATCH,
                *is_match_slot,
                rc.code(),
                rc.range(),
            );
            let bit = rc.decode_bit(is_match_slot);
            attr::bump(attr::SLOT_IS_MATCH, 1);
            spec_attr::bit_end(bit);
            if bit == 0 {
                self.decode_literal(rc, win);
            } else {
                let rep_slot = &mut self.is_rep[self.state as usize];
                spec_attr::bit_begin(spec_attr::C3_REP_DECISION, *rep_slot, rc.code(), rc.range());
                let rep_bit = rc.decode_bit(rep_slot);
                attr::bump(attr::SLOT_REP_DECISION, 1);
                spec_attr::bit_end(rep_bit);
                if rep_bit == 0 {
                    self.decode_match(rc, win, pos_state)?;
                } else {
                    self.decode_rep_match(rc, win, pos_state)?;
                }
            }
        }
        Ok(())
    }

    /// Decode with a trailing end-of-stream marker (unknown-size streams,
    /// e.g. a classic `.lzma` file with `uncompressed_size = -1`). The walk
    /// stops at the end-marker symbol, at the caller's output cap, or as an
    /// error — never unbounded (`markerless` bodies would otherwise grow
    /// forever; the fuzz harness OOM'd on a 20-byte crafted input).
    #[cfg_attr(not(feature = "ring-window"), allow(dead_code))] // ring A/B + tests
    pub(crate) fn decode_to_marker(
        &mut self,
        rc: &mut RangeDecoder,
        dict: &mut Dict,
        out: &mut Vec<u8>,
        out_cap: usize,
    ) -> LazippyResult<()> {
        self.decode_to_marker_in(rc, &mut RingWindow { dict, out }, out_cap)
    }

    /// [`Self::decode_to_marker`] over any [`Window`].
    pub(crate) fn decode_to_marker_in<W: Window>(
        &mut self,
        rc: &mut RangeDecoder,
        win: &mut W,
        out_cap: usize,
    ) -> LazippyResult<()> {
        // Frame-local coder, as in `decode_exact_in`.
        let mut local = rc.local_copy();
        let result = self.decode_to_marker_walk(&mut local, win, out_cap);
        *rc = local;
        result
    }

    #[inline(always)]
    fn decode_to_marker_walk<W: Window>(
        &mut self,
        rc: &mut RangeDecoder,
        win: &mut W,
        out_cap: usize,
    ) -> LazippyResult<()> {
        while !self.end_marker {
            if win.out_len() >= out_cap {
                return Err(LazippyError::range_coder(format!(
                    "unsized stream exceeded the {} MiB output cap before its end marker",
                    out_cap >> 20,
                )));
            }
            win.ensure_room();
            let pos_state = (self.global_pos & self.pos_mask as u64) as usize;
            let is_match_slot = &mut self.is_match[self.state as usize][pos_state];
            // The condition-3 instrument rides this loop's decision walks
            // exactly as in `decode_exact` above (no-op without
            // `spec-attr`).
            spec_attr::bit_begin(
                spec_attr::C3_IS_MATCH,
                *is_match_slot,
                rc.code(),
                rc.range(),
            );
            let bit = rc.decode_bit(is_match_slot);
            attr::bump(attr::SLOT_IS_MATCH, 1);
            spec_attr::bit_end(bit);
            if bit == 0 {
                self.decode_literal(rc, win);
            } else {
                let rep_slot = &mut self.is_rep[self.state as usize];
                spec_attr::bit_begin(spec_attr::C3_REP_DECISION, *rep_slot, rc.code(), rc.range());
                let rep_bit = rc.decode_bit(rep_slot);
                attr::bump(attr::SLOT_REP_DECISION, 1);
                spec_attr::bit_end(rep_bit);
                if rep_bit == 0 {
                    self.decode_match(rc, win, pos_state)?;
                } else {
                    self.decode_rep_match(rc, win, pos_state)?;
                }
            }
        }
        Ok(())
    }

    #[inline(always)]
    fn decode_literal<W: Window>(&mut self, rc: &mut RangeDecoder, win: &mut W) {
        attr::bump(attr::SLOT_SYM_LITERAL, 1);
        let prev = win.get_byte(0);
        let in_literal_state = self.state_is_literal();
        let reps0 = self.reps[0];
        // With lp == 0 (the common lc=3/lp=0 preset) the position term of the
        // sub-coder index is always zero: the row base needs only the shifted
        // previous-byte context — no mask arithmetic on global_pos. The branch
        // is engine-constructor-stable, so it predicts perfectly.
        let sub = if self.lp_mask == 0 {
            (prev as u32 >> self.literal_sub_stride) as usize
        } else {
            literal_sub_index(
                prev,
                self.global_pos as usize,
                self.lp_mask as usize,
                self.lc_bits,
            )
        };
        // Locate the row once, before the bit loop. The production walks
        // take the whole padded `[u16; 0x400]` row (the child fan-out's
        // discarded last-level loads land in the padding); the
        // `single-bit-chain` A/B walks use its `0x300` probability tree.
        let row = &mut self.literal_probs[sub];

        let symbol: u32;
        if in_literal_state {
            // Spec-redesign family instrument (no-op without `spec-attr`):
            // snapshot the frozen row + rc state; the walk's truth is folded
            // by the matching `literal_end` below. The last two arguments
            // are the H81 row keys for the reopening-condition-1 class
            // measurement: the walk's already-computed sub-coder index and
            // the prev-byte run class off the decoded stream's tail.
            spec_attr::literal_begin(
                &row[..0x300],
                rc.code(),
                rc.range(),
                sub,
                spec_attr::run_class_of(win.output()),
            );
            #[cfg(feature = "single-bit-chain")]
            {
                let probs = &mut row[..0x300];
                let mut sym = 1u32;
                while sym < 0x100 {
                    sym = (sym << 1) | rc.decode_bit(&mut probs[sym as usize]);
                }
                symbol = sym;
            }
            #[cfg(not(feature = "single-bit-chain"))]
            {
                symbol = 0x100 | rc.decode_literal_fanout(row);
            }
            attr::bump(attr::SLOT_LIT_NORMAL, 8);
        } else {
            let match_byte = win.get_byte(reps0 as usize) as u32;
            // Spec-redesign condition-2 instrument (no-op without
            // `spec-attr`): snapshot the frozen full row + rc state + the
            // leading-run byte this walk's lanes are biased against; the
            // same `literal_end` below folds the matched replay.
            spec_attr::matched_begin(&row[..0x300], rc.code(), rc.range(), match_byte);
            #[cfg(feature = "single-bit-chain")]
            {
                let probs = &mut row[..0x300];
                let mut match_byte = match_byte;
                let mut sym = 1u32;
                let mut offset: u32 = 0x100;
                while sym < 0x100 {
                    match_byte <<= 1;
                    let match_bit = match_byte & offset;
                    let bit = rc.decode_bit(&mut probs[(offset + match_bit + sym) as usize]);
                    sym = (sym << 1) | bit;
                    offset &= (0u32.wrapping_sub(bit)) ^ !match_bit;
                }
                symbol = sym;
            }
            #[cfg(not(feature = "single-bit-chain"))]
            {
                symbol = 0x100 | rc.decode_matched_literal_fanout(row, match_byte);
            }
            attr::bump(attr::SLOT_LIT_MATCHED, 8);
        }
        let byte = symbol as u8;
        spec_attr::literal_end(byte);
        win.push_literal(byte);
        self.global_pos += 1;
        self.update_literal_state();
    }

    #[inline(always)]
    fn decode_match<W: Window>(
        &mut self,
        rc: &mut RangeDecoder,
        win: &mut W,
        pos_state: usize,
    ) -> LazippyResult<()> {
        attr::bump(attr::SLOT_SYM_MATCH, 1);
        self.update_match_state();
        self.reps[3] = self.reps[2];
        self.reps[2] = self.reps[1];
        self.reps[1] = self.reps[0];

        let len = self.len.decode(pos_state, rc);

        let dist_state = dist_state_for(len);
        spec_attr::tree_begin(
            spec_attr::C3_DIST_SLOT,
            &self.dist_slots[dist_state],
            false,
            rc.code(),
            rc.range(),
        );
        #[cfg(feature = "single-bit-chain")]
        let slot = rc.decode_bit_tree(&mut self.dist_slots[dist_state]);
        #[cfg(not(feature = "single-bit-chain"))]
        let slot = rc.decode_tree_fanout::<DIST_SLOTS, false>(&mut self.dist_slots[dist_state]);
        spec_attr::tree_end(slot);
        attr::bump(attr::SLOT_DIST_SLOT, 6);

        let mut dist: u32;
        if (slot as usize) < DIST_MODEL_START {
            dist = slot;
        } else {
            let limit = (slot >> 1) - 1;
            dist = (2 | (slot & 1)) << limit;
            let column = slot as usize - DIST_MODEL_START;
            if (slot as usize) < DIST_MODEL_END {
                let lo = DIST_SPECIAL_INDEX[column];
                let hi = DIST_SPECIAL_END[column];
                spec_attr::tree_begin(
                    spec_attr::C3_DIST_SPECIAL,
                    &self.dist_special[lo..hi],
                    true,
                    rc.code(),
                    rc.range(),
                );
                #[cfg(feature = "single-bit-chain")]
                let footer = rc.decode_reverse_bit_tree(&mut self.dist_special[lo..hi]);
                #[cfg(not(feature = "single-bit-chain"))]
                let footer = rc.decode_reverse_fanout_at(&mut self.dist_special, lo, limit);
                spec_attr::tree_end(footer);
                dist += footer;
                attr::bump(attr::SLOT_DIST_SPECIAL, (hi - lo) as u64);
            } else {
                dist += (rc.decode_direct_bits(limit - ALIGN_BITS as u32)) << ALIGN_BITS;
                spec_attr::tree_begin(
                    spec_attr::C3_DIST_ALIGN,
                    &self.dist_align,
                    true,
                    rc.code(),
                    rc.range(),
                );
                #[cfg(feature = "single-bit-chain")]
                let align = rc.decode_reverse_bit_tree(&mut self.dist_align);
                #[cfg(not(feature = "single-bit-chain"))]
                let align =
                    rc.decode_tree_fanout::<{ 1 << ALIGN_BITS }, true>(&mut self.dist_align);
                spec_attr::tree_end(align);
                dist += align;
                attr::bump(attr::SLOT_DIST_DIRECT, (limit - ALIGN_BITS as u32) as u64);
                attr::bump(attr::SLOT_DIST_ALIGN, 4);
            }
        }

        if dist == 0xFFFF_FFFF {
            self.end_marker = true;
            if std::env::var_os("LAZIPPY_TRACE").is_some() {
                eprintln!(
                    "[engine] end marker at out.len={} target={:?} pos={} {}",
                    win.out_len(),
                    self.target_len.map(|v| v.to_string()).unwrap_or("-".into()),
                    rc.consumed(),
                    len
                );
            }
            return Ok(());
        }
        self.reps[0] = dist;
        let dist_us = dist as usize;
        win.repeat(dist_us, len as usize)?;
        attr::bump(attr::SLOT_DICT_MATCH_BYTES, len as u64);
        self.global_pos += len as u64;
        Ok(())
    }

    #[inline(always)]
    fn decode_rep_match<W: Window>(
        &mut self,
        rc: &mut RangeDecoder,
        win: &mut W,
        pos_state: usize,
    ) -> LazippyResult<()> {
        attr::bump(attr::SLOT_SYM_REP_MATCH, 1);
        // The rep-decision chain: each decision bit is its own 1-bit walk
        // for the condition-3 instrument (the chain's branches select the
        // next tree, which the instrument measures walk-by-walk).
        let s = self.state as usize;
        spec_attr::bit_begin(
            spec_attr::C3_REP_DECISION,
            self.is_rep0[s],
            rc.code(),
            rc.range(),
        );
        let rep0_bit = rc.decode_bit(&mut self.is_rep0[s]);
        spec_attr::bit_end(rep0_bit);
        if rep0_bit == 0 {
            attr::bump(attr::SLOT_REP_DECISION, 1);
            spec_attr::bit_begin(
                spec_attr::C3_REP_DECISION,
                self.is_rep0_long[s][pos_state],
                rc.code(),
                rc.range(),
            );
            let long_bit = rc.decode_bit(&mut self.is_rep0_long[s][pos_state]);
            spec_attr::bit_end(long_bit);
            if long_bit == 0 {
                attr::bump(attr::SLOT_REP_DECISION, 1);
                attr::bump(attr::SLOT_SYM_SHORT_REP, 1);
                self.update_short_rep_state();
                // A short rep is a 1-byte match at `reps[0]`.
                win.repeat(self.reps[0] as usize, 1)?;
                self.global_pos += 1;
                return Ok(());
            }
            attr::bump(attr::SLOT_REP_DECISION, 1);
        } else {
            attr::bump(attr::SLOT_REP_DECISION, 1);
            let tmp: u32;
            spec_attr::bit_begin(
                spec_attr::C3_REP_DECISION,
                self.is_rep1[s],
                rc.code(),
                rc.range(),
            );
            let rep1_bit = rc.decode_bit(&mut self.is_rep1[s]);
            spec_attr::bit_end(rep1_bit);
            if rep1_bit == 0 {
                attr::bump(attr::SLOT_REP_DECISION, 1);
                tmp = self.reps[1];
            } else {
                attr::bump(attr::SLOT_REP_DECISION, 1);
                spec_attr::bit_begin(
                    spec_attr::C3_REP_DECISION,
                    self.is_rep2[s],
                    rc.code(),
                    rc.range(),
                );
                let rep2_bit = rc.decode_bit(&mut self.is_rep2[s]);
                spec_attr::bit_end(rep2_bit);
                if rep2_bit == 0 {
                    attr::bump(attr::SLOT_REP_DECISION, 1);
                    tmp = self.reps[2];
                } else {
                    attr::bump(attr::SLOT_REP_DECISION, 1);
                    tmp = self.reps[3];
                    self.reps[3] = self.reps[2];
                }
                self.reps[2] = self.reps[1];
            }
            self.reps[1] = self.reps[0];
            self.reps[0] = tmp;
        }

        self.update_long_rep_state();
        let len = self.rep_len.decode(pos_state, rc);
        let dist = self.reps[0] as usize;
        win.repeat(dist, len as usize)?;
        attr::bump(attr::SLOT_DICT_MATCH_BYTES, len as u64);
        self.global_pos += len as u64;
        Ok(())
    }
}

// ── Length + distance models ─────────────────────────────────────────────────

pub(crate) struct LengthCoder {
    choice: [u16; 2],
    low: [[u16; LOW_SYMBOLS]; POS_STATES_MAX],
    mid: [[u16; MID_SYMBOLS]; POS_STATES_MAX],
    high: [u16; HIGH_SYMBOLS],
}

impl LengthCoder {
    fn new() -> Self {
        Self {
            choice: fresh(),
            low: fresh2(),
            mid: fresh2(),
            high: fresh(),
        }
    }

    fn reset(&mut self) {
        self.choice = fresh();
        self.low = fresh2();
        self.mid = fresh2();
        self.high = fresh();
    }

    /// Length + position decode, called once per match — kept inline so the
    /// range-coder state stays in registers across the tree walks.
    #[inline(always)]
    fn decode(&mut self, pos_state: usize, rc: &mut RangeDecoder) -> u32 {
        spec_attr::bit_begin(
            spec_attr::C3_LEN_CHOICE0,
            self.choice[0],
            rc.code(),
            rc.range(),
        );
        let choice0_bit = rc.decode_bit(&mut self.choice[0]);
        spec_attr::bit_end(choice0_bit);
        if choice0_bit == 0 {
            spec_attr::tree_begin(
                spec_attr::C3_LEN_LOW,
                &self.low[pos_state],
                false,
                rc.code(),
                rc.range(),
            );
            #[cfg(feature = "single-bit-chain")]
            let len = rc.decode_bit_tree(&mut self.low[pos_state]);
            #[cfg(not(feature = "single-bit-chain"))]
            let len = rc.decode_tree_fanout::<LOW_SYMBOLS, false>(&mut self.low[pos_state]);
            spec_attr::tree_end(len);
            attr::bump(attr::SLOT_LEN_LOW, 4);
            return len + MATCH_LEN_MIN as u32;
        }
        spec_attr::bit_begin(
            spec_attr::C3_LEN_CHOICE1,
            self.choice[1],
            rc.code(),
            rc.range(),
        );
        let choice1_bit = rc.decode_bit(&mut self.choice[1]);
        spec_attr::bit_end(choice1_bit);
        if choice1_bit == 0 {
            spec_attr::tree_begin(
                spec_attr::C3_LEN_MID,
                &self.mid[pos_state],
                false,
                rc.code(),
                rc.range(),
            );
            #[cfg(feature = "single-bit-chain")]
            let len = rc.decode_bit_tree(&mut self.mid[pos_state]);
            #[cfg(not(feature = "single-bit-chain"))]
            let len = rc.decode_tree_fanout::<MID_SYMBOLS, false>(&mut self.mid[pos_state]);
            spec_attr::tree_end(len);
            attr::bump(attr::SLOT_LEN_MID, 5);
            len + MATCH_LEN_MIN as u32 + LOW_SYMBOLS as u32
        } else {
            spec_attr::tree_begin(
                spec_attr::C3_LEN_HIGH,
                &self.high,
                false,
                rc.code(),
                rc.range(),
            );
            #[cfg(feature = "single-bit-chain")]
            let len = rc.decode_bit_tree(&mut self.high);
            #[cfg(not(feature = "single-bit-chain"))]
            let len = rc.decode_tree_fanout::<HIGH_SYMBOLS, false>(&mut self.high);
            spec_attr::tree_end(len);
            attr::bump(attr::SLOT_LEN_HIGH, 10);
            len + MATCH_LEN_MIN as u32 + LOW_SYMBOLS as u32 + MID_SYMBOLS as u32
        }
    }
}

/// `len < DIST_STATES + MATCH_LEN_MIN` indexes by `len - MATCH_LEN_MIN`,
/// otherwise `DIST_STATES - 1`.
fn dist_state_for(len: u32) -> usize {
    if (len as usize) < DIST_STATES + MATCH_LEN_MIN {
        len as usize - MATCH_LEN_MIN
    } else {
        DIST_STATES - 1
    }
}

/// Literal sub-coder index: `(prev_byte >> (8 - lc)) | ((pos & lp_mask) << lc)`.
#[inline(always)]
fn literal_sub_index(prev: u8, pos: usize, lp_mask: usize, lc_bits: u8) -> usize {
    // Widen first: with lc = 0 the shift is 8, which overflows a u8.
    let low = (prev as u32 >> (8 - lc_bits as u32)) as usize;
    let high = (pos & lp_mask) << lc_bits;
    low + high
}

fn fresh<const N: usize>() -> [u16; N] {
    [PROB_INIT; N]
}

fn fresh2<const N: usize, const M: usize>() -> [[u16; N]; M] {
    [[PROB_INIT; N]; M]
}
