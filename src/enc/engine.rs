//! Native LZMA encode engine: the write-direction state machine mirroring
//! [`crate::decode::engine::Engine`].
//!
//! Every probability table, state transition, and distance encoding here is
//! the exact counterpart of the decode engine (`is_match`/`is_rep*` shapes,
//! literal sub-coders of size `0x300 << (lc + lp)`, dist-slot trees, the
//! `DIST_SPECIAL_INDEX/END` reverse-tree ranges, the align tree, and the
//! low/mid/high length coder), so streams produced by this engine are
//! interchangeable with both decoders (the native one and `lzma-rust2`,
//! the Phase-1 backend).
//!
//! The rules follow the public LZMA SDK behaviors the whole decoder family
//! implements; the phrasing and structure are lazippy's own.

use crate::error::{LazippyError, LazippyResult};
use crate::range_coder::decoder::PROB_INIT;
use crate::range_coder::encoder::{get_bit_price, RangeEncoder};

pub(crate) const STATES: usize = 12;
const LIT_STATES: u8 = 7;
const POS_STATES_MAX: usize = 16;
const LOW_SYMBOLS: usize = 1 << 3;
const MID_SYMBOLS: usize = 1 << 3;
const HIGH_SYMBOLS: usize = 1 << 8;
pub(crate) const MATCH_LEN_MIN: usize = 2;
const MATCH_LEN_MAX: usize = 273;
const DIST_STATES: usize = 4;
const DIST_SLOTS: usize = 64;
pub(crate) const DIST_MODEL_START: usize = 4;
pub(crate) const DIST_MODEL_END: usize = 14;
const ALIGN_BITS: usize = 4;
pub(crate) const REPS: usize = 4;

pub(crate) const DIST_SPECIAL_INDEX: [usize; 10] = [0, 2, 4, 8, 12, 20, 28, 44, 60, 92];
pub(crate) const DIST_SPECIAL_END: [usize; 10] = [2, 4, 8, 12, 20, 28, 44, 60, 92, 124];

fn fresh<const N: usize>() -> [u16; N] {
    [PROB_INIT; N]
}

fn fresh2<const N: usize, const M: usize>() -> [[u16; N]; M] {
    [[PROB_INIT; N]; M]
}

/// Write-direction length coder (choice/low/mid/high), mirroring the decode
/// side's [`crate::decode::engine::LengthCoder`].
struct LengthEncoder {
    choice: [u16; 2],
    low: [[u16; LOW_SYMBOLS]; POS_STATES_MAX],
    mid: [[u16; MID_SYMBOLS]; POS_STATES_MAX],
    high: [u16; HIGH_SYMBOLS],
}

impl LengthEncoder {
    fn new() -> Self {
        Self {
            choice: fresh(),
            low: fresh2(),
            mid: fresh2(),
            high: fresh(),
        }
    }

    /// Immutably borrowed probability trees at one `pos_state`, for the
    /// optimal-parse tier's static price tables (it never mutates through
    /// this view; the encode calls below mutate through the owner).
    pub(crate) fn trees(&self, pos_state: usize) -> LengthTrees<'_> {
        LengthTrees {
            choice: &self.choice,
            low: &self.low[pos_state],
            mid: &self.mid[pos_state],
            high: &self.high,
        }
    }

    fn encode(&mut self, rc: &mut RangeEncoder, len: usize, pos_state: usize) {
        let len = len - MATCH_LEN_MIN;
        if len < LOW_SYMBOLS {
            rc.encode_bit(&mut self.choice[0], 0);
            rc.encode_bit_tree(&mut self.low[pos_state], len as u32);
        } else {
            rc.encode_bit(&mut self.choice[0], 1);
            let len = len - LOW_SYMBOLS;
            if len < MID_SYMBOLS {
                rc.encode_bit(&mut self.choice[1], 0);
                rc.encode_bit_tree(&mut self.mid[pos_state], len as u32);
            } else {
                rc.encode_bit(&mut self.choice[1], 1);
                rc.encode_bit_tree(&mut self.high, (len - MID_SYMBOLS) as u32);
            }
        }
    }
}

/// Snapshot-free borrow of a [`LengthEncoder`]'s probability trees at one
/// `pos_state` — the read side the optimal-parse tier prices lengths through.
pub(crate) struct LengthTrees<'a> {
    pub(crate) choice: &'a [u16; 2],
    pub(crate) low: &'a [u16; LOW_SYMBOLS],
    pub(crate) mid: &'a [u16; MID_SYMBOLS],
    pub(crate) high: &'a [u16; HIGH_SYMBOLS],
}

/// The LZMA encoder state: probability models, the LZMA state machine, and
/// the most-recent match distances — the write-direction twin of the decode
/// engine.
pub(crate) struct Engine {
    lc_bits: u8,
    lp_mask: u32,
    pos_mask: u32,
    /// Monotonic encode position (never wrapped) for context models.
    encode_pos: u64,

    state: u8,
    /// 0-based distances (`d`): a physical match `d + 1` bytes back.
    reps: [u32; REPS],

    is_match: [[u16; POS_STATES_MAX]; STATES],
    is_rep: [u16; STATES],
    is_rep0: [u16; STATES],
    is_rep1: [u16; STATES],
    is_rep2: [u16; STATES],
    is_rep0_long: [[u16; POS_STATES_MAX]; STATES],
    dist_slots: [[u16; DIST_SLOTS]; DIST_STATES],
    dist_special: [u16; 124],
    dist_align: [u16; 1 << ALIGN_BITS],

    len: LengthEncoder,
    rep_len: LengthEncoder,
    literal_probs: Vec<u16>,
}

impl Engine {
    pub(crate) fn new(lc: u32, lp: u32, pb: u32) -> LazippyResult<Self> {
        // In sync with the decode engine's validation (LZMA1 file streams
        // allow lc up to 8; the lc + lp ≤ 4 sum limit is an LZMA2-only rule).
        if lc > 8 || lp > 4 || pb > 4 {
            return Err(LazippyError::invalid_header(format!(
                "invalid LZMA props lc={lc} lp={lp} pb={pb}"
            )));
        }
        Ok(Self {
            lc_bits: lc as u8,
            lp_mask: (1u32 << lp).wrapping_sub(1),
            pos_mask: (1u32 << pb).wrapping_sub(1),
            encode_pos: 0,
            state: 0,
            reps: [0; REPS],
            is_match: fresh2(),
            is_rep: fresh(),
            is_rep0: fresh(),
            is_rep1: fresh(),
            is_rep2: fresh(),
            is_rep0_long: fresh2(),
            dist_slots: fresh2(),
            dist_special: fresh(),
            dist_align: fresh(),
            len: LengthEncoder::new(),
            rep_len: LengthEncoder::new(),
            literal_probs: vec![PROB_INIT; 0x300usize << (lc + lp)],
        })
    }

    /// Absolute position of the next byte to encode.
    pub(crate) fn encode_pos(&self) -> u64 {
        self.encode_pos
    }

    /// Move the context position without encoding anything — the LZMA2
    /// uncompressed-chunk semantics: raw bytes advance the pos-state and
    /// literal contexts (`processedPos` in the reference decoder) while the
    /// probability model, state machine, and reps stay untouched.
    pub(crate) fn set_window_pos(&mut self, pos: u64) {
        self.encode_pos = pos;
    }

    /// The most-recent match distances, 0-based.
    pub(crate) fn reps(&self) -> [u32; REPS] {
        self.reps
    }

    /// `pos_state` for the current encode position.
    #[inline(always)]
    pub(crate) fn pos_state(&self) -> usize {
        (self.encode_pos & self.pos_mask as u64) as usize
    }

    /// `pos_state` for an arbitrary stream position — the priced parser
    /// prices forward positions it has not coded yet.
    #[inline(always)]
    pub(crate) fn pos_state_at(&self, pos: u64) -> usize {
        (pos & self.pos_mask as u64) as usize
    }

    /// Price of keeping a symbol a literal at `state`/`pos_state`: the
    /// `is_match[state][pos_state] = 0` branch.
    pub(crate) fn get_literal_decision_price(&self, state: u8, pos_state: usize) -> u32 {
        get_bit_price(self.is_match[state as usize][pos_state], 0)
    }

    // ── Read side for the optimal-parse tier ────────────────────────────────
    //
    // The priced parser (see [`crate::enc::priced`]) prices candidate symbols
    // against the *live* probability model without mutating it. These views
    // expose the tables it needs; every mutation stays in the encode calls
    // above.

    /// The current state-machine id (`0..12`), the row selector for every
    /// `is_*` probability table.
    pub(crate) fn state(&self) -> u8 {
        self.state
    }

    /// Static (no-symbol) price of opening a match at `state`/`pos_state`:
    /// the `is_match[state][pos_state] = 1` bit, in 1/16-bit units.
    pub(crate) fn get_any_match_price(&self, state: u8, pos_state: usize) -> u32 {
        get_bit_price(self.is_match[state as usize][pos_state], 1)
    }

    /// Price of a *normal* (new-distance) match on top of the `is_match`
    /// bit: the `is_rep = 0` decision.
    pub(crate) fn get_normal_match_price(&self, any_match_price: u32, state: u8) -> u32 {
        any_match_price + get_bit_price(self.is_rep[state as usize], 0)
    }

    /// Price of the *rep-family* on top of the `is_match` bit: the
    /// `is_rep = 1` decision.
    pub(crate) fn get_any_rep_price(&self, any_match_price: u32, state: u8) -> u32 {
        any_match_price + get_bit_price(self.is_rep[state as usize], 1)
    }

    /// Price of a short rep (one byte at `reps[0]`): `is_rep0 = 0` plus the
    /// `is_rep0_long = 0` (len 1) decision.
    pub(crate) fn get_short_rep_price(
        &self,
        any_rep_price: u32,
        state: u8,
        pos_state: usize,
    ) -> u32 {
        any_rep_price
            + get_bit_price(self.is_rep0[state as usize], 0)
            + get_bit_price(self.is_rep0_long[state as usize][pos_state], 0)
    }

    /// Price of opening a long rep match against distance slot `rep`:
    /// the `is_rep0`/`is_rep1`/`is_rep2` decision chain.
    pub(crate) fn get_long_rep_price(
        &self,
        any_rep_price: u32,
        rep: usize,
        state: u8,
        pos_state: usize,
    ) -> u32 {
        let mut price = any_rep_price;
        if rep == 0 {
            price += get_bit_price(self.is_rep0[state as usize], 0)
                + get_bit_price(self.is_rep0_long[state as usize][pos_state], 1);
        } else {
            price += get_bit_price(self.is_rep0[state as usize], 1);
            if rep == 1 {
                price += get_bit_price(self.is_rep1[state as usize], 0);
            } else {
                price += get_bit_price(self.is_rep1[state as usize], 1)
                    + get_bit_price(self.is_rep2[state as usize], (rep - 2) as u32);
            }
        }
        price
    }

    /// The literal sub-coder row (probabilities) for a literal at stream
    /// position `pos` preceded by `prev_byte` — `0x300` probs for the 8-bit
    /// literal tree (normal or matched; the modeling distinguishes at the
    /// caller).
    pub(crate) fn literal_probs_for(&self, prev_byte: u8, pos: u64) -> &[u16] {
        let sub =
            literal_sub_index(prev_byte, pos as usize, self.lp_mask as usize, self.lc_bits) * 0x300;
        &self.literal_probs[sub..sub + 0x300]
    }

    /// The match-length coder's trees at `pos_state`.
    pub(crate) fn match_len_trees(&self, pos_state: usize) -> LengthTrees<'_> {
        self.len.trees(pos_state)
    }

    /// The rep-length coder's trees at `pos_state`.
    pub(crate) fn rep_len_trees(&self, pos_state: usize) -> LengthTrees<'_> {
        self.rep_len.trees(pos_state)
    }

    /// The dist-slot trees for a `dist_state` row (`dist_state ≤ 3`).
    pub(crate) fn dist_slot_probs(&self, dist_state: usize) -> &[u16; DIST_SLOTS] {
        &self.dist_slots[dist_state]
    }

    /// The reverse-coded low-distance footer trees (`dist` 4..128 suffixes,
    /// concatenated).
    pub(crate) fn dist_special_probs(&self) -> &[u16; 124] {
        &self.dist_special
    }

    /// The align tree (the lowest 4 bits of far distances).
    pub(crate) fn dist_align_probs(&self) -> &[u16; 1 << ALIGN_BITS] {
        &self.dist_align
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

    /// Encode one byte as a literal at the current position.
    ///
    /// `prev_byte` is the byte before the current one (`0` at position 0) and
    /// `match_byte` is the byte `reps[0] + 1` bytes back. When the state is
    /// non-literal the matched-literal tree is used, mirroring the decode
    /// engine's literal path.
    pub(crate) fn encode_literal(
        &mut self,
        rc: &mut RangeEncoder,
        prev_byte: u8,
        cur_byte: u8,
        match_byte: u8,
    ) {
        let sub = literal_sub_index(
            prev_byte,
            self.encode_pos as usize,
            self.lp_mask as usize,
            self.lc_bits,
        );
        let base = sub * 0x300;
        let state = self.state as usize;
        let pos_state = (self.encode_pos & self.pos_mask as u64) as usize;
        let matched = self.state >= LIT_STATES && self.encode_pos > 0;
        let probs = &mut self.literal_probs[base..base + 0x300];

        // is_match[state][pos_state] = 0: this is a literal.
        rc.encode_bit(&mut self.is_match[state][pos_state], 0);

        let mut symbol = cur_byte as u32 | 0x100;
        if !matched {
            while symbol < 0x1_0000 {
                let bit = (symbol >> 7) & 1;
                let node = symbol >> 8;
                rc.encode_bit(&mut probs[node as usize], bit);
                symbol <<= 1;
            }
        } else {
            let mut match_byte = match_byte as u32;
            let mut offset: u32 = 0x100;
            while symbol < 0x1_0000 {
                match_byte <<= 1;
                let match_bit = match_byte & offset;
                let node = offset + match_bit + (symbol >> 8);
                let bit = (symbol >> 7) & 1;
                rc.encode_bit(&mut probs[node as usize], bit);
                symbol <<= 1;
                offset &= !(match_byte ^ symbol);
            }
        }

        self.encode_pos += 1;
        self.update_literal_state();
    }

    /// Encode a match of `len` bytes at stream distance `d` (0-based: the
    /// matched bytes sit `d + 1` bytes back). Matches the decode engine's
    /// `reps` domain; `d == u32::MAX` is the end-of-stream marker.
    pub(crate) fn encode_match(
        &mut self,
        rc: &mut RangeEncoder,
        d: u32,
        len: usize,
        pos_state: usize,
    ) {
        // matches decode_exact's is_match=1 → is_rep=0 → match/read order.
        let state = self.state as usize;
        rc.encode_bit(&mut self.is_match[state][pos_state], 1);
        rc.encode_bit(&mut self.is_rep[state], 0);

        self.update_match_state();
        self.len.encode(rc, len, pos_state);

        let slot = dist_slot(d);
        let dist_state = dist_state_for(len);
        rc.encode_bit_tree(&mut self.dist_slots[dist_state], slot);

        if slot as usize >= DIST_MODEL_START {
            let footer_bits = (slot >> 1) - 1;
            let base = (2 | (slot & 1)) << footer_bits;
            let dist_reduced = d - base;

            if (slot as usize) < DIST_MODEL_END {
                let col = slot as usize - DIST_MODEL_START;
                rc.encode_reverse_bit_tree(
                    &mut self.dist_special[DIST_SPECIAL_INDEX[col]..DIST_SPECIAL_END[col]],
                    dist_reduced,
                );
            } else {
                rc.encode_direct_bits(dist_reduced >> ALIGN_BITS, footer_bits - ALIGN_BITS as u32);
                rc.encode_reverse_bit_tree(&mut self.dist_align, dist_reduced & 0xF);
            }
        }

        self.reps[3] = self.reps[2];
        self.reps[2] = self.reps[1];
        self.reps[1] = self.reps[0];
        self.reps[0] = d;
        self.encode_pos += len as u64;
    }

    /// Encode a repeated-match of `len` bytes against `reps[rep]`.
    /// `rep` ∈ 0..4. A single `len == 1` case is the short rep.
    ///
    /// Encodes the `is_match=1` / `is_rep=1` prefix, mirroring
    /// `decode_exact`'s read order into `decode_rep_match`.
    pub(crate) fn encode_rep_match(
        &mut self,
        rc: &mut RangeEncoder,
        rep: usize,
        len: usize,
        pos_state: usize,
    ) {
        let state = self.state as usize;
        rc.encode_bit(&mut self.is_match[state][pos_state], 1);
        rc.encode_bit(&mut self.is_rep[state], 1);

        if rep == 0 {
            rc.encode_bit(&mut self.is_rep0[state], 0);
            rc.encode_bit(
                &mut self.is_rep0_long[self.state as usize][pos_state],
                if len == 1 { 0 } else { 1 },
            );
        } else {
            let dist = self.reps[rep];
            rc.encode_bit(&mut self.is_rep0[state], 1);

            if rep == 1 {
                rc.encode_bit(&mut self.is_rep1[state], 0);
            } else {
                rc.encode_bit(&mut self.is_rep1[state], 1);
                rc.encode_bit(&mut self.is_rep2[state], (rep - 2) as u32);
                if rep == 3 {
                    self.reps[3] = self.reps[2];
                }
                self.reps[2] = self.reps[1];
            }
            self.reps[1] = self.reps[0];
            self.reps[0] = dist;
        }

        if len == 1 {
            self.update_short_rep_state();
        } else {
            self.rep_len.encode(rc, len, pos_state);
            self.update_long_rep_state();
        }
        self.encode_pos += len as u64;
    }

    /// Emit the end-of-stream marker (distance `0xFFFFFFFF`, min length).
    pub(crate) fn encode_end_marker(&mut self, rc: &mut RangeEncoder) {
        self.encode_match(rc, u32::MAX, MATCH_LEN_MIN, self.pos_state());
    }
}

/// Match length to distance-state index: `len - MATCH_LEN_MIN` below
/// `DIST_STATES`, capped there.
pub(crate) fn dist_state_for(len: usize) -> usize {
    if len < DIST_STATES + MATCH_LEN_MIN {
        len - MATCH_LEN_MIN
    } else {
        DIST_STATES - 1
    }
}

/// The dist slot for a 0-based distance `d` (1-based distance minus one):
/// below 4 the distance itself, else twice the top bit's index plus the
/// bit under it.
#[inline]
pub(crate) fn dist_slot(d: u32) -> u32 {
    if d < DIST_MODEL_START as u32 {
        return d;
    }
    let top = 31 - d.leading_zeros();
    (top << 1) | ((d >> (top - 1)) & 1)
}

/// The previous shift-cascade phrasing of [`dist_slot`], kept as the test
/// oracle for the bit-scan form.
#[cfg(test)]
pub(crate) fn dist_slot_ref(d: u32) -> u32 {
    if d <= DIST_MODEL_START as u32 {
        return d;
    }
    let mut n = d;
    let mut i = 31;

    if n & 0xFFFF_0000 == 0 {
        n <<= 16;
        i = 15;
    }

    if n & 0xFF00_0000 == 0 {
        n <<= 8;
        i -= 8;
    }

    if n & 0xF000_0000 == 0 {
        n <<= 4;
        i -= 4;
    }

    if n & 0xC000_0000 == 0 {
        n <<= 2;
        i -= 2;
    }

    if n & 0x8000_0000 == 0 {
        i -= 1;
    }

    (i << 1) + ((d >> (i - 1)) & 1)
}

/// Largest encodable match length (LZMA constant).
pub(crate) const MAX_ENCODE_LEN: usize = MATCH_LEN_MAX;

#[inline(always)]
fn literal_sub_index(prev: u8, pos: usize, lp_mask: usize, lc_bits: u8) -> usize {
    // Widen first: with lc = 0 the shift is 8, which overflows a u8.
    let low = (prev as u32 >> (8 - lc_bits as u32)) as usize;
    let high = (pos & lp_mask) << lc_bits;
    low + high
}

#[cfg(test)]
mod dist_slot_tests {
    use super::{dist_slot, dist_slot_ref};

    /// The bit-scan slot equals the shift-cascade one everywhere it can be
    /// asked (every distance below 2^21 plus the high range's edges).
    #[test]
    fn bit_scan_matches_reference() {
        for d in 0..(1u32 << 21) {
            assert_eq!(dist_slot(d), dist_slot_ref(d), "d {d}");
        }
        for shift in 21..32 {
            for d in [
                (1u32 << shift) - 1,
                1u32 << shift,
                (1u32 << shift) + 1,
                u32::MAX,
            ] {
                assert_eq!(dist_slot(d), dist_slot_ref(d), "d {d}");
            }
        }
    }
}
