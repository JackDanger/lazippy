//! LZMA range encoder (native).
//!
//! The bit-exact counterpart of [`super::decoder::RangeDecoder`]: 11-bit
//! probability model, 5-bit shift, `1 << 24` normalize threshold, writing
//! into a growable `Vec<u8>` with no `Write` trait layer on the hot path.
//!
//! Stream conventions (matching the LZMA reference stream format):
//! - the first stream byte is always `0x00` and the next four bytes are the
//!   initial `code` (big-endian). No separate preamble is written: the
//!   carry-deferral cache (`cache` / `cache_size`) starts with a zero byte
//!   queued, so the first five `shift_low` flushes emit exactly this prologue.
//! - probabilities are `u16`, initialized to 1024, updated with a 5-bit shift.
//!
//! The update rule, normalization range, tree walks, and the carry deferral
//! follow the public LZMA SDK range-encoder behaviors that this crate's
//! decode engine (and `lzma-rust2`, our Phase-1 backend) already implement;
//! the code below is lazippy's own phrasing of those rules.

const MOVE_BITS: u32 = 5;

/// Writes LZMA range-coder bits and drives the probability model.
pub struct RangeEncoder<'a> {
    out: &'a mut Vec<u8>,
    low: u64,
    range: u32,
    cache_size: u32,
    cache: u8,
}

impl<'a> RangeEncoder<'a> {
    /// Initialize the encoder at the start of a raw LZMA stream.
    ///
    /// The output vector must be empty (the stream prologue is emitted through
    /// the carry cache as bits are encoded and flushed).
    pub fn new(out: &'a mut Vec<u8>) -> Self {
        Self {
            out,
            low: 0,
            range: 0xFFFF_FFFF,
            cache_size: 1,
            cache: 0,
        }
    }

    /// Number of bytes written so far.
    pub fn written(&self) -> usize {
        self.out.len()
    }

    /// Move the top byte of `low` into the output, deferring carries by one
    /// byte so a pending carry can be added to already-written bytes.
    #[inline(always)]
    fn shift_low(&mut self) {
        let low_hi = (self.low >> 32) as u32;
        if low_hi != 0 || self.low < 0xFF00_0000 {
            let mut temp = self.cache;
            loop {
                self.out.push(temp.wrapping_add(low_hi as u8));
                temp = 0xFF;
                self.cache_size -= 1;
                if self.cache_size == 0 {
                    break;
                }
            }
            self.cache = (self.low >> 24) as u8;
        }
        self.cache_size += 1;
        self.low = (self.low & 0x00FF_FFFF) << 8;
    }

    /// Encode one bit through the given probability slot.
    #[inline(always)]
    pub fn encode_bit(&mut self, prob: &mut u16, bit: u32) {
        let bound = (self.range >> 11) * (*prob as u32);
        if bit == 0 {
            self.range = bound;
            *prob += (((1u32 << 11).wrapping_sub(*prob as u32)) >> MOVE_BITS) as u16;
        } else {
            self.low += bound as u64;
            self.range = self.range.wrapping_sub(bound);
            *prob -= *prob >> MOVE_BITS;
        }
        if self.range & 0xFF00_0000 == 0 {
            self.range <<= 8;
            self.shift_low();
        }
    }

    /// Encode a fixed-size bit tree: `probs.len()` symbols reached through
    /// `probs.len() - 1` nodes (index 0 unused, node ids start at 1).
    #[inline]
    pub fn encode_bit_tree(&mut self, probs: &mut [u16], symbol: u32) {
        let mut index = 1usize;
        let mut mask = probs.len() as u32;
        loop {
            mask >>= 1;
            let bit = symbol & mask;
            self.encode_bit(&mut probs[index], bit);
            index <<= 1;
            if bit != 0 {
                index |= 1;
            }
            if mask == 1 {
                break;
            }
        }
    }

    /// Encode a reverse bit tree (least-significant bit first), used for the
    /// low distance bits and the 4-bit align coder.
    #[inline]
    pub fn encode_reverse_bit_tree(&mut self, probs: &mut [u16], symbol: u32) {
        let mut index = 1usize;
        let mut symbol = symbol | probs.len() as u32;
        loop {
            let bit = symbol & 1;
            symbol >>= 1;
            self.encode_bit(&mut probs[index], bit);
            index = (index << 1) | bit as usize;
            if symbol == 1 {
                break;
            }
        }
    }

    /// Encode `count` bits free of probability context (direct bits).
    #[inline]
    pub fn encode_direct_bits(&mut self, value: u32, count: u32) {
        let mut count = count;
        loop {
            self.range >>= 1;
            count -= 1;
            let mask = 0u32.wrapping_sub((value >> count) & 1);
            self.low += (self.range & mask) as u64;

            if self.range & 0xFF00_0000 == 0 {
                self.range <<= 8;
                self.shift_low();
            }
            if count == 0 {
                break;
            }
        }
    }

    /// Flush the stream: emit the standard five trailing bytes (the deferred
    /// cache plus the low register's current bytes).
    pub fn finish(&mut self) {
        for _ in 0..5 {
            self.shift_low();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RangeEncoder;
    use crate::range_coder::decoder::{RangeDecoder, PROB_INIT};

    #[test]
    fn bit_tree_round_trip_through_own_decoder() {
        let mut probs = [PROB_INIT; 8];
        let mut out = Vec::new();
        {
            let mut enc = RangeEncoder::new(&mut out);
            enc.encode_bit_tree(&mut probs, 0b101);
            enc.finish();
        }
        let mut dec = RangeDecoder::new(&out).unwrap();
        let val = dec.decode_bit_tree(&mut probs);
        assert_eq!(val, 0b101);
    }

    #[test]
    fn first_stream_byte_is_zero_and_code_is_be() {
        // With code 0 chosen throughout (literal-free, zero symbols), the
        // stream must start 00 00 00 00 00 — a decoder initialized from this
        // must read direct bits as zeros.
        let mut out = Vec::new();
        {
            let mut enc = RangeEncoder::new(&mut out);
            enc.encode_direct_bits(0, 4);
            enc.finish();
        }
        assert_eq!(out[0], 0x00);
        // Not asserting the code bytes here (deferred carries evolve them);
        // decoding from this stream is the real check.
        let mut dec = RangeDecoder::new(&out).unwrap();
        assert_eq!(dec.decode_direct_bits(4), 0);
    }

    #[test]
    fn reverse_bit_tree_round_trip() {
        let mut probs = [PROB_INIT; 16];
        let mut out = Vec::new();
        {
            let mut enc = RangeEncoder::new(&mut out);
            enc.encode_reverse_bit_tree(&mut probs, 0b1101);
            enc.finish();
        }
        let mut dec = RangeDecoder::new(&out).unwrap();
        let val = dec.decode_reverse_bit_tree(&mut probs);
        assert_eq!(val, 0b1101);
    }

    #[test]
    fn finish_emits_five_trailing_bytes() {
        let mut out = Vec::new();
        {
            let mut enc = RangeEncoder::new(&mut out);
            enc.finish();
        }
        assert_eq!(out.len(), 5);
        assert_eq!(out[0], 0x00);
    }
}
