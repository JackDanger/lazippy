//! Incremental, window-persistent LZMA encoder — the streaming face of
//! [`crate::enc`].
//!
//! [`StreamingLzmaEncoder`] keeps the whole encoder state alive across
//! `push_input` calls: the match finder's hash chains and dictionary window,
//! the probability model, the LZMA state machine, and the rep distances.
//! Each push codes greedily as far as the received data allows (the last
//! `TAIL_LOOKAHEAD` bytes stay uncoded so a match start can reach data that
//! arrives with the *next* push), returning the finished LZMA1 sub-streams —
//! "regions" — cut wherever the caller's per-region budgets demanded.
//!
//! A region cut is the LZMA2 chunk primitive: it flushes the range coder
//! (its five trailing bytes) and reopens a fresh one while the probability
//! state keeps flowing — the decoder-side contract the `0x80`-family
//! (no-reset) continuation chunks ride on. Cuts split the *sub-stream*, not
//! the state, so multi-region encodes keep cross-region matches and trained
//! literal contexts, which is the reason a persistent LZMA2 orchestration
//! can hold ratio parity with an optimal-parse wrapper.
//!
//! Two rules keep the streaming contract honest, and they mirror the
//! `lzma-rust2` reference writer's chunk loop exactly:
//!
//! - a budget cut **ends the drive**: after a cut no further symbol is
//!   coded within the same `push_input` call, because the cut region's
//!   fate (LZMA chunk vs. uncompressed passthrough) is the caller's
//!   decision and later symbols must not build probability state on top
//!   of a region that may be discarded;
//! - [`StreamingLzmaEncoder::advance_uncompressed`] retroactively turns
//!   the open region into passthrough coding: pending packed bytes drop,
//!   the probability model/state machine/reps reset, and the dictionary
//!   window plus the context position carry over — the encode-side mirror
//!   of what a decoder does across an LZMA2 uncompressed chunk.
//!
//! The API stays bit-compatible with the one-shot
//! [`crate::enc::encode_lzma_raw`]: pushing the entire input at once and
//! finishing produces the same bytes the one-shot path always did (see the
//! tests). Reachable from here only by intention: the `.lzma` unknown-size
//! convention gets its end-of-stream marker through
//! [`StreamingLzmaEncoder::finish_with_marker`], dict resets are expressed
//! by building a fresh encoder, and output-size bookkeeping stays with the
//! caller (chunk headers carry it).

use crate::enc::engine::{Engine, MATCH_LEN_MIN, MAX_ENCODE_LEN, REPS};
use crate::enc::mf::{CoderMatches, MatchFinder};
use crate::enc::priced::{OptimalParser, WINDOW_CAP};
use crate::error::{LazippyError, LazippyResult};
use crate::range_coder::encoder::RangeEncoder;

/// How many stream bytes stay uncoded at the window end between pushes:
/// a fresh match start needs a full 4-byte hash look-ahead, so the last
/// three bytes of a push wait for the next one (or for the finish) instead
/// of forcing a literal too early.
const TAIL_LOOKAHEAD: usize = 3;

/// The priced tier's mid-stream hold-back. Its match finder runs in
/// binary-tree mode, whose trees stay search trees only if every insertion
/// compares through the full nice length: a node inserted against a
/// truncated window end splices out equal-so-far neighbours at the shorter
/// precision, and a later full-precision walk would then trust a shared
/// prefix that is not there (a false match — the 2026-12-06 smoke fuzz
/// caught it). A priced window walks (and inserts) up to `WINDOW_CAP`
/// positions past the drive position, each needing `MAX_ENCODE_LEN` bytes
/// after it, so holding back their sum keeps every mid-stream insertion at
/// full precision; only the final flush (where limits only shrink) runs
/// short.
const PRICED_TAIL_LOOKAHEAD: usize = WINDOW_CAP + MAX_ENCODE_LEN + 1;

/// One finished LZMA1 sub-stream: `unpacked` input bytes coded into the
/// `packed` range-coder bytes. LZMA2 chunk headers carry both; every LZMA2
/// chunk maps onto exactly one [`SubStream`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubStream {
    /// Unpacked bytes represented by this sub-stream.
    pub unpacked: usize,
    /// The range-coded sub-stream (owned; taken from the encoder).
    pub packed: Vec<u8>,
}

/// How the drive picks each symbol: the greedy leaderboard (default) or the
/// opt-in priced parse (see [`StreamingLzmaEncoder::with_optimal_parse`]).
enum ParseTier {
    Greedy(Box<LazyGreedy>),
    Priced(Box<OptimalParser>),
}

/// The greedy tier's candidate buffers: the list at the position being
/// decided, and the one-step look-ahead list at `pos + 1` (kept so a
/// deferred literal does not walk the same position twice).
struct LazyGreedy {
    cur: CoderMatches,
    ahead: CoderMatches,
    /// `(pos, pushed_end)` the `ahead` list was walked at; a push changes
    /// the reachable length, so the key carries the window end too.
    ahead_key: Option<(usize, usize)>,
}

impl LazyGreedy {
    fn new() -> Box<Self> {
        Box::new(Self {
            cur: CoderMatches::new(),
            ahead: CoderMatches::new(),
            ahead_key: None,
        })
    }
}

/// The greedy tier drops 3-byte fresh matches at or past this 0-based
/// distance (measured on Silesia: 1024 beat 256/4096/16384/65536/never;
/// x-ray −1.3%, every member smaller than never-dropping).
const FAR_LEN3_DIST: u32 = 1 << 10;

/// `true` when the match at `big` is so much farther than the one at
/// `small` that one byte of length is not worth the extra distance bits
/// (a 128× ratio, the classic fast-parse threshold).
#[inline]
fn far_worse(small: u32, big: u32) -> bool {
    (big >> 7) > small
}

/// One decided symbol, ready for the engine's encode call.
enum Decision {
    Literal,
    ShortRep,
    LongRep { rep: usize, len: usize },
    Match { d: u32, len: usize },
}

/// Incremental LZMA encoder keeping the match-finder, dictionary window,
/// and probability state across pushes.
///
/// A typical LZMA2 orchestrator pushes input as it arrives and, after every
/// returned [`SubStream`], either wraps it in a chunk header (control
/// `0xE0`-family for the first chunk — dictionary reset + props — then
/// `0x80`-family continuity) or hands the same input span to uncompressed
/// passthrough chunks and calls
/// [`StreamingLzmaEncoder::advance_uncompressed`] so the state matches the
/// decoder's. [`StreamingLzmaEncoder::finish_stream`] flushes the final
/// region; the orchestrator terminates the chunk stream with the `0x00`
/// marker itself.
pub struct StreamingLzmaEncoder {
    mf: MatchFinder,
    engine: Engine,
    rc: RangeEncoder,
    /// The parse tier in charge of decisions (greedy by default).
    tier: ParseTier,

    /// Absolute stream position where the open (still-uncut) region began.
    /// The position itself lives in the engine (the context position, in
    /// lockstep with the decode side's `processedPos` reads); region math
    /// derives from [`Engine::encode_pos`].
    region_start: usize,

    lc: u32,
    lp: u32,
    pb: u32,
    dict_size: u32,
    /// Remembered from the constructor for the tier knob.
    nice_len: usize,

    /// Per-region ceilings (`with_region_budgets`): 0 = unlimited.
    unpacked_budget: usize,
    packed_budget: usize,

    trace: bool,
}

impl StreamingLzmaEncoder {
    /// Build the encoder: `lc`/`lp`/`pb`/`dict_size` mirror the one-shot
    /// [`crate::enc::encode_lzma_raw`] validations; `nice_len` and `depth`
    /// are the match-finder quality knobs (lazippy's greedy parse v1 runs
    /// 96/96).
    ///
    /// # Errors
    /// [`LazippyError::InvalidHeader`] when the props are out of range or
    /// the dictionary is below the LZMA 4096-byte minimum.
    pub fn new(
        lc: u32,
        lp: u32,
        pb: u32,
        dict_size: u32,
        nice_len: usize,
        depth: usize,
    ) -> LazippyResult<Self> {
        #[cfg(feature = "enc-attr")]
        let _init_guard = crate::enc::attr::PhaseGuard::start(&crate::enc::attr::P5_INIT_NS);
        let engine = Engine::new(lc, lp, pb)?;
        if dict_size < 4096 {
            return Err(LazippyError::invalid_header(format!(
                "dict size {dict_size} below the LZMA minimum of 4096"
            )));
        }
        Ok(Self {
            mf: MatchFinder::new(dict_size as usize, nice_len, depth),
            engine,
            rc: RangeEncoder::new(),
            tier: ParseTier::Greedy(LazyGreedy::new()),
            region_start: 0,
            lc,
            lp,
            pb,
            dict_size,
            nice_len,
            unpacked_budget: 0,
            packed_budget: 0,
            trace: std::env::var_os("LAZIPPY_TRACE").is_some(),
        })
    }

    /// Opt the remaining pushes into the priced (optimal) parse tier: from
    /// here on every drive step prices a bounded window of symbol recipes
    /// (literal, short rep, long reps, fresh matches, and their literal
    /// stitched recipes) against the live probability model and codes the
    /// cheapest path — slower per byte, smaller on compressible input. The
    /// greedy tier stays the constructor default; this knob is for A/B runs
    /// and opt-in callers (`encode_lzma_raw_optimal`).
    ///
    /// `depth` is the tier's match-finder walk budget per position (0 = the
    /// tier default of 32 binary-tree steps): the tier switches the match
    /// finder to binary-tree mode (BT4 class). Call before the
    /// first push; safe, but pointless, after — a pending priced chain (if
    /// one existed) is discarded.
    pub fn with_optimal_parse(mut self, depth: usize) -> Self {
        // The tier's price rows hold exactly the pos-states the drive can
        // code at (`1 << pb`); rows beyond that would only ever be
        // initialized by refresh and never read.
        let parser = OptimalParser::new(self.nice_len, depth, 1usize << self.pb);
        self.mf.enable_tree(parser.mf_depth());
        self.tier = ParseTier::Priced(Box::new(parser));
        self
    }

    /// Absolute stream position of the next byte to code.
    #[inline]
    fn encode_pos(&self) -> usize {
        self.engine.encode_pos() as usize
    }

    /// Give the encoder concrete region budgets: an open sub-stream is cut
    /// before any symbol that would start its coding above
    /// `unpacked_budget` bytes, and when its pending packed output reaches
    /// `packed_budget` bytes. Budgets book-keep at a per-symbol granularity
    /// (a symbol adds at most one match length to the unpacked count and a
    /// few bytes to the packed stream), so callers pass the payload they can
    /// represent minus that margin — xzippy's LZMA2 orchestration pins
    /// `unpacked_budget` just under the format's 2 MiB unpacked ceiling and
    /// `packed_budget` well under the 64 KiB packed field, the same shape
    /// the `lzma-rust2` reference writer's chunk loop uses. Zero leaves a
    /// budget unlimited.
    ///
    /// The margins live with the caller on purpose: budgets are a
    /// streaming-format concern, and a single-shot user (`.lzma` files) has
    /// no region ceilings at all.
    pub fn with_region_budgets(mut self, unpacked_budget: usize, packed_budget: usize) -> Self {
        self.unpacked_budget = unpacked_budget;
        self.packed_budget = packed_budget;
        self
    }

    /// Append raw input bytes; code greedily and return the region that
    /// finished, if any (a budget cut stops the drive — see the module
    /// docs — so at most one region completes per call). Region positions
    /// are absolute from the very first push, so the caller's chunk
    /// headers book-keep from a plain zero-based stream.
    pub fn push_input(&mut self, data: &[u8]) -> Vec<SubStream> {
        self.mf.push(data);
        let mut events = Vec::new();
        self.drive(&mut events, false);
        events
    }

    /// Total unpacked bytes represented by the stream so far: coded LZMA
    /// bytes plus any [`StreamingLzmaEncoder::advance_uncompressed`] spans
    /// (both move the decoder's window position the same way).
    pub fn unpacked_len(&self) -> u64 {
        self.engine.encode_pos()
    }

    /// Packed bytes pending in the open region (borrowed). The open region
    /// finishes with [`StreamingLzmaEncoder::finish_stream`] (which flushes
    /// its range coder) or gets retroactively declared passthrough with
    /// [`StreamingLzmaEncoder::advance_uncompressed`] — dropped bytes never
    /// reach the wire.
    pub fn pending_stream(&self) -> &[u8] {
        self.rc.stream()
    }

    /// Retroactively declare the open region's span (`encode_pos -
    /// region_start` raw bytes, already pushed) as uncompressed passthrough:
    /// the pending packed bytes covering them are dropped and the
    /// probability model, state machine, and reps reset — exactly what a
    /// decoder does across an LZMA2 uncompressed chunk. The dictionary
    /// window keeps the bytes (later matches may reach them; the decoder's
    /// window holds them too) and the context position/encode pos carry
    /// over unchanged.
    pub fn advance_uncompressed(&mut self) {
        // A pending priced chain was decided against the model state that
        // just reset — no such decisions can survive a passthrough flip.
        if let ParseTier::Priced(parser) = &mut self.tier {
            parser.reset();
        }
        let pos = self.engine.encode_pos();
        self.engine = Engine::new(self.lc, self.lp, self.pb).expect("props validated at new");
        self.engine.set_window_pos(pos);
        self.rc = RangeEncoder::new();
        self.region_start = pos as usize;
    }

    /// Finish the stream: code the held-back tail bytes, flush the open
    /// region's range coder, and return everything still owed together
    /// with the properties byte, `(pb * 5 + lp) * 9 + lc`. The common case
    /// is exactly one tail sub-stream; a zero-unpacked tail (nothing
    /// pushed at all, or a region boundary already flushed everything)
    /// still carries the range-coder prologue because the `.lzma` known-size
    /// convention wires an empty stream to those five bytes — LZMA2
    /// orchestrators drop zero-unpacked regions and terminate the chunk
    /// stream with the `0x00` marker themselves.
    ///
    /// # Errors
    /// [`LazippyError::InvalidHeader`] cannot occur for the stored props
    /// (they were validated at construction); the `Result` shape keeps the
    /// same caller-facing contract as [`crate::enc::encode_lzma_raw`].
    pub fn finish_stream(self) -> LazippyResult<(u8, Vec<SubStream>)> {
        self.finish_with_marker(false)
    }

    /// The marker-carrying flush shared by
    /// [`StreamingLzmaEncoder::finish_stream`] and the `.lzma` unknown-size
    /// path: `end_marker` emits the LZMA end-of-stream marker (a match at
    /// distance `u32::MAX`, minimum length) before the five-byte flush.
    ///
    /// This stays `crate`-internal because the marker decision belongs to
    /// the file-format wrappers ([`crate::encode`]), not to the streaming API.
    pub(crate) fn finish_with_marker(
        mut self,
        end_marker: bool,
    ) -> LazippyResult<(u8, Vec<SubStream>)> {
        let mut events = Vec::new();
        self.drive(&mut events, true);
        // The end-of-stream marker is a phantom match (the decoders flag it
        // instead of producing bytes), so the final region's unpacked span
        // is snapshotted before it encodes.
        let code_pos = self.engine.encode_pos() as usize;
        if end_marker {
            self.engine.encode_end_marker(&mut self.rc);
        }
        self.rc.finish();
        let packed = self.rc.take_output();
        let unpacked = code_pos - self.region_start;
        if unpacked > 0 || !packed.is_empty() {
            events.push(SubStream { unpacked, packed });
        }
        let props = ((self.pb * 5 + self.lp) * 9 + self.lc) as u8;
        Ok((props, events))
    }

    /// Drive the greedy parse. `tail` lets the flush run past the final
    /// look-ahead margin to the exact window end; mid-stream drives stop
    /// `TAIL_LOOKAHEAD` bytes short so a future push can extend matches.
    /// A budget cut flushes the open region into `events` and (mid-stream)
    /// ends the drive — later symbols must not stand on a region the
    /// caller may yet discard.
    fn drive(&mut self, events: &mut Vec<SubStream>, tail: bool) {
        let end = self.mf.pushed_end();
        let limit = if tail {
            end
        } else {
            let hold = match self.tier {
                ParseTier::Greedy(_) => TAIL_LOOKAHEAD,
                ParseTier::Priced(_) => PRICED_TAIL_LOOKAHEAD,
            };
            end.saturating_sub(hold)
        };

        while self.encode_pos() < limit {
            // Region budgets flush before a symbol would start coding past
            // the caller's ceiling — the same shape the reference LZMA2
            // writer's chunk loop uses (`while region <= LIMIT { symbol }`).
            if self.packed_budget > 0 && self.rc.written() >= self.packed_budget {
                if let Some(sub) = self.cut_region() {
                    events.push(sub);
                }
                if !tail {
                    break;
                }
            }
            if self.unpacked_budget > 0
                && self.encode_pos() - self.region_start > self.unpacked_budget
            {
                if let Some(sub) = self.cut_region() {
                    events.push(sub);
                }
                if !tail {
                    break;
                }
            }

            let pos = self.encode_pos();
            {
                #[cfg(feature = "enc-attr")]
                let _copy_guard =
                    crate::enc::attr::PhaseGuard::start(&crate::enc::attr::P4_COPY_NS);
                self.mf.insert_up_to(pos);
            }

            // Decide this position's symbol through the tier in charge.
            let decision = match &mut self.tier {
                ParseTier::Greedy(lazy) => {
                    let d = greedy_decision(lazy, &mut self.mf, &self.engine, pos, self.nice_len);
                    if self.trace {
                        eprintln!("[enc] pos {pos} greedy {:?}", DecisionTrace(&d));
                    }
                    d
                }
                ParseTier::Priced(parser) => {
                    let (len, back) = parser.next_symbol(pos, &mut self.mf, &self.engine);
                    if self.trace {
                        eprintln!("[enc] pos {pos} priced {len} back {back}");
                    }
                    if back < 0 {
                        Decision::Literal
                    } else if back < REPS as i32 {
                        if len == 1 {
                            Decision::ShortRep
                        } else {
                            Decision::LongRep {
                                rep: back as usize,
                                len,
                            }
                        }
                    } else {
                        Decision::Match {
                            d: (back - REPS as i32) as u32,
                            len,
                        }
                    }
                }
            };

            // The shared encode site. The literal's context bytes are pure
            // window reads (the same values either tier settled on).
            let pos_state = self.engine.pos_state();
            #[cfg(feature = "enc-attr")]
            let _emit_guard = crate::enc::attr::PhaseGuard::start(&crate::enc::attr::P3_EMIT_NS);
            match decision {
                Decision::Literal => {
                    let rep0 = self.engine.reps()[0] as usize;
                    let prev = self.mf.prev_byte(pos);
                    let mbyte = if rep0 < pos {
                        self.mf.byte_at(pos - rep0 - 1)
                    } else {
                        0
                    };
                    self.engine
                        .encode_literal(&mut self.rc, prev, self.mf.byte_at(pos), mbyte);
                }
                Decision::ShortRep => {
                    self.engine.encode_rep_match(&mut self.rc, 0, 1, pos_state);
                }
                Decision::LongRep { rep, len } => {
                    self.engine
                        .encode_rep_match(&mut self.rc, rep, len, pos_state);
                }
                Decision::Match { d, len } => {
                    debug_assert!(
                        (0..len).all(|i| self.mf.byte_at(pos + i)
                            == self.mf.byte_at(pos + i - d as usize - 1)),
                        "false match at {pos}: d {d} len {len} (real {})",
                        self.mf.rep_len(pos, pos - d as usize - 1)
                    );
                    self.engine.encode_match(&mut self.rc, d, len, pos_state);
                }
            }
        }

        self.mf
            .trim(self.encode_pos().saturating_sub(self.dict_size as usize));
    }

    /// Flush the open region: finish its range coder, take the sub-stream,
    /// and open a fresh one at the current position. The LZMA state
    /// (probabilities, machine, reps) keeps flowing across the cut — the
    /// decoder carries the same state into the next chunk, whose range
    /// reader starts over. `None` marks an open-but-empty region: nothing
    /// to flush.
    fn cut_region(&mut self) -> Option<SubStream> {
        let unpacked = self.encode_pos() - self.region_start;
        if unpacked == 0 && self.rc.written() == 0 {
            return None;
        }
        self.rc.finish();
        let packed = self.rc.take_output();
        self.rc = RangeEncoder::new();
        self.region_start = self.encode_pos();
        Some(SubStream { unpacked, packed })
    }
}

/// Trace formatting for a [`Decision`] (`LAZIPPY_TRACE`).
struct DecisionTrace<'a>(&'a Decision);

impl std::fmt::Debug for DecisionTrace<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Decision::Literal => write!(f, "literal"),
            Decision::ShortRep => write!(f, "short rep"),
            Decision::LongRep { rep, len } => write!(f, "rep{rep} len {len}"),
            Decision::Match { d, len } => write!(f, "match d {d} len {len}"),
        }
    }
}

/// Longest rep match at `pos` over the engine's four recent distances
/// (`(len, rep)`, len 0 when none reaches [`MATCH_LEN_MIN`]).
#[inline]
fn best_rep_at(mf: &MatchFinder, reps: &[u32; REPS], pos: usize) -> (usize, usize) {
    let (mut best_len, mut best) = (0usize, 0usize);
    for (i, &r) in reps.iter().enumerate() {
        let r = r as usize;
        if r < pos {
            let len = mf.rep_len(pos, pos - r - 1);
            if len >= MATCH_LEN_MIN && len > best_len {
                best_len = len;
                best = i;
            }
        }
    }
    (best_len, best)
}

/// The greedy tier's decision at `pos`: the longest fresh match versus the
/// best rep, with two cheap price proxies on top of plain longest-match:
///
/// - **pair trim** — when the candidate one byte shorter sits at a far
///   nearer distance (≥128× nearer), take it: a length byte costs less than
///   the distance bits it saves;
/// - **one-step look-ahead** — if the match starting one byte later is
///   longer (or as long and nearer), code a literal now and let the next
///   step take it.
///
/// Rep matches win near-ties against a fresh match (they skip the distance
/// coder). This is the fast-parse rule set of the LZMA family's
/// non-optimal mode, phrased over this crate's candidate lists; the bytes
/// it picks are always true matches, so the decode side is unaffected.
fn greedy_decision(
    lazy: &mut LazyGreedy,
    mf: &mut MatchFinder,
    engine: &Engine,
    pos: usize,
    nice_len: usize,
) -> Decision {
    let end = mf.pushed_end();
    let depth = mf.depth();
    if lazy.ahead_key == Some((pos, end)) {
        std::mem::swap(&mut lazy.cur, &mut lazy.ahead);
    } else {
        mf.find_matches(pos, depth, &mut lazy.cur);
    }
    lazy.ahead_key = None;

    let reps = engine.reps();
    let (rep_len, rep_idx) = best_rep_at(mf, &reps, pos);
    if rep_len >= nice_len {
        return Decision::LongRep {
            rep: rep_idx,
            len: rep_len,
        };
    }

    let cur = &lazy.cur;
    let (mut main_len, mut main_d) = cur.longest().unwrap_or((0, 0));
    if main_len >= nice_len {
        return Decision::Match {
            d: main_d,
            len: main_len,
        };
    }
    if main_len >= MATCH_LEN_MIN {
        let mut i = cur.count - 1;
        while i > 0
            && cur.lens[i - 1] as usize + 1 == main_len
            && far_worse(cur.dists[i - 1], main_d)
        {
            i -= 1;
            main_len -= 1;
            main_d = cur.dists[i];
        }
        if main_len == MATCH_LEN_MIN && main_d >= 0x80 {
            main_len = 0;
        }
        // A 3-byte match this far back spends more distance bits than the
        // three literals it replaces usually cost.
        if main_len == 3 && main_d >= FAR_LEN3_DIST {
            main_len = 0;
        }
    }

    if rep_len >= MATCH_LEN_MIN
        && (rep_len + 1 >= main_len
            || (rep_len + 2 >= main_len && main_d >= 1 << 9)
            || (rep_len + 3 >= main_len && main_d >= 1 << 15))
    {
        return Decision::LongRep {
            rep: rep_idx,
            len: rep_len,
        };
    }

    if main_len < MATCH_LEN_MIN || end - pos <= MATCH_LEN_MIN {
        let rep0 = reps[0] as usize;
        return if rep0 < pos && mf.byte_at(pos) == mf.byte_at(pos - rep0 - 1) {
            Decision::ShortRep
        } else {
            Decision::Literal
        };
    }

    // One-step look-ahead: walk pos + 1 (inserting pos first) and defer to a
    // literal when the later start is the better match.
    mf.insert_up_to(pos + 1);
    mf.find_matches(pos + 1, depth, &mut lazy.ahead);
    lazy.ahead_key = Some((pos + 1, end));
    if let Some((next_len, next_d)) = lazy.ahead.longest() {
        if (next_len >= main_len && next_d < main_d)
            || (next_len == main_len + 1 && !far_worse(main_d, next_d))
            || next_len > main_len + 1
            || (next_len + 1 >= main_len && main_len >= 3 && far_worse(next_d, main_d))
        {
            return Decision::Literal;
        }
    }
    // A rep at pos + 1 nearly as long as this match is the cheaper start.
    for &r in reps.iter() {
        let r = r as usize;
        if r <= pos {
            let len = mf.rep_len(pos + 1, pos - r);
            if len >= MATCH_LEN_MIN && len + 1 >= main_len {
                return Decision::Literal;
            }
        }
    }
    Decision::Match {
        d: main_d,
        len: main_len,
    }
}

impl std::fmt::Debug for StreamingLzmaEncoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamingLzmaEncoder")
            .field("encode_pos", &self.encode_pos())
            .field("region_start", &self.region_start)
            .field("dict_size", &self.dict_size)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::{StreamingLzmaEncoder, SubStream};
    use crate::decode;
    use crate::enc::encode_lzma_raw;
    use crate::tests::fixtures;

    /// The samples, keyed by name — the same shape families the one-shot
    /// `enc` tests cover, kept small.
    fn sample(name: &str) -> Vec<u8> {
        match name {
            "empty" => Vec::new(),
            "one_byte" => b"x".to_vec(),
            "text_repeat" => b"the quick brown fox jumps over the lazy dog. ".repeat(3_000),
            "alternating" => [0xAAu8, 0x55].repeat(16_384),
            "json_repeat" => {
                let mut v = Vec::with_capacity(200_000);
                for i in 0..2_000 {
                    v.extend_from_slice(b"{\"seq\":");
                    v.extend_from_slice(i.to_string().as_bytes());
                    v.extend_from_slice(b",\"flags\":[1,2,4],\"msg\":\"8z-jumpy user\"}\n");
                }
                v
            }
            "random_64k" => fixtures::random_seeded(64 * 1024),
            "rle_pattern" => {
                let mut pattern: Vec<u8> = Vec::new();
                for _i in 0..20_000 {
                    pattern.push(0x00);
                    pattern.push(0x5A);
                }
                pattern
            }
            other => panic!("unknown sample {other}"),
        }
    }

    /// The 7z-style decoder props blob for [`decode::decode_7z`]: the LZMA
    /// properties byte and the little-endian dictionary size.
    fn props_blob(props: u8, dict: u32) -> [u8; 5] {
        let mut blob = [0u8; 5];
        blob[0] = props;
        blob[1..5].copy_from_slice(&dict.to_le_bytes());
        blob
    }

    /// (lc, lp, pb, dict) quarters: the 7zz defaults, the degenerate
    /// zero-context case, an lp != 0 split, and a 64 KiB window.
    const CONFIGS: [(u32, u32, u32, u32); 4] = [
        (3, 0, 2, 1 << 20),
        (0, 0, 0, 1 << 14),
        (1, 2, 2, 1 << 20),
        (3, 0, 2, 1 << 16),
    ];

    /// The one-shot equivalence: pushing the entire input and finishing
    /// yields the exact bytes [`encode_lzma_raw`] produced all along.
    #[test]
    fn one_shot_push_matches_encode_lzma_raw() {
        let names = [
            "empty",
            "one_byte",
            "text_repeat",
            "alternating",
            "json_repeat",
            "random_64k",
            "rle_pattern",
        ];
        for name in names {
            let input = sample(name);
            for &(lc, lp, pb, dict) in &CONFIGS {
                let (want_props, want) = encode_lzma_raw(&input, lc, lp, pb, dict, false).unwrap();
                let mut enc = StreamingLzmaEncoder::new(
                    lc,
                    lp,
                    pb,
                    dict,
                    crate::enc::NICE_LEN,
                    crate::enc::CHAIN_DEPTH,
                )
                .unwrap();
                assert!(
                    enc.push_input(&input).is_empty(),
                    "unlimited budgets must not cut regions"
                );
                let (props, tail) = enc.finish_stream().unwrap();
                assert_eq!(props, want_props, "props byte ({name}, {lc}/{lp}/{pb})");
                assert_eq!(tail.len(), 1);
                assert_eq!(tail[0].unpacked, input.len(), "unpacked count ({name})");
                assert_eq!(tail[0].packed, want, "stream bytes ({name})");

                let blob = props_blob(props, dict);
                let decoded =
                    decode::decode_7z(&tail[0].packed, &blob, input.len() as u64).unwrap();
                assert_eq!(decoded, input, "decode round trip ({name})");
            }
        }
    }

    /// The marker path: the `.lzma` unknown-size convention walks through
    /// [`StreamingLzmaEncoder::finish_with_marker`] with the marker flushed.
    #[test]
    fn one_shot_push_with_marker_matches_encode_lzma_raw() {
        for name in ["empty", "one_byte", "text_repeat", "random_64k"] {
            let input = sample(name);
            let (want_props, want) = encode_lzma_raw(&input, 3, 0, 2, 1 << 16, true).unwrap();
            let mut enc = StreamingLzmaEncoder::new(3, 0, 2, 1 << 16, 96, 96).unwrap();
            enc.push_input(&input);
            let (props, tail) = enc.finish_with_marker(true).unwrap();
            assert_eq!(props, want_props);
            assert_eq!(tail.len(), 1);
            assert_eq!(tail[0].unpacked, input.len());
            assert_eq!(tail[0].packed, want);
        }
    }

    /// Multi-push round trips: any push granularity decodes to the exact
    /// input through the props-decoder path. 1-byte pushes are the harshest
    /// case (every push boundary is a potential match cap), the big pushes
    /// mirror how an LZMA2 orchestrator feeds real payload slices.
    #[test]
    fn incremental_pushes_round_trip() {
        for chunk_size in [1usize, 7, 1024, 4096, 64 * 1024] {
            let input = sample("text_repeat");
            let dict = 1u32 << 16;
            let mut enc = StreamingLzmaEncoder::new(3, 0, 2, dict, 96, 96).unwrap();
            for piece in input.chunks(chunk_size) {
                enc.push_input(piece);
            }
            let (props, tail) = enc.finish_stream().unwrap();
            assert_eq!(tail.len(), 1);
            let blob = props_blob(props, dict);
            let decoded = decode::decode_7z(&tail[0].packed, &blob, input.len() as u64)
                .unwrap_or_else(|e| panic!("decode failed for chunk {chunk_size}: {e}"));
            assert_eq!(decoded, input, "chunked push diverged ({chunk_size})");
        }
    }

    /// Region budgets: cuts fire, the unpacked count adds up over all
    /// regions (the tail included), and each region stays inside its
    /// ceiling plus one symbol's overshoot.
    #[test]
    fn region_budgets_cut_and_add_up() {
        let input = sample("text_repeat");
        let dict = 1u32 << 16;
        let unpacked_budget = 4096;
        let packed_budget = 512;
        let mut enc = StreamingLzmaEncoder::new(3, 0, 2, dict, 96, 96)
            .unwrap()
            .with_region_budgets(unpacked_budget, packed_budget);
        let mut events: Vec<SubStream> = Vec::new();
        for piece in input.chunks(8 * 1024) {
            events.extend(enc.push_input(piece));
        }
        let (props, tail) = enc.finish_stream().unwrap();
        events.extend(tail);
        assert_eq!(props, 93);

        let unpacked_total: usize = events.iter().map(|e| e.unpacked).sum();
        assert_eq!(unpacked_total, input.len(), "regions cover the input");
        // A region codes symbols while it fits the budget, so at most one
        // max-length symbol (273) overshoots the unpacked ceiling.
        assert!(
            events.iter().all(|e| e.unpacked <= unpacked_budget + 273),
            "unpacked ceiling respected"
        );
        // Packed overshoot is a few bytes of accounting; 32 covers it with
        // room for the 5-byte flush.
        assert!(
            events.iter().all(|e| e.packed.len() <= packed_budget + 32),
            "packed ceiling respected"
        );
        assert!(
            events.len() >= input.len() / (unpacked_budget + 273),
            "budgeted regions produce multiple cuts ({})",
            events.len()
        );
    }

    /// The uncompressed-passthrough state advance: the open region's pending
    /// packed bytes drop, the unpacked count and the coding position stay
    /// put, and later pushes resume from a fresh probability state at the
    /// same position. The LZMA2 framing these regions ride is exercised by
    /// xzippy's orchestration tests.
    #[test]
    fn advance_uncompressed_bookkeeping() {
        let text = sample("text_repeat");
        let dict = 1u32 << 16;
        let mut enc = StreamingLzmaEncoder::new(3, 0, 2, dict, 96, 96).unwrap();

        // No budgets: nothing cuts, the open region holds pending bytes.
        enc.push_input(&text[..4096]);
        let before = enc.unpacked_len();
        assert!(
            !enc.pending_stream().is_empty(),
            "the open region holds pending bytes"
        );

        enc.advance_uncompressed();
        assert_eq!(enc.unpacked_len(), before);
        assert!(
            enc.pending_stream().is_empty(),
            "a passthrough flip drops the pending packed bytes"
        );

        // Coding resumes at the same position and the counts close out.
        enc.push_input(&text[4096..]);
        let total = enc.unpacked_len();
        let (_props, tail) = enc.finish_stream().unwrap();
        assert_eq!(total, text.len() as u64);
        let tail_unpacked: usize = tail.iter().map(|e| e.unpacked).sum();
        assert_eq!(tail_unpacked, text.len() - (before as usize));
    }

    /// The constructor's error shape mirrors [`encode_lzma_raw`].
    #[test]
    fn constructor_rejects_bad_props_and_dicts() {
        let err = StreamingLzmaEncoder::new(9, 0, 0, 1 << 20, 96, 96).unwrap_err();
        assert!(matches!(err, crate::error::LazippyError::InvalidHeader(_)));
        let err = StreamingLzmaEncoder::new(0, 0, 0, 4095, 96, 96).unwrap_err();
        assert!(matches!(err, crate::error::LazippyError::InvalidHeader(_)));
    }
}
