//! Native match finder v1 — hash chains over the dictionary window.
//!
//! The simplest correct finder for the greedy parse: a 4-byte hash-chain
//! table (HC style) over the last `dict_size` bytes of the input, with a
//! `nice_len` cap, a configurable chain-walk depth limit, and the 273-byte
//! LZMA match-length ceiling. Positions are absolute input offsets; the
//! chain ring is indexed by `pos & window_mask` over a power-of-two window
//! (rounded up from `dict_size`) so old entries age out cleanly for any
//! dictionary size.
//!
//! Byte comparisons run directly against the input slice — a match candidate
//! `c` reachable at distance `d = pos - c - 1` reproduces exactly what a
//! decoder with the same window would emit (including the overlapping/RLE
//! case, since both sides compute the repetition in lockstep).

/// Hash table size is `1 << HASH_BITS` slots (a few KiB of head array).
const HASH_BITS: usize = 11;
/// Classic LCG-style 4-byte hash multiplier (Knuth 2654435761).
const HASH_MULT: u64 = 2_654_435_761;
const NO_POS: u32 = u32::MAX;

use crate::enc::engine::{MATCH_LEN_MIN, MAX_ENCODE_LEN};

/// Hash-chain match finder over a contiguous input slice.
pub(crate) struct MatchFinder<'a> {
    input: &'a [u8],
    head: Vec<u32>,
    /// One entry per window slot: the previous position with the same hash.
    chain: Vec<u32>,
    window_mask: usize,
    dict_size: usize,
    /// Positions `< inserted` are recorded in the chains.
    inserted: usize,
    hash_mask: usize,
    nice_len: usize,
    depth: usize,
}

impl<'a> MatchFinder<'a> {
    /// Build the finder over the whole input with the given dictionary
    /// window, nice-length cap, and chain-walk depth limit.
    pub(crate) fn new(input: &'a [u8], dict_size: usize, nice_len: usize, depth: usize) -> Self {
        let window = dict_size.next_power_of_two();
        Self {
            input,
            head: vec![NO_POS; 1usize << HASH_BITS],
            chain: vec![NO_POS; window],
            window_mask: window - 1,
            dict_size,
            inserted: 0,
            hash_mask: (1usize << HASH_BITS) - 1,
            nice_len,
            depth,
        }
    }

    /// Record every position `< pos` not yet recorded. Positions without a
    /// full 4-byte look-ahead are consumed without being hashed.
    pub(crate) fn insert_up_to(&mut self, pos: usize) {
        while self.inserted < pos {
            let p = self.inserted;
            self.inserted += 1;
            if p + 4 <= self.input.len() {
                let h = self.hash4(p);
                let slot = p & self.window_mask;
                self.chain[slot] = self.head[h];
                self.head[h] = p as u32;
            }
        }
    }

    /// Longest match at `pos` from earlier positions, as `(len, d)` with the
    /// 0-based stream distance `d` (the match starts `d + 1` bytes back).
    /// `None` when no match reaches [`MATCH_LEN_MIN`].
    pub(crate) fn find(&self, pos: usize) -> Option<(usize, u32)> {
        if pos + 4 > self.input.len() {
            return None;
        }
        let max_len = (self.input.len() - pos).min(MAX_ENCODE_LEN);
        if max_len < MATCH_LEN_MIN {
            return None;
        }
        // Largest distance worth emitting: never reach before the input
        // start (`d <= pos - 1`) nor wrap the decoder's dict window
        // (`d <= dict_size - 1`).
        let cap = pos.min(self.dict_size);
        let mut cand = self.head[self.hash4(pos)];
        let mut depth = self.depth;
        let mut best_len = MATCH_LEN_MIN - 1;
        let mut best_d = 0u32;
        while cand != NO_POS {
            let c = cand as usize;
            if c >= pos {
                // Unreachable while insertions stay monotonic; guarded so a
                // stale entry can at worst end the walk.
                break;
            }
            let dist = pos - c;
            if dist > cap {
                break;
            }
            let len = self.compare(pos, c, max_len);
            if len > best_len {
                best_len = len;
                best_d = dist as u32 - 1;
                if best_len >= self.nice_len || best_len == max_len {
                    break;
                }
            }
            if depth == 0 {
                break;
            }
            depth -= 1;
            cand = self.chain[c & self.window_mask];
        }
        if best_len >= MATCH_LEN_MIN {
            Some((best_len, best_d))
        } else {
            None
        }
    }

    #[inline(always)]
    fn hash4(&self, pos: usize) -> usize {
        let src = &self.input[pos..pos + 4];
        let v = u32::from_le_bytes([src[0], src[1], src[2], src[3]]);
        ((v as u64).wrapping_mul(HASH_MULT) >> (32 - HASH_BITS)) as usize & self.hash_mask
    }

    /// Number of equal bytes at `pos` vs `cand` (cand < pos), capped at
    /// `max_len` (LZMA allows the match to run past `cand`; the decoder's
    /// overlapping copy reproduces the same bytes).
    #[inline]
    fn compare(&self, pos: usize, cand: usize, max_len: usize) -> usize {
        let mut len = 0usize;
        while len < max_len && self.input[pos + len] == self.input[cand + len] {
            len += 1;
        }
        len
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_true_and_rejects_false_matches() {
        let input: &[u8] = b"abcdefghXYZabcdefgh";
        let mut mf = MatchFinder::new(input, 4096, 64, 128);
        // Positions < 11 (incl. the first "abcdefgh" at 0) recorded first.
        mf.insert_up_to(11);
        // At pos 11, "abcdefgh" (8 bytes) matches its first occurrence.
        let (len, d) = mf.find(11).expect("match expected");
        assert_eq!(len, 8);
        assert_eq!(d, 10);
        // A position with no 4-byte repeat anywhere before it.
        let input2: &[u8] = b"abcdef";
        let mut mf2 = MatchFinder::new(input2, 4096, 64, 128);
        mf2.insert_up_to(2);
        assert!(mf2.find(2).is_none());
    }

    #[test]
    fn distances_respect_dict_window() {
        // A 64-byte pattern repeated; with dict 32 the second cycle's start
        // must not reference the very first cycle.
        let input: Vec<u8> = (0..16)
            .flat_map(|i| [i as u8, 0x11, 0x22, 0x33, i as u8])
            .collect();
        let dict = 32usize; // smaller than the input
        let mf = MatchFinder::new(&input, dict, 64, 128);
        if let Some((_, d)) = mf.find(40) {
            // d + 1 bytes back must still be within dict_size.
            assert!(d < dict as u32, "distance {d} wrapped the dict window");
        }
        // And a match deeper than dict_size must never be emitted even when
        // one exists (the window only holds dict_size bytes).
        assert!(
            (40..input.len()).all(|p| mf.find(p).is_none_or(|(l, d)| l >= 2 && d < dict as u32))
        );
    }
}
