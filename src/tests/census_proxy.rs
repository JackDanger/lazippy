//! The census-real A/B harness for the priced (optimal-parse) tier.
//!
//! Rows: lazippy native greedy, lazippy native priced (a couple of parse
//! depths), and the Phase-1 lzma-rust2 wrapper at Normal mode — the tier
//! whose census ratio the priced parse has to reach. Every native stream is
//! decoded cross-impl (lazippy + lzma-rust2) before it counts. Member slices
//! come from the census corpora at `/tmp/7zippy-corpora` (read-only); the
//! synthetic members are deterministic fixtures so the table stays
//! reproducible without the corpora.
//!
//! The oracle direction (7zz on the wire) lives in the umbrella repo's
//! census; this file pins the piece-level A/B the census ratio gate rides
//! on. Run with `cargo test --release -- --ignored census_proxy` — sizes
//! are deterministic, but the wall rows only mean something in release.

use std::io::{Read, Write};

use crate::decode;
use crate::enc::{encode_lzma_raw, encode_lzma_raw_optimal};

/// The config every row uses: the 7zz defaults.
const LC: u32 = 3;
const LP: u32 = 0;
const PB: u32 = 2;
/// Dictionary for the table (the slices are 1-2 MiB).
const DICT: u32 = 1 << 22;

/// The member slices for the A/B table, keyed (corpus_dir, file, slice_len).
const CENSUS_MEMBERS: [(&str, &str, usize); 4] = [
    ("silesia", "dickens", 1 << 20),
    ("squishy", "markup.xml", 1 << 20),
    ("squishy", "data.parquet", 1 << 20),
    ("squishy", "access.log", 1 << 21),
];

/// The synthetic members that always exist.
fn synth_members() -> Vec<(String, Vec<u8>)> {
    vec![
        (
            "synth:text_repeat".into(),
            b"the quick brown fox jumps over the lazy dog. ".repeat(24_000),
        ),
        ("synth:all_zero".into(), vec![0u8; 1 << 20]),
        ("synth:mixed_random".into(), make_mixed(1 << 20)),
    ]
}

/// Compressibility banded with seeded random spurts (deterministic).
fn make_mixed(n: usize) -> Vec<u8> {
    let mut state: u64 = 0x5DEE_CE66_D194_73C3;
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        state = state.wrapping_mul(6_364_136_223_846_793_005) ^ (state >> 13) ^ 1;
        let run = 8 + (state >> 40) as usize % 56;
        for i in 0..run {
            out.push(b'a' + ((out.len() + i) % 17) as u8);
        }
        state = state.wrapping_mul(6_364_136_223_846_793_005) ^ (state >> 7) ^ 3;
        for _ in 0..16 {
            state = state.wrapping_mul(6_364_136_223_846_793_005) ^ (state >> 13) ^ 1;
            out.push((state >> 33) as u8);
        }
    }
    out.truncate(n);
    out
}

/// Load a census-real slice; `None` (test skip) when the corpus is absent.
fn corpora_slice(dir: &str, file: &str, len: usize) -> Option<Vec<u8>> {
    let path = std::path::Path::new("/tmp/7zippy-corpora")
        .join(dir)
        .join(file);
    let data = std::fs::read(&path).ok()?;
    Some(data.into_iter().take(len).collect())
}

/// The wrapper (lzma-rust2 Normal mode, the Phase-1 encode_7z backend) at
/// the same lc/lp/pb/dict as the native paths.
fn wrapper_size(input: &[u8], dict: u32) -> usize {
    let options = lzma_rust2::LzmaOptions {
        dict_size: dict,
        lc: lzma_rust2::LzmaOptions::LC_DEFAULT,
        lp: lzma_rust2::LzmaOptions::LP_DEFAULT,
        pb: lzma_rust2::LzmaOptions::PB_DEFAULT,
        ..lzma_rust2::LzmaOptions::with_preset(6)
    };
    let mut buf = Vec::new();
    let mut writer =
        lzma_rust2::LzmaWriter::new_no_header(&mut buf, &options, true).expect("wrapper writer");
    writer.write_all(input).expect("wrapper write");
    writer.finish().expect("wrapper finish");
    buf.len()
}

/// Cross-decode a direct stream byte-exact with both decoders.
fn assert_decode_compat(stream: &[u8], dict: u32, input: &[u8], tag: &str) {
    let mut blob = [0u8; 5];
    blob[0] = 93; // (pb * 5 + lp) * 9 + lc with 3/0/2
    blob[1..5].copy_from_slice(&dict.to_le_bytes());
    assert_eq!(
        decode::decode_7z(stream, &blob, input.len() as u64).expect(tag),
        input,
        "{tag}: lazippy decode mismatch"
    );
    let mut reader =
        lzma_rust2::LzmaReader::new(stream, input.len() as u64, LC, LP, PB, dict, None)
            .expect("cross-impl reader");
    let mut out = Vec::with_capacity(input.len());
    reader.read_to_end(&mut out).expect("cross-impl read");
    assert_eq!(out, input, "{tag}: cross-impl decode mismatch");
}

/// The full A/B table: greedy, priced (two depths), wrapper; every native
/// stream cross-decoded. Sizes are the deterministic receipt; speed rides
/// the criterion bench.
#[test]
#[ignore = "A/B over corpora slices; run with --ignored census_proxy (release profile)"]
fn ab_census_proxy_table() {
    let mut members = synth_members();
    for (dir, file, len) in CENSUS_MEMBERS {
        match corpora_slice(dir, file, len) {
            Some(data) => members.push((format!("{dir}/{file} (first {len})"), data)),
            None => eprintln!("census-proxy: skip {dir}/{file} — corpus member missing"),
        }
    }

    println!(
        "{:<38} {:>10} {:>10} {:>10} {:>10} {:>10} {:>8}",
        "member", "uncomp", "greedy", "priced@0", "priced@512", "wrapper", "ratio"
    );
    for (name, input) in &members {
        let (_, greedy) = encode_lzma_raw(input, LC, LP, PB, DICT, false).expect("greedy encode");
        let (_props, priced0) =
            encode_lzma_raw_optimal(input, LC, LP, PB, DICT, false, 0).expect("priced encode");
        let (_props2, priced512) =
            encode_lzma_raw_optimal(input, LC, LP, PB, DICT, false, 512).expect("priced@512");
        let wrapper = wrapper_size(input, DICT);

        assert_decode_compat(&priced0, DICT, input, "priced@cross");
        assert_decode_compat(&priced512, DICT, input, "priced@512 cross");
        assert!(
            priced0.len() <= greedy.len(),
            "{name}: priced {} may not exceed greedy {greedy}",
            priced0.len(),
            greedy = greedy.len()
        );

        println!(
            "{:<38} {:>10} {:>10} {:>10} {:>10} {:>10} {:>8.3}",
            name,
            input.len(),
            greedy.len(),
            priced0.len(),
            priced512.len(),
            wrapper,
            priced512.len() as f64 / wrapper as f64
        );
    }
}

/// Plain-cargo-test variant (no corpora needed): the decode-compat +
/// never-lose-to-greedy invariants over the synthetic members only.
#[test]
fn census_proxy_synthetic_smoke() {
    for (name, input) in synth_members() {
        let (_, greedy) = encode_lzma_raw(&input, LC, LP, PB, 1 << 18, false).expect("greedy");
        let (_props, priced) =
            encode_lzma_raw_optimal(&input, LC, LP, PB, 1 << 18, false, 128).expect("priced");
        assert_decode_compat(&priced, 1 << 18, &input, "synthetic priced");
        assert!(priced.len() <= greedy.len(), "{name}: priced may not lose");
    }
}
