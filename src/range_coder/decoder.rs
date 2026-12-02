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

/// Reads LZMA range-coder bits and drives the probability model.
pub struct RangeDecoder<'a> {
    bytes: &'a [u8],
    pos: usize,
    range: u32,
    code: u32,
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

            // We clamp to the size of the slice because `pos == bytes.len()`
            // signals that there is nothing more to read.
            self.pos = pos.min(buf.len());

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

            // We clamp to the size of the slice because `pos == bytes.len()`
            // signals that there is nothing more to read.
            self.pos = pos.min(buf.len());

            result
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    /// `push_byte` padding); the asm fast path must agree — and clamp its
    /// `pos` at the slice length where the portable loop keeps counting.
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
        // With the assembly fast path, the write-back clamps `pos` at
        // `bytes.len()`; without it both paths count on identically.
        #[cfg(all(
            feature = "optimization",
            any(target_arch = "aarch64", target_arch = "x86_64")
        ))]
        assert_eq!(real.consumed(), bytes.len());
        assert!(portable.consumed() >= real.consumed());
    }
}
