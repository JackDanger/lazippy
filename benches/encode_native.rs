use std::hint::black_box;
use std::io::Write;

use criterion::{Criterion, Throughput};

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

// The depth sweep's mixed-shape generator AND wall anchors: the group
// below is the h2-priced-wall D3 bench (priced_512 pin, persistent
// production shape, wrapper control, greedy reference) ported verbatim —
// its rows are the pinned references the sweep pairs against, in this
// same build/window.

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

// ── Depth sweep (`exp/depth-sweep-census`) ───────────────────────────────
//
// The priced (optimal-parse) tier's wall-vs-ratio trade at explicit
// `with_optimal_parse(depth)` chain depths: is there a depth whose wall
// stays cheap enough (≤2× the wrapper route's) while its ratio penalty
// holds ≤1% on BOTH census shapes? Wall rows ride criterion at the same
// regime as the `census_5mib` group above; the depth-512 pinned reference
// and the mixed-shape wrapper control ride that group's rows in this same
// invocation/build/window. Byte rows print in the `LAZIPPY_BYTES_ONLY=1`
// mode (see `bytes_report`), one untimed encode per row.

/// Real-text sweep shape: the staged dickens census member, first `n`
/// bytes — the same slice the xzippy census gates use. `None` when the
/// corpora are not staged on this box; the text sweep skips quietly, like
/// those gates.
fn dickens_slice(n: usize) -> Option<Vec<u8>> {
    let path = std::path::Path::new("/tmp/7zippy-corpora/silesia/dickens");
    if !path.exists() {
        eprintln!("[skip] {path:?} is not staged on this box");
        return None;
    }
    let staged = std::fs::read(path).expect("read the staged dickens member");
    Some(staged.iter().take(n).copied().collect())
}

/// Mirror of xzippy's `tests::fixtures::random_seeded` (lazippy's own
/// fixtures module is private to the crate).
fn random_seeded(n: usize) -> Vec<u8> {
    let mut state: u64 = 42;
    (0..n)
        .map(|_| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) as u8
        })
        .collect()
}

/// Depths swept; 512 is the route's pinned reference (xzippy's
/// `PRICED_PARSE_DEPTH`).
const SWEEP_DEPTHS: [usize; 5] = [8, 16, 32, 64, 512];

fn bench_depth_sweep(c: &mut Criterion) {
    // Mixed shape: wall rows for depths {8,16,32,64} one-shot and in the
    // production persistent shape (xzippy's budgets + 16 KiB pushes). The
    // depth-512 one-shot/persistent pins and the wrapper control ride the
    // `census_5mib` group above.
    let sample = census_mixed(5 << 20);
    let mut group = c.benchmark_group("depth_sweep_5mib");
    group.sample_size(10);
    group.throughput(Throughput::Bytes(sample.len() as u64));
    for depth in [8usize, 16, 32, 64] {
        group.bench_function(format!("priced_d{depth}"), |b| {
            b.iter(|| {
                let (_props, stream) =
                    lazippy::enc::encode_lzma_raw_optimal(&sample, 3, 0, 2, 1 << 23, false, depth)
                        .expect("priced encode");
                black_box(stream.len())
            });
        });
    }
    let persistent_at = |depth: usize| -> u64 {
        let mut enc = lazippy::enc::StreamingLzmaEncoder::new(3, 0, 2, 1 << 23, 96, 96)
            .expect("encoder")
            .with_optimal_parse(depth)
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
    for depth in [8usize, 16, 32, 64] {
        group.bench_function(format!("priced_persistent_d{depth}"), |b| {
            b.iter(|| black_box(persistent_at(depth)))
        });
    }
    group.finish();

    // Real-text shape (staged dickens, 5 MiB): one-shot rows for every
    // swept depth including the pinned 512, plus this shape's wrapper
    // control and greedy reference at matched options.
    let Some(text) = dickens_slice(5 << 20) else {
        return;
    };
    let options = lzma_rust2::LzmaOptions {
        dict_size: 1 << 23,
        lc: lzma_rust2::LzmaOptions::LC_DEFAULT,
        lp: lzma_rust2::LzmaOptions::LP_DEFAULT,
        pb: lzma_rust2::LzmaOptions::PB_DEFAULT,
        ..lzma_rust2::LzmaOptions::with_preset(6)
    };
    let mut group = c.benchmark_group("depth_sweep_text_5mib");
    group.sample_size(10);
    group.throughput(Throughput::Bytes(text.len() as u64));
    for depth in SWEEP_DEPTHS {
        group.bench_function(format!("priced_text_d{depth}"), |b| {
            b.iter(|| {
                let (_props, stream) =
                    lazippy::enc::encode_lzma_raw_optimal(&text, 3, 0, 2, 1 << 23, false, depth)
                        .expect("priced encode");
                black_box(stream.len())
            });
        });
    }
    group.bench_function("wrapper_text", |b| {
        b.iter(|| {
            let mut buf = Vec::new();
            let mut writer = lzma_rust2::LzmaWriter::new_no_header(&mut buf, &options, true)
                .expect("lzma-rust2 writer");
            writer.write_all(&text).expect("write");
            writer.finish().expect("finish");
            black_box(buf.len())
        });
    });
    group.bench_function("native_v1_greedy_text", |b| {
        b.iter(|| {
            let out = lazippy::enc::encode_lzma(&text, 3, 0, 2, 1 << 23).expect("native encode");
            black_box(out.len())
        });
    });
    group.finish();
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        h ^= byte as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

fn wrapper_lzma1_stream(input: &[u8], dict: u32) -> Vec<u8> {
    let options = lzma_rust2::LzmaOptions {
        dict_size: dict,
        ..lzma_rust2::LzmaOptions::with_preset(6)
    };
    let mut buf = Vec::new();
    let mut writer =
        lzma_rust2::LzmaWriter::new_no_header(&mut buf, &options, true).expect("lzma-rust2 writer");
    writer.write_all(input).expect("write");
    writer.finish().expect("finish");
    buf
}

/// The census gates' wrapper denominator: `Lzma2Writer` at preset 6 + dict
/// (xzippy's `ratio` harness, mirrored).
fn wrapper_lzma2_size(input: &[u8], dict: u32) -> usize {
    let mut opts = lzma_rust2::Lzma2Options::with_preset(6);
    opts.lzma_options.dict_size = dict;
    let mut compressed = Vec::new();
    let mut writer = lzma_rust2::Lzma2Writer::new(&mut compressed, opts);
    writer.write_all(input).expect("write");
    writer.finish().expect("finish");
    compressed.len()
}

fn priced_oneshot_stream(input: &[u8], dict: u32, depth: usize) -> Vec<u8> {
    lazippy::enc::encode_lzma_raw_optimal(input, 3, 0, 2, dict, false, depth)
        .expect("priced encode")
        .1
}

/// The persistent production shape (xzippy's budgets + 16 KiB pushes),
/// returning the concatenated packed sub-streams — the LZMA1 chunk carry
/// the LZMA2 layer would frame.
fn priced_persistent_stream(input: &[u8], dict: u32, depth: usize) -> Vec<u8> {
    let mut enc = lazippy::enc::StreamingLzmaEncoder::new(3, 0, 2, dict, 96, 96)
        .expect("encoder")
        .with_optimal_parse(depth)
        .with_region_budgets((1 << 21) - 273, (1 << 16) - 26);
    let mut packed = Vec::new();
    for step in input.chunks(1 << 14) {
        for sub in enc.push_input(step) {
            packed.extend_from_slice(&sub.packed);
        }
    }
    let (_props, tail) = enc.finish_stream().expect("finish");
    for sub in tail {
        packed.extend_from_slice(&sub.packed);
    }
    packed
}

/// The xzippy census band constants this sweep maps depths against (see
/// lazippier's `src/tests/native_encode.rs` `priced_route` module and
/// `src/tests/native_persistent.rs` `ratio` module + the dickens gate;
/// their denominators are `Lzma2Writer` sizes).
const BAND_MIXED_2MIB: f64 = 1.02;
const BAND_DICKENS_5MIB: f64 = 1.05;
const BAND_DICKENS_TEXT_600K: f64 = 1.02;
const BAND_TEXT_600KIB: f64 = 1.30;
const BAND_ZEROS_5MIB: f64 = 1.40;
const BAND_RANDOM_64KIB: f64 = 1.02;
/// The priced-route parse pin: the routed stream must sit ≥1.2% under the
/// greedy tier on the census text slice (pin ≤ 0.988× of greedy).
const PIN_PRICED_OVER_GREEDY: f64 = 0.988;

fn print_sweep_priced_rows(
    shape: &str,
    input: &[u8],
    dict: u32,
    w1: usize,
    w2: usize,
    band: Option<f64>,
    depths: &[usize],
) {
    for &depth in depths {
        let oneshot = priced_oneshot_stream(input, dict, depth);
        let persistent = priced_persistent_stream(input, dict, depth);
        eprintln!(
            "BYTES shape {} route priced_oneshot depth {} dict {} len {} fnv {:016x} ratio_lzma1 {:.4} ratio_lzma2 {:.4}{}",
            shape,
            depth,
            dict,
            oneshot.len(),
            fnv1a(&oneshot),
            oneshot.len() as f64 / w1 as f64,
            oneshot.len() as f64 / w2 as f64,
            match band {
                Some(band) => format!(
                    " band {:.2} pass {}",
                    band,
                    if oneshot.len() as f64 / w2 as f64 <= band { "yes" } else { "NO" }
                ),
                None => String::new(),
            }
        );
        eprintln!(
            "BYTES shape {} route priced_persistent depth {} dict {} len {} fnv {:016x} ratio_lzma1 {:.4} ratio_lzma2 {:.4}{}",
            shape,
            depth,
            dict,
            persistent.len(),
            fnv1a(&persistent),
            persistent.len() as f64 / w1 as f64,
            persistent.len() as f64 / w2 as f64,
            match band {
                Some(band) => format!(
                    " band {:.2} pass {}",
                    band,
                    if persistent.len() as f64 / w2 as f64 <= band { "yes" } else { "NO" }
                ),
                None => String::new(),
            }
        );
    }
}

fn print_gate_rows(shape: &str, input: &[u8], dict: u32, band: f64, greedy_pin: Option<usize>) {
    let w2 = wrapper_lzma2_size(input, dict);
    eprintln!(
        "BYTES cell {} route wrapper_lzma2 dict {} len {}",
        shape, dict, w2
    );
    for &depth in &SWEEP_DEPTHS {
        for (route, stream) in [
            ("priced_oneshot", priced_oneshot_stream(input, dict, depth)),
            (
                "priced_persistent",
                priced_persistent_stream(input, dict, depth),
            ),
        ] {
            let ratio = stream.len() as f64 / w2 as f64;
            eprintln!(
                "BYTES cell {} route {} depth {} dict {} len {} fnv {:016x} ratio {:.4} band {:.2} pass {}{}",
                shape,
                route,
                depth,
                dict,
                stream.len(),
                fnv1a(&stream),
                ratio,
                band,
                if ratio <= band { "yes" } else { "NO" },
                match greedy_pin {
                    Some(greedy) => format!(
                        " vs_greedy {:.4} pin {}",
                        stream.len() as f64 / greedy as f64,
                        if stream.len() as f64 / greedy as f64 <= PIN_PRICED_OVER_GREEDY {
                            "PASS"
                        } else {
                            "FAIL"
                        }
                    ),
                    None => String::new(),
                }
            );
        }
    }
}

/// `LAZIPPY_BYTES_ONLY=1`: one untimed encode per row — sizes, FNV-1a
/// digests, and ratios vs the wrapper's stream at matched settings, so the
/// sweep's ratio half never pays timed iterates at the pinned depth. Runs
/// instead of criterion (the binary exits before `Criterion` is built).
/// `LAZIPPY_EXTRA_DEPTHS=96,128,192,256` swaps the sweep shapes' depth
/// list for intermediate depths (attacks unmeasured region of the curve;
/// gate cells then run at the default list, so pass this flag only for the
/// intermediate-depth pass).
fn bytes_report() {
    let extra: Option<Vec<usize>> = std::env::var("LAZIPPY_EXTRA_DEPTHS").ok().map(|spec| {
        spec.split(',')
            .map(|d| d.trim().parse::<usize>().expect("parse depth"))
            .collect()
    });
    let sweep_depths: Vec<usize> = match &extra {
        Some(list) => list.clone(),
        None => SWEEP_DEPTHS.to_vec(),
    };
    let run_gates = extra.is_none();
    // Sweep shapes: mixed 5 MiB (census-mixed generator) and the staged
    // dickens 5 MiB slice. Wrapper denominators printed first: the LZMA1
    // no-header stream at matched options (the wall bench's control) and
    // the census gates' LZMA2 stream.
    let mixed = census_mixed(5 << 20);
    let mixed_w1 = wrapper_lzma1_stream(&mixed, 1 << 23);
    let mixed_w2 = wrapper_lzma2_size(&mixed, 1 << 23);
    let greedy = lazippy::enc::encode_lzma(&mixed, 3, 0, 2, 1 << 23).expect("greedy encode");
    eprintln!(
        "BYTES shape mixed_5mib route wrapper_lzma1 dict {} len {} fnv {:016x}",
        1 << 23,
        mixed_w1.len(),
        fnv1a(&mixed_w1)
    );
    eprintln!(
        "BYTES shape mixed_5mib route wrapper_lzma2 dict {} len {}",
        1 << 23,
        mixed_w2
    );
    eprintln!(
        "BYTES shape mixed_5mib route greedy dict {} len {} fnv_nohdr {:016x}",
        1 << 23,
        greedy.len(),
        fnv1a(&greedy[13..])
    );
    print_sweep_priced_rows(
        "mixed_5mib",
        &mixed,
        1 << 23,
        mixed_w1.len(),
        mixed_w2,
        None,
        &sweep_depths,
    );

    if let Some(text) = dickens_slice(5 << 20) {
        let w1 = wrapper_lzma1_stream(&text, 1 << 23);
        let w2 = wrapper_lzma2_size(&text, 1 << 23);
        let greedy = lazippy::enc::encode_lzma(&text, 3, 0, 2, 1 << 23).expect("greedy encode");
        eprintln!(
            "BYTES shape dickens_5mib route wrapper_lzma1 dict {} len {} fnv {:016x}",
            1 << 23,
            w1.len(),
            fnv1a(&w1)
        );
        eprintln!(
            "BYTES shape dickens_5mib route wrapper_lzma2 dict {} len {}",
            1 << 23,
            w2
        );
        eprintln!(
            "BYTES shape dickens_5mib route greedy dict {} len {} fnv_nohdr {:016x} ratio_vs_lzma2 {:.4}",
            1 << 23,
            greedy.len(),
            fnv1a(&greedy[13..]),
            greedy.len() as f64 / w2 as f64
        );
        print_sweep_priced_rows(
            "dickens_5mib",
            &text,
            1 << 23,
            w1.len(),
            w2,
            Some(BAND_DICKENS_5MIB),
            &sweep_depths,
        );
    }

    if !run_gates {
        return;
    }

    // The census gate cells at their exact gated shapes/dicts (lazippier's
    // test bands): the gated route is the persistent wire-up, so both the
    // one-shot and the persistent shape are printed.
    print_gate_rows(
        "mixed_2mib",
        &census_mixed(2 << 20),
        1 << 23,
        BAND_MIXED_2MIB,
        None,
    );
    print_gate_rows(
        "zeros_5mib",
        &vec![0u8; 5 << 20],
        1 << 23,
        BAND_ZEROS_5MIB,
        None,
    );
    print_gate_rows(
        "random_64kib",
        &random_seeded(64 * 1024),
        1 << 23,
        BAND_RANDOM_64KIB,
        None,
    );
    print_gate_rows(
        "text_600kib",
        &b"the quick brown fox jumps over the lazy dog. ".repeat(14_000),
        1 << 23,
        BAND_TEXT_600KIB,
        None,
    );
    // The 600 KiB dickens slice's gates ride the census's 1 MiB dict
    // (`CENSUS_DICT_SIZE`): the 1.02 wrapper band (floor 1.03) and the
    // priced-vs-greedy parse pin (≤ 0.988 of `encode_lzma_raw` at the
    // same dict).
    if let Some(text600) = dickens_slice(600 * 1024) {
        let greedy1m =
            lazippy::enc::encode_lzma(&text600, 3, 0, 2, 1 << 20).expect("greedy encode");
        eprintln!(
            "BYTES cell dickens_text_600k route greedy(dict_1mib) dict {} len {}",
            1 << 20,
            greedy1m.len()
        );
        print_gate_rows(
            "dickens_text_600k",
            &text600,
            1 << 20,
            BAND_DICKENS_TEXT_600K,
            Some(greedy1m.len()),
        );
    }
}

fn main() {
    if std::env::var_os("LAZIPPY_BYTES_ONLY").is_some() {
        bytes_report();
        return;
    }
    let mut c = criterion::Criterion::default().configure_from_args();
    bench_encode_native(&mut c);
    bench_census_5mib(&mut c);
    bench_depth_sweep(&mut c);
    c.final_summary();
}

// `main` above is hand-installed (not `criterion_main!`): the same bench
// binary doubles as the `LAZIPPY_BYTES_ONLY` gauge runner; it configures
// Criterion from args, calls `final_summary()`, and does NOT need a second
// criterion_group! registration (c.f. criterion_group! with an empty list
// would not register the groups the main() loop drives manually).
