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

/// The 5 MiB census-shape wall rows: the priced tier (one-shot and the
/// production persistent shape) against the wrapper route at matched
/// settings — the encode-wall A/B the census ratio row rides on. The
/// sample is the `fixtures::mixed` shape (64-byte compressible runs +
/// 32-byte seeded random chunks), the same generator the xzippy census
/// gates use.
fn census_mixed(n: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(n);
    let mut rand_state: u64 = 0xDEAD_BEEF_CAFE_BABE;
    let mut i = 0usize;
    while out.len() < n {
        let run_len = 64.min(n - out.len());
        out.extend(std::iter::repeat_n(
            b'A'.wrapping_add((i & 0x1F) as u8),
            run_len,
        ));
        i += 1;
        if out.len() >= n {
            break;
        }
        let rand_len = 32.min(n - out.len());
        for _ in 0..rand_len {
            rand_state = rand_state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            out.push((rand_state >> 33) as u8);
        }
    }
    out.truncate(n);
    out
}

fn bench_census_5mib(c: &mut Criterion) {
    let sample = census_mixed(5 << 20);

    let props = lazippy::decode::header::Properties {
        lc: 3,
        lp: 0,
        pb: 2,
        dict_size: 1 << 23,
        uncompressed_size: Some(sample.len() as u64),
    };
    let wrapper = lazippy::encode::encode(&sample, props).expect("wrapper encode sample");
    let (_props, priced) =
        lazippy::enc::encode_lzma_raw_optimal(&sample, 3, 0, 2, 1 << 23, false, 512)
            .expect("priced encode sample");
    eprintln!(
        "census_5mib bench: input {} B | priced@512 {} B | wrapper {} B (ratio {:.4})",
        sample.len(),
        priced.len(),
        wrapper.len(),
        priced.len() as f64 / wrapper.len() as f64
    );
    assert!(wrapper.len() > 13 && priced.len() > 13);

    let options = lzma_rust2::LzmaOptions {
        dict_size: 1 << 23,
        lc: lzma_rust2::LzmaOptions::LC_DEFAULT,
        lp: lzma_rust2::LzmaOptions::LP_DEFAULT,
        pb: lzma_rust2::LzmaOptions::PB_DEFAULT,
        ..lzma_rust2::LzmaOptions::with_preset(6)
    };

    // The production persistent shape (xzippy's wire-up): region budgets
    // just under the LZMA2 chunk ceilings, 16 KiB pushes. Region outputs
    // are dropped; the row measures the drive's wall.
    let priced_persistent = || {
        let mut enc = lazippy::enc::StreamingLzmaEncoder::new(3, 0, 2, 1 << 23, 96, 96)
            .expect("encoder")
            .with_optimal_parse(512)
            .with_region_budgets((1 << 21) - 273, (1 << 16) - 26);
        let mut unpacked = 0u64;
        for step in sample.chunks(1 << 14) {
            unpacked += enc
                .push_input(step)
                .iter()
                .map(|s| s.unpacked)
                .sum::<usize>() as u64;
        }
        let (_props, tail) = enc.finish_stream().expect("finish");
        unpacked + tail.iter().map(|s| s.unpacked).sum::<usize>() as u64
    };
    assert_eq!(priced_persistent(), sample.len() as u64);

    let mut group = c.benchmark_group("census_5mib");
    // Criterion's default 100 samples can't fit next to the priced tier's
    // multi-second walls; 10 samples keep each run inside minutes while
    // still separating the bands that gate this experiment (3×+ deltas).
    group.sample_size(10);
    group.throughput(Throughput::Bytes(sample.len() as u64));
    group.bench_function("priced_512", |b| {
        b.iter(|| {
            let (_props, stream) =
                lazippy::enc::encode_lzma_raw_optimal(&sample, 3, 0, 2, 1 << 23, false, 512)
                    .expect("priced encode");
            black_box(stream.len())
        });
    });
    group.bench_function("priced_persistent", |b| {
        b.iter(|| black_box(priced_persistent()));
    });
    group.bench_function("wrapper", |b| {
        b.iter(|| {
            let mut buf = Vec::new();
            let mut writer = lzma_rust2::LzmaWriter::new_no_header(&mut buf, &options, true)
                .expect("lzma-rust2 writer");
            writer.write_all(&sample).expect("write");
            writer.finish().expect("finish");
            black_box(buf.len())
        });
    });
    group.bench_function("native_v1_greedy", |b| {
        b.iter(|| {
            let out = lazippy::enc::encode_lzma(&sample, 3, 0, 2, 1 << 23).expect("native encode");
            black_box(out.len())
        });
    });
    group.finish();
}

criterion_group!(benches, bench_encode_native, bench_census_5mib);
criterion_main!(benches);
