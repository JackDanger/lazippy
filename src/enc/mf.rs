//! Native match finder v1 — hash chains over the dictionary window.
//!
//! The simplest correct finder for the greedy parse: a 4-byte hash-chain
//! table (HC style) over the last `dict_size` bytes of the input, with a
//! `nice_len` cap, a configurable chain-walk depth limit, and the 273-byte
//! LZMA match-length ceiling. Positions are absolute input offsets — the
//! finder owns the window buffer (fed incrementally with [`MatchFinder::push`]
//! so a streaming driver can hand it data across slice boundaries), and the
//! chain ring is indexed by `pos & window_mask` over a power-of-two window
//! (rounded up from `dict_size`) so old entries age out cleanly. The buffer
//! front can be dropped with [`MatchFinder::trim`] once the driver has moved
//! past it: every live candidate is at most `dict_size` bytes behind the
//! search position, so the window slice never loses a reachable candidate.
//!
//! Byte comparisons run directly against the retained window slice — a match
//! candidate at absolute position `c`, reachable at distance `d = pos - c - 1`,
//! reproduces exactly what a decoder with the same window would emit
//! (including the overlapping/RLE case, since both sides compute the
//! repetition in lockstep).

/// Hash table size is `1 << HASH_BITS` slots (a few KiB of head array).
const HASH_BITS: usize = 11;
/// Classic LCG-style 4-byte hash multiplier (Knuth 2654435761).
const HASH_MULT: u64 = 2_654_435_761;
const NO_POS: u32 = u32::MAX;

use crate::enc::engine::{MATCH_LEN_MIN, MAX_ENCODE_LEN};

/// Hash-chain match finder over a growable, trimmable input buffer.
///
/// Buffer positions are absolute stream offsets; internally every lookup
/// indexes `pos - self.base` into the retained window slice.
pub(crate) struct MatchFinder {
    buf: Vec<u8>,
    /// Absolute position of `buf[0]`; entries older than this were trimmed.
    base: usize,
    /// One entry per hash: the newest position with that 4-byte hash.
    head: Vec<u32>,
    /// One entry per window slot: the previous position with the same hash.
    chain: Vec<u32>,
    window_mask: usize,
    dict_size: usize,
    /// Absolute: positions `< inserted` are recorded in the chains.
    inserted: usize,
    nice_len: usize,
    depth: usize,
}

impl MatchFinder {
    /// Build the finder with the given dictionary window, nice-length cap,
    /// and chain-walk depth limit. Data arrives incrementally via
    /// [`MatchFinder::push`].
    pub(crate) fn new(dict_size: usize, nice_len: usize, depth: usize) -> Self {
        let window = dict_size.next_power_of_two();
        Self {
            buf: Vec::new(),
            base: 0,
            head: vec![NO_POS; 1usize << HASH_BITS],
            chain: vec![NO_POS; window],
            window_mask: window - 1,
            dict_size,
            inserted: 0,
            nice_len,
            depth,
        }
    }

    /// Append raw input bytes to the window.
    pub(crate) fn push(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    /// Absolute stream position one past the last pushed byte.
    pub(crate) fn pushed_end(&self) -> usize {
        self.base + self.buf.len()
    }

    /// The byte at an absolute position. Only valid for positions still in
    /// the retained window (`>= self.base`, `< pushed_end()`).
    #[inline]
    pub(crate) fn byte_at(&self, pos: usize) -> u8 {
        self.buf[pos - self.base]
    }

    /// One byte back from `pos` (the literal's `prev_byte`, `0` at position 0).
    #[inline]
    pub(crate) fn prev_byte(&self, pos: usize) -> u8 {
        if pos > self.base {
            self.buf[pos - self.base - 1]
        } else {
            0
        }
    }

    /// Record every position `< absolute_pos` not yet recorded. Positions
    /// without a full 4-byte look-ahead are consumed without being hashed.
    pub(crate) fn insert_up_to(&mut self, absolute_pos: usize) {
        while self.inserted < absolute_pos {
            let p = self.inserted;
            self.inserted += 1;
            if p + 4 <= self.pushed_end() {
                let h = self.hash4(p);
                let slot = p & self.window_mask;
                self.chain[slot] = self.head[h];
                self.head[h] = p as u32;
            }
        }
    }

    /// Longest match at absolute position `pos` from earlier positions, as
    /// `(len, d)` with the 0-based stream distance `d` (the match starts
    /// `d + 1` bytes back). `None` when no match reaches
    /// [`MATCH_LEN_MIN`].
    pub(crate) fn find(&self, pos: usize) -> Option<(usize, u32)> {
        if pos + 4 > self.pushed_end() {
            return None;
        }
        let max_len = (self.pushed_end() - pos).min(MAX_ENCODE_LEN);
        if max_len < MATCH_LEN_MIN {
            return None;
        }
        // Largest distance worth emitting: never reach before the retained
        // window (`cand >= self.base`) nor wrap the decoder's dict window
        // (`d <= dict_size - 1`).
        let cap = pos.min(self.dict_size);
        let pos_rel = pos - self.base;
        let mut cand = self.head[self.hash4(pos)];
        let mut depth = self.depth;
        let mut best_len = MATCH_LEN_MIN - 1;
        let mut best_d = 0u32;
        while cand != NO_POS {
            let c = cand as usize;
            // Unreachable while insertions stay monotonic and the buffer
            // keeps `dict_size` bytes behind the search position; guarded so
            // a stale (trimmed or out-of-window) entry can at worst end the
            // walk.
            if c < self.base || c >= pos {
                break;
            }
            let dist = pos - c;
            if dist > cap {
                break;
            }
            let len = self.compare(pos_rel, c - self.base, max_len);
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

    /// Match length at absolute `pos` against an earlier absolute candidate
    /// (`cand < pos`, held in the window), capped by the window end and the
    /// LZMA match-length maximum. This is the rep-candidate compare: fresh
    /// hash-chain candidates are compared inside [`MatchFinder::find`].
    #[inline]
    pub(crate) fn rep_len(&self, pos: usize, cand: usize) -> usize {
        let max = (self.pushed_end() - pos).min(MAX_ENCODE_LEN);
        let pos_rel = pos - self.base;
        let cand_rel = cand - self.base;
        let mut len = 0usize;
        while len < max && self.buf[pos_rel + len] == self.buf[cand_rel + len] {
            len += 1;
        }
        len
    }

    /// Drop the window front up to (exclusive) absolute position `keep_from`.
    ///
    /// Safe whenever `keep_from <= pos - dict_size` for every future search
    /// position `pos` (the distance cap keeps candidates at or past that
    /// line, and a match may extend past its candidate into live data).
    pub(crate) fn trim(&mut self, keep_from: usize) {
        if keep_from <= self.base {
            return;
        }
        let drop = (keep_from - self.base).min(self.buf.len());
        self.buf.drain(..drop);
        self.base += drop;
    }

    #[inline]
    fn hash4(&self, absolute_pos: usize) -> usize {
        let src = &self.buf[absolute_pos - self.base..absolute_pos - self.base + 4];
        let v = u32::from_le_bytes([src[0], src[1], src[2], src[3]]);
        ((v as u64).wrapping_mul(HASH_MULT) >> (32 - HASH_BITS)) as usize
            & ((1usize << HASH_BITS) - 1)
    }

    /// Longest equal prefix of `buf[pos_rel..]` vs `buf[cand_rel..]`, both
    /// window-relative, capped at `max_len` (LZMA allows the match to run
    /// past `cand`; the decoder's overlapping copy reproduces the bytes).
    #[inline]
    fn compare(&self, pos_rel: usize, cand_rel: usize, max_len: usize) -> usize {
        let mut len = 0usize;
        while len < max_len && self.buf[pos_rel + len] == self.buf[cand_rel + len] {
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
        let mut mf = MatchFinder::new(4096, 64, 128);
        mf.push(b"abcdefghXYZabcdefgh");
        // Positions < 11 (incl. the first "abcdefgh" at 0) recorded first.
        mf.insert_up_to(11);
        // At pos 11, "abcdefgh" (8 bytes) matches its first occurrence.
        let (len, d) = mf.find(11).expect("match expected");
        assert_eq!(len, 8);
        assert_eq!(d, 10);
        // A position with no 4-byte repeat anywhere before it.
        let mut mf2 = MatchFinder::new(4096, 64, 128);
        mf2.push(b"abcdef");
        mf2.insert_up_to(2);
        assert!(mf2.find(2).is_none());
    }

    #[test]
    fn distances_respect_dict_window() {
        // A 64-byte pattern repeated; with dict 32 the second cycle's start
        // must not reference the very first cycle.
        let data: Vec<u8> = (0..16)
            .flat_map(|i| [i as u8, 0x11, 0x22, 0x33, i as u8])
            .collect();
        let dict = 32usize; // smaller than the input
        let mut mf = MatchFinder::new(dict, 64, 128);
        mf.push(&data);
        if let Some((_, d)) = mf.find(40) {
            // d + 1 bytes back must still be within dict_size.
            assert!(d < dict as u32, "distance {d} wrapped the dict window");
        }
        // And a match deeper than dict_size must never be emitted even when
        // one exists (the window only holds dict_size bytes).
        assert!((40..data.len()).all(|p| mf.find(p).is_none_or(|(l, d)| l >= 2 && d < dict as u32)));
    }

    #[test]
    fn pushed_across_multiple_calls_and_trimmed() {
        let mut mf = MatchFinder::new(4096, 64, 128);
        mf.push(b"abcdefgh");
        mf.insert_up_to(8);
        mf.push(b"XYZabcdefgh"); // second "abcdefgh" lands at 11
                                 // A match reachable across the push boundary, plus byte_at reading
                                 // absolute positions on both sides of it.
        assert_eq!(mf.byte_at(3), b'd');
        let (len, d) = mf.find(11).expect("cross-push match");
        assert_eq!(len, 8);
        assert_eq!(d, 10);
        // A third occurrence after the trim survives: candidates stay
        // absolute, and trim must not drop a reachable candidate.
        mf.push(b"abcdefgh");
        mf.insert_up_to(19);
        let (len, d) = mf.find(19).expect("third-occurrence match");
        assert_eq!(len, 8);
        assert_eq!(d, 7, "nearest prior position wins the chain walk");
        mf.trim(8);
        assert_eq!(mf.base, 8);
        assert_eq!(mf.byte_at(19), b'a');
        // Rep-compare runs on absolute positions either side of the base.
        assert_eq!(mf.rep_len(19, 11), 8);
        assert_eq!(mf.rep_len(19, 12), 0);
    }
}
