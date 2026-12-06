//! Feature-gated decode attribution runner.
//!
//! Mirrors `benches/decode.rs::compress_sample` exactly, decodes the same
//! packed stream with the native engine, and prints the per-class call
//! accounting that `src/decode/attr.rs` collected.
//!
//! Run with:
//!   cargo run --release --example decode_attr --features decode-attr
//!
//! With a path argument (`-- <file.lzma>`) it attributes that classic
//! `.lzma` stream instead of the bench sample (the census members' class
//! weights).

fn compress_sample() -> (Vec<u8>, Vec<u8>, u64, Vec<u8>) {
    let mut state: u64 = 0x1234_5678_9ABC_DEF0;
    let mut sample: Vec<u8> = b"the quick brown fox jumps over the lazy dog. ".repeat(12_000);
    for _ in 0..2048 {
        for _ in 0..64 {
            state = state.wrapping_mul(6_364_136_223_846_793_005) ^ (state >> 13) ^ 1;
            sample.push((state >> 33) as u8);
        }
    }
    let props = lazippy::decode::header::Properties {
        lc: 3,
        lp: 0,
        pb: 2,
        dict_size: 1 << 23,
        uncompressed_size: Some(sample.len() as u64),
    };
    let packed = lazippy::encode::encode(&sample, props).expect("encode sample");
    (
        packed[..5].to_vec(),
        packed[13..].to_vec(),
        sample.len() as u64,
        sample,
    )
}

fn main() {
    if let Some(path) = std::env::args().nth(1) {
        let stream = std::fs::read(&path).expect("read .lzma stream");
        let out = lazippy::decode::decode(&stream).expect("native decode");
        eprintln!(
            "{path}: {} output bytes, packed {} bytes",
            out.len(),
            stream.len()
        );
        lazippy::decode::attr::report(out.len() as u64);
        return;
    }
    let (props, packed, uncomp, sample) = compress_sample();

    let out = lazippy::decode::decode_7z(&packed, &props, uncomp).expect("native decode");
    assert_eq!(out.len() as u64, uncomp);
    assert_eq!(out, sample, "native decode must be bit-exact on the sample");
    eprintln!(
        "bit-exact OK: {} output bytes, packed {} bytes (ratio {:.3})",
        uncomp,
        packed.len(),
        packed.len() as f64 / uncomp as f64
    );

    lazippy::decode::attr::report(uncomp);

    // Dump the packed stream for cross-engine comparisons (opt-in).
    if std::env::var_os("LAZIPPY_DUMP_SAMPLE").is_some() {
        std::fs::write("/tmp/bench_props.bin", &props).expect("write props");
        std::fs::write("/tmp/bench_packed.bin", &packed).expect("write packed");
        eprintln!("dumped /tmp/bench_packed.bin + /tmp/bench_props.bin");
    }
}
