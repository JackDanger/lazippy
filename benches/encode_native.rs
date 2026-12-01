use std::hint::black_box;
use std::io::Write;

use criterion::{criterion_group, criterion_main, Criterion, Throughput};

/// ~2 MiB style sample, same shape as the decode bench's: text repetition
/// plus seeded random inserts.
fn bench_sample() -> Vec<u8> {
    let mut state: u64 = 0x1234_5678_9ABC_DEF0;
    let mut sample: Vec<u8> = b"the quick brown fox jumps over the lazy dog. ".repeat(12_000);
    for _ in 0..2048 {
        for _ in 0..64 {
            state = state.wrapping_mul(6_364_136_223_846_793_005) ^ (state >> 13) ^ 1;
            sample.push((state >> 33) as u8);
        }
    }
    sample
}

fn bench_encode_native(c: &mut Criterion) {
    let sample = bench_sample();

    // Encoded-size report (native v1 greedy hash-chain parse, the priced
    // parse tier at its default depth, and the lzma-rust2 optimal-parse
    // wrapper), computed once outside the timed region.
    let props = lazippy::decode::header::Properties {
        lc: 3,
        lp: 0,
        pb: 2,
        dict_size: 1 << 23,
        uncompressed_size: Some(sample.len() as u64),
    };
    let wrapper = lazippy::encode::encode(&sample, props).expect("wrapper encode sample");
    let native =
        lazippy::enc::encode_lzma(&sample, 3, 0, 2, 1 << 23).expect("native encode sample");
    let (_props, priced) =
        lazippy::enc::encode_lzma_raw_optimal(&sample, 3, 0, 2, 1 << 23, false, 512)
            .expect("priced encode sample");
    let (_props_s, priced_128) =
        lazippy::enc::encode_lzma_raw_optimal(&sample, 3, 0, 2, 1 << 23, false, 128)
            .expect("priced encode sample@128");
    eprintln!(
        "encode_native bench: input {} B | native_v1 {} B (raw {}) | priced@512 {} B (raw {}) | priced@128 (raw {}) | wrapper {} B (raw {})",
        sample.len(),
        native.len(),
        native.len() - 13,
        priced.len(),
        priced.len() - 13,
        priced_128.len(),
        wrapper.len(),
        wrapper.len() - 13
    );
    assert!(wrapper.len() > 13, "wrapper produced a stream");
    assert!(native.len() > 13, "native produced a stream");

    let options = lzma_rust2::LzmaOptions {
        dict_size: 1 << 23,
        lc: lzma_rust2::LzmaOptions::LC_DEFAULT,
        lp: lzma_rust2::LzmaOptions::LP_DEFAULT,
        pb: lzma_rust2::LzmaOptions::PB_DEFAULT,
        ..lzma_rust2::LzmaOptions::with_preset(6)
    };

    let mut group = c.benchmark_group("encode_native");
    group.throughput(Throughput::Bytes(sample.len() as u64));
    group.bench_function("encode_native_v1", |b| {
        b.iter(|| {
            let out = lazippy::enc::encode_lzma(&sample, 3, 0, 2, 1 << 23).expect("native encode");
            black_box(out.len())
        });
    });
    group.bench_function("encode_native_v1_priced", |b| {
        b.iter(|| {
            let (_props, stream) =
                lazippy::enc::encode_lzma_raw_optimal(&sample, 3, 0, 2, 1 << 23, false, 512)
                    .expect("priced encode");
            black_box(stream.len())
        });
    });
    group.bench_function("encode_rust2", |b| {
        b.iter(|| {
            let mut buf = Vec::new();
            let mut writer = lzma_rust2::LzmaWriter::new_no_header(&mut buf, &options, true)
                .expect("lzma-rust2 writer");
            writer.write_all(&sample).expect("write");
            writer.finish().expect("finish");
            black_box(buf.len())
        });
    });
    // The production entry point (`crate::encode::encode_7z`, now backed by
    // the native range-coder path): the A/B row against `encode_rust2` above
    // is the wrapper→native delta through the real API.
    group.bench_function("encode_7z", |b| {
        b.iter(|| {
            let (props, stream) = lazippy::encode::encode_7z(&sample, 1 << 23).expect("encode_7z");
            black_box((props.len(), stream.len()))
        });
    });
    group.finish();
}

criterion_group!(benches, bench_encode_native);
criterion_main!(benches);
