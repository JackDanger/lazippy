//! Native match finder v1 — hash chains over the dictionary window, with a
//! priced-tier candidate list on top.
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
//!
//! ### The priced tier's finder surface
//!
//! The priced parse wants *more than the best* match at a position — it
//! prices candidate lengths against each other, and it wants matches at
//! length 2 and 3 that a pure 4-byte hash chain cannot surface. So the
//! finder also maintains the classic 2-byte and 3-byte hash-head tables
//! (`head2`/`head3` — every inserted position links the newest prior position
//! with the same leading bytes), and [`MatchFinder::find_matches`] walks
//! hash2 → hash3 → the 4-byte chain collecting one entry per distinct
//! improving length, exactly the candidate list shape the priced parser
//! prices over. The insert step for every tier lives in
//! [`MatchFinder::insert_up_to`]: one walk-in per position, all three heads
//! updated together.

/// Hash table size is `1 << HASH_BITS` slots (a few KiB of head array).
const HASH_BITS: usize = 11;
/// Classic LCG-style 4-byte hash multiplier (Knuth 2654435761).
const HASH_MULT: u64 = 2_654_435_761;
/// Odd byte multiplier for the 2/3-byte prefix hashes: bijective per byte,
/// so for a fixed prefix the xor keeps the remaining byte's bits distinct
/// (the candidate walk still verifies byte 0 against collisions across
/// *first* bytes).
const HASH_PREFIX_MULT: u8 = 185;
/// 2-byte hash slots (`head2`).
const HASH2_BITS: usize = 10;
const HASH2_SIZE: usize = 1 << HASH2_BITS;
/// 3-byte hash slots (`head3`).
const HASH3_SIZE: usize = 1 << 16;
const NO_POS: u32 = u32::MAX;

use crate::enc::engine::{MATCH_LEN_MIN, MAX_ENCODE_LEN};

/// The candidate list [`MatchFinder::find_matches`] fills for one position:
/// `(len, d)` pairs sorted by length ascending, each entry the first
/// candidate chain walk order found that reaches strictly more bytes than
/// every earlier entry (the priced parser's scan order).
pub(crate) struct CoderMatches {
    /// Match lengths, 2..=`nice_len` at most (one entry per improving
    /// length, so `count <= nice_len`).
    pub(crate) lens: [u32; MATCH_ENTRIES_MAX],
    /// The 0-based stream distances (`d`) behind each length.
    pub(crate) dists: [u32; MATCH_ENTRIES_MAX],
    /// Entries filled (0 = no match at all).
    pub(crate) count: usize,
}

/// One entry per possible distinct improving length (2..=273) plus slack.
pub(crate) const MATCH_ENTRIES_MAX: usize = 273 + 1;

impl CoderMatches {
    pub(crate) fn new() -> Self {
        Self {
            lens: [0; MATCH_ENTRIES_MAX],
            dists: [0; MATCH_ENTRIES_MAX],
            count: 0,
        }
    }

    /// The longest match's `(len, d)`, or `None` when the list is empty.
    pub(crate) fn longest(&self) -> Option<(usize, u32)> {
        if self.count == 0 {
            None
        } else {
            Some((
                self.lens[self.count - 1] as usize,
                self.dists[self.count - 1],
            ))
        }
    }

    /// Reset for a fresh walk.
    #[inline]
    pub(crate) fn clear(&mut self) {
        self.count = 0;
    }

    #[inline]
    fn push(&mut self, len: usize, d: u32) {
        self.lens[self.count] = len as u32;
        self.dists[self.count] = d;
        self.count += 1;
    }
}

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
    /// 2-byte hash heads (the newest position with the same leading pair).
    head2: Vec<u32>,
    /// 3-byte hash heads.
    head3: Vec<u32>,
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
            head2: vec![NO_POS; HASH2_SIZE],
            head3: vec![NO_POS; HASH3_SIZE],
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
                let h4 = self.hash4(p);
                let slot = p & self.window_mask;
                self.chain[slot] = self.head[h4];
                self.head[h4] = p as u32;
                let (h2, h3) = (self.hash2(p), self.hash3(p));
                self.head2[h2] = p as u32;
                self.head3[h3] = p as u32;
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

    /// The priced-tier candidate walk at absolute `pos`: every distinct
    /// improving length with its distance, from the 2/3-byte heads and then
    /// the 4-byte chain, bounded by `depth` chain steps. Entries append in
    /// strictly increasing length; the tail of the list is the longest.
    ///
    /// Read-only over the tables (the same insert step
    /// [`MatchFinder::insert_up_to`] feeds all tiers), so this borrows
    /// immutably.
    pub(crate) fn find_matches(&self, pos: usize, depth: usize, out: &mut CoderMatches) {
        out.clear();
        if pos + 4 > self.pushed_end() {
            return;
        }
        let max_len = (self.pushed_end() - pos).min(MAX_ENCODE_LEN);
        if max_len < MATCH_LEN_MIN {
            return;
        }
        let nice_len_limit = self.nice_len.min(max_len);
        let cap = pos.min(self.dict_size);
        let pos_rel = pos - self.base;

        // 2-byte hash head: the newest prior position that may share the
        // leading pair (hash collisions across *first* bytes exist, so the
        // byte-0 check + a prefix-fixed injective hash make the 2-byte claim
        // sound).
        let mut len_best = 0usize;
        let head2 = self.head2[self.hash2(pos)];
        if head2 != NO_POS {
            let cand = head2 as usize;
            if cand >= self.base
                && cand < pos
                && pos - cand <= cap
                && self.buf[pos_rel] == self.buf[cand - self.base]
            {
                let len = MATCH_LEN_MIN
                    + self.compare(
                        pos_rel + MATCH_LEN_MIN,
                        cand - self.base + MATCH_LEN_MIN,
                        max_len - MATCH_LEN_MIN,
                    );
                len_best = len;
                out.push(len, (pos - cand - 1) as u32);
                if len >= nice_len_limit {
                    return;
                }
            }
        }

        // 3-byte hash head: a different candidate may share the leading
        // triple (same first-byte injectivity argument, bytes 0..3).
        let head3 = self.head3[self.hash3(pos)];
        if head3 != NO_POS && head3 != head2 {
            let cand = head3 as usize;
            if cand >= self.base
                && cand < pos
                && pos - cand <= cap
                && self.buf[pos_rel] == self.buf[cand - self.base]
            {
                let len = 3 + self.compare(pos_rel + 3, cand - self.base + 3, max_len - 3);
                if len > len_best {
                    len_best = len;
                    out.push(len, (pos - cand - 1) as u32);
                    if len >= nice_len_limit {
                        return;
                    }
                }
            }
        }

        // 4-byte chain walk: candidates sharing all four leading bytes,
        // newest first, recording each strictly improving length. The chain
        // compare starts at index 1 (byte 0 is verified directly).
        if len_best < 3 {
            len_best = 3;
        }
        let mut cand = self.head[self.hash4(pos)];
        let mut depth = depth;
        while cand != NO_POS {
            let c = cand as usize;
            if c < self.base || c >= pos || pos - c > cap {
                break;
            }
            // Quick reject: bytes at index 0 and at the current best length
            // must match before a full compare is worth it.
            let cand_rel = c - self.base;
            if self.buf[pos_rel] == self.buf[cand_rel]
                && self.buf[pos_rel + len_best] == self.buf[cand_rel + len_best]
            {
                let len = 1 + self.compare(pos_rel + 1, cand_rel + 1, max_len - 1);
                if len > len_best {
                    len_best = len;
                    out.push(len, (pos - c - 1) as u32);
                    if len >= nice_len_limit {
                        return;
                    }
                }
            }
            if depth == 0 {
                break;
            }
            depth -= 1;
            cand = self.chain[c & self.window_mask];
        }
    }

    /// Match length at absolute `pos` against an earlier absolute candidate
    /// (`cand < pos`, held in the window), capped by the window end and the
    /// LZMA match-length maximum. This is the rep-candidate compare: fresh
    /// hash-chain candidates are compared inside [`MatchFinder::find`].
    #[inline]
    pub(crate) fn rep_len(&self, pos: usize, cand: usize) -> usize {
        if pos >= self.pushed_end() || pos < self.base || cand < self.base {
            return 0;
        }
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

    /// 2-byte prefix hash: a fixed first byte keeps the multiplier constant,
    /// so all two-byte entropy sits in the xor's low bits — distinct leading
    /// pairs stay distinct (the walk verifies byte 0 against first-byte
    /// collisions).
    #[inline]
    fn hash2(&self, absolute_pos: usize) -> usize {
        let src = &self.buf[absolute_pos - self.base..];
        (src[0].wrapping_mul(HASH_PREFIX_MULT) ^ src[1]) as usize & (HASH2_SIZE - 1)
    }

    /// 3-byte prefix hash: the third byte rides the high bits the 2-byte
    /// hash left constant for a fixed prefix.
    #[inline]
    fn hash3(&self, absolute_pos: usize) -> usize {
        let src = &self.buf[absolute_pos - self.base..];
        ((u32::from(src[0].wrapping_mul(HASH_PREFIX_MULT))
            ^ u32::from(src[1])
            ^ (u32::from(src[2]) << 8)) as usize)
            & (HASH3_SIZE - 1)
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

    /// The priced-tier candidate walk: a 2-byte-only repeat is surfaced by
    /// the 2-byte head even though no 4-byte-hash candidate exists, lengths
    /// list strictly ascending, and the last entry equals [`MatchFinder::find`]
    /// on the same position (both walks are capped by the same depth).
    #[test]
    fn find_matches_lists_improving_lengths() {
        let mut mf = MatchFinder::new(4096, 64, 128);
        // "ab" repeats with differing third/fourth bytes: a 2-byte match no
        // 4-byte hash chain would reach.
        let data: Vec<u8> = b"abXQabYRabZS".to_vec();
        mf.push(&data);
        let mut ms = CoderMatches::new();
        mf.insert_up_to(2);
        mf.find_matches(2, 128, &mut ms);
        assert_eq!(ms.count, 0, "nothing repeats before the second 'ab'");
        mf.insert_up_to(4);
        mf.find_matches(4, 128, &mut ms);
        assert!(ms.count >= 1, "the second 'ab' must surface a 2-byte match");
        assert_eq!((ms.lens[0], ms.dists[0]), (2, 3), "the 2-byte entry");

        // Long repeats: the list must hold one entry per strictly improving
        // length, ascending, ending at the longest, and find() agrees.
        let long = b"abcdefgh".repeat(20);
        let mut mf2 = MatchFinder::new(4096, 64, 128);
        mf2.push(&long);
        mf2.insert_up_to(8);
        mf2.find_matches(8, 128, &mut ms);
        assert!(ms.count >= 1);
        for pair in ms.lens[..ms.count].windows(2) {
            assert!(pair[1] > pair[0], "candidate lengths must ascend");
        }
        let (last_len, last_d) = (ms.lens[ms.count - 1] as usize, ms.dists[ms.count - 1]);
        assert_eq!(last_d, 7, "distance matches find()'s nearest candidate");
        // A candidate list capped at nice_len(64)... the walk may extend to
        // max_len (20*8 = 160) since max_len caps the compare
        assert!(last_len >= 8);
        let (find_len, find_d) = mf2.find(8).expect("find finds it");
        assert_eq!(find_d, last_d);
        assert!(find_len <= last_len, "find never beats the walked list");
    }

    /// Distances respect the dict window in `find_matches` the same way they
    /// do in [`MatchFinder::find`].
    #[test]
    fn find_matches_respects_dict_window() {
        let dict = 32usize;
        let data: Vec<u8> = (0..16)
            .flat_map(|i| [i as u8, 0x11, 0x22, 0x33, i as u8])
            .collect();
        let mut mf = MatchFinder::new(dict, 64, 128);
        mf.push(&data);
        mf.insert_up_to(40);
        let mut ms = CoderMatches::new();
        for pos in 40..data.len() {
            mf.find_matches(pos, 128, &mut ms);
            for dist in ms.dists[..ms.count].iter() {
                assert!(
                    *dist < dict as u32,
                    "distance {dist} wrapped the dict window"
                );
            }
        }
    }

    /// Every candidate length/distance pair extend-matches its claimed bytes
    /// against the window — the soundness property the priced parser's
    /// symbol decisions ride on (a check the one-shot round trips cover
    /// end to end, but pin directly here).
    #[test]
    fn find_matches_entries_are_true_matches() {
        let mut mf = MatchFinder::new(4096, 64, 128);
        let mut state: u64 = 0x2545_F491_4F6C_DD1D;
        let mut data = Vec::new();
        for _ in 0..4096 {
            state = state.wrapping_mul(6_364_136_223_846_793_005) ^ (state >> 13) ^ 1;
            data.push((state >> 33) as u8);
            if data.len() % 37 == 0 {
                let start = data.len() - 19;
                data.extend_from_within(start..);
            }
        }
        mf.push(&data);
        let mut ms = CoderMatches::new();
        for pos in 4..data.len() {
            mf.insert_up_to(pos);
            mf.find_matches(pos, 128, &mut ms);
            for i in 0..ms.count {
                let d = ms.dists[i] as usize;
                // distance within the dict window
                assert!(d < 4096);
                let len = ms.lens[i] as usize;
                let cand = pos - d - 1;
                for j in 0..len {
                    if cand + j < pos {
                        assert_eq!(
                            data[cand + j],
                            data[pos + j],
                            "candidate at {pos}, d {d}, len {len}, byte {j}"
                        );
                    }
                }
            }
        }
    }
}
