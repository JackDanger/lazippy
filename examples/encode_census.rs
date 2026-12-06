//! Encode census: per-member wall + packed size of the production
//! `encode::encode_7z` route (and, with `--priced <depth>`, the opt-in
//! optimal-parse tier), median-of-N, at a fixed dict size.
//!
//! ```text
//! cargo run --release --example encode_census -- [--dict 1m] [--reps 2] \
//!     [--priced 0] [--bench-sample] [--write-lzma DIR] FILE...
//! ```
//!
//! `--write-lzma DIR` also writes each member's stream as `DIR/<name>.lzma`
//! (13-byte header, props 93, the census dict) for the `7zz e -so`
//! round-trip.
//!
//! One TSV row per member: `name unpacked packed wall_ms mib_s`. The 7zz
//! side of the census is driven from the shell (`7zz a -t7z -m0=lzma
//! -md=1m -mmt=1 -mx=5`), see STATUS.md for the receipt.
//!
//! With the `enc-attr` feature, the encoder's per-class event counters
//! (match-finder steps, compare bytes, range-coder bits per symbol class,
//! `shift_low` emits) print after each member.

use std::time::Instant;

/// The ~2 MiB bench sample `benches/encode_native.rs` uses.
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

fn parse_size(s: &str) -> u32 {
    let (num, mul) = match s.as_bytes().last() {
        Some(b'k') => (&s[..s.len() - 1], 1 << 10),
        Some(b'm') => (&s[..s.len() - 1], 1 << 20),
        _ => (s, 1),
    };
    num.parse::<u32>().expect("size") * mul
}

fn main() {
    let mut dict = 1u32 << 20;
    let mut reps = 2usize;
    let mut priced: Option<usize> = None;
    let mut write_dir: Option<std::path::PathBuf> = None;
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--dict" => dict = parse_size(&args.next().expect("--dict value")),
            "--reps" => reps = args.next().expect("--reps value").parse().expect("reps"),
            "--priced" => {
                priced = Some(args.next().expect("--priced value").parse().expect("depth"))
            }
            "--write-lzma" => write_dir = Some(args.next().expect("--write-lzma dir").into()),
            "--bench-sample" => files.push(("bench_sample".into(), bench_sample())),
            path => {
                let name = std::path::Path::new(path)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string());
                files.push((name, std::fs::read(path).expect("read member")));
            }
        }
    }
    println!("member\tunpacked\tpacked\twall_ms\tmib_s");
    let (mut tot_in, mut tot_out, mut tot_ms) = (0usize, 0usize, 0f64);
    for (name, data) in &files {
        let mut walls = Vec::with_capacity(reps);
        let mut packed = 0usize;
        let mut last: Vec<u8> = Vec::new();
        for _ in 0..reps {
            #[cfg(feature = "enc-attr")]
            lazippy::enc::attr::reset();
            let t = Instant::now();
            let stream = match priced {
                None => lazippy::encode::encode_7z(data, dict).expect("encode").1,
                Some(depth) => {
                    lazippy::enc::encode_lzma_raw_optimal(data, 3, 0, 2, dict, false, depth)
                        .expect("encode")
                        .1
                }
            };
            walls.push(t.elapsed().as_secs_f64() * 1e3);
            packed = stream.len();
            last = stream;
        }
        if let Some(dir) = &write_dir {
            let mut file = vec![93u8];
            file.extend_from_slice(&dict.to_le_bytes());
            file.extend_from_slice(&(data.len() as u64).to_le_bytes());
            file.extend_from_slice(&last);
            std::fs::write(dir.join(format!("{name}.lzma")), file).expect("write .lzma");
        }
        walls.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let med = if walls.len() % 2 == 1 {
            walls[walls.len() / 2]
        } else {
            (walls[walls.len() / 2 - 1] + walls[walls.len() / 2]) / 2.0
        };
        tot_in += data.len();
        tot_out += packed;
        tot_ms += med;
        println!(
            "{name}\t{}\t{packed}\t{med:.1}\t{:.2}",
            data.len(),
            data.len() as f64 / (1 << 20) as f64 / (med / 1e3)
        );
        #[cfg(feature = "enc-attr")]
        lazippy::enc::attr::print(name, data.len());
    }
    println!(
        "TOTAL\t{tot_in}\t{tot_out}\t{tot_ms:.1}\t{:.2}",
        tot_in as f64 / (1 << 20) as f64 / (tot_ms / 1e3)
    );
}
