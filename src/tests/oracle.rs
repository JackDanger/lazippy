//! Oracle-style decode tests for lazippy.
//!
//! The official 7-Zip builds cannot create `.lzma` containers (E_NOTIMPL),
//! so direct 7zz-level comparison of raw LZMA lives in the umbrella:
//! JackDanger/7zippy's oracle suite round-trips 7zz-produced *in-archive*
//! LZMA through this decoder — run `make oracle-check` there after changing
//! the decode path. Here we pin two independently produced LZMA streams
//! (xz --format=lzma) plus the lazippy encode → native decode round trip,
//! and the 7zz acceptance direction (`7zz e -so` on a lazippy-written
//! `.lzma`).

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

/// Locate `7zz` (or `7z`) by walking `PATH`; `None` when absent.
fn seven_zz_path() -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .flat_map(|dir| [dir.join("7zz"), dir.join("7z")])
        .find(|candidate| candidate.is_file())
}

/// Decode a lazippy-written `.lzma` through `7zz e -so` and return the bytes.
fn seven_zz_decode_lzma(seven_zip: &std::path::Path, lzma: &[u8], tag: &str) -> Vec<u8> {
    use std::process::{Command, Stdio};

    let dir = std::env::temp_dir().join(format!("lazippy-oracle-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    std::fs::write(dir.join("sample.lzma"), lzma).expect("write sample.lzma");

    let out = Command::new(seven_zip)
        .args(["e", "-y", "-so", "sample.lzma"])
        .current_dir(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("spawn 7zz");

    let _ = std::fs::remove_dir_all(&dir);

    assert!(
        out.status.success(),
        "7zz e failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    out.stdout
}

/// 7zz acceptance, encode direction: a production `encode()`-written `.lzma`
/// must decode byte-identically through `7zz e -so`. Covers the default
/// (lc=3/lp=0/pb=2) route at several dictionary sizes plus a non-default
/// `lp ≠ 0` prop set — the program encodes, 7-Zip decodes, so a stream 7zz
/// rejects fails here.
#[test]
#[ignore = "oracle: needs 7zz; run with --include-ignored oracle"]
fn oracle_7zz_accepts_lazippy_encode() {
    use crate::decode::header::Properties;
    use crate::tests::fixtures;

    let Some(seven_zip) = seven_zz_path() else {
        eprintln!("[skip] 7zz not on PATH — oracle test skipped");
        return;
    };

    let text: Vec<u8> = b"LZMA yields real repetition patterns. ".repeat(1024);
    let random = fixtures::random_seeded(65_536);
    let empty: Vec<u8> = Vec::new();

    for dict_size in [1usize << 14, 1 << 20] {
        for (name, input) in [("text", &text), ("random", &random), ("empty", &empty)] {
            let props = Properties {
                lc: 3,
                lp: 0,
                pb: 2,
                dict_size: dict_size as u32,
                uncompressed_size: Some(input.len() as u64),
            };
            let lzma = crate::encode::encode(input, props)
                .unwrap_or_else(|e| panic!("encode {name}: {e:?}"));
            let decoded = seven_zz_decode_lzma(&seven_zip, &lzma, &format!("{name}-{dict_size}"));
            assert_eq!(
                &decoded, input,
                "{name} dict {dict_size}: 7zz decoded lazippy's stream differently"
            );
        }
    }

    // A non-default prop set within the native v1's accepted range
    // (lc≤8, lp≤4, pb≤4): the literal sub-coder position contexts.
    let props = crate::decode::header::Properties {
        lc: 1,
        lp: 2,
        pb: 2,
        dict_size: 1 << 16,
        uncompressed_size: Some(text.len() as u64),
    };
    let lzma = crate::encode::encode(&text, props).expect("encode lc1/lp2");
    let decoded = seven_zz_decode_lzma(&seven_zip, &lzma, "lc1-lp2");
    assert_eq!(decoded, text, "7zz decoded the lc1/lp2 stream differently");
}

/// 7zz acceptance for the priced (optimal-parse) tier: a stream written by
/// `encode_lzma_raw_optimal`, framed the same 13-byte-header way, must
/// decode byte-identically through `7zz e -so`. The priced parse makes
/// parse choices the greedy tier never would (literal + rep stitches), so
/// this direction pins its stream against the reference decoder.
#[test]
#[ignore = "oracle: needs 7zz; run with --include-ignored oracle"]
fn oracle_7zz_accepts_priced_parse_encode() {
    let Some(seven_zip) = seven_zz_path() else {
        eprintln!("[skip] 7zz not on PATH — oracle test skipped");
        return;
    };

    let text: Vec<u8> = b"LZMA yields real repetition patterns. ".repeat(1024);
    let random = crate::tests::fixtures::random_seeded(65_536);

    for dict_size in [1usize << 14, 1 << 20] {
        for (name, input) in [("text", &text), ("random", &random)] {
            let (props, stream) =
                crate::enc::encode_lzma_raw_optimal(input, 3, 0, 2, dict_size as u32, false, 256)
                    .unwrap_or_else(|e| panic!("priced encode {name}: {e:?}"));

            assert_eq!(props, 93, "{name}: default props byte");

            // Frame the raw stream as a 7z folder would present it.
            let mut lzma = vec![props];
            lzma.extend_from_slice(&(dict_size as u32).to_le_bytes());
            lzma.extend_from_slice(&(input.len() as u64).to_le_bytes());
            lzma.extend_from_slice(&stream);

            let decoded =
                seven_zz_decode_lzma(&seven_zip, &lzma, &format!("priced-{name}-{dict_size}"));
            assert_eq!(
                &decoded, input,
                "{name} dict {dict_size}: 7zz decoded the priced-parse stream differently"
            );
        }
    }
}

/// 7zz acceptance for the 7z-shaped production stream: `encode_7z`'s raw
/// LZMA1 + 5-byte props blob, framed in a 13-byte header that declares the
/// true size (exactly how a 7z folder presents it: known length, no
/// end-of-stream marker), must decode byte-identically through `7zz e -so`.
/// Pins the props byte at 93 (lc=3/lp=0/pb=2) and the marker-less stream.
#[test]
#[ignore = "oracle: needs 7zz; run with --include-ignored oracle"]
fn oracle_7zz_accepts_encode_7z_stream() {
    let Some(seven_zip) = seven_zz_path() else {
        eprintln!("[skip] 7zz not on PATH — oracle test skipped");
        return;
    };

    let text: Vec<u8> = b"LZMA yields real repetition patterns. ".repeat(1024);
    let random = crate::tests::fixtures::random_seeded(65_536);

    for dict_size in [1usize << 14, 1 << 20] {
        for (name, input) in [("text", &text), ("random", &random)] {
            let (props_blob, stream) = crate::encode::encode_7z(input, dict_size as u32)
                .unwrap_or_else(|e| panic!("encode_7z {name}: {e:?}"));

            assert_eq!(props_blob.len(), 5, "{name}: props blob shape");
            // The default (lc=3, lp=0, pb=2) props byte: (2*5 + 0) * 9 + 3.
            assert_eq!(props_blob[0], 93, "{name}: default props byte");
            assert_eq!(
                &props_blob[1..5],
                &(dict_size as u32).to_le_bytes(),
                "{name}: dict size in the blob"
            );

            // Frame the raw stream as a 7z folder would present it.
            let mut lzma = props_blob;
            lzma.extend_from_slice(&(input.len() as u64).to_le_bytes());
            lzma.extend_from_slice(&stream);

            let decoded =
                seven_zz_decode_lzma(&seven_zip, &lzma, &format!("7z-{name}-{dict_size}"));
            assert_eq!(
                &decoded, input,
                "{name} dict {dict_size}: 7zz decoded the raw encode_7z stream differently"
            );
        }
    }
}
