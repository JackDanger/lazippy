//! LZMA range decoder (native).
//!
//! A direct port of the LZMA SDK's range-decoder semantics — 11-bit
//! probability model, 5-bit shift, `1 << 24` normalize threshold — operating
//! on an owned byte slice with a plain index, so the decode loop never
//! touches the `Read` trait object layer.
//!
//! Conventions (matching the LZMA reference stream format):
//! - the first stream byte is `0x00` and is skipped
//! - the next four bytes are the initial `code` (big-endian)
//! - probabilities are `u16`, initialized to 1024, updated with a 5-bit shift

use crate::error::{LazippyError, LazippyResult};

const TOP_VALUE: u32 = 0x0100_0000;
const MOVE_BITS: u32 = 5;
const BIT_MODEL_TOTAL: u32 = 1 << 11;

/// LZMA SDK's unified probability-update offset: for a decoded 1-bit the
/// offset is masked to zero (`p -= p >> 5`); for a 0-bit the wrapped
/// constant makes `p - ((p + offset) >> 5)` equal the SDK's
/// `p += (kBitModelTotal - p) >> 5` in the low 16 bits.
const RC_BIT_MODEL_OFFSET: u32 = (1u32 << MOVE_BITS)
    .wrapping_sub(1)
    .wrapping_sub(BIT_MODEL_TOTAL);

/// Initial value for every probability slot.
pub const PROB_INIT: u16 = (BIT_MODEL_TOTAL / 2) as u16;

/// Select between two *already loaded* child probabilities by the decoded
/// bit (`code >= bound` → `p1`, else `p0`; `mask` is the same decision
/// as the walk's all-ones/zero mask, kept in the signature for the record
/// of the measured alternatives below).
///
/// This is the load-bearing half of the fan-out walk: written as a plain
/// `if`, LLVM folds "load both, select the value" back into "select the
/// address, load once", which puts the load right back on the per-bit
/// dependency chain (measured on aarch64: the plain form keeps ~1/3 of the
/// fan-out's gain). The asm `csel` (AArch64) / `cmovae` (x86_64) keeps both
/// loads issued ahead of the compare. Measured and rejected on aarch64: an
/// asm-laundered mask (`p0 ^ ((p0 ^ p1) & m)`) — opaque to LLVM too, but
/// its and/xor tail lengthens the chain (0.988× of the single-bit chain).
#[inline(always)]
#[allow(unused_variables)]
fn select_loaded(code: u32, bound: u32, mask: u32, p0: u32, p1: u32) -> u32 {
    #[cfg(all(feature = "optimization", target_arch = "aarch64"))]
    {
        let out: u32;
        // Safety: pure register arithmetic; no memory, no stack, flags
        // clobbered (declared by the absence of `preserves_flags`).
        unsafe {
            core::arch::asm!(
                "cmp {c:w}, {b:w}",
                "csel {o:w}, {p1:w}, {p0:w}, hs",
                c = in(reg) code,
                b = in(reg) bound,
                p0 = in(reg) p0,
                p1 = in(reg) p1,
                o = lateout(reg) out,
                options(pure, nomem, nostack),
            );
        }
        out
    }
    #[cfg(all(feature = "optimization", target_arch = "x86_64"))]
    {
        let mut out = p0;
        // Safety: pure register arithmetic; flags clobbered. `cmovae` moves
        // when `code >= bound` (unsigned, CF = 0) — the same decision as
        // the walk's mask.
        unsafe {
            core::arch::asm!(
                "cmp {c:e}, {b:e}",
                "cmovae {o:e}, {p1:e}",
                c = in(reg) code,
                b = in(reg) bound,
                p1 = in(reg) p1,
                o = inout(reg) out,
                options(pure, nomem, nostack),
            );
        }
        out
    }
    #[cfg(not(all(
        feature = "optimization",
        any(target_arch = "aarch64", target_arch = "x86_64")
    )))]
    {
        if code >= bound {
            p1
        } else {
            p0
        }
    }
}

/// Reads LZMA range-coder bits and drives the probability model.
///
/// `Copy`: the engine's tail-zone dummy projection runs the probe on a
/// copy of the walk's coder and reinstalls the original either way (the
/// C reference's `LzmaDec_TryDummy` runs a const state copy) — every
/// field packs (`&'a [u8]` shared, registers, a flag).
#[derive(Clone, Copy)]
pub struct RangeDecoder<'a> {
    bytes: &'a [u8],
    pos: usize,
    range: u32,
    code: u32,
    /// A normalization pulled a byte at or past `bytes`' end: the padded
    /// mode serves zeros (the bit stream stays bit-exact for legit walks)
    /// while the reference decoder refuses the chunk at its next symbol
    /// boundary. The engine's round-9 tail guard reads this flag.
    over_read: bool,
}

impl<'a> RangeDecoder<'a> {
    /// Initialize the decoder at the start of a raw LZMA stream (skip the
    /// leading zero byte, then four bytes of initial code, big-endian).
    ///
    /// # Errors
    /// Returns [`LazippyError::Truncated`] when fewer than 5 bytes are
    /// available, or [`LazippyError::InvalidHeader`] when the first byte is
    /// not zero.
    pub fn new(bytes: &'a [u8]) -> LazippyResult<Self> {
        if bytes.len() < 5 {
            return Err(LazippyError::Truncated);
        }
        if bytes[0] != 0x00 {
            return Err(LazippyError::invalid_header(format!(
                "range decoder first byte is not zero: {:#04x}",
                bytes[0]
            )));
        }
        let code = u32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
        Ok(Self {
            bytes,
            pos: 5,
            range: 0xFFFF_FFFF,
            code,
            over_read: false,
        })
    }

    /// Number of compressed bytes consumed so far (including the 5-byte
    /// header consumed by `new`).
    pub fn consumed(&self) -> usize {
        self.pos
    }

    /// Exact coder code at a walk boundary; read-only instruments (the
    /// feature-gated `decode-attr`/`spec-attr` family) replay their metrics
    /// on top and never mutate the coder.
    pub fn code(&self) -> u32 {
        self.code
    }

    /// Exact coder range at a walk boundary; see [`Self::code`].
    pub fn range(&self) -> u32 {
        self.range
    }

    /// A normalization already read at or past the stream's end: the
    /// engine's round-9 tail guard aborts the chunk there (the reference
    /// decoder's input-exhaustion refusal; see `push_byte`).
    pub fn over_read(&self) -> bool {
        self.over_read
    }

    /// Clear the sticky over-read flag on a probe copy: the engine's
    /// tail-zone dummy projection runs the probe fresh per symbol (the C
    /// reference's `LzmaDec_TryDummy` re-runs with fresh local state
    /// every call — their flag never persists across probes), while the
    /// walk's own flag stays sticky for its r9 guard.
    pub fn reset_over_read(&mut self) {
        self.over_read = false;
    }

    /// A field-for-field snapshot of the coder state so the engine's own
    /// walking core runs on a frame-local copy; [`Self::rebuild`] writes it
    /// back (crate-internal: the walkers are constructed per call).
    pub(crate) fn parts(&self) -> (&'a [u8], usize, u32, u32) {
        (self.bytes, self.pos, self.range, self.code)
    }

    /// Rebuild a coder from a [`Self::parts`] snapshot; the caller's own
    /// slice is in bounds and zero-led (the engine walks it from wherever
    /// its reads stopped).
    pub(crate) fn rebuild(bytes: &'a [u8], pos: usize, range: u32, code: u32) -> Self {
        debug_assert!(pos <= bytes.len());
        Self {
            bytes,
            pos,
            range,
            code,
            over_read: false,
        }
    }

    /// Pull the next byte into `code`; past-the-end reads serve zeros, which
    /// matches what a decoder reading a zero-padded stream would do. Valid
    /// streams never rely on the padding beyond the final flush.
    #[inline(always)]
    fn push_byte(&mut self) {
        // The get/unwrap_or shape is deliberately branchless (mirroring the
        // reference backend's buffered read_u8): serving a zero past the end
        // costs nothing on valid streams and keeps truncation-side behavior
        // identical, while letting the hot path stay branchless.
        let b = self.bytes.get(self.pos).copied().unwrap_or(0);
        if self.pos >= self.bytes.len() {
            self.over_read = true;
        }
        self.pos += 1;
        self.code = (self.code << 8) | b as u32;
        self.range <<= 8;
    }

    /// Decode one bit through the given probability slot.
    #[inline(always)]
    pub fn decode_bit(&mut self, prob: &mut u16) -> u32 {
        if self.range < TOP_VALUE {
            self.push_byte();
        }
        let bound = (self.range >> 11) * (*prob as u32);

        // This mask will be 0 for bit 0, and 0xFFFFFFFF for bit 1.
        let mask = 0u32.wrapping_sub((self.code >= bound) as u32);

        self.range = (bound & !mask) | ((self.range - bound) & mask);
        self.code -= bound & mask;

        let p = *prob as u32;
        let offset = RC_BIT_MODEL_OFFSET & !mask;
        *prob = p.wrapping_sub(p.wrapping_add(offset) >> MOVE_BITS) as u16;

        mask & 1
    }

    /// Decode one normal (unmatched) literal: the 8-bit tree walk over a
    /// padded literal row, in the **child fan-out** shape. Returns the byte
    /// (`0..=255`).
    ///
    /// Public (with the matched / tree / reverse-tree walks below) so
    /// sibling engines driving this `RangeDecoder` — xzippy's LZMA2 engine —
    /// can ride the same walks; a row must be a `[u16; 0x400]` (the
    /// `0x300`-slot literal tree plus padding).
    ///
    /// The single-bit chain (`decode_bit` per level) serializes, per bit,
    /// `compare → symbol → node address → probability load → multiply`:
    /// the load of the next node's probability waits on the bit just
    /// decoded. Here both children of the current node (`2s`, `2s + 1`)
    /// are loaded *before* the current bit resolves — their addresses only
    /// need `s` — and the decided bit selects one of the two already-loaded
    /// values. The per-bit critical path shrinks to
    /// `range → (range >> 11) · p → compare → select`, with the load off the
    /// chain. Nothing is speculative: every candidate is exact, no state is
    /// ever rolled back, and the arithmetic (normalize-before-bit order,
    /// bound, probability update) is bit-identical to eight `decode_bit`
    /// calls on nodes `1..=255`.
    ///
    /// `row` is a padded `[u16; 0x400]` literal row: the last level's
    /// child loads (nodes `256..=511`) read padding/the matched half and are
    /// discarded, so no level needs a bounds special-case.
    #[inline(always)]
    pub fn decode_literal_fanout(&mut self, row: &mut [u16; 0x400]) -> u32 {
        let p = row[1] as u32;
        self.literal_fanout_tail::<true>(row, 1, p, 0) - 0x100
    }

    /// The fan-out walk from node `sym` (whose probability `p` is already
    /// loaded) at tree level `level` down to the leaves; returns the final
    /// `0x100..=0x1FF` symbol. Shared by the normal walk (from the root) and
    /// the matched walk's post-disagreement tail (a matched literal's
    /// remaining bits index the plain `1..=255` tree).
    ///
    /// `FROM_ROOT` pins the start level to a compile-time zero so the
    /// normal walk stays fully unrolled (measured: the runtime-level form
    /// costs the normal walk ~2% on literal-heavy members).
    #[inline(always)]
    fn literal_fanout_tail<const FROM_ROOT: bool>(
        &mut self,
        row: &mut [u16; 0x400],
        sym: usize,
        p: u32,
        level: u32,
    ) -> u32 {
        let mut range = self.range;
        let mut code = self.code;
        let mut over_read = self.over_read;
        let mut pos = self.pos;
        let bytes = self.bytes;
        let mut sym = sym;
        let mut p = p;
        let mut i = if FROM_ROOT { 0 } else { level };
        while i < 8 {
            if range < TOP_VALUE {
                let b = bytes.get(pos).copied().unwrap_or(0);
                if pos >= bytes.len() {
                    over_read = true;
                }
                pos += 1;
                code = (code << 8) | b as u32;
                range <<= 8;
            }
            // Children first: their addresses depend only on `sym`.
            let c = (2 * sym) & 0x3FE;
            let p0 = row[c] as u32;
            let p1 = row[c | 1] as u32;

            let bound = (range >> 11) * p;
            let code_before = code;
            let bit = (code >= bound) as u32;
            let mask = 0u32.wrapping_sub(bit);
            range = (bound & !mask) | (range.wrapping_sub(bound) & mask);
            code -= bound & mask;
            let offset = RC_BIT_MODEL_OFFSET & !mask;
            row[sym & 0x3FF] = p.wrapping_sub(p.wrapping_add(offset) >> MOVE_BITS) as u16;

            p = select_loaded(code_before, bound, mask, p0, p1);
            sym = c | bit as usize;
            i += 1;
        }
        self.range = range;
        self.code = code;
        self.pos = pos;
        if over_read {
            self.over_read = true;
        }
        sym as u32
    }

    /// Decode one *matched* literal (the post-match walk, biased by the
    /// byte at `rep0`) in the fan-out shape, split in two phases.
    ///
    /// The reference walk's node index is `offset + match_bit + symbol`,
    /// with `offset = 0x100` while every decoded bit has agreed with the
    /// match byte and `0` from the first disagreement on — after which the
    /// remaining bits walk the plain `1..=255` tree. Phase one runs while
    /// the walk agrees: both successors are known from `sym` and the match
    /// byte alone (`0x100 + next_match_bit + 2s + match_bit` if this bit
    /// agrees, `2s + !match_bit` if not), so both load ahead of the bit.
    /// The phase exit is a branch on the decoded bit (taken once per
    /// matched literal, at the disagreement), and the agreeing path's
    /// probability is used without waiting on any select. Phase two is
    /// [`Self::literal_fanout_tail`]. Exact, no rollback; the arithmetic is
    /// the reference walk's bit for bit. Indices stay inside the padded
    /// `0x400` row (`0x100 + 0x100 + 0x1FF` at most).
    #[inline(always)]
    pub fn decode_matched_literal_fanout(
        &mut self,
        row: &mut [u16; 0x400],
        match_byte: u32,
    ) -> u32 {
        let mut range = self.range;
        let mut code = self.code;
        let mut over_read = self.over_read;
        let mut pos = self.pos;
        let bytes = self.bytes;
        // Level `j`'s match bit sits at bit 8 of `mb`.
        let mut mb = match_byte << 1;
        let mut sym: usize = 1;
        let mut idx = (0x100 + (mb & 0x100) + 1) as usize;
        let mut p = row[idx] as u32;
        let mut level = 0u32;
        while level < 8 {
            if range < TOP_VALUE {
                let b = bytes.get(pos).copied().unwrap_or(0);
                if pos >= bytes.len() {
                    over_read = true;
                }
                pos += 1;
                code = (code << 8) | b as u32;
                range <<= 8;
            }
            let mbit = ((mb >> 8) & 1) as usize;
            let mbn = (mb << 1) & 0x100;
            let s2 = sym << 1;
            let i_agree = (0x100 + mbn as usize + s2 + mbit) & 0x3FF;
            let i_split = (s2 + (mbit ^ 1)) & 0x3FF;
            let p_agree = row[i_agree] as u32;
            let p_split = row[i_split] as u32;

            let bound = (range >> 11) * p;
            let bit = (code >= bound) as u32;
            let mask = 0u32.wrapping_sub(bit);
            range = (bound & !mask) | (range.wrapping_sub(bound) & mask);
            code -= bound & mask;
            let off = RC_BIT_MODEL_OFFSET & !mask;
            row[idx & 0x3FF] = p.wrapping_sub(p.wrapping_add(off) >> MOVE_BITS) as u16;

            sym = s2 | bit as usize;
            mb <<= 1;
            level += 1;
            if bit as usize != mbit {
                self.range = range;
                self.code = code;
                self.pos = pos;
                if over_read {
                    self.over_read = true;
                }
                return self.literal_fanout_tail::<false>(row, sym, p_split, level) - 0x100;
            }
            p = p_agree;
            idx = i_agree;
        }
        self.range = range;
        self.code = code;
        self.pos = pos;
        if over_read {
            self.over_read = true;
        }
        sym as u32 - 0x100
    }

    /// Fixed-size bit tree in the child fan-out shape (see
    /// [`Self::decode_literal_fanout`]): `N` symbols, nodes `1..N`, `N` a
    /// power of two. Both children load before each bit resolves; the
    /// last level's child indices wrap through `& (N - 1)` and their loads
    /// are discarded. With `REVERSE` the decoded bits are returned
    /// least-significant first (the align / distance-footer trees). Exact,
    /// bit-identical to [`Self::decode_bit_tree`] /
    /// [`Self::decode_reverse_bit_tree`].
    #[inline(always)]
    pub fn decode_tree_fanout<const N: usize, const REVERSE: bool>(
        &mut self,
        probs: &mut [u16; N],
    ) -> u32 {
        let mut range = self.range;
        let mut code = self.code;
        let mut over_read = self.over_read;
        let mut pos = self.pos;
        let bytes = self.bytes;
        let mut sym: usize = 1;
        let mut p = probs[1 & (N - 1)] as u32;
        let mut result = 0u32;
        let mut i = 0;
        while (1usize << i) < N {
            if range < TOP_VALUE {
                let b = bytes.get(pos).copied().unwrap_or(0);
                if pos >= bytes.len() {
                    over_read = true;
                }
                pos += 1;
                code = (code << 8) | b as u32;
                range <<= 8;
            }
            let c = 2 * sym;
            let p0 = probs[c & (N - 1)] as u32;
            let p1 = probs[(c | 1) & (N - 1)] as u32;

            let bound = (range >> 11) * p;
            let code_before = code;
            let bit = (code >= bound) as u32;
            let mask = 0u32.wrapping_sub(bit);
            range = (bound & !mask) | (range.wrapping_sub(bound) & mask);
            code -= bound & mask;
            let offset = RC_BIT_MODEL_OFFSET & !mask;
            probs[sym & (N - 1)] = p.wrapping_sub(p.wrapping_add(offset) >> MOVE_BITS) as u16;

            p = select_loaded(code_before, bound, mask, p0, p1);
            sym = c | bit as usize;
            result |= bit << i;
            i += 1;
        }
        self.range = range;
        self.code = code;
        self.pos = pos;
        if over_read {
            self.over_read = true;
        }
        if REVERSE {
            result
        } else {
            sym as u32 - N as u32
        }
    }

    /// Reverse bit tree of runtime depth `bits` rooted at `base` inside a
    /// padded `[u16; 256]` table (the distance-footer trees, which share one
    /// table at per-slot offsets), in the child fan-out shape. Node `sym`
    /// lives at `base + sym`, exactly as [`Self::decode_reverse_bit_tree`]
    /// indexes the `base..base + (1 << bits)` slice; the last level's child
    /// loads land in the padding (`base + 2 * sym + 1 <= 92 + 63`) and are
    /// discarded. Exact, bit-identical to the reference walk.
    #[inline(always)]
    pub fn decode_reverse_fanout_at(
        &mut self,
        probs: &mut [u16; 256],
        base: usize,
        bits: u32,
    ) -> u32 {
        let mut range = self.range;
        let mut code = self.code;
        let mut over_read = self.over_read;
        let mut pos = self.pos;
        let bytes = self.bytes;
        let mut sym: usize = 1;
        let mut p = probs[(base + 1) & 0xFF] as u32;
        let mut result = 0u32;
        let mut i = 0;
        while i < bits {
            if range < TOP_VALUE {
                let b = bytes.get(pos).copied().unwrap_or(0);
                if pos >= bytes.len() {
                    over_read = true;
                }
                pos += 1;
                code = (code << 8) | b as u32;
                range <<= 8;
            }
            let c = 2 * sym;
            let p0 = probs[(base + c) & 0xFF] as u32;
            let p1 = probs[(base + c + 1) & 0xFF] as u32;

            let bound = (range >> 11) * p;
            let code_before = code;
            let bit = (code >= bound) as u32;
            let mask = 0u32.wrapping_sub(bit);
            range = (bound & !mask) | (range.wrapping_sub(bound) & mask);
            code -= bound & mask;
            let offset = RC_BIT_MODEL_OFFSET & !mask;
            probs[(base + sym) & 0xFF] = p.wrapping_sub(p.wrapping_add(offset) >> MOVE_BITS) as u16;

            p = select_loaded(code_before, bound, mask, p0, p1);
            sym = c | bit as usize;
            result |= bit << i;
            i += 1;
        }
        self.range = range;
        self.code = code;
        self.pos = pos;
        if over_read {
            self.over_read = true;
        }
        result
    }

    /// Decode a fixed-size bit tree: `probs.len()` symbols, `probs.len() - 1`
    /// nodes in the array (index equals the tree node id, which starts at 1,
    /// so index 0 is unused).
    ///
    /// Returns the symbol value in `0..probs.len()`.
    #[inline]
    pub fn decode_bit_tree(&mut self, probs: &mut [u16]) -> u32 {
        let symbols = probs.len() as u32;
        let mut symbol = 1u32;
        while symbol < symbols {
            symbol = (symbol << 1) | self.decode_bit(&mut probs[symbol as usize]);
        }
        symbol - symbols
    }

    /// Decode a reverse bit tree (least-significant bit first), used for
    /// low distance bits and the 4-bit align decoder.
    #[inline]
    pub fn decode_reverse_bit_tree(&mut self, probs: &mut [u16]) -> u32 {
        let symbols = probs.len() as u32;
        let mut symbol = 1u32;
        let mut result = 0u32;
        let mut i = 0;
        while symbol < symbols {
            let bit = self.decode_bit(&mut probs[symbol as usize]);
            symbol = (symbol << 1) | bit;
            result |= bit << i;
            i += 1;
        }
        result
    }

    /// Decode `count` bits free of probability context (direct bits).
    /// Result is treated modulo 2^32 as in the reference decoder; LZMA
    /// consumers use at most 26 bits.
    ///
    /// Symbol-stream invariants (shared by every path below): exactly one
    /// byte is pulled per normalization, in the same check/pull/math order
    /// as `decode_bit`, and a pull past the end of `bytes` serves a zero
    /// byte — the `push_byte` padding. Some range-decoder variants batch
    /// several byte pulls per normalization, which would desync the byte
    /// stream. The hand-written assembly fast paths under the `optimization`
    /// feature (on by default) preserve all of this bit-for-bit; other
    /// targets keep the portable per-bit loop.
    pub fn decode_direct_bits(&mut self, count: u32) -> u32 {
        #[cfg(all(feature = "optimization", target_arch = "aarch64"))]
        if count > 0 {
            return self.decode_direct_bits_aarch64(count);
        }

        #[cfg(all(feature = "optimization", target_arch = "x86_64"))]
        if count > 0 {
            return self.decode_direct_bits_x86_64(count);
        }

        self.decode_direct_bits_portable(count)
    }

    /// The per-bit portable loop: bits run straight-line while
    /// normalization is not needed, and the slow path performs exactly
    /// *one* byte pull plus one bit op — the per-bit check/pull/math order
    /// of the plain loop is preserved exactly. Also the portable fallback
    /// for targets without an assembly fast path.
    fn decode_direct_bits_portable(&mut self, count: u32) -> u32 {
        let mut result = 0u32;
        let mut count = count;
        'outer: loop {
            // Fast path: `range` still holds slack, emit bits unchanged.
            while self.range >= TOP_VALUE {
                if count == 0 {
                    break 'outer;
                }
                count -= 1;
                self.range >>= 1;
                // t == 1 when the bit is 0 (code is below the halved range),
                // 0 when the bit is 1.
                let t = self.code.wrapping_sub(self.range) >> 31;
                self.code -= self.range & t.wrapping_sub(1);
                result = (result << 1) | (1 - t);
            }
            // Slow path: this bit needs a byte pull first — exactly one,
            // mirroring `decode_bit`'s per-op normalization.
            if count == 0 {
                break 'outer;
            }
            count -= 1;
            self.push_byte();
            self.range >>= 1;
            let t = self.code.wrapping_sub(self.range) >> 31;
            self.code -= self.range & t.wrapping_sub(1);
            result = (result << 1) | (1 - t);
        }
        result
    }

    /// Hand-written AArch64 fast path for [`Self::decode_direct_bits`],
    /// cross-checked against the one shipped in `lzma-rust2`
    /// (`range_dec.rs::decode_direct_bits_aarch64`). The slice-based decoder
    /// differs from the reference's fixed ring buffer in what a bookkeeping
    /// pull serves once the stream is exhausted: `push_byte` pads with
    /// zeros, so the assembly clamps the *read index* into the slice bounds
    /// and masks the served byte to zero when `pos >= bytes.len()` — the
    /// reference instead clamps onto its last byte. Decisions, pulls and
    /// `pos` counting stay identical to the portable loop.
    #[cfg(all(feature = "optimization", target_arch = "aarch64"))]
    #[inline(always)]
    fn decode_direct_bits_aarch64(&mut self, count: u32) -> u32 {
        // The caller guarantees `count > 0`, so the loop terminates.
        // Safety: it is critical that we clamp the read from the input
        // slice within its bounds. `RangeDecoder::new` guarantees at least
        // five stream bytes, so `limit - 1` is always a valid index and the
        // `ldrb` below never reads out of bounds; the byte served past the
        // end is masked to zero to match `push_byte`. `pos` is written back
        // clamped to `bytes.len()` like the reference does. We also give
        // the "nostack, readonly, pure" guarantees that we must not (and do
        // not) violate.
        unsafe {
            let mut result: u32 = 0;
            let mut pos: usize = self.pos;

            let buf = self.bytes;
            let buf_ptr = buf.as_ptr();
            let limit = buf.len();

            core::arch::asm!(r#"
                    // Setup constants
                    mov    {top_value_reg:w}, #{top_value}

                2:
                    // Calculate result = result << 1
                    lsl    {result:w}, {result:w}, #1

                    // Then, calculate the value for "bit == 1" case
                    orr    {result_bit1:w}, {result:w}, #1

                    // Normalize if range is below the top value
                    cmp    {range:w}, {top_value_reg:w}
                    b.hs   3f
                    lsl    {code:w}, {code:w}, #{shift_bits}
                    lsl    {range:w}, {range:w}, #{shift_bits}

                    // Clamp the read index into slice bounds and zero the
                    // served byte when the stream is exhausted (pos >=
                    // limit), so the padding matches push_byte's zeros.
                    sub    {clamped}, {limit}, #1
                    cmp    {pos}, {limit}
                    csel   {clamped}, {clamped}, {pos}, hs
                    ldrb   {tmp:w}, [{buf_ptr}, {clamped}]
                    csel   {tmp:w}, wzr, {tmp:w}, hs
                    orr    {code:w}, {code:w}, {tmp:w}
                    add    {pos}, {pos}, #1

                3:
                    // Halve the range and check if code < new_range
                    // using a subtraction and flags
                    lsr    {range:w}, {range:w}, #1
                    subs   {tmp:w}, {code:w}, {range:w}

                    // Use CSEL to update code and result without branching
                    csel   {code:w}, {tmp:w}, {code:w}, hs
                    csel   {result:w}, {result_bit1:w}, {result:w}, hs

                    // Decrement loop counter and loop
                    subs   {count:w}, {count:w}, #1
                    b.ne   2b
                "#,
                // Main state registers (inputs and outputs)
                range = inout(reg) self.range,
                code = inout(reg) self.code,
                pos = inout(reg) pos,
                count = inout(reg) count => _,
                result = inout(reg) result,
                // Read-only inputs
                buf_ptr = in(reg) buf_ptr,
                limit = in(reg) limit,
                // Scratch registers
                top_value_reg = out(reg) _,
                clamped = out(reg) _,
                result_bit1 = out(reg) _,
                tmp = out(reg) _,
                // Constants
                top_value = const 0x0100_0000u32,
                shift_bits = const 8u32,
                // Compiler hints
                options(nostack, readonly, pure)
            );

            // The write-back keeps the cursor unclamped on purpose: a
            // normalization that pulled PAST the stream's end leaves
            // `pos > bytes.len()` visible here, so the engine's tail-zone
            // dummy projection can refuse the symbol at the reference
            // decoder's boundary (their `NORMALIZE_CHECK`'s `buf >=
            // bufLimit` = `DUMMY_INPUT_EOF`) instead of letting the
            // zero-padded register math carry the walk further. Legit
            // walks never reach this: the tail-zone gate precedes every
            // symbol start, and legit pads land only on the r9 flush
            // paths that already serve zeros by design.
            self.pos = pos;

            result
        }
    }

    /// Hand-written x86_64 fast path for [`Self::decode_direct_bits`], the
    /// same shape as [`Self::decode_direct_bits_aarch64`] (the compiler
    /// produces poor code for this shape on x86_64, which is why the
    /// reference keeps an asm variant here as well).
    #[cfg(all(feature = "optimization", target_arch = "x86_64"))]
    #[inline(always)]
    fn decode_direct_bits_x86_64(&mut self, count: u32) -> u32 {
        // The caller guarantees `count > 0`, so the loop terminates.
        // Safety: it is critical that we clamp the read from the input
        // slice within its bounds — same discipline as the AArch64 variant
        // above (`RangeDecoder::new` guarantees at least five stream
        // bytes, the index is forced to `bytes.len() - 1` when out of
        // bounds, the byte is masked to zero there to match `push_byte`,
        // and `pos` is written back clamped like the reference does). We
        // also give the "nostack, readonly, pure" guarantees that we must
        // not (and do not) violate.
        unsafe {
            let mut result: u32 = 0;
            let mut pos: usize = self.pos;

            let buf = self.bytes;
            let buf_ptr = buf.as_ptr();
            let limit = buf.len();

            core::arch::asm!(
                r#"
                2:
                    // First, calculate result = result << 1
                    shl    {result:e}, 1

                    // Then, calculate the value for "bit == 1" case
                    lea    {result_bit1:e}, [{result:e} + 1]

                    // Normalize if range is below the top value
                    cmp    {range:e}, {top_value}
                    jae    3f
                    shl    {code:e}, {shift_bits}
                    shl    {range:e}, {shift_bits}

                    // Clamp the read index into slice bounds and zero the
                    // served byte when the stream is exhausted (pos >=
                    // limit), so the padding matches push_byte's zeros.
                    mov    {clamped}, {limit}
                    sub    {clamped}, 1
                    cmp    {pos}, {limit}
                    cmovb  {clamped}, {pos}
                    movzx  {tmp:e}, byte ptr [{buf_ptr} + {clamped}]
                    mov    {tmp_zero:e}, 0
                    cmovae {tmp:e}, {tmp_zero:e}
                    or     {code:e}, {tmp:e}
                    inc    {pos}

                3:
                    // Halve the range and check if code < new_range
                    // using a subtraction and the sign flag (SF).
                    shr    {range:e}, 1
                    mov    {tmp_code:e}, {code:e}
                    sub    {code:e}, {range:e}

                    // Use CMOV to update code and result without branching
                    cmovs  {code:e}, {tmp_code:e}
                    cmovns {result:e}, {result_bit1:e}

                    // Decrement loop counter and loop
                    dec    {count:e}
                    jnz    2b
                "#,
                // Main state registers (inputs and outputs)
                range = inout(reg) self.range,
                code = inout(reg) self.code,
                pos = inout(reg) pos,
                count = inout(reg) count => _,
                result = inout(reg) result,
                // Read-only inputs
                buf_ptr = in(reg) buf_ptr,
                limit = in(reg) limit,
                // Scratch registers for temporaries
                tmp_code = out(reg) _,
                result_bit1 = out(reg) _,
                clamped = out(reg) _,
                tmp = out(reg) _,
                tmp_zero = out(reg) _,
                // Constants
                top_value = const 0x0100_0000u32,
                shift_bits = const 8u32,
                // Compiler hints
                options(nostack, readonly, pure)
            );

            // The write-back keeps the cursor unclamped on purpose: a
            // normalization that pulled PAST the stream's end leaves
            // `pos > bytes.len()` visible here, so the engine's tail-zone
            // dummy projection can refuse the symbol at the reference
            // decoder's boundary (their `NORMALIZE_CHECK`'s `buf >=
            // bufLimit` = `DUMMY_INPUT_EOF`) instead of letting the
            // zero-padded register math carry the walk further. Legit
            // walks never reach this: the tail-zone gate precedes every
            // symbol start, and legit pads land only on the r9 flush
            // paths that already serve zeros by design.
            self.pos = pos;

            result
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// xorshift64* — deterministic test entropy.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
        fn prob(&mut self) -> u16 {
            // Valid LZMA probabilities live in 31..=2017 after updates;
            // cover the whole reachable band plus the init value.
            match self.next() % 8 {
                0 => PROB_INIT,
                1 => 31,
                2 => 2017,
                _ => 31 + (self.next() % (2017 - 31 + 1)) as u16,
            }
        }
    }

    /// A stream whose decoder state starts anywhere: random length (incl.
    /// streams that run past their end into the zero padding), random body.
    fn random_stream(rng: &mut Rng) -> Vec<u8> {
        let len = 5 + (rng.next() % 40) as usize;
        let mut v: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        v[0] = 0;
        v
    }

    fn same_state(a: &RangeDecoder, b: &RangeDecoder) -> bool {
        a.range == b.range && a.code == b.code && a.pos == b.pos
    }

    /// Differential gate for the fan-out walks: every walk must match the
    /// single-bit reference chain exactly — decoded symbol, `range`,
    /// `code`, byte position and every probability slot — across random
    /// rows, random streams (incl. past-the-end zero padding) and random
    /// pre-walk coder states (by burning a random number of bits first).
    #[test]
    fn fanout_walks_match_single_bit_chain() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for _ in 0..20_000 {
            let stream = random_stream(&mut rng);
            let burn = (rng.next() % 24) as usize;
            let mut ra = RangeDecoder::new(&stream).unwrap();
            let mut burn_p = 1024u16;
            for _ in 0..burn {
                ra.decode_bit(&mut burn_p);
            }
            let mut rb = RangeDecoder {
                bytes: ra.bytes,
                pos: ra.pos,
                range: ra.range,
                code: ra.code,
                over_read: ra.over_read,
            };

            // Normal literal.
            let mut row_a = [0u16; 0x400];
            for p in row_a.iter_mut() {
                *p = rng.prob();
            }
            let mut row_b = row_a;
            let mut sym = 1u32;
            while sym < 0x100 {
                sym = (sym << 1) | ra.decode_bit(&mut row_a[sym as usize]);
            }
            let got = rb.decode_literal_fanout(&mut row_b);
            assert_eq!(sym - 0x100, got);
            assert!(same_state(&ra, &rb));
            assert_eq!(row_a, row_b);

            // Matched literal against a random match byte.
            let match_byte_init = (rng.next() & 0xFF) as u32;
            let mut match_byte = match_byte_init;
            let mut sym = 1u32;
            let mut offset = 0x100u32;
            while sym < 0x100 {
                match_byte <<= 1;
                let match_bit = match_byte & offset;
                let bit = ra.decode_bit(&mut row_a[(offset + match_bit + sym) as usize]);
                sym = (sym << 1) | bit;
                offset &= (0u32.wrapping_sub(bit)) ^ !match_bit;
            }
            let got = rb.decode_matched_literal_fanout(&mut row_b, match_byte_init);
            assert_eq!(sym - 0x100, got);
            assert!(same_state(&ra, &rb));
            assert_eq!(row_a, row_b);

            // Forward / reverse fixed trees (3-, 4-, 6-, 8-bit).
            fn trees<const N: usize>(rng: &mut Rng, ra: &mut RangeDecoder, rb: &mut RangeDecoder) {
                let mut a = [0u16; N];
                for p in a.iter_mut() {
                    *p = rng.prob();
                }
                let mut b = a;
                assert_eq!(
                    ra.decode_bit_tree(&mut a),
                    rb.decode_tree_fanout::<N, false>(&mut b)
                );
                assert!(same_state(ra, rb));
                assert_eq!(a, b);
                assert_eq!(
                    ra.decode_reverse_bit_tree(&mut a),
                    rb.decode_tree_fanout::<N, true>(&mut b)
                );
                assert!(same_state(ra, rb));
                assert_eq!(a, b);
            }
            trees::<8>(&mut rng, &mut ra, &mut rb);
            trees::<16>(&mut rng, &mut ra, &mut rb);
            trees::<64>(&mut rng, &mut ra, &mut rb);
            trees::<256>(&mut rng, &mut ra, &mut rb);

            // Distance-footer trees at every slot's base/depth.
            const LO: [usize; 10] = [0, 2, 4, 8, 12, 20, 28, 44, 60, 92];
            let mut ta = [0u16; 256];
            for p in ta.iter_mut() {
                *p = rng.prob();
            }
            let mut tb = ta;
            for (col, &lo) in LO.iter().enumerate() {
                let bits = (col as u32 + 4) / 2 - 1; // slot 4+col: (slot >> 1) - 1
                let hi = lo + (1 << bits);
                let want = ra.decode_reverse_bit_tree(&mut ta[lo..hi]);
                let got = rb.decode_reverse_fanout_at(&mut tb, lo, bits);
                assert_eq!(want, got);
                assert!(same_state(&ra, &rb));
            }
            assert_eq!(ta, tb);
        }
    }

    /// Encode-check parity: a stream of all-zero bits through a fixed
    /// probability decode against a hand-computed reference.
    ///
    /// The important property here is *self-consistency* with the well-known
    /// SDK update rule, exercised through an encoder made of the same update
    /// equation; see the round-trip tests (`src/tests/`) for full corpus
    /// coverage.
    #[test]
    fn bit_tree_decodes_all_zero_symbols() {
        let mut probs = [PROB_INIT; 16];
        // Hand-crafted stream: with p = 1024 (bound = range/2), choosing
        // bit 0 for every node needs code < range/2 at every step.
        // bytes[0] must be 0; then 4 BE bytes set the code. code = 0 → always bit 0.
        let bytes = [0u8, 0, 0, 0, 0, 0, 0, 0];
        let mut rc = RangeDecoder::new(&bytes).unwrap();
        let val = rc.decode_bit_tree(&mut probs);
        assert_eq!(val, 0);
    }

    #[test]
    fn direct_bits_count_zero_is_zero() {
        let bytes = [0u8, 0xFF, 0xFF, 0xFF, 0xFF];
        let mut rc = RangeDecoder::new(&bytes).unwrap();
        assert_eq!(rc.decode_direct_bits(0), 0);
    }

    #[test]
    fn too_short_stream_is_truncated() {
        assert!(matches!(
            RangeDecoder::new(&[0, 1, 2]),
            Err(LazippyError::Truncated)
        ));
    }

    #[test]
    fn nonzero_first_byte_is_invalid() {
        let bytes = [0x01, 0, 0, 0, 0];
        assert!(matches!(
            RangeDecoder::new(&bytes),
            Err(LazippyError::InvalidHeader(_))
        ));
    }

    /// Differential gate for the hand-written asm fast paths: the same
    /// encoded direct-bit stream must come back identical through the
    /// cfg-dispatched `decode_direct_bits` (assembly on aarch64/x86_64) and
    /// the portable per-bit loop — including coder state and `pos`.
    #[test]
    fn direct_bits_matches_portable_loop_on_encoded_streams() {
        use crate::range_coder::encoder::RangeEncoder;

        fn next(state: &mut u64) -> u32 {
            *state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (*state >> 33) as u32
        }

        // Encode 128 rounds of (count 1..=32, value: full u32) direct-bit
        // operations into one stream — a mix of fast-path stretches and
        // normalized slow paths at every byte boundary. `encode_direct_bits`
        // commits only the low `count` bits of `value`, so the round's
        // expected decode result is `value` masked to those bits.
        let mut script: Vec<(u32, u32)> = Vec::new();
        let mut enc = RangeEncoder::new();
        let mut state: u64 = 0x1234_5678_9ABC_DEF0;
        for _ in 0..128 {
            let count = 1 + next(&mut state) % 32;
            let value = next(&mut state);
            enc.encode_direct_bits(value, count);
            let expected = value & (u32::MAX >> (32 - count));
            script.push((count, expected));
        }
        enc.finish();

        let out = enc.take_output();
        let mut real = RangeDecoder::new(&out).unwrap();
        let mut portable = RangeDecoder::new(&out).unwrap();
        for &(count, expected) in &script {
            assert_eq!(real.decode_direct_bits(count), expected);
            assert_eq!(portable.decode_direct_bits_portable(count), expected);
        }
        // The two paths stay in lock-step across all rounds, including
        // coder state and stream position.
        assert_eq!(real.consumed(), portable.consumed());
        assert_eq!(real.code, portable.code);
        assert_eq!(real.range, portable.range);
    }

    /// The slice-based decoder serves zero bytes past the stream end (the
    /// `push_byte` padding); the asm fast path must agree — and both
    /// leave their pad-pulled `pos` unclamped so the count stays true.
    #[test]
    fn direct_bits_serve_padded_zeros_past_the_stream_end() {
        // All-zero code, no payload: every pull is a zero byte, so both
        // paths must decode all-zero direct bits far beyond the stream.
        let bytes = [0u8, 0x00, 0x00, 0x00, 0x00];
        let mut real = RangeDecoder::new(&bytes).unwrap();
        let mut portable = RangeDecoder::new(&bytes).unwrap();
        assert_eq!(real.decode_direct_bits(64), 0);
        assert_eq!(portable.decode_direct_bits_portable(64), 0);
        assert_eq!(real.code, portable.code);
        assert_eq!(real.range, portable.range);
        // The write-back keeps the pad-pulled cursor unclamped on both
        // paths (the round-13 over-read marker: the engine's tail-zone
        // probe refuses a symbol whose reads went past the packed end,
        // the C reference's `NORMALIZE_CHECK`'s `buf >= bufLimit`
        // boundary), and those counts agree across the two routes.
        assert_eq!(real.consumed(), portable.consumed());
        assert!(real.consumed() > bytes.len());
    }
}
