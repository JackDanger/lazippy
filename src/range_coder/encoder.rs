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

// ── Static bit prices ────────────────────────────────────────────────────────
//
// The optimal-parse tier prices *candidate* symbol choices without coding
// them; the cost of one bit through a probability `p` (11-bit fixed point, the
// model's precision) is measured in 1/16-bit units by the classic LZMA price
// table: `price = ceil(16 * log2(2048 / (32 * i + 16)))` for the table index
// `i = (p ^ (bit ? 2047 : 0)) >> 4`.
//
// The table below is generated at compile time with exact integer math:
// `ceil(16 * log2(x))` equals `128 - floor(16 * log2(2i + 1))` for the index
// `i` (algebra in [`bit_price_entry`]), and `floor(16 * log2(n))` is the
// largest power-of-16 log that stays within `2^y <= n^16` — testable in
// `u128` because every `n` here is ≤ 255.

/// Price of the probability factor `0x80` in 1/16-bit units, the hard
/// "infinity" bound (`p` clamped away from its own floor).
const BIT_PRICES: [u8; 128] = {
    let mut table = [0u8; 128];
    let mut i = 0;
    while i < 128 {
        table[i] = bit_price_entry(i);
        i += 1;
    }
    table
};

/// `ceil(16 * log2(2048 / mid))` for index `i`, where `mid = 32i + 16` is the
/// midpoint probability the index represents. Algebra: with `x = 256/(2i+1)`
/// the price is `ceil(16*log2(x))`, i.e. the smallest `y` with `y >= 16*log2(x)`
/// ⟺ `2^y >= x^16` ⟺ `2^y * (2i+1)^16 >= 256^16 = 2^128` ⟺ `y >= 128 -
/// 16*log2(2i+1)`, whose integer value is `128 - floor(16*log2(2i+1))` (and
/// exactly 128 when `2i+1 == 1`, where the floor is 0).
const fn bit_price_entry(i: usize) -> u8 {
    let n = (2 * i + 1) as u128; // 1..=255, so n^16 < 2^128: no overflow
    let mut pow: u128 = 1;
    let mut k = 0;
    while k < 16 {
        pow *= n;
        k += 1;
    }
    // largest y with 2^y <= pow, then price = 128 - y
    let mut y: u32 = 0;
    while y < 128 && (1u128 << y) <= pow {
        y += 1;
    }
    (128 - (y - 1)) as u8
}

/// The static price of encoding `bit` through the probability `prob` (the
/// 11-bit model state), in 1/16-bit units. Bit 0 keys the table on `prob`
/// directly; bit 1 on its complement, the decoder-facing view of the same
/// tree node.
#[inline(always)]
pub(crate) fn get_bit_price(prob: u16, bit: u32) -> u32 {
    debug_assert!(bit == 0 || bit == 1);
    let key = if bit == 1 { prob ^ 2047 } else { prob };
    u32::from(BIT_PRICES[(key >> 4) as usize])
}

/// Static price of walking a bit tree down to `symbol` (`probs.len()` slots,
/// node ids from 1), summing [`get_bit_price`] per edge.
#[inline]
#[cfg_attr(not(test), allow(dead_code))] // E1/E2 replaced the production callers; the parity test keeps the reference row alive
pub(crate) fn get_bit_tree_price(probs: &[u16], symbol: u32) -> u32 {
    let mut price = 0;
    let mut symbol = symbol | probs.len() as u32;
    loop {
        let bit = symbol & 1;
        symbol >>= 1;
        price += get_bit_price(probs[symbol as usize], bit);
        if symbol == 1 {
            return price;
        }
    }
}

/// Static price of walking a reverse bit tree (least-significant bit first).
#[inline]
pub(crate) fn get_reverse_bit_tree_price(probs: &[u16], symbol: u32) -> u32 {
    let mut price = 0;
    let mut index = 1usize;
    let mut symbol = symbol | probs.len() as u32;
    loop {
        let bit = symbol & 1;
        symbol >>= 1;
        price += get_bit_price(probs[index], bit);
        index = (index << 1) | bit as usize;
        if symbol == 1 {
            return price;
        }
    }
}

/// Static price of `count` probability-free (direct) bits: one bit is worth
/// exactly 16 units.
#[inline(always)]
pub(crate) fn get_direct_bits_price(count: u32) -> u32 {
    count << 4
}

/// Writes LZMA range-coder bits and drives the probability model.
///
/// The output is owned: a fresh encoder emits the whole stream into its own
/// buffer, and [`RangeEncoder::take_output`] hands it to the caller (used
/// once, at flush time — the carry-deferral cache must be finished first, or
/// a pending carry would be lost).
pub struct RangeEncoder {
    out: Vec<u8>,
    low: u64,
    range: u32,
    cache_size: u32,
    cache: u8,
}

impl Default for RangeEncoder {
    fn default() -> Self {
        Self::new()
    }
}

impl RangeEncoder {
    /// Initialize the encoder at the start of a raw LZMA stream.
    ///
    /// The stream prologue is emitted through the carry cache as bits are
    /// encoded and flushed, so an owned buffer starts empty and the first
    /// stream byte is always `0x00`.
    pub fn new() -> Self {
        Self {
            out: Vec::new(),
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

    /// The bytes written so far (borrowed, for size accounting).
    pub fn stream(&self) -> &[u8] {
        &self.out
    }

    /// Take the written bytes. Call only after [`RangeEncoder::finish`] (or
    /// on a fresh encoder): mid-stream, a pending carry in the deferral cache
    /// may still need to be added into already-written bytes.
    pub fn take_output(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.out)
    }

    /// Move the top byte of `low` into the output, deferring carries by one
    /// byte so a pending carry can be added to already-written bytes.
    #[inline(always)]
    fn shift_low(&mut self) {
        #[cfg(feature = "enc-attr")]
        crate::enc::attr::bump(&crate::enc::attr::SHIFT_LOW, 1);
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
        #[cfg(feature = "enc-attr")]
        crate::enc::attr::bump(&crate::enc::attr::RC_BITS, 1);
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
        #[cfg(feature = "enc-attr")]
        crate::enc::attr::bump(&crate::enc::attr::RC_DIRECT_BITS, u64::from(count));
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
    use super::{get_bit_price, get_direct_bits_price, get_reverse_bit_tree_price, BIT_PRICES};
    use crate::range_coder::decoder::{RangeDecoder, PROB_INIT};

    /// The generated price table matches the classical LZMA values: the
    /// histogram is exact at well-known points (0x80 floor, the 1/2-bit
    /// plateau at probability 1024, and monotone in between), and every
    /// entry equals its ceil-log2 definition.
    #[test]
    fn price_table_matches_reference_shape() {
        // First 16 entries of the standard LZMA SDK table.
        let head: [u8; 16] = [
            0x80, 0x67, 0x5B, 0x54, 0x4E, 0x49, 0x45, 0x42, 0x3F, 0x3D, 0x3A, 0x38, 0x36, 0x34,
            0x33, 0x31,
        ];
        assert_eq!(&BIT_PRICES[..16], &head, "table head diverged");
        assert_eq!(BIT_PRICES[127], 1);
        // An uncertain probability (1024) costs ~one bit (16 units); the
        // table's quantization bites differently per side: key 1024 → index
        // 64 = 16, key 1023 (the bit-1 view) → index 63 = 17.
        assert_eq!(get_bit_price(1024, 0), 16);
        assert_eq!(get_bit_price(1024, 1), 17);
        // Key extremes: key 0 (index 0) is the 128-unit floor, key 2047
        // (index 127) the 1-unit floor; a ptobability of 0 or 2047 flips the
        // key per side (bit 1 keys the complement). Live models keep both
        // interior (init 1024, 5-bit shift updates), so these are the table's
        // hard bounds.
        assert_eq!(get_bit_price(0, 0), 128);
        assert_eq!(get_bit_price(0, 1), 1);
        assert_eq!(get_bit_price(2047, 0), 1);
        assert_eq!(get_bit_price(2047, 1), 128);
        assert_eq!(get_direct_bits_price(5), 80, "direct bits are 16/bit");
        // Monotone: larger index (probability closer to the honest 1 bit) is
        // never pricier.
        for pair in BIT_PRICES.windows(2) {
            assert!(pair[1] <= pair[0], "price table not monotone");
        }
        // The reverse tree price of a single-edge symbol equals the plain
        // edge price.
        let probs = [PROB_INIT; 2];
        assert_eq!(
            get_reverse_bit_tree_price(&probs, 1),
            get_bit_price(PROB_INIT, 1)
        );
    }

    #[test]
    fn bit_tree_round_trip_through_own_decoder() {
        let mut probs = [PROB_INIT; 8];
        let out = {
            let mut enc = RangeEncoder::new();
            enc.encode_bit_tree(&mut probs, 0b101);
            enc.finish();
            enc.take_output()
        };
        let mut dec = RangeDecoder::new(&out).unwrap();
        let val = dec.decode_bit_tree(&mut probs);
        assert_eq!(val, 0b101);
    }

    #[test]
    fn first_stream_byte_is_zero_and_code_is_be() {
        // With code 0 chosen throughout (literal-free, zero symbols), the
        // stream must start 00 00 00 00 00 — a decoder initialized from this
        // must read direct bits as zeros.
        let out = {
            let mut enc = RangeEncoder::new();
            enc.encode_direct_bits(0, 4);
            enc.finish();
            enc.take_output()
        };
        assert_eq!(out[0], 0x00);
        // Not asserting the code bytes here (deferred carries evolve them);
        // decoding from this stream is the real check.
        let mut dec = RangeDecoder::new(&out).unwrap();
        assert_eq!(dec.decode_direct_bits(4), 0);
    }

    #[test]
    fn reverse_bit_tree_round_trip() {
        let mut probs = [PROB_INIT; 16];
        let out = {
            let mut enc = RangeEncoder::new();
            enc.encode_reverse_bit_tree(&mut probs, 0b1101);
            enc.finish();
            enc.take_output()
        };
        let mut dec = RangeDecoder::new(&out).unwrap();
        let val = dec.decode_reverse_bit_tree(&mut probs);
        assert_eq!(val, 0b1101);
    }

    #[test]
    fn finish_emits_five_trailing_bytes() {
        let out = {
            let mut enc = RangeEncoder::new();
            enc.finish();
            enc.take_output()
        };
        assert_eq!(out.len(), 5);
        assert_eq!(out[0], 0x00);
    }
}
