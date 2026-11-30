//! Round-trip integration test: encode → decode → assert equality.

#[test]
fn lzma_round_trip() {
    use crate::decode::header::Properties;
    use crate::tests::fixtures;

    let input = fixtures::random_seeded(64 * 1024);

    let props = Properties {
        lc: 3,
        lp: 0,
        pb: 2,
        dict_size: 1 << 23,
        uncompressed_size: Some(input.len() as u64),
    };

    let compressed = crate::encode::encode(&input, props).expect("encode");
    let decompressed = crate::decode::decode(&compressed).expect("decode");

    assert_eq!(input, decompressed, "round-trip must be byte-identical");
}

/// Cross-check against the reference wrapper on the bench sample: the same
/// ~2 MB sample the decode bench builds (`benches/decode.rs`
/// `compress_sample`, same LCG) must decode byte-identically through both
/// the native engine and the `lzma-rust2` `LzmaReader` wrapper.
#[test]
fn bench_sample_decodes_identically_through_native_and_wrapper() {
    use std::io::Read;

    let mut state: u64 = 0x1234_5678_9ABC_DEF0;
    let mut sample: Vec<u8> = b"the quick brown fox jumps over the lazy dog. ".repeat(12_000);
    for _ in 0..2048 {
        for _ in 0..64 {
            state = state.wrapping_mul(6_364_136_223_846_793_005) ^ (state >> 13) ^ 1;
            sample.push((state >> 33) as u8);
        }
    }

    let props = crate::decode::header::Properties {
        lc: 3,
        lp: 0,
        pb: 2,
        dict_size: 1 << 23,
        uncompressed_size: Some(sample.len() as u64),
    };
    let packed = crate::encode::encode(&sample, props).expect("encode");
    let (props_blob, stream) = (&packed[..5], &packed[13..]);

    let ours = crate::decode::decode_7z(stream, props_blob, sample.len() as u64).expect("native");
    assert_eq!(ours, sample, "native decode differs from the source");

    let mut reader = lzma_rust2::LzmaReader::new_with_props(
        stream,
        sample.len() as u64,
        props_blob[0],
        u32::from_le_bytes([props_blob[1], props_blob[2], props_blob[3], props_blob[4]]),
        None,
    )
    .expect("rust2 reader");
    let mut wrapper = Vec::with_capacity(sample.len());
    reader.read_to_end(&mut wrapper).expect("rust2 decode");
    assert_eq!(ours, wrapper, "native decode differs from the wrapper");
}
