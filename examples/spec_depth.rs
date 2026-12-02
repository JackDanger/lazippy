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
//! Reopening-condition-1 hypothesis measurement (ledger #10's class —
//! position-majored freeze rows keyed by a prev-byte run pattern, measured
//! with the receipted row-reading replay-identical verify and the model-(b)
//! commit-depth definition): add `--h81`. With files, each census member
//! gets H-A/H-B rows under its existing model-(a)/(b) rows; with no files,
//! the battery body plus the benches' 2 MiB `fixtures::mixed` shape run as
//! the paired reference.
//!
//!   cargo run --release --example spec_depth --features decode-attr,spec-attr \
//!       -- --h81 /path/member1 [...]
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

/// Verbatim port of `src/tests/fixtures.rs::mixed` — the engineered
/// compressible-runs-plus-random shape the benches' `mixed` rows use.
/// `tests` is `#[cfg(test)]`-gated, so the example carries this copy to
/// measure the census gates' paired reference without new production
/// surface.
fn mixed_2mib() -> Vec<u8> {
    let n = 2 << 20;
    let mut out = Vec::with_capacity(n);
    let mut rand_state: u64 = 0xDEAD_BEEF_CAFE_BABE;
    let mut i = 0usize;
    while out.len() < n {
        // 64-byte compressible run
        let run_len = (64).min(n - out.len());
        out.extend(std::iter::repeat_n(
            b'A'.wrapping_add((i & 0x1F) as u8),
            run_len,
        ));
        i += 1;
        if out.len() >= n {
            break;
        }
        // 32-byte random chunk
        let rand_len = (32).min(n - out.len());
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

#[derive(Default)]
struct Totals {
    members: u64,
    walk_members: u64,
    normal_literals: u64,
    matched_literals: u64,
    k_static: [u64; 9],
    k_ml: [u64; 9],
    k_ha: [u64; 9],
    k_hb: [u64; 9],
    h81_a_match: [u64; 8],
    h81_b_match: [u64; 8],
    h81_class: [u64; 5],
    ml_match: [u64; 8],
    true_zero: [u64; 8],
    mid_steps: u64,
    mid_mismatch: u64,
    margin_steps: u64,
    margin_skipped: u64,
}

impl Totals {
    fn add(&mut self, s: &SpecSnapshot, h: &spec_attr::H81Snapshot) {
        self.walk_members += 1;
        self.normal_literals += s.normal_literals;
        self.matched_literals += s.matched_literals;
        for k in 0..9 {
            self.k_static[k] += s.k_static[k];
            self.k_ml[k] += s.k_ml[k];
            self.k_ha[k] += h.k_a[k];
            self.k_hb[k] += h.k_b[k];
        }
        for j in 0..8 {
            self.ml_match[j] += s.ml_match[j];
            self.true_zero[j] += s.true_zero[j];
            self.h81_a_match[j] += h.a_match[j];
            self.h81_b_match[j] += h.b_match[j];
        }
        for c in 0..5 {
            self.h81_class[c] += h.class_of[c];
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
            self.k_ha[k] += t.k_ha[k];
            self.k_hb[k] += t.k_hb[k];
        }
        for j in 0..8 {
            self.ml_match[j] += t.ml_match[j];
            self.true_zero[j] += t.true_zero[j];
            self.h81_a_match[j] += t.h81_a_match[j];
            self.h81_b_match[j] += t.h81_b_match[j];
        }
        for c in 0..5 {
            self.h81_class[c] += t.h81_class[c];
        }
        self.mid_steps += t.mid_steps;
        self.mid_mismatch += t.mid_mismatch;
        self.margin_steps += t.margin_steps;
        self.margin_skipped += t.margin_skipped;
    }
}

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

fn run_body(name: &str, sample: &[u8], h81: bool) -> Totals {
    let t0 = Instant::now();
    let props = lazippy::decode::header::Properties {
        lc: 3,
        lp: 0,
        pb: 2,
        dict_size: 1 << 23,
        uncompressed_size: Some(sample.len() as u64),
    };
    if h81 {
        // Fresh hypothetical rows per measured body (the read-and-reset
        // pattern: `--h81` measures one decode per reset/snapshot pair).
        spec_attr::h81_reset();
    }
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

    let mut t = Totals {
        members: 1,
        ..Totals::default()
    };
    if h81 {
        // Reopening-condition-1 measurement: the two position-majored
        // arrangements' commit-depth distributions over the same walks the
        // model (a)/(b) rows above were read from.
        let h81snap = spec_attr::h81_take_snapshot();
        println!(
            "  hypothesis H-A (position-major freeze row, keys pos x prev-byte run class): E[K] = {:.3}",
            e_k(&h81snap.k_a, total)
        );
        println!("{}", histogram_line("K histogram 0..=8", &h81snap.k_a));
        let age4: u64 = h81snap.k_a[4..].iter().sum();
        println!(
            "    P(K>=4) = {:.1}%  P(K=8) = {:.1}%  committed bits {} / {} walks",
            pct(age4, total),
            pct(h81snap.k_a[8], total),
            h81snap
                .k_a
                .iter()
                .enumerate()
                .map(|(k, n)| (k as u64) * n)
                .sum::<u64>(),
            total
        );
        println!(
            "  hypothesis H-B (position-major freeze row, keys pos x sub-row x prev-byte run class; the condition-1 exact spec): E[K] = {:.3}",
            e_k(&h81snap.k_b, total)
        );
        println!("{}", histogram_line("K histogram 0..=8", &h81snap.k_b));
        let bge4h: u64 = h81snap.k_b[4..].iter().sum();
        println!(
            "    P(K>=4) = {:.1}%  P(K=8) = {:.1}%  committed bits {} / {} walks",
            pct(bge4h, total),
            pct(h81snap.k_b[8], total),
            h81snap
                .k_b
                .iter()
                .enumerate()
                .map(|(k, n)| (k as u64) * n)
                .sum::<u64>(),
            total
        );
        println!(
            "  H81 ML curve H-A: {} | H-B: {}",
            h81snap
                .a_match
                .iter()
                .map(|n| pct(*n, total).to_string())
                .collect::<Vec<_>>()
                .join(" "),
            h81snap
                .b_match
                .iter()
                .map(|n| pct(*n, total).to_string())
                .collect::<Vec<_>>()
                .join(" ")
        );
        println!(
            "  prev-byte run-class occupancy (r=1,2,3,4,>=5): {}",
            h81snap
                .class_of
                .iter()
                .map(|n| pct(*n, total).to_string())
                .collect::<Vec<_>>()
                .join(" ")
        );
        println!(
            "TSV\th81\t{name}\twalks={total}\tEKA={:.4}\tEKB={:.4}\tkha={}\tkhb={}\tam={}\tbm={}\tclass={}",
            e_k(&h81snap.k_a, total),
            e_k(&h81snap.k_b, total),
            h81snap.k_a
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(","),
            h81snap.k_b
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(","),
            h81snap.a_match
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(","),
            h81snap.b_match
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(","),
            h81snap.class_of
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(",")
        );
        t.add(&spec, &h81snap);
    } else {
        t.add(&spec, &spec_attr::H81Snapshot::default());
    }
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
    let h81 = args.iter().any(|a| a == "--h81");
    let paths: Vec<&String> = args.iter().filter(|a| a.as_str() != "--h81").collect();

    let mut totals = Totals::default();
    if paths.is_empty() {
        let (_, _, _, sample) = compress_sample();
        totals.merge(&run_body("bench_sample", &sample, h81));
        if h81 {
            // The benches' engineered 2 MiB shape as the second paired
            // reference (`fixtures::mixed`, dict 8 MiB — the ratio gates'
            // body; parsed and adapted in-process like every member above).
            totals.merge(&run_body("bench_mixed_2mib", &mixed_2mib(), true));
        }
    } else {
        for path in &paths {
            let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("read {path}: {e}"));
            let name = std::path::Path::new(path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(path);
            let member = run_body(name, &bytes, h81);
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
    if h81 {
        // Walk-pooled (== literal-mass-weighted: mass = walks x 8) H81
        // aggregates over the same members the model rows above pooled.
        println!(
            "  hypothesis E[K] (pooled walks): H-A = {:.3}  P(K>=4) = {:.1}%  |  H-B = {:.3}  P(K>=4) = {:.1}%  (model (b) = {:.3} row-ML baseline)",
            e_k(&totals.k_ha, total),
            pct(totals.k_ha[4..].iter().sum::<u64>(), total),
            e_k(&totals.k_hb, total),
            pct(totals.k_hb[4..].iter().sum::<u64>(), total),
            e_k(&totals.k_ml, total)
        );
        println!(
            "  H81 aggregate ML curve H-A: {}",
            totals
                .h81_a_match
                .iter()
                .map(|n| pct(*n, total).to_string())
                .collect::<Vec<_>>()
                .join(" ")
        );
        println!(
            "  H81 aggregate ML curve H-B: {}",
            totals
                .h81_b_match
                .iter()
                .map(|n| pct(*n, total).to_string())
                .collect::<Vec<_>>()
                .join(" ")
        );
        println!(
            "  pooled prev-byte run-class occupancy (r=1,2,3,4,>=5): {}",
            totals
                .h81_class
                .iter()
                .map(|n| pct(*n, total).to_string())
                .collect::<Vec<_>>()
                .join(" ")
        );
        println!(
            "TSV\th81_pooled\tpooled\tmembers={}\twalks={total}\tEKA={:.4}\tEKB={:.4}\tEKb_baseline={:.4}\tkha={}\tkhb={}",
            totals.members,
            e_k(&totals.k_ha, total),
            e_k(&totals.k_hb, total),
            e_k(&totals.k_ml, total),
            totals
                .k_ha
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(","),
            totals
                .k_hb
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(",")
        );
    }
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
