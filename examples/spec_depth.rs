//! Speculative multi-bit decode depth instrument (decode-redesign family).
//!
//! Encodes each input at the receipted bench props (`lc=3 lp=0 pb=2`, 8 MiB
//! dict), decodes it through the native engine with the `spec-attr`
//! instrument riding the normal-literal walks, and reports the achievable
//! speculative-depth histograms per literal plus the decision-band shape
//! the rollback design would rely on.
//!
//! Run:
//!   cargo run --release --example spec_depth --features decode-attr,spec-attr
//!   cargo run --release --example spec_depth --features decode-attr,spec-attr \
//!       -- /path/member1 [/path/member2 ...]
//!
//! Gate: on the bench sample this prints the same decode-attr class
//! counters that `examples/decode_attr.rs` prints (same body, same encode);
//! the two outputs must diff clean, and the instrument's own walk counts
//! are asserted in-process against the engine's `attr` snapshot.
//!
//! Without the features the binary compiles (so the default `cargo test`
//! battery stays untouched) and exits with the runbook line instead; the
//! helpers are then unused, which is allowed explicitly.
#![cfg_attr(
    not(all(feature = "decode-attr", feature = "spec-attr")),
    allow(dead_code)
)]

use std::time::Instant;

use lazippy::decode::attr;
use lazippy::decode::spec_attr;
use lazippy::decode::spec_attr::SpecSnapshot;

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

#[derive(Default)]
struct Totals {
    members: u64,
    walk_members: u64,
    normal_literals: u64,
    matched_literals: u64,
    k_static: [u64; 9],
    k_ml: [u64; 9],
    ml_match: [u64; 8],
    true_zero: [u64; 8],
    mid_steps: u64,
    mid_mismatch: u64,
    margin_steps: u64,
    margin_skipped: u64,
}

impl Totals {
    fn add(&mut self, s: &SpecSnapshot) {
        self.walk_members += 1;
        self.normal_literals += s.normal_literals;
        self.matched_literals += s.matched_literals;
        for k in 0..9 {
            self.k_static[k] += s.k_static[k];
            self.k_ml[k] += s.k_ml[k];
        }
        for j in 0..8 {
            self.ml_match[j] += s.ml_match[j];
            self.true_zero[j] += s.true_zero[j];
        }
        self.mid_steps += s.mid_steps;
        self.mid_mismatch += s.mid_mismatch;
        self.margin_steps += s.margin_steps;
        self.margin_skipped += s.margin_skipped;
    }

    /// Fold one member's already-aggregated row (its `members` is 1).
    fn merge(&mut self, t: &Totals) {
        self.members += t.members;
        self.walk_members += t.walk_members;
        self.normal_literals += t.normal_literals;
        self.matched_literals += t.matched_literals;
        for k in 0..9 {
            self.k_static[k] += t.k_static[k];
            self.k_ml[k] += t.k_ml[k];
        }
        for j in 0..8 {
            self.ml_match[j] += t.ml_match[j];
            self.true_zero[j] += t.true_zero[j];
        }
        self.mid_steps += t.mid_steps;
        self.mid_mismatch += t.mid_mismatch;
        self.margin_steps += t.margin_steps;
        self.margin_skipped += t.margin_skipped;
    }
}

fn pct(n: u64, d: u64) -> f64 {
    if d == 0 {
        0.0
    } else {
        n as f64 * 100.0 / d as f64
    }
}

fn e_k(hist: &[u64; 9], walks: u64) -> f64 {
    if walks == 0 {
        return 0.0;
    }
    hist.iter()
        .enumerate()
        .map(|(k, n)| (k as u64) * n)
        .sum::<u64>() as f64
        / walks as f64
}

fn histogram_line(name: &str, hist: &[u64; 9]) -> String {
    let row: Vec<String> = hist.iter().map(|n| n.to_string()).collect();
    format!("  {name}: {}", row.join(" "))
}

fn run_body(name: &str, sample: &[u8]) -> Totals {
    let t0 = Instant::now();
    let props = lazippy::decode::header::Properties {
        lc: 3,
        lp: 0,
        pb: 2,
        dict_size: 1 << 23,
        uncompressed_size: Some(sample.len() as u64),
    };
    let packed = lazippy::encode::encode(sample, props).expect("encode");
    let unpacked = sample.len() as u64;

    let props_blob = &packed[..5];
    let body = &packed[13..];
    let out = lazippy::decode::decode_7z(body, props_blob, unpacked).expect("native decode");
    assert_eq!(out.len() as u64, unpacked);
    assert!(out == sample, "decode must be bit-exact on {name}");

    // The engine's per-class counters (read-and-reset) and the instrument's
    // view of the same decode (the hooks rode the decode above).
    let attr_counts = attr::snapshot();
    let spec = spec_attr::take_snapshot();

    // Differential gate: the instrument walked exactly the walks the
    // engine's counters billed.
    assert_eq!(
        spec.normal_literals * 8,
        attr_counts[attr::SLOT_LIT_NORMAL],
        "{name}: normal-literal walk counts must match the engine's counters"
    );
    assert_eq!(
        spec.matched_literals * 8,
        attr_counts[attr::SLOT_LIT_MATCHED],
        "{name}: matched-literal walk counts must match the engine's counters"
    );

    println!(
        "== {name} (in {} B, packed {} B, ratio {:.3}) ==",
        unpacked,
        packed.len(),
        packed.len() as f64 / unpacked as f64
    );
    println!(
        "  walks: normal {} ({} bits) matched {} ({} bits); is_match {} bits",
        spec.normal_literals,
        spec.normal_literals * 8,
        spec.matched_literals,
        spec.matched_literals * 8,
        attr_counts[attr::SLOT_IS_MATCH]
    );
    println!(
        "  [attr cross-check: normal={} matched={} is_match={}]",
        attr_counts[attr::SLOT_LIT_NORMAL],
        attr_counts[attr::SLOT_LIT_MATCHED],
        attr_counts[attr::SLOT_IS_MATCH]
    );

    let total: u64 = spec.k_static.iter().sum();
    println!(
        "  model (a) static zero-info hypothesis (row at band mid): E[K] = {:.3}",
        e_k(&spec.k_static, total)
    );
    println!("{}", histogram_line("K histogram 0..=8", &spec.k_static));
    let ge4: u64 = spec.k_static[4..].iter().sum();
    println!(
        "    P(K>=4) = {:.1}%  P(K=8) = {:.1}%  committed bits {} / {} walks",
        pct(ge4, total),
        pct(spec.k_static[8], total),
        spec.committed_bits_static(),
        total
    );
    println!(
        "  model (b) row-ML hypothesis (replay-identical verify): E[K] = {:.3}",
        e_k(&spec.k_ml, total)
    );
    println!("{}", histogram_line("K histogram 0..=8", &spec.k_ml));
    let bge4: u64 = spec.k_ml[4..].iter().sum();
    println!(
        "    P(K>=4) = {:.1}%  P(K=8) = {:.1}%  committed bits {} / {} walks",
        pct(bge4, total),
        pct(spec.k_ml[8], total),
        spec.committed_bits_ml(),
        total
    );
    println!("  model (c) adversarial hypothesis: K = 0 always (rollback every walk), E[K] = 0");
    println!(
        "  per-level ML match % (curve of P(commit >= level+1)): {}",
        spec.ml_match
            .iter()
            .map(|n| pct(*n, total).to_string())
            .collect::<Vec<_>>()
            .join(" ")
    );
    println!(
        "  per-level true-0 %: {}",
        spec.true_zero
            .iter()
            .map(|n| pct(*n, total).to_string())
            .collect::<Vec<_>>()
            .join(" ")
    );
    println!(
        "  node prob buckets (% of walked nodes, level rows below: <256 256-511 512-1023 ==1024 1025-1535 >=1536):"
    );
    for (j, row) in spec.prob_buckets.iter().enumerate() {
        let cells: Vec<String> = row
            .iter()
            .map(|n| pct(*n, total).round().to_string())
            .collect();
        println!("    L{j}: {}", cells.join(" "));
    }
    println!(
        "  margins |code-bound|/range over {} obs steps ({} skipped post-pull): ==0 {:.2}%  <0.005 {:.2}%  <0.02 {:.2}%  <0.1 {:.2}%  <0.25 {:.2}%  >=0.25 {:.2}%  tight(<0.02)/L: {}",
        spec.margin_steps,
        spec.margin_skipped,
        pct(spec.margin_buckets[0], spec.margin_steps),
        pct(spec.margin_buckets[1], spec.margin_steps),
        pct(spec.margin_buckets[2], spec.margin_steps),
        pct(spec.margin_buckets[3], spec.margin_steps),
        pct(spec.margin_buckets[4], spec.margin_steps),
        pct(spec.margin_buckets[5], spec.margin_steps),
        spec.margin_tight
            .iter()
            .map(|n| pct(*n, total).to_string())
            .collect::<Vec<_>>()
            .join(" ")
    );
    println!(
        "  mid-band blind geometry test mismatch: {} of {} obs steps ({:.2}%)  <- P(a row-blind verify corrupts)",
        spec.mid_mismatch,
        spec.mid_steps,
        pct(spec.mid_mismatch, spec.mid_steps)
    );
    println!(
        "  normalization: {} pulls across {} windows ({:.3}/window; {:.2}% windows with a pull)",
        spec.norm_steps,
        spec.normal_literals,
        spec.norm_steps as f64 / spec.normal_literals.max(1) as f64,
        pct(spec.norm_windows, spec.normal_literals)
    );

    // Machine-readable row (the receipt tabulates from these).
    let rc_bits: u64 = (0..=10).map(|i| attr_counts[i]).sum();
    println!(
        "TSV\tspec_depth\t{name}\tin={unpacked}\tpacked={}\tnormal={}\tmatched={}\tEKa={:.4}\tEKb={:.4}\tkstatic={}\tkml={}\tmlcurve={}\tblind_pct={:.3}\tnorm_per_window={:.3}\trcbits={rc_bits}\tismatch={}\tms={}",
        packed.len(),
        spec.normal_literals,
        spec.matched_literals,
        e_k(&spec.k_static, total),
        e_k(&spec.k_ml, total),
        spec.k_static
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(","),
        spec.k_ml
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(","),
        spec.ml_match
            .iter()
            .map(|n| pct(*n, total).to_string())
            .collect::<Vec<_>>()
            .join(","),
        pct(spec.mid_mismatch, spec.mid_steps),
        spec.norm_steps as f64 / spec.normal_literals.max(1) as f64,
        attr_counts[attr::SLOT_IS_MATCH],
        t0.elapsed().as_millis()
    );

    let t = Totals {
        members: 1,
        ..Totals::default()
    };
    let mut t = t;
    t.add(&spec);
    t
}

fn main() {
    #[cfg(not(all(feature = "decode-attr", feature = "spec-attr")))]
    {
        eprintln!("spec_depth needs --features decode-attr,spec-attr");
        std::process::exit(1);
    }

    #[cfg(all(feature = "decode-attr", feature = "spec-attr"))]
    {
        if std::env::var_os("LAZIPPY_DUMP_SAMPLE").is_some() {
            dump_bench_stream();
        }
        instrument_main();
    }
}

#[cfg(all(feature = "decode-attr", feature = "spec-attr"))]
fn instrument_main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    let mut totals = Totals::default();
    if args.is_empty() {
        let (_, _, _, sample) = compress_sample();
        totals = run_body("bench_sample", &sample);
    } else {
        for path in &args {
            let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("read {path}: {e}"));
            let name = std::path::Path::new(path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(path);
            let member = run_body(name, &bytes);
            totals.merge(&member);
        }
    }

    println!("== TOTALS across members ==");
    let total: u64 = totals.k_static.iter().sum();
    println!(
        "  members {} (with literals: {}); walks: normal {} / matched {}",
        totals.members, totals.walk_members, totals.normal_literals, totals.matched_literals
    );
    println!(
        "  model (a) E[K] = {:.3}  P(K>=4) = {:.1}%  |  model (b) E[K] = {:.3}  P(K>=4) = {:.1}%  |  mid-band blind mismatch {:.2}%  |  margin obs {} (skipped {})",
        e_k(&totals.k_static, total),
        pct(totals.k_static[4..].iter().sum::<u64>(), total),
        e_k(&totals.k_ml, total),
        pct(totals.k_ml[4..].iter().sum::<u64>(), total),
        pct(totals.mid_mismatch, totals.mid_steps),
        totals.margin_steps,
        totals.margin_skipped
    );
    println!(
        "  aggregate ML curve (P(commit >= level+1)): {}",
        totals
            .ml_match
            .iter()
            .map(|n| pct(*n, total).to_string())
            .collect::<Vec<_>>()
            .join(" ")
    );
}

/// Dump the bench body's props + packed stream (mirrors `decode_attr`) for
/// cross-example byte comparisons (`LAZIPPY_DUMP_SAMPLE`).
#[cfg(all(feature = "decode-attr", feature = "spec-attr"))]
fn dump_bench_stream() {
    let (props, packed, _, _) = compress_sample();
    std::fs::write("/tmp/bench_props.bin", &props).expect("write props");
    std::fs::write("/tmp/bench_packed.bin", &packed).expect("write packed");
    eprintln!("dumped /tmp/bench_packed.bin + /tmp/bench_props.bin");
}
