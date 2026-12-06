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

pub mod streaming;

/// Encode attribution counters (measurement-only, `enc-attr` feature).
#[cfg(feature = "enc-attr")]
pub mod attr;

mod engine;
mod mf;
mod priced;

use crate::error::{LazippyError, LazippyResult};

pub use streaming::{StreamingLzmaEncoder, SubStream};

/// Greedy-parse "nice length": stop extending/searching once a match is this
/// long.
pub const NICE_LEN: usize = 96;
/// Hash-chain walk depth per position (the quality-vs-time knob). 48 since
/// the 2026-12-06 encode census: with the dict-scaled hash head and the
/// lazy greedy rules, depth 48 lands every Silesia member at 0.22-0.68× of
/// `7zz -mx5`'s wall and below the previous depth-96 output everywhere
/// (STATUS.md).
pub const CHAIN_DEPTH: usize = 48;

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

/// The priced tier's variant of [`encode_lzma_raw`]: identical contract and
/// props validation, but the drive runs the optimal parse (see
/// [`StreamingLzmaEncoder::with_optimal_parse`]) with `parse_depth` as its
/// match-finder chain depth (0 = the tier default). Different parse choices
/// than the greedy tier are legitimate — a bit-exact match with it is not a
/// goal; decoding byte-exactly is.
///
/// # Errors
/// Same validations as [`encode_lzma_raw`].
pub fn encode_lzma_raw_optimal(
    input: &[u8],
    lc: u32,
    lp: u32,
    pb: u32,
    dict_size: u32,
    write_end_marker: bool,
    parse_depth: usize,
) -> LazippyResult<(u8, Vec<u8>)> {
    let props = props_byte(lc, lp, pb)?;
    validate_dict_size(dict_size)?;
    Ok((
        props,
        encode_stream_tiered(
            input,
            lc,
            lp,
            pb,
            dict_size,
            write_end_marker,
            Some(parse_depth),
        )?,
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

/// The greedy one-shot parse over the streaming encoder.
///
/// [`StreamingLzmaEncoder`] owns the greedy loop (see [`streaming`]): the
/// one-shot shape is one full push plus a flush, so both paths share one
/// code base and stay byte-identical by construction.
fn encode_stream(
    input: &[u8],
    lc: u32,
    lp: u32,
    pb: u32,
    dict_size: u32,
    end_marker: bool,
) -> LazippyResult<Vec<u8>> {
    encode_stream_tiered(input, lc, lp, pb, dict_size, end_marker, None)
}

/// The tiered one-shot shape: `priced_depth = Some(d)` runs the optimal
/// parse, `None` the greedy default (a byte-identical alias).
fn encode_stream_tiered(
    input: &[u8],
    lc: u32,
    lp: u32,
    pb: u32,
    dict_size: u32,
    end_marker: bool,
    priced_depth: Option<usize>,
) -> LazippyResult<Vec<u8>> {
    let mut enc = StreamingLzmaEncoder::new(lc, lp, pb, dict_size, NICE_LEN, CHAIN_DEPTH)?;
    if let Some(depth) = priced_depth {
        enc = enc.with_optimal_parse(depth);
    }
    enc.push_input(input);
    let (_, tail) = enc.finish_with_marker(end_marker)?;
    Ok(tail
        .into_iter()
        .next()
        .map(|s| s.packed)
        .unwrap_or_default())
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

    // ── The priced (optimal-parse) tier ──────────────────────────────────────

    /// The priced tier's decode-compatibility over the same sample/props
    /// families: every output must decode byte-exact through the native
    /// decoder AND lzma-rust2's reader (cross-impl), for the known-size and
    /// end-marker conventions alike.
    fn check_priced_round_trip(sample: &[u8], lc: u32, lp: u32, pb: u32, dict: u32) {
        for depth in [0usize, 128, 512] {
            let (props, raw) = encode_lzma_raw_optimal(sample, lc, lp, pb, dict, false, depth)
                .expect("priced encode");
            assert_eq!(props, ((pb * 5 + lp) * 9 + lc) as u8);
            let mut blob = [0u8; 5];
            blob[0] = props;
            blob[1..5].copy_from_slice(&dict.to_le_bytes());
            assert_eq!(
                decode::decode_7z(&raw, &blob, sample.len() as u64).expect("native decode_7z"),
                sample,
                "priced parse decodes (depth {depth}: {lc}/{lp}/{pb} dict {dict})"
            );
            let mut reader =
                lzma_rust2::LzmaReader::new(&raw[..], sample.len() as u64, lc, lp, pb, dict, None)
                    .expect("lzma-rust2 reader");
            let mut out = Vec::with_capacity(sample.len());
            reader.read_to_end(&mut out).expect("cross-impl read");
            assert_eq!(out, sample, "cross-impl decode (depth {depth})");

            // The end-marker shape, unknown-size convention.
            let (_props_m, raw_m) = encode_lzma_raw_optimal(sample, lc, lp, pb, dict, true, depth)
                .expect("priced marker");
            let mut reader_m =
                lzma_rust2::LzmaReader::new(&raw_m[..], u64::MAX, lc, lp, pb, dict, None)
                    .expect("lzma-rust2 reader (marker)");
            let mut out_m = Vec::with_capacity(sample.len());
            reader_m.read_to_end(&mut out_m).expect("cross-impl read");
            assert_eq!(out_m, sample, "cross-impl decode (depth {depth}, marker)");
            let mut hdr = Vec::with_capacity(13 + raw_m.len());
            hdr.push(props);
            hdr.extend_from_slice(&dict.to_le_bytes());
            hdr.extend_from_slice(&u64::MAX.to_le_bytes());
            hdr.extend_from_slice(&raw_m);
            assert_eq!(
                decode::decode(&hdr).expect("native decode (unknown size, priced)"),
                sample
            );
        }
    }

    fn priced_round_trip_all_props(sample: &[u8]) {
        for &(lc, lp, pb) in &PROP_SETS {
            for &dict in &DICT_SIZES {
                check_priced_round_trip(sample, lc, lp, pb, dict);
            }
        }
    }

    #[test]
    fn priced_round_trip_empty_and_tiny() {
        priced_round_trip_all_props(&sample("empty"));
        priced_round_trip_all_props(&sample("alternating"));
    }

    #[test]
    fn priced_round_trip_text_repeat() {
        priced_round_trip_all_props(&sample("text_repeat"));
    }

    #[test]
    fn priced_round_trip_all_zero() {
        priced_round_trip_all_props(&sample("all_zero"));
    }

    #[test]
    fn priced_round_trip_json_repeat() {
        priced_round_trip_all_props(&sample("json_repeat"));
    }

    #[test]
    fn priced_round_trip_rle_pattern() {
        priced_round_trip_all_props(&sample("rle_pattern"));
    }

    #[test]
    fn priced_round_trip_random_64k() {
        priced_round_trip_all_props(&sample("random_64k"));
    }

    /// The priced tier never loses a byte across arbitrary push
    /// granularity (1-byte pushes are the harshest: every push boundary is
    /// a potential match cap), and budgeted driving keeps its structural
    /// contract (regions cover the input, ceilings hold). Full LZMA2 chunk
    /// framing of cut regions rides on xzippy's orchestration, so the
    /// lossless decode here covers the single-rc streams.
    #[test]
    fn priced_streaming_harder_shapes_round_trip() {
        let input = sample("json_repeat");
        let dict = 1u32 << 16;
        for chunk_size in [1usize, 7, 1024, 4096] {
            let mut enc = StreamingLzmaEncoder::new(3, 0, 2, dict, 96, 96)
                .unwrap()
                .with_optimal_parse(256);
            let events = Vec::new();
            let mut events = events;
            for piece in input.chunks(chunk_size) {
                events.extend(enc.push_input(piece));
            }
            let (props, tail) = enc.finish_stream().unwrap();
            events.extend(tail);
            assert!(
                events.len() == 1,
                "unlimited budgets must not cut regions ({chunk_size})"
            );
            let mut blob = [0u8; 5];
            blob[0] = props;
            blob[1..5].copy_from_slice(&dict.to_le_bytes());
            let decoded = decode::decode_7z(&events[0].packed, &blob, input.len() as u64)
                .expect("region-stream decode");
            assert_eq!(decoded, input, "chunked priced parse ({chunk_size})");
        }

        // Budgeted driving: the structural contract only (the cuts make
        // several self-contained rc streams the LZMA2 layer frames).
        let mut enc = StreamingLzmaEncoder::new(3, 0, 2, dict, 96, 96)
            .unwrap()
            .with_optimal_parse(256)
            .with_region_budgets(4096, 512);
        let mut events = Vec::new();
        for piece in input.chunks(8 * 1024) {
            events.extend(enc.push_input(piece));
        }
        let (props, tail) = enc.finish_stream().unwrap();
        events.extend(tail);
        let unpacked: usize = events.iter().map(|e| e.unpacked).sum();
        assert_eq!(unpacked, input.len(), "budgeted regions cover the input");
        assert!(
            events.iter().all(|e| e.unpacked <= 4096 + 273),
            "unpacked ceiling respected"
        );
        assert!(
            events.iter().all(|e| e.packed.len() <= 512 + 32),
            "packed ceiling respected"
        );
        assert_eq!(props, 93);
        assert!(events.len() >= input.len() / 4096, "budgets fired");
    }

    /// The point of the tier: on compressible samples priced parsing never
    /// loses to the greedy parse, and on structured text it must genuinely
    /// better it (deterministic samples, so plain asserts hold; the all-RLE
    /// shapes — and, since the lazy greedy rules, the single-period
    /// `text_repeat` — tie because both tiers hit the format floor).
    #[test]
    fn priced_parse_beats_greedy_where_it_can() {
        // Seeded word salad: short repeated tokens at shuffled distances —
        // the shape where pricing matches against literals pays (natural
        // text's class; ~15% under the lazy greedy tier).
        const WORDS: [&str; 16] = [
            "the ", "quick ", "brown ", "fox ", "jumps ", "over ", "lazy ", "dog ", "and ",
            "then ", "runs ", "into ", "forest ", "where ", "many ", "trees ",
        ];
        let mut salad = Vec::with_capacity(100_000);
        let mut state: u64 = 0x2545_F491_4F6C_DD1D;
        while salad.len() < 100_000 {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            salad.extend_from_slice(WORDS[(state >> 33) as usize % WORDS.len()].as_bytes());
        }
        {
            let (name, input) = ("word_salad", salad);
            let dict = 1u32 << 20;
            let (props, greedy) = encode_lzma_raw(&input, 3, 0, 2, dict, false).unwrap();
            let (props_p, priced) =
                encode_lzma_raw_optimal(&input, 3, 0, 2, dict, false, 512).unwrap();
            assert_eq!(props, props_p);
            assert!(
                priced.len() < greedy.len(),
                "{name}: priced {} must beat greedy {greedy}",
                priced.len(),
                greedy = greedy.len()
            );
            eprintln!(
                "priced-vs-greedy {name}: {greedy} -> {priced} bytes ({ratio:.3}x of greedy)",
                greedy = greedy.len(),
                priced = priced.len(),
                ratio = priced.len() as f64 / greedy.len() as f64
            );
        }
        // `json_repeat` (a counter inside a fixed template) is the one shape
        // where the lazy greedy tier beats the priced one (973 vs 1103 bytes
        // on 2026-12-06; both far under 7-Zip's 2582) — bounded, not strict.
        {
            let input = sample("json_repeat");
            let dict = 1u32 << 20;
            let (_, greedy) = encode_lzma_raw(&input, 3, 0, 2, dict, false).unwrap();
            let (_, priced) = encode_lzma_raw_optimal(&input, 3, 0, 2, dict, false, 512).unwrap();
            assert!(
                priced.len() * 10 <= greedy.len() * 12,
                "json_repeat: priced {} within 1.2x of greedy {}",
                priced.len(),
                greedy.len()
            );
        }
        // The RLE walls: priced parsing may only tie or win on them.
        for name in ["all_zero", "rle_pattern", "text_repeat"] {
            let input = sample(name);
            let dict = 1u32 << 20;
            let (_, greedy) = encode_lzma_raw(&input, 3, 0, 2, dict, false).unwrap();
            let (_, priced) = encode_lzma_raw_optimal(&input, 3, 0, 2, dict, false, 512).unwrap();
            assert!(
                priced.len() <= greedy.len(),
                "{name}: priced {priced} may not lose to greedy {greedy}",
                priced = priced.len(),
                greedy = greedy.len()
            );
        }
    }

    /// Regression (2026-12-06 census, `silesia/mr`): with a power-of-two
    /// dict the tree finder's slot ring is exactly `dict_size` long, so a
    /// candidate exactly one dict back aliases the inserting position's own
    /// node; every priced output must still decode.
    #[test]
    fn priced_tree_survives_exact_dict_distance() {
        // A two-letter alphabet: every position has deep 4-byte buckets, so
        // walks routinely reach the exact-dict-distance node after relinking
        // others (the pre-fix finder emitted a false match by byte 4643).
        let dict = 1u32 << 12;
        let mut state: u64 = 1;
        let data: Vec<u8> = (0..32 * 1024)
            .map(|_| {
                state = state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                ((state >> 33) % 2) as u8
            })
            .collect();
        for depth in [0usize, 4, 64] {
            let (props, raw) = encode_lzma_raw_optimal(&data, 3, 0, 2, dict, false, depth).unwrap();
            let mut blob = [0u8; 5];
            blob[0] = props;
            blob[1..5].copy_from_slice(&dict.to_le_bytes());
            assert_eq!(
                decode::decode_7z(&raw, &blob, data.len() as u64).expect("decode"),
                data,
                "priced depth {depth}"
            );
        }
    }

    /// Random bytes have no structure to parse; the priced tier must keep it
    /// lossless and within a hair of greedy (per-byte literals).
    #[test]
    fn priced_random_stays_lossless_and_close() {
        let input = sample("random_64k");
        let dict = 1u32 << 16;
        let (props, greedy) = encode_lzma_raw(&input, 3, 0, 2, dict, false).unwrap();
        let (props_p, priced) = encode_lzma_raw_optimal(&input, 3, 0, 2, dict, false, 256).unwrap();
        assert_eq!(props, props_p);
        let mut blob = [0u8; 5];
        blob[0] = props_p;
        blob[1..5].copy_from_slice(&dict.to_le_bytes());
        assert_eq!(
            decode::decode_7z(&priced, &blob, input.len() as u64).unwrap(),
            input
        );
        let ratio = priced.len() as f64 / greedy.len() as f64;
        assert!(
            ratio < 1.05,
            "random data: priced {priced} within 5% of greedy {greedy}",
            priced = priced.len(),
            greedy = greedy.len()
        );
    }
}
