//! Oracle-style decode tests for lazippy.
//!
//! The official 7-Zip builds cannot create `.lzma` containers (E_NOTIMPL),
//! so direct 7zz-level comparison of raw LZMA lives in the umbrella:
//! JackDanger/7zippy's oracle suite round-trips 7zz-produced *in-archive*
//! LZMA through this decoder — run `make oracle-check` there after changing
//! the decode path. Here we pin two independently produced LZMA streams
//! (xz --format=lzma) plus the lazippy encode → native decode round trip.

/// Fixture decode: the 13-byte-header path shared by the 7z folder decode.
#[test]
#[ignore = "oracle fixtures; run with --include-ignored oracle"]
fn decode_xz_lzma_fixtures() {
    for (stem, kind) in [("random_1k", "random"), ("text_novelty", "text")] {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let base = manifest.join("corpora/fixtures/lzma");
        let original = std::fs::read(base.join(format!("{stem}.bin"))).expect("fixture");
        let stream = std::fs::read(base.join(format!("{stem}.lzma"))).expect("fixture");
        let decoded = crate::decode::decode(&stream)
            .unwrap_or_else(|e| panic!("fixture {stem} failed to decode: {e:?}"));
        assert_eq!(
            decoded, original,
            "fixture {stem} decoded differently ({kind})"
        );
    }
}

/// lazippy's own encoder (lzma-rust2 backend, Phase 1) must survive its
/// native decoder byte-identically at real sizes and dictionary shapes.
#[test]
#[ignore = "oracle fixtures; run with --include-ignored oracle"]
fn round_trip_via_oracle_shapes() {
    use crate::tests::fixtures;

    // text-heavy, random-heavy, and highly redundant inputs
    let samples: [(String, Vec<u8>); 3] = [
        ("text".into(), fixtures::random_seeded(4096)),
        (
            "repetitive".into(),
            b"LZMA yields real repetition patterns. ".repeat(1024),
        ),
        ("random".into(), fixtures::random_seeded(65_536)),
    ];
    for (name, input) in samples {
        for dict_size in [1usize << 14, 1 << 20, 1 << 23] {
            let props = crate::decode::header::Properties {
                lc: 3,
                lp: 0,
                pb: 2,
                dict_size: dict_size as u32,
                uncompressed_size: Some(input.len() as u64),
            };
            let compressed = crate::encode::encode(&input, props).expect("lazippy encode");
            let decompressed = crate::decode::decode(&compressed)
                .unwrap_or_else(|e| panic!("{name} dict {dict_size}: decode failed: {e:?}"));
            assert_eq!(
                input, decompressed,
                "{name} round-trip differs at dict_size {dict_size}"
            );
        }
    }
}
