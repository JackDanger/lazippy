//! Seeded encode → decode smoke fuzz for both parse tiers (stable Rust; the
//! family's cargo-fuzz targets live in 7zippy and fuzz the decode side).
//!
//! Each case draws an input shape (small alphabets — deep hash buckets —,
//! word salad, mutated block repeats, runs), a dict (4 KiB-64 KiB, so walks
//! routinely reach the dict-distance edge), a tier (greedy, or priced at a
//! random depth), and a push chunking; the stream must decode byte-exact.
//! `cargo test --release -- --ignored enc_smoke_fuzz` (LAZIPPY_FUZZ_CASES
//! overrides the case count).

use crate::decode;
use crate::enc::StreamingLzmaEncoder;

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn shape(rng: &mut Lcg, len: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(len);
    match rng.below(4) {
        0 => {
            let alpha = 2 + rng.below(6);
            v.extend((0..len).map(|_| rng.below(alpha) as u8));
        }
        1 => {
            const W: [&[u8]; 8] = [
                b"ab ", b"abc ", b"bca ", b"cab ", b"a ", b"aab ", b"bb ", b"c ",
            ];
            while v.len() < len {
                v.extend_from_slice(W[rng.below(8) as usize]);
            }
            v.truncate(len);
        }
        2 => {
            let block = 1 + rng.below(9000) as usize;
            v.extend((0..block.min(len)).map(|_| rng.next() as u8));
            while v.len() < len {
                let start = v.len() - block.min(v.len());
                let take = block.min(len - v.len());
                v.extend_from_within(start..start + take);
                let at = rng.below(v.len() as u64) as usize;
                v[at] ^= 1 + rng.below(255) as u8;
            }
        }
        _ => {
            while v.len() < len {
                let b = rng.next() as u8;
                let run = 1 + rng.below(300) as usize;
                v.extend(std::iter::repeat_n(b, run.min(len - v.len())));
            }
        }
    }
    v
}

#[test]
#[ignore = "smoke fuzz; run with --ignored enc_smoke_fuzz (release profile)"]
fn enc_smoke_fuzz() {
    let cases: u64 = std::env::var("LAZIPPY_FUZZ_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(300);
    for case in 0..cases {
        let mut rng = Lcg(0xC0FF_EE00 ^ case);
        let len = 1 + rng.below(200_000) as usize;
        let input = shape(&mut rng, len);
        let dict = 1u32 << (12 + rng.below(5));
        let priced = rng.below(2) == 1;
        let depth = [0usize, 1, 4, 32, 128][rng.below(5) as usize];
        let chunk = [usize::MAX, 1 + rng.below(70_000) as usize][rng.below(2) as usize];
        let mut enc = StreamingLzmaEncoder::new(3, 0, 2, dict, 96, 48).unwrap();
        if priced {
            enc = enc.with_optimal_parse(depth);
        }
        let mut regions = Vec::new();
        for piece in input.chunks(chunk.min(input.len().max(1))) {
            regions.extend(enc.push_input(piece));
        }
        let (props, tail) = enc.finish_stream().unwrap();
        regions.extend(tail);
        assert_eq!(
            regions.len(),
            1,
            "case {case}: unlimited budgets, one region"
        );
        let mut blob = [0u8; 5];
        blob[0] = props;
        blob[1..5].copy_from_slice(&dict.to_le_bytes());
        let out = decode::decode_7z(&regions[0].packed, &blob, input.len() as u64)
            .unwrap_or_else(|e| panic!("case {case}: decode error {e}"));
        assert!(
            out == input,
            "case {case}: len {len} dict {dict} priced {priced} depth {depth} chunk {chunk}"
        );
    }
}
