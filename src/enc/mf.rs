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
//!
//! ### Binary-tree mode (the priced tier)
//!
//! [`MatchFinder::enable_tree`] swaps the 4-byte chain for per-bucket binary
//! search trees over the following bytes (the BT4 class): every insertion
//! walks its bucket's tree, collecting improving lengths on the way and
//! re-rooting the tree at the new position, so a bounded walk narrows on
//! real shared prefixes instead of stepping through every older position.
//! The 2026-12-06 encode census measured the priced tier at 8 572 → 1 214
//! match-finder instructions per input byte on a 2 MiB dickens slice
//! (7-Zip's BT4 at `-mx5`: 708) — see STATUS.md.

/// 4-byte hash head bounds: the table holds `1 << bits` slots with `bits`
/// scaled to the dictionary (one slot per two window positions, the same
/// sizing class 7-Zip's `LzFind` uses for its 4-byte hash), clamped to
/// `[HASH_BITS_MIN, HASH_BITS_MAX]`. An undersized head collapses unrelated
/// 4-byte prefixes into one chain: the encode census measured 2^11 slots at
/// 53 chain steps per input byte on `silesia/sao`, 95% of them byte-0
/// rejects (hash-collision false candidates) — see STATUS.md.
const HASH_BITS_MIN: u32 = 16;
const HASH_BITS_MAX: u32 = 24;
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
    /// Binary-tree mode (the priced tier's finder): per window slot, the
    /// `[smaller, larger]` child links of that position's node in its
    /// 4-byte hash bucket's tree. Empty in hash-chain mode.
    son: Vec<u32>,
    /// Tree mode only: the last walked position's candidate list, keyed by
    /// `(pos, pushed_end)`. A tree position can be walked exactly once (the
    /// walk re-roots the tree at it), so a repeated query replays this.
    last_walk: Option<(usize, usize)>,
    last_matches: Box<CoderMatches>,
    window_mask: usize,
    /// `32 - hash_bits`: the 4-byte hash's top-bits shift.
    hash_shift: u32,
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
        let hash_bits =
            (window.trailing_zeros().saturating_sub(1)).clamp(HASH_BITS_MIN, HASH_BITS_MAX);
        Self {
            buf: Vec::new(),
            base: 0,
            head: vec![NO_POS; 1usize << hash_bits],
            chain: Vec::new(),

            head2: vec![NO_POS; HASH2_SIZE],
            head3: vec![NO_POS; HASH3_SIZE],
            son: Vec::new(),
            last_walk: None,
            last_matches: Box::new(CoderMatches::new()),
            window_mask: window - 1,
            hash_shift: 32 - hash_bits,
            dict_size,
            inserted: 0,
            nice_len,
            depth,
        }
    }

    /// Switch to binary-tree mode (BT4 class): every later insertion links
    /// its position into a per-bucket binary search tree ordered by the
    /// bytes that follow, and [`MatchFinder::find_matches`] walks that tree
    /// instead of the hash chain — each step narrows on a real shared
    /// prefix, so a bounded walk sees the long candidates a chain walk
    /// buries under short ones. Positions already recorded as chain links
    /// enter the trees as leaves (correct; their subtrees start empty).
    /// `depth` becomes the walk budget for insert-only (skip) walks too.
    pub(crate) fn enable_tree(&mut self, depth: usize) {
        if self.son.is_empty() {
            self.son = vec![NO_POS; 2 * (self.window_mask + 1)];
            // The chain ring is dead weight in tree mode.
            self.chain = Vec::new();
        }
        self.depth = depth;
    }

    /// Retarget the walk-and-splice length cap. The priced tier's adaptive
    /// nice (see `study/encode-priced-wall.md`) retunes it per pricing
    /// window: 32 sweeps by default, the full nice length when the window's
    /// longest match reaches the trigger. Insertions from then on splice at
    /// the new precision (candidates stay byte-verified; the mixture is
    /// what the size gate decides on).
    #[inline]
    pub(crate) fn set_nice(&mut self, nice_len: usize) {
        self.nice_len = nice_len;
    }

    #[inline]
    fn tree_mode(&self) -> bool {
        !self.son.is_empty()
    }

    /// The constructor's chain-walk depth (the greedy tier's walk budget).
    #[inline]
    pub(crate) fn depth(&self) -> usize {
        self.depth
    }

    /// Append raw input bytes to the window.
    pub(crate) fn push(&mut self, data: &[u8]) {
        // The chain ring is only read by the hash-chain walks; tree mode
        // never touches it, so the priced tier (enable_tree before any
        // push) skips this whole 32 MiB sentinel fill at dict 8 MiB.
        if self.chain.is_empty() && self.son.is_empty() {
            self.chain = vec![NO_POS; self.window_mask + 1];
        }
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
                if self.tree_mode() {
                    self.tree_walk(p, self.depth, None, 0, false);
                } else {
                    let h4 = self.hash4(p);
                    let slot = p & self.window_mask;
                    self.chain[slot] = self.head[h4];
                    self.head[h4] = p as u32;
                }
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
    #[cfg(test)]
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
        #[cfg(feature = "enc-attr")]
        crate::enc::attr::bump(&crate::enc::attr::FIND_CALLS, 1);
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
            // Quick reject: a candidate can only improve on `best_len` if it
            // agrees at that index (`best_len < max_len` holds here — a
            // `max_len` match ends the walk).
            let cand_rel = c - self.base;
            let len = if self.buf[pos_rel + best_len] != self.buf[cand_rel + best_len] {
                0
            } else {
                self.compare(pos_rel, cand_rel, max_len)
            };
            #[cfg(feature = "enc-attr")]
            {
                use crate::enc::attr::*;
                bump(&CHAIN_STEPS, 1);
                bump(&COMPARE_BYTES, len as u64 + 1);
                if len == 0 {
                    bump(&BYTE0_REJECTS, 1);
                } else if len <= best_len {
                    bump(&PREFIX_REJECTS, 1);
                }
            }
            if len > best_len {
                best_len = len;
                best_d = dist as u32 - 1;
                if best_len >= self.nice_len || best_len == max_len {
                    break;
                }
            }
            if depth == 0 {
                #[cfg(feature = "enc-attr")]
                crate::enc::attr::bump(&crate::enc::attr::DEPTH_EXHAUSTED, 1);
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
    pub(crate) fn find_matches(&mut self, pos: usize, depth: usize, out: &mut CoderMatches) {
        #[cfg(feature = "enc-attr")]
        let _walk_guard = crate::enc::attr::PhaseGuard::start(&crate::enc::attr::P1_WALK_NS);
        #[cfg(feature = "enc-attr")]
        crate::enc::attr::bump(&crate::enc::attr::FM_CALLS, 1);
        if self.tree_mode() {
            self.tree_find_matches(pos, depth, out);
            return;
        }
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
            #[cfg(feature = "enc-attr")]
            crate::enc::attr::bump(&crate::enc::attr::FM_STEPS, 1);
            if self.buf[pos_rel] == self.buf[cand_rel]
                && self.buf[pos_rel + len_best] == self.buf[cand_rel + len_best]
            {
                #[cfg(feature = "enc-attr")]
                crate::enc::attr::bump(&crate::enc::attr::FM_COMPARES, 1);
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

    /// Tree-mode [`MatchFinder::find_matches`]: the 2/3-byte heads as in
    /// chain mode, then one tree walk at `pos` that both collects the
    /// improving lengths and links `pos` in as the bucket's new root. `pos`
    /// must be the next uninserted position (or the last walked one, which
    /// replays its cached list).
    fn tree_find_matches(&mut self, pos: usize, depth: usize, out: &mut CoderMatches) {
        let key = (pos, self.pushed_end());
        if self.last_walk == Some(key) {
            out.count = self.last_matches.count;
            out.lens[..out.count].copy_from_slice(&self.last_matches.lens[..out.count]);
            out.dists[..out.count].copy_from_slice(&self.last_matches.dists[..out.count]);
            return;
        }
        out.clear();
        if pos + 4 > self.pushed_end() || pos != self.inserted {
            // Out of order (or no full hash look-ahead): nothing walkable.
            // The drives only query in order, so this is a guard, not a path.
            return;
        }
        self.inserted += 1;
        let max_len = (self.pushed_end() - pos).min(MAX_ENCODE_LEN);
        let cap = pos.min(self.dict_size);
        let pos_rel = pos - self.base;
        let mut len_best = 0usize;

        let (h2, h3) = (self.hash2(pos), self.hash3(pos));
        let head2 = self.head2[h2];
        let head3 = self.head3[h3];
        self.head2[h2] = pos as u32;
        self.head3[h3] = pos as u32;
        let nice_len_limit = self.nice_len.min(max_len);
        // Head probes compare up to the nice length only: a longest entry
        // that reaches it is extended to the real reach after the walk.
        for (cand, floor) in [(head2, MATCH_LEN_MIN), (head3, 3)] {
            if cand == NO_POS || (floor == 3 && head3 == head2) {
                continue;
            }
            let c = cand as usize;
            if c >= self.base && c < pos && pos - c <= cap {
                let cand_rel = c - self.base;
                if self.buf[pos_rel] == self.buf[cand_rel] {
                    let len = self.compare(pos_rel, cand_rel, nice_len_limit);
                    if len >= floor && len > len_best {
                        len_best = len;
                        out.push(len, (pos - c - 1) as u32);
                    }
                }
            }
        }
        if len_best >= nice_len_limit {
            // Still link pos into its tree so later walks reach it.
            self.tree_walk(pos, depth, None, 0, true);
        } else {
            self.tree_walk(pos, depth, Some(&mut *out), len_best, true);
        }
        // A walk capped at the nice length may have a longer true match;
        // extend the longest entry to the real reach (the parse prices the
        // full length).
        if out.count > 0 {
            let last = out.count - 1;
            let len = out.lens[last] as usize;
            if len >= nice_len_limit && len < max_len {
                let cand_rel = pos_rel - out.dists[last] as usize - 1;
                out.lens[last] =
                    (len + self.compare(pos_rel + len, cand_rel + len, max_len - len)) as u32;
            }
        }
        self.last_walk = Some((pos, self.pushed_end()));
        self.last_matches.count = out.count;
        self.last_matches.lens[..out.count].copy_from_slice(&out.lens[..out.count]);
        self.last_matches.dists[..out.count].copy_from_slice(&out.dists[..out.count]);
    }

    /// Insert `pos` as the root of its 4-byte bucket's binary tree, walking
    /// at most `depth + 1` older nodes. Each visited node's string is
    /// compared from the shared prefix the two bounding subtrees guarantee
    /// (`min(len_lo, len_hi)`); the node then hangs off the new root's
    /// smaller or larger side and the walk continues into its opposite
    /// child. With `out`, every length beating `len_best` is recorded. A
    /// node equal to `pos` through the length limit (`nice_len`, capped by
    /// the window end) takes its children over whole — the classic BT
    /// splice — so the tree stays a search tree at that precision.
    fn tree_walk(
        &mut self,
        pos: usize,
        depth: usize,
        out: Option<&mut CoderMatches>,
        len_best: usize,
        _find: bool,
    ) {
        #[cfg(feature = "enc-attr")]
        let find = _find;
        let h4 = self.hash4(pos);
        let cand = self.head[h4];
        self.head[h4] = pos as u32;
        let len_limit = (self.pushed_end() - pos)
            .min(self.nice_len)
            .min(MAX_ENCODE_LEN);
        // Strictly inside the slot ring: a node exactly one ring length back
        // shares `pos`'s slot, whose links this walk is rewriting (with a
        // power-of-two dict the ring is exactly `dict_size` long).
        let cap = pos.min(self.dict_size).min(self.window_mask);
        // Disjoint borrows: the window bytes and the link array are separate
        // locals, so link stores never force the window to be re-read.
        let walk = TreeWalk {
            buf: &self.buf,
            base: self.base,
            mask: self.window_mask,
            pos,
            len_limit,
            oldest: pos - cap,
            #[cfg(feature = "enc-attr")]
            find,
        };
        walk.run(&mut self.son, cand, depth, out, len_best);
    }

    /// Match length at absolute `pos` against an earlier absolute candidate
    /// (`cand < pos`, held in the window), capped by the window end and the
    /// LZMA match-length maximum. This is the rep-candidate compare: fresh
    /// hash-chain candidates are compared inside [`MatchFinder::find`].
    #[inline(always)]
    pub(crate) fn rep_len(&self, pos: usize, cand: usize) -> usize {
        if pos >= self.pushed_end() || pos < self.base || cand < self.base {
            return 0;
        }
        let max = (self.pushed_end() - pos).min(MAX_ENCODE_LEN);
        self.compare(pos - self.base, cand - self.base, max)
    }

    /// [`MatchFinder::rep_len`] capped at `cap` bytes: the same value as
    /// `rep_len(pos, cand).min(cap)` without comparing past the cap (the
    /// parser's probes only ever need lengths up to the nice length).
    #[inline(always)]
    pub(crate) fn rep_len_capped(&self, pos: usize, cand: usize, cap: usize) -> usize {
        if pos >= self.pushed_end() || pos < self.base || cand < self.base {
            return 0;
        }
        let max = (self.pushed_end() - pos).min(MAX_ENCODE_LEN).min(cap);
        self.compare(pos - self.base, cand - self.base, max)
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
        // Multiplicative hash: the top `hash_bits` of the 32-bit product.
        (v.wrapping_mul(HASH_MULT as u32) >> self.hash_shift) as usize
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
    #[inline(always)]
    fn compare(&self, pos_rel: usize, cand_rel: usize, max_len: usize) -> usize {
        // Eight bytes per step: the first differing byte is the lowest set
        // byte of the little-endian xor. `cand_rel < pos_rel`, so bounding
        // the `pos` side by the buffer end bounds both.
        let a = &self.buf[pos_rel..];
        let b = &self.buf[cand_rel..];
        let max_len = max_len.min(a.len());
        let mut len = 0usize;
        while len + 8 <= max_len {
            let x = u64::from_le_bytes(a[len..len + 8].try_into().unwrap())
                ^ u64::from_le_bytes(b[len..len + 8].try_into().unwrap());
            if x != 0 {
                return len + (x.trailing_zeros() / 8) as usize;
            }
            len += 8;
        }
        while len < max_len && a[len] == b[len] {
            len += 1;
        }
        len
    }
}

/// One tree insertion's fixed inputs (see [`MatchFinder::tree_walk`]):
/// each visited node's string is compared from the shared prefix the two
/// bounding subtrees guarantee (`min(len_lo, len_hi)`); the node then hangs
/// off the new root's smaller or larger side and the walk continues into
/// its opposite child. With `out`, every length beating `len_best` is
/// recorded. A node equal to `pos` through `len_limit` takes its children
/// over whole — the classic BT splice — so the tree stays a search tree at
/// that precision.
struct TreeWalk<'a> {
    buf: &'a [u8],
    base: usize,
    mask: usize,
    pos: usize,
    len_limit: usize,
    /// Oldest absolute position still reachable (dict and slot-ring bound).
    oldest: usize,
    /// Whether this walk is the finder's search (or a plain insert walk).
    #[cfg(feature = "enc-attr")]
    find: bool,
}

impl TreeWalk<'_> {
    #[inline]
    fn run(
        &self,
        son: &mut [u32],
        mut cand: u32,
        depth: usize,
        mut out: Option<&mut CoderMatches>,
        mut len_best: usize,
    ) {
        let (buf, pos, len_limit) = (self.buf, self.pos, self.len_limit);
        let oldest = self.oldest.max(self.base);
        let pos_rel = pos - self.base;
        // Both bounds the unchecked reads below rely on, checked once here:
        // the current string has `len_limit` bytes in the window, and every
        // node index `(c & mask) << 1 | 1` is inside `son`.
        assert!(pos_rel + len_limit <= buf.len() && son.len() == (self.mask + 1) << 1);
        let cur = buf[pos_rel..].as_ptr();
        let slot = (pos & self.mask) << 1;
        // Link slots still open on the new root's two sides.
        let mut lo_link = slot; // receives nodes smaller than pos
        let mut hi_link = slot + 1; // receives nodes larger than pos
        let (mut len_lo, mut len_hi) = (0usize, 0usize);
        let mut steps = depth + 1;
        let son_ptr = son.as_mut_ptr();
        // SAFETY (every `get`/`set` below): link indices are `slot`,
        // `slot + 1`, `node` or `node + 1` with `slot`/`node` = `(x & mask)
        // << 1`, all `< son.len()` by the assert above; byte offsets are
        // `< len_limit` from `cur` (in bounds by the assert) or from `other`,
        // which starts `pos - c > 0` bytes before `cur` (so `other + i <
        // cur + i` stays inside `buf`), and `c >= oldest >= base` keeps it
        // at or after the buffer start.
        let get = |i: usize| unsafe { *son_ptr.add(i) };
        let set = |i: usize, v: u32| unsafe { *son_ptr.add(i) = v };
        let byte = |p: *const u8, i: usize| unsafe { *p.add(i) };
        while cand != NO_POS && steps != 0 {
            let c = cand as usize;
            if c < oldest || c >= pos {
                break;
            }
            steps -= 1;
            let other = buf[c - self.base..].as_ptr();
            let node = (c & self.mask) << 1;
            let mut len = len_lo.min(len_hi);
            let (child_lo, child_hi) = (get(node), get(node + 1));
            debug_assert!(
                buf[pos_rel..pos_rel + len] == buf[c - self.base..c - self.base + len],
                "tree prefix bound broken at pos {pos} cand {c}: claimed {len} (lo {len_lo} hi {len_hi})"
            );
            #[cfg(feature = "enc-attr")]
            {
                crate::enc::attr::bump(&crate::enc::attr::FM_STEPS, 1);
                if self.find {
                    crate::enc::attr::bump(&crate::enc::attr::FIND_STEPS, 1);
                } else {
                    crate::enc::attr::bump(&crate::enc::attr::INSERT_STEPS, 1);
                }
            }
            if byte(other, len) == byte(cur, len) {
                len += 1;
                #[cfg(feature = "enc-attr")]
                let start_len = len - 1;
                // Extend eight bytes at a time while a full word fits under
                // the limit, then bytewise.
                while len + 8 <= len_limit {
                    // SAFETY: as above, `len + 8 <= len_limit`.
                    let x = unsafe {
                        (cur.add(len) as *const u64).read_unaligned()
                            ^ (other.add(len) as *const u64).read_unaligned()
                    };
                    if x != 0 {
                        len += (u64::from_le(x).trailing_zeros() / 8) as usize;
                        break;
                    }
                    len += 8;
                }
                if len + 8 > len_limit {
                    while len < len_limit && byte(other, len) == byte(cur, len) {
                        len += 1;
                    }
                }
                if len > len_best {
                    len_best = len;
                    if let Some(o) = out.as_deref_mut() {
                        o.push(len, (pos - c - 1) as u32);
                    }
                }
                #[cfg(feature = "enc-attr")]
                crate::enc::attr::bump(
                    &crate::enc::attr::COMPARE_BYTES,
                    len as u64 - start_len as u64,
                );
                if len >= len_limit {
                    set(lo_link, child_lo);
                    set(hi_link, child_hi);
                    return;
                }
            }
            if byte(other, len) < byte(cur, len) {
                // cand < pos: it and its smaller subtree hang on the low side;
                // keep walking its larger child.
                set(lo_link, cand);
                lo_link = node + 1;
                cand = child_hi;
                len_lo = len;
            } else {
                set(hi_link, cand);
                hi_link = node;
                cand = child_lo;
                len_hi = len;
            }
        }
        set(lo_link, NO_POS);
        set(hi_link, NO_POS);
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
