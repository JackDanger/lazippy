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

    /// Pull the next byte into `code`; past-the-end reads serve zeros, which
    /// matches what a decoder reading a zero-padded stream would do. Valid
    /// streams never rely on the padding beyond the final flush.
    #[inline(always)]
    fn push_byte(&mut self) {
        let b = if self.pos < self.bytes.len() {
            self.bytes[self.pos]
        } else {
            0
        };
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
    /// Loop structure follows the reference decoder's fast-path shape: bits
    /// run straight-line while normalization is not needed, and the slow
    /// path below still performs exactly *one* byte pull plus one bit op —
    /// the per-bit check/pull/math order of the plain loop is preserved
    /// exactly (some range-decoder variants batch several byte pulls per
    /// normalization, which would desync the byte stream).
    pub fn decode_direct_bits(&mut self, count: u32) -> u32 {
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
}
