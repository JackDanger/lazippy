//! Window differential gate: the output-backed window (`FlatWindow`, the
//! production shape) must decode every input exactly as the ring
//! dictionary (`RingWindow`, the `ring-window` A/B shape) does — the same
//! bytes for valid streams, and the same error (or the same bytes) for
//! corrupted, truncated and garbage ones.
//!
//! Window wrap is the case that matters: the streams use the 4 KiB minimum
//! dictionary over inputs many times larger, so the ring wraps hundreds of
//! times and matches reach right up to the window edge.

use crate::decode::decode_sized_both;
use crate::decode::header::Properties;
use crate::decode::lzma2::{decode_lzma2, decode_lzma2_ring};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

/// Mixed-entropy input: repeated phrases at varying distances (long
/// matches, rep matches, overlapping RLE runs) interleaved with noise.
fn sample(rng: &mut Rng, len: usize) -> Vec<u8> {
    let words: [&[u8]; 6] = [
        b"lazippy ",
        b"window ",
        b"ring-buffer ",
        b"\x00\x00\x00\x00",
        b"abababab",
        b"zz",
    ];
    let mut v = Vec::with_capacity(len);
    while v.len() < len {
        match rng.next() % 5 {
            0 => v.push(rng.next() as u8),
            1 if v.len() > 300 => {
                // A back-reference at up to 6000 bytes (beyond a 4 KiB window
                // sometimes, so the encoder must re-code it).
                let d = 1 + (rng.next() % 6000).min(v.len() as u64 - 1) as usize;
                let n = 2 + (rng.next() % 40) as usize;
                for _ in 0..n {
                    let b = v[v.len() - d];
                    v.push(b);
                }
            }
            2 => {
                let b = rng.next() as u8;
                let n = 1 + (rng.next() % 300) as usize;
                v.extend(std::iter::repeat_n(b, n));
            }
            _ => v.extend_from_slice(words[(rng.next() % 6) as usize]),
        }
    }
    v.truncate(len);
    v
}

fn lzma_body(data: &[u8], dict_size: u32, lc: u8, lp: u8, pb: u8) -> Vec<u8> {
    let props = Properties {
        lc,
        lp,
        pb,
        dict_size,
        uncompressed_size: Some(data.len() as u64),
    };
    let packed = crate::encode::encode(data, props).expect("encode");
    packed[13..].to_vec()
}

fn same<T: PartialEq + std::fmt::Debug>(
    ring: &crate::error::LazippyResult<T>,
    flat: &crate::error::LazippyResult<T>,
    what: &str,
) {
    match (ring, flat) {
        (Ok(a), Ok(b)) => assert!(a == b, "{what}: window shapes decoded different bytes"),
        (Err(a), Err(b)) => assert_eq!(a.to_string(), b.to_string(), "{what}: different errors"),
        (a, b) => panic!(
            "{what}: ring {} vs flat {}",
            if a.is_ok() { "Ok" } else { "Err" },
            if b.is_ok() { "Ok" } else { "Err" }
        ),
    }
}

#[test]
fn window_shapes_decode_identically_lzma() {
    let mut rng = Rng(0xD1CE_F00D_1234_5678);
    let props_sets: [(u8, u8, u8); 4] = [(3, 0, 2), (0, 2, 0), (4, 0, 4), (8, 0, 0)];
    for case in 0..48 {
        let len = match case % 4 {
            0 => (rng.next() % 64) as usize,
            1 => 1 + (rng.next() % 5000) as usize,
            _ => 20_000 + (rng.next() % 60_000) as usize,
        };
        let data = sample(&mut rng, len);
        let (lc, lp, pb) = props_sets[case % 4];
        let dict = if case % 3 == 0 { 1 << 16 } else { 4096 };
        let body = lzma_body(&data, dict, lc, lp, pb);
        let (lc, lp, pb) = (lc as u32, lp as u32, pb as u32);

        // Valid stream: both shapes reproduce the input.
        let (ring, flat) = decode_sized_both(&body, lc, lp, pb, dict, data.len());
        assert_eq!(ring.as_ref().expect("ring decodes"), &data);
        same(&ring, &flat, "valid");

        // Corrupt shapes: byte flips, truncation, wrong declared size.
        for _ in 0..24 {
            let mut bad = body.clone();
            match rng.next() % 3 {
                0 if bad.len() > 6 => {
                    for _ in 0..1 + rng.next() % 4 {
                        let i = 5 + (rng.next() as usize % (bad.len() - 5));
                        bad[i] ^= 1 << (rng.next() % 8);
                    }
                }
                1 => bad.truncate(rng.next() as usize % (bad.len() + 1)),
                _ => {}
            }
            let n = match rng.next() % 3 {
                0 => data.len(),
                1 => data.len() + (rng.next() % 512) as usize,
                _ => data.len().saturating_sub((rng.next() % 512) as usize),
            };
            let (ring, flat) = decode_sized_both(&bad, lc, lp, pb, dict, n);
            same(&ring, &flat, "corrupt");
        }
    }
}

#[test]
fn window_shapes_decode_identically_garbage() {
    // Pure garbage bodies (first byte forced 0) drive the engine into
    // arbitrary distances, including ones past the window.
    let mut rng = Rng(0x0BAD_5EED_0000_0001);
    for _ in 0..4000 {
        let len = 5 + (rng.next() % 200) as usize;
        let mut body: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        body[0] = 0;
        let n = (rng.next() % 20_000) as usize;
        let lc = (rng.next() % 9) as u32;
        let (ring, flat) = decode_sized_both(&body, lc, 0, 2, 4096, n);
        same(&ring, &flat, "garbage");
    }
}

/// Raw LZMA2 chunk stream via the reference writer; `chunk` sets its
/// independent-chunk size (dictionary resets every `chunk` bytes).
fn lzma2_stream(data: &[u8], dict_size: u32, chunk: Option<u64>) -> Vec<u8> {
    use std::io::Write;
    let mut opts = lzma_rust2::Lzma2Options::with_preset(6);
    opts.lzma_options.dict_size = dict_size;
    opts.chunk_size = chunk.and_then(std::num::NonZeroU64::new);
    let mut buf = Vec::new();
    {
        let mut w = lzma_rust2::Lzma2Writer::new(&mut buf, opts);
        w.write_all(data).unwrap();
        w.finish().unwrap();
    }
    buf
}

#[test]
fn window_shapes_decode_identically_lzma2() {
    let mut rng = Rng(0x1A2B_3C4D_5E6F_7081);
    // props byte 0: (2 | 0) << 11 = 4 KiB (the walker's 4096 minimum).
    let props_byte = 0u8;
    assert_eq!(
        crate::decode::lzma2::lzma2_dict_size(props_byte).unwrap(),
        4096
    );
    for case in 0..24 {
        let (na, nb) = (
            1 + (rng.next() % 40_000) as usize,
            1 + (rng.next() % 40_000) as usize,
        );
        let a = sample(&mut rng, na);
        let mut b = sample(&mut rng, nb);
        if case % 2 == 0 {
            // Incompressible tail: the writer emits uncompressed chunks.
            for x in b.iter_mut() {
                *x = rng.next() as u8;
            }
        }
        // Two streams back to back = a mid-stream dictionary reset (the
        // second stream opens with a dict-reset chunk).
        let chunk = (case % 3 == 1).then_some(8192);
        let mut s = lzma2_stream(&a, 4096, chunk);
        assert_eq!(s.pop(), Some(0x00));
        s.extend_from_slice(&lzma2_stream(&b, 4096, chunk));
        let mut whole = a.clone();
        whole.extend_from_slice(&b);

        let ring = decode_lzma2_ring(&s, props_byte, whole.len() as u64);
        let flat = decode_lzma2(&s, props_byte, whole.len() as u64);
        assert_eq!(ring.as_ref().expect("ring lzma2"), &whole);
        same(&ring, &flat, "lzma2 valid");

        for _ in 0..16 {
            let mut bad = s.clone();
            if rng.next().is_multiple_of(2) {
                let i = rng.next() as usize % bad.len();
                bad[i] ^= 1 << (rng.next() % 8);
            } else {
                bad.truncate(rng.next() as usize % bad.len());
            }
            let ring = decode_lzma2_ring(&bad, props_byte, whole.len() as u64);
            let flat = decode_lzma2(&bad, props_byte, whole.len() as u64);
            same(&ring, &flat, "lzma2 corrupt");
        }
    }
}
