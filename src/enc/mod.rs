//! Native LZMA encoder (Phase 2), the production path behind
//! [`crate::encode`].
//!
//! `crate::encode` switches here now: its public functions build their
//! `.lzma` / 7z-shaped outputs from the streams below, keeping the Phase-1
//! `lzma-rust2` wrapper only as a fallback for regimes this encoder
//! explicitly rejects. Everything here mirrors the decode engine
//! ([`crate::decode::engine`]) so encodes are bit-compatible by construction:
//!
//! - [`crate::range_coder::encoder::RangeEncoder`] for the entropy coding
//! - a write-direction twin of the decode probability tables (`engine`)
//! - a hash-chain match finder feeding a greedy parse (`mf`)
//!
//! End-of-stream marker support (stream distance `0xFFFFFFFF`) is available
//! through [`encode_lzma_raw`]'s `write_end_marker` flag. A caller composing
//! an unknown-size `.lzma` file writes `0xFFFF_FFFF_FFFF_FFFF` into the
//! header's size field and sets the marker (the classic unsized convention).
//!
//! The rules follow the public LZMA SDK behaviors this crate's decode engine
//! (and the `lzma-rust2` Phase-1 backend) already implement; the phrasing is
//! lazippy's own.

mod engine;
mod mf;

use crate::error::{LazippyError, LazippyResult};
use crate::range_coder::encoder::RangeEncoder;

use engine::Engine;
use mf::MatchFinder;

/// Greedy-parse "nice length": stop extending/searching once a match is this
/// long.
const NICE_LEN: usize = 96;
/// Hash-chain walk depth per position (the quality-vs-time knob).
const CHAIN_DEPTH: usize = 96;
/// LZMA match-length minimum (stream constant).
const MATCH_LEN_MIN: usize = 2;

/// Compress `input` into a full `.lzma` stream with the 13-byte header.
///
/// The header records the properties byte, `dict_size`, and the exact
/// uncompressed size, so no end-of-stream marker is emitted (the classic
/// known-size `.lzma` convention).
///
/// # Errors
/// [`LazippyError::InvalidHeader`] on out-of-range `lc`/`lp`/`pb`, or a
/// `dict_size` below the LZMA minimum of 4096.
pub fn encode_lzma(
    input: &[u8],
    lc: u32,
    lp: u32,
    pb: u32,
    dict_size: u32,
) -> LazippyResult<Vec<u8>> {
    let props = props_byte(lc, lp, pb)?;
    let dict_size = validate_dict_size(dict_size)?;
    let mut out = Vec::new();
    out.push(props);
    out.extend_from_slice(&dict_size.to_le_bytes());
    out.extend_from_slice(&(input.len() as u64).to_le_bytes());
    out.extend_from_slice(&encode_stream(input, lc, lp, pb, dict_size, false)?);
    Ok(out)
}

/// Compress `input` to a raw LZMA stream (no `.lzma` header), returning the
/// properties byte and the stream.
///
/// With `write_end_marker` the stream ends in an end-of-stream marker —
/// required when the caller does not transmit the output size separately
/// (e.g. an unknown-size `.lzma` file), and legal, if unusual, alongside a
/// declared size.
///
/// # Errors
/// Same validations as [`encode_lzma`].
pub fn encode_lzma_raw(
    input: &[u8],
    lc: u32,
    lp: u32,
    pb: u32,
    dict_size: u32,
    write_end_marker: bool,
) -> LazippyResult<(u8, Vec<u8>)> {
    let props = props_byte(lc, lp, pb)?;
    validate_dict_size(dict_size)?;
    Ok((
        props,
        encode_stream(input, lc, lp, pb, dict_size, write_end_marker)?,
    ))
}

/// The properties byte: `(pb * 5 + lp) * 9 + lc`, with the same limits the
/// decode engine enforces (`lc ≤ 8`, `lp ≤ 4`, `pb ≤ 4`).
fn props_byte(lc: u32, lp: u32, pb: u32) -> LazippyResult<u8> {
    if lc > 8 || lp > 4 || pb > 4 {
        return Err(LazippyError::invalid_header(format!(
            "invalid LZMA props lc={lc} lp={lp} pb={pb}"
        )));
    }
    Ok(((pb * 5 + lp) * 9 + lc) as u8)
}

fn validate_dict_size(dict_size: u32) -> LazippyResult<u32> {
    if dict_size < 4096 {
        return Err(LazippyError::invalid_header(format!(
            "dict size {dict_size} below the LZMA minimum of 4096"
        )));
    }
    Ok(dict_size)
}

/// The greedy parse. Returns the raw stream bytes.
///
/// For every position: extend the hash chains, take the longest fresh match
/// from them, measure the best match against the four most-recent distances,
/// and pick greedily — rep on ties, fresh match when strictly longer, the
/// short rep for a lone equal byte at rep0, otherwise a literal.
fn encode_stream(
    input: &[u8],
    lc: u32,
    lp: u32,
    pb: u32,
    dict_size: u32,
    end_marker: bool,
) -> LazippyResult<Vec<u8>> {
    let trace = std::env::var_os("LAZIPPY_TRACE").is_some();
    let mut engine = Engine::new(lc, lp, pb)?;
    let mut mf = MatchFinder::new(input, dict_size as usize, NICE_LEN, CHAIN_DEPTH);
    let mut out = Vec::new();
    {
        let mut rc = RangeEncoder::new(&mut out);

        while (engine.encode_pos() as usize) < input.len() {
            let pos = engine.encode_pos() as usize;
            let pos_state = engine.pos_state();
            mf.insert_up_to(pos);

            // Fresh longest match from the hash chains…
            let new_match = mf.find(pos);

            // …versus the best match against the four recent distances.
            let mut best_rep = usize::MAX;
            let mut best_rep_len = 0usize;
            for (i, &r) in engine.reps().iter().enumerate() {
                let r = r as usize;
                if r < pos {
                    let len = match_len(input, pos, pos - r - 1);
                    if len >= MATCH_LEN_MIN && len > best_rep_len {
                        best_rep_len = len;
                        best_rep = i;
                    }
                }
            }

            if best_rep_len > 0 && best_rep_len >= new_match.map_or(0, |(l, _)| l) {
                if trace {
                    eprintln!("[enc] pos {pos} rep{best_rep} len {best_rep_len}");
                }
                engine.encode_rep_match(&mut rc, best_rep, best_rep_len, pos_state);
            } else if let Some((len, d)) = new_match {
                if trace {
                    eprintln!("[enc] pos {pos} match d {d} len {len}");
                }
                engine.encode_match(&mut rc, d, len, pos_state);
            } else {
                let rep0 = engine.reps()[0] as usize;
                if rep0 < pos && input[pos] == input[pos - rep0 - 1] {
                    if trace {
                        eprintln!("[enc] pos {pos} short rep");
                    }
                    engine.encode_rep_match(&mut rc, 0, 1, pos_state);
                } else {
                    if trace {
                        eprintln!("[enc] pos {pos} literal {:x}", input[pos]);
                    }
                    let prev = if pos > 0 { input[pos - 1] } else { 0 };
                    let mbyte = if rep0 < pos { input[pos - rep0 - 1] } else { 0 };
                    engine.encode_literal(&mut rc, prev, input[pos], mbyte);
                }
            }
        }

        if end_marker {
            engine.encode_end_marker(&mut rc);
        }
        rc.finish();
    }
    Ok(out)
}

/// Match `input[pos..]` against `input[cand..]` (cand < pos), capped by the
/// input end and the LZMA match-length maximum. A match may run past the
/// candidate; the decoder's overlapping copy reproduces the same bytes.
#[inline]
fn match_len(input: &[u8], pos: usize, cand: usize) -> usize {
    let max = (input.len() - pos).min(engine::MAX_ENCODE_LEN);
    let mut len = 0usize;
    while len < max && input[pos + len] == input[cand + len] {
        len += 1;
    }
    len
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode;
    use crate::tests::fixtures;

    use std::io::Read;

    /// (lc, lp, pb) sets from the task: the 7zz defaults, the degenerate
    /// zero-context case, and an `lp ≠ 0` case exercising the literal
    /// sub-coder position contexts.
    const PROP_SETS: [(u32, u32, u32); 3] = [(3, 0, 2), (0, 0, 0), (1, 2, 2)];
    /// Dictionary sizes: small (forces many window wraps) and 1 MiB.
    const DICT_SIZES: [u32; 2] = [1 << 14, 1 << 20];

    /// The eight samples, keyed by name.
    fn sample(name: &str) -> Vec<u8> {
        match name {
            // Pathological RLE: a Vec pushed one byte at a time, cleared at a
            // 65536-byte period — long self-overlapping runs across the dict
            // window edge, with sparse 0x5A bytes so short and long matches
            // interleave.
            "rle_pattern" => {
                let mut pattern: Vec<u8> = Vec::new();
                for _i in 0..200_000 {
                    if pattern.len() == 65536 {
                        pattern.clear();
                    }
                    pattern.push(0x00);
                    pattern.push(0x5A);
                }
                pattern
            }
            "all_zero" => vec![0x00; 65_536],
            "random_64k" => fixtures::random_seeded(64 * 1024),
            "random_1m" => fixtures::random_seeded(1024 * 1024),
            "text_repeat" => b"the quick brown fox jumps over the lazy dog. ".repeat(3_000),
            "alternating" => [0xAAu8, 0x55].repeat(16_384),
            // Structured text where matches are short, frequent, and mixed
            // with varying bytes — exercises the length coder's mid/high
            // trees and many literal contexts.
            "json_repeat" => {
                let mut v = Vec::with_capacity(200_000);
                for i in 0..2_000 {
                    v.extend_from_slice(b"{\"seq\":");
                    v.extend_from_slice(i.to_string().as_bytes());
                    v.extend_from_slice(b",\"flags\":[1,2,4],\"msg\":\"8z-jumpy user\"}\n");
                }
                v
            }
            "empty" => Vec::new(),
            other => panic!("unknown sample {other}"),
        }
    }

    /// Decompress via lzma-rust2 with explicit props and a known size.
    fn rust2_decode(stream: &[u8], uncomp: u64, lc: u32, lp: u32, pb: u32, dict: u32) -> Vec<u8> {
        let mut reader = lzma_rust2::LzmaReader::new(stream, uncomp, lc, lp, pb, dict, None)
            .expect("lzma-rust2 reader");
        let mut out = Vec::new();
        reader.read_to_end(&mut out).expect("lzma-rust2 read");
        out
    }

    /// Decompress via lzma-rust2 given a full `.lzma` file header.
    fn rust2_decode_header(stream: &[u8]) -> Vec<u8> {
        let mut reader = lzma_rust2::LzmaReader::new_mem_limit(stream, u32::MAX, None)
            .expect("lzma-rust2 reader");
        let mut out = Vec::new();
        reader.read_to_end(&mut out).expect("lzma-rust2 read");
        out
    }

    fn check_round_trip(sample: &[u8], lc: u32, lp: u32, pb: u32, dict: u32) {
        // encode_lzma: 13-byte header path through our decoder, then
        // cross-checked via lzma-rust2's header reader.
        let full = encode_lzma(sample, lc, lp, pb, dict).expect("encode_lzma");
        assert_eq!(
            decode::decode(&full).expect("native decode (13-byte header)"),
            sample
        );
        assert_eq!(rust2_decode_header(&full), sample, "cross-impl (header)");

        // encode_lzma_raw with the marker off: 7z-style props + known size,
        // through decode_7z and lzma-rust2's props reader.
        let (props, raw) = encode_lzma_raw(sample, lc, lp, pb, dict, false).expect("raw encode");
        let mut blob = [0u8; 5];
        blob[0] = props;
        blob[1..5].copy_from_slice(&dict.to_le_bytes());
        assert_eq!(
            decode::decode_7z(&raw, &blob, sample.len() as u64).expect("native decode_7z"),
            sample
        );
        assert_eq!(
            rust2_decode(&raw, sample.len() as u64, lc, lp, pb, dict),
            sample,
            "cross-impl (props + known size)"
        );

        // End-of-stream marker: lzma-rust2 at unknown size…
        let (props_m, raw_m) =
            encode_lzma_raw(sample, lc, lp, pb, dict, true).expect("marker encode");
        assert_eq!(
            rust2_decode(&raw_m, u64::MAX, lc, lp, pb, dict),
            sample,
            "cross-impl (end marker)"
        );

        // …and a hand-built unknown-size .lzma header through our own decoder
        // (the unsized path).
        let mut hdr = Vec::with_capacity(13 + raw_m.len());
        hdr.push(props_m);
        hdr.extend_from_slice(&dict.to_le_bytes());
        hdr.extend_from_slice(&u64::MAX.to_le_bytes());
        hdr.extend_from_slice(&raw_m);
        assert_eq!(
            decode::decode(&hdr).expect("native decode (unknown size)"),
            sample
        );
    }

    fn round_trip_all_props(sample: &[u8]) {
        for &(lc, lp, pb) in &PROP_SETS {
            for &dict in &DICT_SIZES {
                check_round_trip(sample, lc, lp, pb, dict);
            }
        }
    }

    #[test]
    fn round_trip_empty() {
        round_trip_all_props(&sample("empty"));
    }

    #[test]
    fn round_trip_all_zero() {
        round_trip_all_props(&sample("all_zero"));
    }

    #[test]
    fn round_trip_random_64k() {
        round_trip_all_props(&sample("random_64k"));
    }

    #[test]
    fn round_trip_text_repeat() {
        round_trip_all_props(&sample("text_repeat"));
    }

    #[test]
    fn round_trip_alternating() {
        round_trip_all_props(&sample("alternating"));
    }

    #[test]
    fn round_trip_rle_pattern() {
        round_trip_all_props(&sample("rle_pattern"));
    }

    #[test]
    fn round_trip_random_1m() {
        round_trip_all_props(&sample("random_1m"));
    }

    #[test]
    fn round_trip_json_repeat() {
        round_trip_all_props(&sample("json_repeat"));
    }
}
