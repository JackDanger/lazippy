//! The confidence-audit GRID (`cargo bench --bench competitors --features ffi-anchor`).
//!
//! Lazippy against the audited competitor classes, everything in one
//! process at matched settings (dict 8 MiB, lc3/lp0/pb2):
//!
//! | row id | source | encode params (receipted) |
//! |---|---|---|
//! | ours_greedy | lazippy native | `encode_lzma_raw` (write_end_marker=false) |
//! | ours_priced32 | lazippy native | `encode_lzma_raw_optimal(depth 32)` (the `-mx5`-class twin) |
//! | ours_priced512 | lazippy native | `encode_lzma_raw_optimal(depth 512)` (the census pin) |
//! | sevenzip_sdk_c25 | 7-Zip 25.01 C legs | `LzmaEncode`, level 5, caller's dict, 3/0/2 |
//! | sevenzip_sdk_c26 | 7-Zip 26.06 C legs | `LzmaEncode`, level 5, caller's dict, 3/0/2 (pin-skew leg) |
//! | p7zip_c1602 | p7zip 16.02 C legs | `LzmaEncode`, level 5, caller's dict, 3/0/2 |
//! | liblzma_xz56 | xz 5.6.4 liblzma | `lzma_raw_encoder` LZMA1 preset 6, dict/props overridden |
//! | liblzma_xz58 | xz 5.8.5 liblzma | `lzma_raw_encoder` LZMA1 preset 6, dict/props overridden (pin-skew leg) |
//! | lzma_rs030 | lzma-rs 0.3.0 | its fixed encoder (no tunables this release) |
//! | lzma_rust216 | lzma-rust2 0.16.5 | `LzmaOptions` preset 6 + matched dict |
//!
//! Decode direction: every competitor decodes the SAME lazippy-written
//! `.lzma` (marker-less sized, props 93, dict 8 MiB); decode has no tuning
//! knobs — the props travel in the stream's header. The adversarial
//! inventory leg `lzma_turbo012` (post-audit crates.io crate porting the
//! 7-Zip decode loop) decodes the same streams through its own
//! streaming `.lzma` reader.
//!
//! `LAZIPPY_AUDIT_BYTES_ONLY=1` skips criterion and prints, per shape and
//! engine: one untimed encode (body size + FNV-1a digest + round-trip
//! identity through lazippy's own decoder) and one untimed decode of
//! lazippy's stream (identity receipt).

use std::io::{BufReader, Cursor, Read, Write};
use std::time::Duration;

use criterion::{criterion_group, criterion_main, Criterion, Throughput};

const DICT: u32 = 1 << 23;

/// The standing decode-bench sample (benches/decode.rs's generator,
/// verbatim): text-like repetition + fixed-sequence random blocks.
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

/// 2 MiB slice of a Silesia member from the box corpora (the standing
/// receipt family's shapes: `dickens` = text, `sao` = floating-point).
fn silesia_slice(file: &str, len: usize) -> Vec<u8> {
    let dir = std::env::var("LAZIPPY_AUDIT_CORPORA")
        .unwrap_or_else(|_| "/tmp/7zippy-corpora/silesia".to_string());
    let path = format!("{dir}/{file}");
    match std::fs::read(&path) {
        Ok(data) => data[..len.min(data.len())].to_vec(),
        Err(e) => panic!("corpus {path} unreadable ({e}); set LAZIPPY_AUDIT_CORPORA"),
    }
}

fn props5(dict: u32) -> [u8; 5] {
    let mut v = [0u8; 5];
    v[0] = 93; // lc3/lp0/pb2
    v[1..5].copy_from_slice(&dict.to_le_bytes());
    v
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn shapes() -> Vec<(&'static str, Vec<u8>)> {
    // The audit's three shapes; `LAZIPPY_AUDIT_SHAPES` (comma list) trims
    // the run to a subset when the bench box is shared.
    let wanted: Vec<String> = std::env::var("LAZIPPY_AUDIT_SHAPES")
        .map(|v| v.split(',').map(|s| s.trim().to_string()).collect())
        .unwrap_or_default();
    let all: Vec<(&'static str, Vec<u8>)> = vec![
        ("mixed", bench_sample()),
        ("text", silesia_slice("dickens", 2 << 20)),
        ("fp", silesia_slice("sao", 2 << 20)),
    ];
    if wanted.is_empty() {
        all
    } else {
        all.into_iter()
            .filter(|(name, _)| wanted.iter().any(|w| w == name))
            .collect()
    }
}

const ENGINES: [&str; 13] = [
    "ours_greedy",
    "ours_priced32",
    "ours_priced512",
    "sevenzip_sdk_c25",
    "sevenzip_sdk_c26",
    "sevenzip_sdk_c25_fb64",
    "sevenzip_sdk_c26_fb64",
    "p7zip_c1602",
    "liblzma_xz56",
    "liblzma_xz58",
    "lzma_rs030",
    "lzma_rust216",
    "lzma_rust226",
];

/// One untimed encode for `engine` at the matched settings; returns
/// `(props5, body)` (body = the bytes a size receipt counts; headers are
/// excluded uniformly).
fn encode_one(engine: &str, input: &[u8]) -> (Vec<u8>, Vec<u8>) {
    match engine {
        "ours_greedy" => lazippy::enc::encode_lzma_raw(input, 3, 0, 2, DICT, false)
            .map(|(_, s)| (audit_props5(), s))
            .expect("ours greedy encode"),
        "ours_priced32" => lazippy::enc::encode_lzma_raw_optimal(input, 3, 0, 2, DICT, false, 32)
            .map(|(_, s)| (audit_props5(), s))
            .expect("ours priced32 encode"),
        "ours_priced512" => lazippy::enc::encode_lzma_raw_optimal(input, 3, 0, 2, DICT, false, 512)
            .map(|(_, s)| (audit_props5(), s))
            .expect("ours priced512 encode"),
        "sevenzip_sdk_c25" => {
            lazippy::ffi_anchor::sevenzip_encode(input, DICT).expect("7zip encode")
        }
        "sevenzip_sdk_c25_fb64" => {
            lazippy::ffi_anchor::sevenzip_encode_fb(input, DICT, 64).expect("7zip fb64 encode")
        }
        "sevenzip_sdk_c26" => {
            lazippy::ffi_anchor::sevenzip26_encode(input, DICT).expect("7zip26 encode")
        }
        "sevenzip_sdk_c26_fb64" => {
            lazippy::ffi_anchor::sevenzip26_encode_fb(input, DICT, 64).expect("7zip26 fb64 encode")
        }
        "p7zip_c1602" => lazippy::ffi_anchor::p7zip_encode(input, DICT).expect("p7zip encode"),
        "liblzma_xz56" => lazippy::ffi_anchor::liblzma_encode(input, DICT).expect("liblzma encode"),
        "liblzma_xz58" => {
            lazippy::ffi_anchor::liblzma58_encode(input, DICT).expect("liblzma58 encode")
        }
        "lzma_rs030" => {
            let mut out = Vec::new();
            lzma_rs::lzma_compress_with_options(
                &mut BufReader::new(Cursor::new(input)),
                &mut out,
                &lzma_rs::compress::Options {
                    unpacked_size: lzma_rs::compress::UnpackedSize::WriteToHeader(Some(
                        input.len() as u64,
                    )),
                },
            )
            .expect("lzma-rs encode");
            (props5(DICT).to_vec(), out.split_off(13))
        }
        "lzma_rust216" => {
            let options = lzma_rust2::LzmaOptions {
                dict_size: DICT,
                ..lzma_rust2::LzmaOptions::with_preset(6)
            };
            let mut buf = Vec::new();
            {
                let mut writer = lzma_rust2::LzmaWriter::new_no_header(&mut buf, &options, false)
                    .expect("lzma-rust2 writer");
                writer.write_all(input).expect("lzma-rust2 write");
                writer.finish().expect("lzma-rust2 finish");
            }
            (props5(DICT).to_vec(), buf)
        }
        "lzma_rust226" => {
            let options = lzma_rust2_26::LzmaOptions {
                dict_size: DICT,
                ..lzma_rust2_26::LzmaOptions::with_preset(6)
            };
            let mut buf = Vec::new();
            {
                let mut writer =
                    lzma_rust2_26::LzmaWriter::new_no_header(&mut buf, &options, false)
                        .expect("lzma-rust2-26 writer");
                writer.write_all(input).expect("lzma-rust2-26 write");
                writer.finish().expect("lzma-rust2-26 finish");
            }
            (props5(DICT).to_vec(), buf)
        }
        other => panic!("unknown engine {other}"),
    }
}

/// One untimed decode for `engine` of a lazippy-written raw stream.
fn decode_one(engine: &str, stream: &[u8], props: &[u8], out_len: usize) -> Vec<u8> {
    match engine {
        "ours_native" => {
            lazippy::decode::decode_7z(stream, props, out_len as u64).expect("ours decode")
        }
        "sevenzip_sdk_c25" => {
            lazippy::ffi_anchor::sevenzip_decode(stream, props, out_len).expect("7zip decode")
        }
        "sevenzip_sdk_c26" => {
            lazippy::ffi_anchor::sevenzip26_decode(stream, props, out_len).expect("7zip26 decode")
        }
        "p7zip_c1602" => {
            lazippy::ffi_anchor::p7zip_decode(stream, props, out_len).expect("p7zip decode")
        }
        "liblzma_xz56" => {
            lazippy::ffi_anchor::liblzma_decode(stream, props, out_len).expect("liblzma decode")
        }
        "liblzma_xz58" => {
            lazippy::ffi_anchor::liblzma58_decode(stream, props, out_len).expect("liblzma58 decode")
        }
        "lzma_turbo012" => {
            // The .lzma-Alone header shape its streaming reader wants:
            // the audit's 5-byte props + 8-byte LE unpacked size + body.
            let mut full = Vec::with_capacity(13 + stream.len());
            full.extend_from_slice(props);
            full.extend_from_slice(&(out_len as u64).to_le_bytes());
            full.extend_from_slice(stream);
            let mut out: Vec<u8> = Vec::with_capacity(out_len);
            lzma_turbo::LzmaReader::new(Cursor::new(&full))
                .expect("lzma-turbo reader")
                .read_to_end(&mut out)
                .expect("lzma-turbo read");
            out
        }
        "lzma_rust017" => {
            // dyz1990's lzma-rust 0.1.7: raw-LZMA reader over the audit's
            // props/size/body exactly like the lzma-rust2 rows.
            let mut reader = lzma_rust::LZMAReader::new_with_props(
                Cursor::new(stream),
                out_len as u64,
                props[0],
                u32::from_le_bytes([props[1], props[2], props[3], props[4]]),
                None,
            )
            .expect("lzma-rust reader");
            let mut out = Vec::with_capacity(out_len);
            reader.read_to_end(&mut out).expect("lzma-rust read");
            out
        }
        "omnizip_lzma021" => {
            // omnizip-lzma 0.21.118: the .lzma-Alone one-shot entry (its
            // only wired decode surface), full 13-byte header + body.
            let mut full = Vec::with_capacity(13 + stream.len());
            full.extend_from_slice(props);
            full.extend_from_slice(&(out_len as u64).to_le_bytes());
            full.extend_from_slice(stream);
            omnizip_lzma::lzma_alone_decompress(&full).expect("omnizip decode")
        }
        "lzma_rs030" => {
            let mut full = Vec::with_capacity(13 + stream.len());
            full.extend_from_slice(props);
            full.extend_from_slice(&(out_len as u64).to_le_bytes());
            full.extend_from_slice(stream);
            let mut input = BufReader::new(Cursor::new(&full[..]));
            let mut out: Vec<u8> = Vec::with_capacity(out_len);
            lzma_rs::lzma_decompress(&mut input, &mut out).expect("lzma-rs decode");
            out
        }
        "lzma_rust216" => {
            let mut reader = lzma_rust2::LzmaReader::new_with_props(
                stream,
                out_len as u64,
                props[0],
                u32::from_le_bytes([props[1], props[2], props[3], props[4]]),
                None,
            )
            .expect("lzma-rust2 reader");
            let mut out = Vec::with_capacity(out_len);
            reader.read_to_end(&mut out).expect("lzma-rust2 read");
            out
        }
        "lzma_rust226" => {
            let mut reader = lzma_rust2_26::LzmaReader::new_with_props(
                stream,
                out_len as u64,
                props[0],
                u32::from_le_bytes([props[1], props[2], props[3], props[4]]),
                None,
            )
            .expect("lzma-rust2-26 reader");
            let mut out = Vec::with_capacity(out_len);
            reader.read_to_end(&mut out).expect("lzma-rust2-26 read");
            out
        }
        other => panic!("unknown engine {other}"),
    }
}

/// The 5-byte 7z props blob the rows share (93 = lc3/lp0/pb2, dict LE).
fn audit_props5() -> Vec<u8> {
    let mut v = [0u8; 5];
    v[0] = 93;
    v[1..5].copy_from_slice(&DICT.to_le_bytes());
    v.to_vec()
}

const DECODE_ROWS: [&str; 12] = [
    "ours_native",
    "sevenzip_sdk_c25",
    "sevenzip_sdk_c26",
    "p7zip_c1602",
    "liblzma_xz56",
    "liblzma_xz58",
    "lzma_rs030",
    "lzma_rust216",
    "lzma_rust226",
    "lzma_turbo012",
    "lzma_rust017",
    "omnizip_lzma021",
];

/// Marker-less sized sources (the C SDKs' one-call shape) terminate on the
/// exact size, so only the engines that do not require the end-of-stream
/// marker can sit in a cross-source decode row — the standing
/// liblzma-terminates-on-EOPM receipt. lzma-rust 0.1.7's reader carries
/// the exactly-known `uncomp_size`, and lzma-turbo's/omnizip's `.lzma`
/// headers carry the same size field, so both shapes are exact-sized for
/// them; the canonical source (ours) carries the marker for the raw-API
/// engines.
const CROSS_DECODE_ROWS: [&str; 7] = [
    "ours_native",
    "sevenzip_sdk_c25",
    "sevenzip_sdk_c26",
    "p7zip_c1602",
    "lzma_turbo012",
    "lzma_rust017",
    "omnizip_lzma021",
];

/// The comparison-validity decode leg (`LAZIPPY_AUDIT_DECODE_SOURCE`):
/// `ours` (the canonical marker'd GRID source, default), or a competitor's
/// own encoder (`sevenzip25` / `sevenzip26` / `p7zip`), so the flagged
/// rows can also be timed over a stream we did not write.
fn cross_decode_source(input: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let kind = std::env::var("LAZIPPY_AUDIT_DECODE_SOURCE").unwrap_or_default();
    match kind.as_str() {
        "" | "ours" => {
            let (_, stream) = lazippy::enc::encode_lzma_raw(input, 3, 0, 2, DICT, true)
                .expect("ours decode-source stream");
            (audit_props5(), stream)
        }
        "sevenzip25" => {
            let (props, body) =
                lazippy::ffi_anchor::sevenzip_encode(input, DICT).expect("7zip25 source");
            (props, body)
        }
        "sevenzip26" => {
            let (props, body) =
                lazippy::ffi_anchor::sevenzip26_encode(input, DICT).expect("7zip26 source");
            (props, body)
        }
        "p7zip" => {
            let (props, body) =
                lazippy::ffi_anchor::p7zip_encode(input, DICT).expect("p7zip source");
            (props, body)
        }
        other => panic!("unknown LAZIPPY_AUDIT_DECODE_SOURCE {other}"),
    }
}

// ---- the bytes receipt mode ---------------------------------------------

fn bytes_mode() {
    for (shape, input) in shapes() {
        println!("== bytes/{shape} ({} B in, dict {DICT})", input.len());
        let (source_byte, source_stream) =
            lazippy::enc::encode_lzma_raw(&input, 3, 0, 2, DICT, true)
                .expect("decode-source stream");
        debug_assert_eq!(source_byte, 93, "props byte stays 93 for lc3/lp0/pb2");
        let source_props = audit_props5();
        for engine in DECODE_ROWS {
            let out = decode_one(engine, &source_stream, &source_props, input.len());
            assert_eq!(out, input, "{engine} decodes lazippy's stream");
            println!(
                "decode {shape:6} {engine:16} fnv {:016x}  identity ok",
                fnv1a(&out)
            );
        }
        for engine in ENGINES {
            let (props, stream) = encode_one(engine, &input);
            let ours_view = lazippy::decode::decode_7z(&stream, &props, input.len() as u64)
                .map(|out| out == input);
            let rt = match ours_view {
                Ok(true) => "RT ok",
                Ok(false) => "RT MISMATCH",
                Err(e) => return eprintln!("RT FAIL {engine}: {e}"),
            };
            println!(
                "encode {shape:6} {engine:16} {:12} bytes  fnv {:016x}  {rt}",
                stream.len(),
                fnv1a(&stream)
            );
        }
    }
}

// ---- criterion ------------------------------------------------------------

/// Scale factor for the criterion measurement windows: the audit's official
/// receipt family runs 10-sample full windows; the runner-side short grids
/// ask for 5 (`LAZIPPY_AUDIT_REPS=5`) — criterion floors `sample_size` at
/// 10, so the knob shortens the measurement windows instead and the rows
/// still carry the 10-sample medians.
fn window_secs(base: u64) -> f64 {
    let reps: f64 = std::env::var("LAZIPPY_AUDIT_REPS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10.0);
    base as f64 * (reps / 10.0).max(0.2)
}

fn bench_grid(c: &mut Criterion) {
    if std::env::var_os("LAZIPPY_AUDIT_BYTES_ONLY").is_some() {
        bytes_mode();
        return;
    }
    let cross_source = matches!(
        std::env::var("LAZIPPY_AUDIT_DECODE_SOURCE")
            .unwrap_or_default()
            .as_str(),
        "sevenzip25" | "sevenzip26" | "p7zip"
    );
    let decode_rows: &[&str] = if cross_source {
        &CROSS_DECODE_ROWS
    } else {
        &DECODE_ROWS
    };
    for (shape, input) in shapes() {
        let out_len = input.len();
        let (source_props, source_stream) = cross_decode_source(&input);

        let mut d = c.benchmark_group(format!("decode/{shape}"));
        d.throughput(Throughput::Bytes(out_len as u64));
        d.sample_size(10);
        d.measurement_time(Duration::from_secs_f64(window_secs(5)));
        for &engine in decode_rows {
            let source = source_stream.clone();
            let props = source_props.clone();
            d.bench_function(engine, |b| {
                b.iter(|| std::hint::black_box(decode_one(engine, &source, &props, out_len)))
            });
        }
        d.finish();

        // Cross-source windows bench the decode leg only (the source is
        // the other engine's own encode; the encode group reruns in the
        // canonical windows).
        if !cross_source {
            let mut e = c.benchmark_group(format!("encode/{shape}"));
            e.throughput(Throughput::Bytes(input.len() as u64));
            e.sample_size(10);
            e.measurement_time(Duration::from_secs_f64(window_secs(8)));
            for engine in ENGINES {
                let input = input.clone();
                e.bench_function(engine, |b| {
                    b.iter(|| {
                        let (_, s) = encode_one(engine, &input);
                        std::hint::black_box(s)
                    })
                });
            }
            e.finish();
        }
    }
}

criterion_group!(benches, bench_grid);
criterion_main!(benches);
