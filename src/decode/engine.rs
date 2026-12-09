//! Native LZMA decode engine: the state machine, literal decoder, match
//! decoder, and length/position decoders that together replace the
//! `lzma-rust2` decode wrapper (Phase 2).
//!
//! Probability-update rules, state transitions, and distance math are ported
//! one-to-one from the proven reference decoder semantics (the `lzma-rust2`
//! /LZMA SDK rules 7zippy has oracle-tested since Phase 1), while the hot
//! path reads a raw byte slice and fills an exact-capacity output vector —
//! no `Read`/`Write` trait layer, no generic plumbing.
//!
//! # The decode step-set (xzippy `study/ffi-anchor.md`)
//!
//! The symbol walk carries the decode step-set the sibling LZMA2 engine
//! receipted against 7-Zip's aarch64 `LzmaDecOpt.S` asm leg (1.067× →
//! 0.984× of the asm), transferred to the raw `.lzma` body:
//!
//! - **the engine's own range decoder** (`rc::Rc`): per tree level both
//!   children load before the bit and the bit selects between two
//!   precomputed grandchild indices; range/code/cursor live in locals for a
//!   whole walk; the body is decoded from a zero-padded copy so a
//!   normalization reads without a bounds check, with one `guard` compare
//!   per symbol;
//! - **hot symbol state in locals** ([`Hot`]): `state`, the decode position
//!   and the end flag live in walk-local registers; the previous byte
//!   rides in a register for normal literals (`state < 7` means the
//!   previous symbol was a literal, so the next literal's context does not
//!   wait on a store-to-load forward of the byte just written);
//! - **per-branch literal state update**: each literal arm knows its state
//!   class (`state.saturating_sub(3)` for the normal arm, the two-way
//!   select for the matched arm) instead of one three-way chain after the
//!   walk;
//! - **`prev` dead on the match path**: a match or rep overwrite it with 0,
//!   so its old value is dead across the match walks;
//! - **end-marker loop exit**: the marker leaves the symbol loop (no
//!   per-symbol flag test); the too-early error is decided once, with the
//!   same message and the same persisted flag;
//! - **pointer cursors for the range coder and the output window**
//!   ([`dict::FlatCursor`]).
//!
//! The `single-bit-chain` feature keeps the pre-fan-out single-bit chain
//! (`rc::Chain` over the public [`RangeDecoder`] walks): the differential
//! and A/B reference arm.

use super::attr;
use super::dict::{Dict, RingWindow, Window};
use super::rc::{self, Walks};
use super::spec_attr;
use crate::error::{LazippyError, LazippyResult};
#[allow(unused_imports)] // the `single-bit-chain` A/B arm + the write-back type
use crate::range_coder::decoder::RangeDecoder;
use crate::range_coder::decoder::PROB_INIT;

pub(crate) const STATES: usize = 12;
/// The literal/rep decision boundary: `state < LIT_STATES` is the literal
/// class (`update_literal_state`), `state >= 7` the match class.
const LIT_STATES: u8 = 7;
pub(crate) const POS_STATES_MAX: usize = 16;
const LOW_SYMBOLS: usize = 1 << 3;
const MID_SYMBOLS: usize = 1 << 3;
const HIGH_SYMBOLS: usize = 1 << 8;
const MATCH_LEN_MIN: usize = 2;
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

/// The all-distance-away code the model emits for the end-of-stream
/// marker.
const END_MARKER_DIST: u32 = 0xFFFF_FFFF;

/// The per-symbol decoder state, held in locals for a whole walk.
struct Hot {
    state: usize,
    /// Monotonic decode position (never wrapped) for the context models.
    pos: usize,
    /// The last byte written to the window (0 before the first); only
    /// read while `state < 7` (the previous symbol was a literal).
    prev: u8,
}

/// The decoder state: probability models, the LZMA state machine, and the
/// most-recent match distances.
pub(crate) struct Engine {
    lc_bits: u8,
    lp_mask: u32,
    pos_mask: u32,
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
        self.walk(rc, win, target_len, false)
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
        self.walk(rc, win, out_cap, true)
    }

    /// The symbol loop under both walkers: the engine's own range decoder
    /// ([`rc::Rc`], zero-padded when the body fits) on the production arm,
    /// [`rc::Chain`] over the public walks under `single-bit-chain`.
    ///
    /// `limit` is the decode's end condition: the declared output size
    /// (`marker = false`, the exact-size LZMA streams) or the caller's
    /// output cap (`marker = true`, the end-marker exit).
    #[inline(always)]
    fn walk<W: Window>(
        &mut self,
        rc: &mut RangeDecoder,
        win: &mut W,
        limit: usize,
        marker: bool,
    ) -> LazippyResult<()> {
        {
            let (bytes, pos, range, code) = rc.parts();
            let result = if bytes.len() <= rc::PADDED_INPUT_CAP {
                // Zero-padded mode: the body is copied once with `PAD`
                // zero bytes past its end, so a normalization reads
                // without a bounds check and the walker's `guard` clamps
                // the cursor to the end at each symbol start (the copy is
                // noise next to the decode).
                let padded = rc::padded_copy(bytes);
                let mut walker = rc::Rc::<true>::new_padded(&padded, bytes.len())
                    .expect("5-byte zero-led body validated at RangeDecoder::new");
                let r = self.decode_walk(&mut walker, win, limit, marker);
                let (range, code, consumed) = walker.parts();
                *rc = RangeDecoder::rebuild(bytes, consumed.min(bytes.len()), range, code);
                r
            } else {
                // Oversized body: the bounds-checked walker over the
                // caller's slice (byte-identical; the copy stops being
                // negligible next to a multi-hundred-MiB allocation).
                let mut walker = rc::Rc::<false>::new_state(bytes, pos, range, code)
                    .expect("5-byte zero-led body validated at RangeDecoder::new");
                let r = self.decode_walk(&mut walker, win, limit, marker);
                let (range, code, consumed) = walker.parts();
                *rc = RangeDecoder::rebuild(bytes, consumed, range, code);
                r
            };
            result
        }
    }

    /// The symbol loop the walkers share, byte-exact with the pre-port
    /// engine (the step-set only re-shapes where the state lives and how
    /// the loop exits).
    #[inline(always)]
    fn decode_walk<C: Walks, W: Window>(
        &mut self,
        walker: &mut C,
        win: &mut W,
        limit: usize,
        marker: bool,
    ) -> LazippyResult<()> {
        // The per-symbol state lives in locals for the whole walk (the
        // probability stores through `self`'s tables would otherwise pin
        // it to memory), and the previous byte rides in a register: the
        // literal context of the next symbol needs it, and reading it
        // back from the window is a store-to-load forward on the
        // critical path.
        let r = if marker {
            // The marker walk's output end is unknown up front, so the walk
            // keeps the plain window (its `ensure_room` grows on demand).
            let mut h = Hot {
                state: self.state as usize,
                pos: self.global_pos as usize,
                prev: win.get_byte(0),
            };
            while !self.end_marker {
                if win.out_len() >= limit {
                    return Err(LazippyError::range_coder(format!(
                        "unsized stream exceeded the {} MiB output cap before its end marker",
                        limit >> 20
                    )));
                }
                if self.decode_symbol::<C, W>(walker, win, &mut h)? {
                    self.end_marker = true;
                    break;
                }
            }
            self.state = h.state as u8;
            self.global_pos = h.pos as u64;
            Ok(())
        } else {
            // The sized walk opens the pointer cursor once: `FlatWindow`
            // reserves the whole pass plus one symbol's room, the ring's own
            // shape is unchanged, and the per-symbol capacity check inside
            // the cursor is a no-op.
            let mut cur = win.cursor(limit);
            let mut h = Hot {
                state: self.state as usize,
                pos: self.global_pos as usize,
                prev: cur.get_byte(0),
            };
            let out = loop {
                if cur.out_len() >= limit {
                    break Ok(());
                }
                if self.end_marker {
                    break Err(LazippyError::range_coder(
                        "end-of-stream marker before the declared size",
                    ));
                }
                match self.decode_symbol(&mut *walker, &mut cur, &mut h) {
                    Ok(true) => break Ok(()),
                    Ok(false) => {}
                    Err(e) => break Err(e),
                }
            };
            self.state = h.state as u8;
            self.global_pos = h.pos as u64;
            out
        };
        r
    }

    /// One symbol: the is_match decision bit, then the literal / match /
    /// rep-match body. The marker arm (a match whose distance is the
    /// all-distance-away code) reports so the loop can exit.
    #[inline(always)]
    fn decode_symbol<C: Walks, W: Window>(
        &mut self,
        walker: &mut C,
        win: &mut W,
        h: &mut Hot,
    ) -> LazippyResult<bool> {
        win.ensure_room();
        walker.guard();
        let pos_state = h.pos & self.pos_mask as usize;
        let is_match_slot = &mut self.is_match[h.state][pos_state];
        // Spec-redesign opening condition 3 instrument (no-op without
        // `spec-attr`): the 1-bit decision walk's frozen slot + rc state
        // snapshot, folded by the matching `bit_end` below.
        spec_attr::bit_begin(
            spec_attr::C3_IS_MATCH,
            *is_match_slot,
            walker.code(),
            walker.range(),
        );
        let bit = walker.bit(is_match_slot);
        attr::bump(attr::SLOT_IS_MATCH, 1);
        spec_attr::bit_end(bit);
        if bit == 0 {
            self.decode_literal::<C, W>(walker, win, h);
            return Ok(false);
        }
        let rep_slot = &mut self.is_rep[h.state];
        spec_attr::bit_begin(
            spec_attr::C3_REP_DECISION,
            *rep_slot,
            walker.code(),
            walker.range(),
        );
        let rep_bit = walker.bit(rep_slot);
        attr::bump(attr::SLOT_REP_DECISION, 1);
        spec_attr::bit_end(rep_bit);
        if rep_bit == 0 {
            if self.decode_match::<C, W>(walker, win, pos_state, h)? {
                return Ok(true);
            }
        } else {
            self.decode_rep_match::<C, W>(walker, win, pos_state, h)?;
        }
        // `prev` is only read while `state < 7`, and a match or rep leaves
        // `state >= 7`: overwrite it so its old value is dead on this path
        // and the allocator need not keep it (it spilled).
        h.prev = 0;
        Ok(false)
    }

    #[inline(always)]
    fn decode_literal<C: Walks, W: Window>(&mut self, walker: &mut C, win: &mut W, h: &mut Hot) {
        attr::bump(attr::SLOT_SYM_LITERAL, 1);
        // The state update is split by branch: each knows its state class.
        // `state < LIT_STATES` exactly when the previous symbol was a
        // literal, whose byte is `h.prev`; after a match / rep the walk
        // reads the window (it needs the match byte from there anyway).
        let byte = if h.state < LIT_STATES as usize {
            // With lp == 0 (the common lc=3/lp=0 preset) the position term
            // of the sub-coder index is always zero: the row base needs
            // only the shifted previous-byte context — no mask arithmetic
            // on the decode position. The branch is engine-constructor-
            // stable, so it predicts perfectly.
            let sub = if self.lp_mask == 0 {
                (h.prev as u32 >> self.literal_sub_stride) as usize
            } else {
                literal_sub_index(h.prev, h.pos, self.lp_mask as usize, self.lc_bits)
            };
            // 0..=3 -> 0, 4..=6 -> state - 3.
            h.state = h.state.saturating_sub(3);
            let row = &mut self.literal_probs[sub];
            // Spec-redesign family instrument (no-op without
            // `spec-attr`): snapshot the frozen row + rc state; the walk's
            // truth is folded by the matching `literal_end` below. The
            // last two arguments are the H81 row keys for the
            // reopening-condition-1 class measurement: the walk's
            // already-computed sub-coder index and the prev-byte run
            // class off the decoded stream's tail.
            spec_attr::literal_begin(
                &row[..0x300],
                walker.code(),
                walker.range(),
                sub,
                spec_attr::run_class_of(win.output()),
            );
            let symbol = walker.literal(row);
            attr::bump(attr::SLOT_LIT_NORMAL, 8);
            symbol as u8
        } else {
            let sub =
                literal_sub_index(win.get_byte(0), h.pos, self.lp_mask as usize, self.lc_bits);
            let reps0 = self.reps[0];
            let row = &mut self.literal_probs[sub];
            let match_byte = win.get_byte(reps0 as usize) as u32;
            // Spec-redesign condition-2 instrument (no-op without
            // `spec-attr`): snapshot the frozen full row + rc state + the
            // leading-run byte this walk's lanes are biased against; the
            // same `literal_end` below folds the matched replay.
            spec_attr::matched_begin(&row[..0x300], walker.code(), walker.range(), match_byte);
            let symbol = walker.matched_literal(row, match_byte);
            attr::bump(attr::SLOT_LIT_MATCHED, 8);
            // 7..=9 -> state - 3, 10..=11 -> state - 6.
            h.state -= if h.state < 10 { 3 } else { 6 };
            symbol as u8
        };
        spec_attr::literal_end(byte);
        win.push_literal(byte);
        h.prev = byte;
        h.pos += 1;
    }

    #[inline(always)]
    fn decode_match<C: Walks, W: Window>(
        &mut self,
        walker: &mut C,
        win: &mut W,
        pos_state: usize,
        h: &mut Hot,
    ) -> LazippyResult<bool> {
        attr::bump(attr::SLOT_SYM_MATCH, 1);
        // The state update rides the branch: match ⇒ literal state 7/10.
        h.state = if h.state < LIT_STATES as usize { 7 } else { 10 };
        self.reps[3] = self.reps[2];
        self.reps[2] = self.reps[1];
        self.reps[1] = self.reps[0];

        let len = self.len.decode::<C>(pos_state, walker);

        let dist_state = dist_state_for(len);
        spec_attr::tree_begin(
            spec_attr::C3_DIST_SLOT,
            &self.dist_slots[dist_state],
            false,
            walker.code(),
            walker.range(),
        );
        let slot = walker.tree::<DIST_SLOTS>(&mut self.dist_slots[dist_state]);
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
                let low = DIST_SPECIAL_INDEX[column];
                let hi = DIST_SPECIAL_END[column];
                spec_attr::tree_begin(
                    spec_attr::C3_DIST_SPECIAL,
                    &self.dist_special[low..hi],
                    true,
                    walker.code(),
                    walker.range(),
                );
                let footer = walker.reverse_at(&mut self.dist_special, low, limit);
                spec_attr::tree_end(footer);
                dist += footer;
                attr::bump(attr::SLOT_DIST_SPECIAL, (hi - low) as u64);
            } else {
                dist += (walker.direct(limit - ALIGN_BITS as u32)) << ALIGN_BITS;
                spec_attr::tree_begin(
                    spec_attr::C3_DIST_ALIGN,
                    &self.dist_align,
                    true,
                    walker.code(),
                    walker.range(),
                );
                let align = walker.align(&mut self.dist_align);
                spec_attr::tree_end(align);
                dist += align;
                attr::bump(attr::SLOT_DIST_DIRECT, (limit - ALIGN_BITS as u32) as u64);
                attr::bump(attr::SLOT_DIST_ALIGN, 4);
            }
        }

        if dist == END_MARKER_DIST {
            if std::env::var_os("LAZIPPY_TRACE").is_some() {
                eprintln!(
                    "[engine] end marker at out.len={} target={:?} pos={} {}",
                    win.out_len(),
                    self.target_len.map(|v| v.to_string()).unwrap_or("-".into()),
                    walker.consumed(),
                    len
                );
            }
            return Ok(true);
        }
        self.reps[0] = dist;
        let dist_us = dist as usize;
        win.repeat(dist_us, len as usize)?;
        attr::bump(attr::SLOT_DICT_MATCH_BYTES, len as u64);
        h.pos += len as usize;
        Ok(false)
    }

    #[inline(always)]
    fn decode_rep_match<C: Walks, W: Window>(
        &mut self,
        walker: &mut C,
        win: &mut W,
        pos_state: usize,
        h: &mut Hot,
    ) -> LazippyResult<()> {
        attr::bump(attr::SLOT_SYM_REP_MATCH, 1);
        // The rep-decision chain: each decision bit is its own 1-bit walk
        // for the condition-3 instrument (the chain's branches select the
        // next tree, which the instrument measures walk-by-walk).
        let s = h.state;
        spec_attr::bit_begin(
            spec_attr::C3_REP_DECISION,
            self.is_rep0[s],
            walker.code(),
            walker.range(),
        );
        let rep0_bit = walker.bit(&mut self.is_rep0[s]);
        spec_attr::bit_end(rep0_bit);
        let lit = s < LIT_STATES as usize;
        if rep0_bit == 0 {
            attr::bump(attr::SLOT_REP_DECISION, 1);
            spec_attr::bit_begin(
                spec_attr::C3_REP_DECISION,
                self.is_rep0_long[s][pos_state],
                walker.code(),
                walker.range(),
            );
            let long_bit = walker.bit(&mut self.is_rep0_long[s][pos_state]);
            spec_attr::bit_end(long_bit);
            if long_bit == 0 {
                attr::bump(attr::SLOT_REP_DECISION, 1);
                attr::bump(attr::SLOT_SYM_SHORT_REP, 1);
                // The state update rides the branch: literal state 9/11.
                h.state = if lit { 9 } else { 11 };
                // A short rep is a 1-byte match at `reps[0]`.
                win.short_rep(self.reps[0] as usize)?;
                h.pos += 1;
                return Ok(());
            }
            attr::bump(attr::SLOT_REP_DECISION, 1);
        } else {
            attr::bump(attr::SLOT_REP_DECISION, 1);
            let tmp: u32;
            spec_attr::bit_begin(
                spec_attr::C3_REP_DECISION,
                self.is_rep1[s],
                walker.code(),
                walker.range(),
            );
            let rep1_bit = walker.bit(&mut self.is_rep1[s]);
            spec_attr::bit_end(rep1_bit);
            if rep1_bit == 0 {
                attr::bump(attr::SLOT_REP_DECISION, 1);
                tmp = self.reps[1];
            } else {
                attr::bump(attr::SLOT_REP_DECISION, 1);
                spec_attr::bit_begin(
                    spec_attr::C3_REP_DECISION,
                    self.is_rep2[s],
                    walker.code(),
                    walker.range(),
                );
                let rep2_bit = walker.bit(&mut self.is_rep2[s]);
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

        // The state update rides the branch: literal state 8/11.
        h.state = if lit { 8 } else { 11 };
        let len = self.rep_len.decode::<C>(pos_state, walker);
        let dist = self.reps[0] as usize;
        win.repeat(dist, len as usize)?;
        attr::bump(attr::SLOT_DICT_MATCH_BYTES, len as u64);
        h.pos += len as usize;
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
    fn decode<C: Walks>(&mut self, pos_state: usize, walker: &mut C) -> u32 {
        spec_attr::bit_begin(
            spec_attr::C3_LEN_CHOICE0,
            self.choice[0],
            walker.code(),
            walker.range(),
        );
        let choice0_bit = walker.bit(&mut self.choice[0]);
        spec_attr::bit_end(choice0_bit);
        if choice0_bit == 0 {
            spec_attr::tree_begin(
                spec_attr::C3_LEN_LOW,
                &self.low[pos_state],
                false,
                walker.code(),
                walker.range(),
            );
            let len = walker.tree::<LOW_SYMBOLS>(&mut self.low[pos_state]);
            spec_attr::tree_end(len);
            attr::bump(attr::SLOT_LEN_LOW, 4);
            return len + MATCH_LEN_MIN as u32;
        }
        spec_attr::bit_begin(
            spec_attr::C3_LEN_CHOICE1,
            self.choice[1],
            walker.code(),
            walker.range(),
        );
        let choice1_bit = walker.bit(&mut self.choice[1]);
        spec_attr::bit_end(choice1_bit);
        if choice1_bit == 0 {
            spec_attr::tree_begin(
                spec_attr::C3_LEN_MID,
                &self.mid[pos_state],
                false,
                walker.code(),
                walker.range(),
            );
            let len = walker.tree::<MID_SYMBOLS>(&mut self.mid[pos_state]);
            spec_attr::tree_end(len);
            attr::bump(attr::SLOT_LEN_MID, 5);
            len + MATCH_LEN_MIN as u32 + LOW_SYMBOLS as u32
        } else {
            spec_attr::tree_begin(
                spec_attr::C3_LEN_HIGH,
                &self.high,
                false,
                walker.code(),
                walker.range(),
            );
            let len = walker.tree::<HIGH_SYMBOLS>(&mut self.high);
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

#[cfg(test)]
mod walk_tail_tests {
    use super::*;

    /// The frame-local walker hands the caller's coder back exactly where
    /// the walk left it, on success and on the error exits.
    #[test]
    fn frame_local_coder_is_written_back() {
        let bytes = [0u8, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
        let mut engine = Engine::new(3, 0, 2).unwrap();
        let mut rc = RangeDecoder::new(&bytes).unwrap();
        let mut dict = Dict::new(1 << 16);
        let mut out = Vec::new();
        // Garbage input: either it decodes 64 bytes or errors on a bad
        // distance; both exits must leave the advanced coder behind.
        let _ = engine.decode_exact(&mut rc, &mut dict, &mut out, 64);
        assert!(rc.consumed() > 5, "the frame-local coder not written back");
    }
}
