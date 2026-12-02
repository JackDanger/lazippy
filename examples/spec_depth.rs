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
//! Reopening-condition-2 measurement (ledger #11's remaining named lane:
//! the matched-literal walks' own speculative-family arithmetic): add
//! `--c2`. The matched walk (`decode_literal`'s rep-context branch) runs
//! on the same `0x300` sub-row table the normal lane reads but indexes it
//! match-biased while its bits still agree with the leading-run byte —
//! the `dict.get_byte(reps[0])` probe read before the walk — falling onto
//! the normal-tree node ids from the first divergent bit on. In the same
//! replay-identical legality (I1: node ids stay distinct within the walk)
//! the instrument replays the row-ML model and the static zero-information
//! model on that walk's own frozen row snapshot, plus the leading-run
//! agreement profile (the divergence source), and the totals block prints
//! the weight-mapped census arithmetic and the GO/NO-GO decision in the
//! receipt-#11 §4 conventions.
//!
//!   cargo run --release --example spec_depth --features decode-attr,spec-attr \
//!       -- --c2 /path/member1 [...]
//!
//! Reopening-condition-3 measurement (ledger #12's last unmeasured class:
//! the match-path tree walks — is_match, the rep-decision chain, the length
//! alphabets, the distance trees): add `--c3`. Every match-path tree walk
//! (`is_match[state][pos_state]`, `is_rep`/`is_rep0`/`is_rep0_long`/
//! `is_rep1`/`is_rep2`, the `len` choice bits + low/mid/high alphabets, the
//! 6-bit dist-slot tree, the special footers' reverse trees, the 4-bit
//! align footer) is snapshotted frozen at walk start by the new engine
//! hooks (1-bit decisions and multi-bit trees alike; the direct-distance
//! bits are out of family — receipted batched asm, no row to freeze), and
//! the walk's own decoded symbol replays the row-ML commit-depth measure
//! per class. The totals block pools the classes over the census weight
//! map and prints the receipted-band arithmetic and the GO/NO-GO decision.
//!
//!   cargo run --release --example spec_depth --features decode-attr,spec-attr \
//!       -- --c3 /path/member1 [...]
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
    /// The member's total rc bits (the decode-attr slots 0..=10 sum — the
    /// weight map for the conversion arithmetic).
    rcbits: u64,
    k_static: [u64; 9],
    k_ml: [u64; 9],
    k_ha: [u64; 9],
    k_hb: [u64; 9],
    h81_a_match: [u64; 8],
    h81_b_match: [u64; 8],
    h81_class: [u64; 5],
    ml_match: [u64; 8],
    true_zero: [u64; 8],
    c2_k_ml: [u64; 9],
    c2_k_stat: [u64; 9],
    c2_ml_match: [u64; 8],
    c2_agree: [u64; 8],
    c2_lead: [u64; 9],
    c3_walks: [u64; spec_attr::C3_CLASS_COUNT],
    c3_bits: [u64; spec_attr::C3_CLASS_COUNT],
    c3_k_ml: [[u64; 9]; spec_attr::C3_CLASS_COUNT],
    c3_k_stat: [[u64; 9]; spec_attr::C3_CLASS_COUNT],
    c3_ml_match: [[u64; 8]; spec_attr::C3_CLASS_COUNT],
    /// The engine's special-footer attr cell (it bills the walks' PROBABILITY
    /// counts, Σ 2^m; the replay bills decoded bits, Σ m — the weights-map
    /// reconciliation delta).
    c3_special_attr: u64,
    mid_steps: u64,
    mid_mismatch: u64,
    margin_steps: u64,
    margin_skipped: u64,
}

/// The c3 class names, in `spec_attr.rs` index order.
const C3_NAMES: [&str; spec_attr::C3_CLASS_COUNT] = [
    "is_match",
    "rep-decisions",
    "len-choice0",
    "len-choice1",
    "len-low",
    "len-mid",
    "len-high",
    "dist-slot",
    "dist-specials",
    "dist-align",
];

impl Totals {
    fn add(
        &mut self,
        s: &SpecSnapshot,
        h: &spec_attr::H81Snapshot,
        c: &spec_attr::C2Snapshot,
        t: &spec_attr::C3Snapshot,
        rcbits: u64,
        attr_special: u64,
    ) {
        self.walk_members += 1;
        self.normal_literals += s.normal_literals;
        self.matched_literals += s.matched_literals;
        self.rcbits += rcbits;
        for k in 0..9 {
            self.k_static[k] += s.k_static[k];
            self.k_ml[k] += s.k_ml[k];
            self.k_ha[k] += h.k_a[k];
            self.k_hb[k] += h.k_b[k];
            self.c2_k_ml[k] += c.k_ml[k];
            self.c2_k_stat[k] += c.k_stat[k];
            self.c2_lead[k] += c.lead[k];
        }
        for j in 0..8 {
            self.ml_match[j] += s.ml_match[j];
            self.true_zero[j] += s.true_zero[j];
            self.h81_a_match[j] += h.a_match[j];
            self.h81_b_match[j] += h.b_match[j];
            self.c2_ml_match[j] += c.ml_match[j];
            self.c2_agree[j] += c.agree[j];
        }
        for c in 0..5 {
            self.h81_class[c] += h.class_of[c];
        }
        for c in 0..spec_attr::C3_CLASS_COUNT {
            self.c3_walks[c] += t.walks[c];
            self.c3_bits[c] += t.bits[c];
            for k in 0..9 {
                self.c3_k_ml[c][k] += t.k_ml[c][k];
                self.c3_k_stat[c][k] += t.k_stat[c][k];
            }
            for j in 0..8 {
                self.c3_ml_match[c][j] += t.ml_match[c][j];
            }
        }
        self.c3_special_attr += attr_special;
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
        self.rcbits += t.rcbits;
        for k in 0..9 {
            self.k_static[k] += t.k_static[k];
            self.k_ml[k] += t.k_ml[k];
            self.k_ha[k] += t.k_ha[k];
            self.k_hb[k] += t.k_hb[k];
            self.c2_k_ml[k] += t.c2_k_ml[k];
            self.c2_k_stat[k] += t.c2_k_stat[k];
            self.c2_lead[k] += t.c2_lead[k];
        }
        for j in 0..8 {
            self.ml_match[j] += t.ml_match[j];
            self.true_zero[j] += t.true_zero[j];
            self.h81_a_match[j] += t.h81_a_match[j];
            self.h81_b_match[j] += t.h81_b_match[j];
            self.c2_ml_match[j] += t.c2_ml_match[j];
            self.c2_agree[j] += t.c2_agree[j];
        }
        for c in 0..5 {
            self.h81_class[c] += t.h81_class[c];
        }
        for c in 0..spec_attr::C3_CLASS_COUNT {
            self.c3_walks[c] += t.c3_walks[c];
            self.c3_bits[c] += t.c3_bits[c];
            for k in 0..9 {
                self.c3_k_ml[c][k] += t.c3_k_ml[c][k];
                self.c3_k_stat[c][k] += t.c3_k_stat[c][k];
            }
            for j in 0..8 {
                self.c3_ml_match[c][j] += t.c3_ml_match[c][j];
            }
        }
        self.c3_special_attr += t.c3_special_attr;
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

fn run_body(name: &str, sample: &[u8], h81: bool, c2: bool, c3: bool) -> Totals {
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
    if c2 {
        // Fresh matched-lane counters per measured body (the same pattern:
        // `--c2` folds one decode per reset/snapshot pair).
        spec_attr::c2_reset();
    }
    if c3 {
        // Fresh match-path tree counters per measured body (the same
        // read-and-reset pattern as c2's above).
        spec_attr::c3_reset();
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

    // Condition-2 matched-lane snapshot (read-and-reset; the pooled
    // arithmetic prints at the totals block). Read unconditionally: the
    // matched hook folds under the feature in every mode, keeping the
    // differential gate below exact; the block prints only under `--c2`.
    let c2snap = spec_attr::c2_take_snapshot();
    let c2walks: u64 = c2snap.k_ml.iter().sum();
    // Differential gate: the matched hook folded exactly the matched walks
    // the engine's counters billed.
    assert_eq!(
        c2walks, spec.matched_literals,
        "{name}: c2 folded-walk counts must equal the engine's matched-literal walks"
    );
    if c2 {
        println!(
            "  condition-2 matched-lane row-ML (replay-identical verify on the match-biased chain): E[K] = {:.3}  P(K>=4) = {:.1}%  P(K=8) = {:.1}%",
            e_k(&c2snap.k_ml, c2walks),
            pct(c2snap.k_ml[4..].iter().sum::<u64>(), c2walks),
            pct(c2snap.k_ml[8], c2walks)
        );
        println!("{}", histogram_line("    K histogram 0..=8", &c2snap.k_ml));
        println!(
            "    committed bits {} / {} walks (normal lane same decode: row-ML {} / {})",
            c2snap
                .k_ml
                .iter()
                .enumerate()
                .map(|(k, n)| (k as u64) * n)
                .sum::<u64>(),
            c2walks,
            spec.committed_bits_ml(),
            total
        );
        println!(
            "  condition-2 matched-lane static zero-info hypothesis: E[K] = {:.3}",
            e_k(&c2snap.k_stat, c2walks)
        );
        println!(
            "{}",
            histogram_line("    K histogram 0..=8", &c2snap.k_stat)
        );
        let sge4: u64 = c2snap.k_stat[4..].iter().sum();
        println!(
            "    P(K>=4) = {:.1}%  P(K=8) = {:.1}%",
            pct(sge4, c2walks),
            pct(c2snap.k_stat[8], c2walks)
        );
        println!(
            "  matched-lane ML curve (P(commit >= level+1)): {}",
            c2snap
                .ml_match
                .iter()
                .map(|n| pct(*n, c2walks).to_string())
                .collect::<Vec<_>>()
                .join(" ")
        );
        println!(
            "  leading-run agreement per level (walk bit == run byte's bit; the biased slots' regime ends where this falls): {}",
            c2snap
                .agree
                .iter()
                .map(|n| pct(*n, c2walks).to_string())
                .collect::<Vec<_>>()
                .join(" ")
        );
        println!(
            "  leading agreement length (0..=8: the bit level the walk first disagrees with the run byte; 8 = byte copies the run exactly): counts {}",
            c2snap.lead.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(" ")
        );
        println!(
            "TSV\tc2\t{name}\tmatched={}\tc2walks={c2walks}\tEKml={:.4}\tEKstat={:.4}\tkml={}\tkstat={}\tmli={}\tagree={}\tlead={}",
            spec.matched_literals,
            e_k(&c2snap.k_ml, c2walks),
            e_k(&c2snap.k_stat, c2walks),
            c2snap
                .k_ml
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(","),
            c2snap
                .k_stat
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(","),
            c2snap
                .ml_match
                .iter()
                .map(|n| pct(*n, c2walks).to_string())
                .collect::<Vec<_>>()
                .join(","),
            c2snap
                .agree
                .iter()
                .map(|n| pct(*n, c2walks).to_string())
                .collect::<Vec<_>>()
                .join(","),
            c2snap
                .lead
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(",")
        );
    }

    // Condition-3 match-path-tree snapshot (read-and-reset; the pooled
    // arithmetic prints at the totals block). Unconditional read: the tree
    // hooks fold under the feature in every mode, keeping the differential
    // gates below exact.
    let c3snap = spec_attr::c3_take_snapshot();
    // Differential gates: the tree hooks folded exactly the walks and
    // decoded bits the engine's counters billed (the decode-attr slots).
    // The special footers' attr cell bills their PROBABILITIES (Σ 2^m
    // probs per walk) rather than their decoded bits (Σ m); the replay
    // bills decoded bits — the totals block prints that reconciliation.
    assert_eq!(
        c3snap.walks[spec_attr::C3_IS_MATCH],
        attr_counts[attr::SLOT_IS_MATCH],
        "{name}: c3 is_match walks must equal the engine's is_match bits"
    );
    assert_eq!(
        c3snap.walks[spec_attr::C3_REP_DECISION],
        attr_counts[attr::SLOT_REP_DECISION],
        "{name}: c3 rep-decision walks must equal the engine's rep-decision bits"
    );
    assert_eq!(
        c3snap.bits[spec_attr::C3_DIST_SLOT],
        attr_counts[attr::SLOT_DIST_SLOT],
        "{name}: c3 dist-slot bits must equal the engine's slot-tree bits"
    );
    assert_eq!(
        c3snap.bits[spec_attr::C3_DIST_ALIGN],
        attr_counts[attr::SLOT_DIST_ALIGN],
        "{name}: c3 dist-align bits must equal the engine's align-tree bits"
    );
    assert_eq!(
        c3snap.walks[spec_attr::C3_LEN_CHOICE0],
        c3snap.walks[spec_attr::C3_LEN_LOW]
            + c3snap.walks[spec_attr::C3_LEN_MID]
            + c3snap.walks[spec_attr::C3_LEN_HIGH],
        "{name}: every length decode must end in exactly one alphabet tree"
    );
    assert_eq!(
        c3snap.walks[spec_attr::C3_LEN_CHOICE1],
        c3snap.walks[spec_attr::C3_LEN_MID] + c3snap.walks[spec_attr::C3_LEN_HIGH],
        "{name}: choice1 walks must equal the mid+high decodes"
    );
    let len_bits: u64 = [
        spec_attr::C3_LEN_CHOICE0,
        spec_attr::C3_LEN_CHOICE1,
        spec_attr::C3_LEN_LOW,
        spec_attr::C3_LEN_MID,
        spec_attr::C3_LEN_HIGH,
    ]
    .iter()
    .map(|c| c3snap.bits[*c])
    .sum();
    assert_eq!(
        len_bits,
        attr_counts[attr::SLOT_LEN_LOW]
            + attr_counts[attr::SLOT_LEN_MID]
            + attr_counts[attr::SLOT_LEN_HIGH],
        "{name}: c3 length bits must equal the engine's length-slot bits"
    );
    assert!(
        c3snap.bits[spec_attr::C3_DIST_SPECIAL] <= attr_counts[attr::SLOT_DIST_SPECIAL],
        "{name}: special-footer decoded bits cannot exceed the probabilities billed"
    );
    if c3 {
        println!("  condition-3 match-path tree classes (row-ML, replay-identical verify; walks / bits / n-hat / E[K] / P(K>=4) / P(full commit)):");
        for (c, name) in C3_NAMES.iter().enumerate() {
            let w = c3snap.walks[c];
            let b = c3snap.bits[c];
            if w == 0 {
                println!("    {:<14} 0 walks", name);
                continue;
            }
            let n_bar = b as f64 / w as f64;
            let ek = e_k(&c3snap.k_ml[c], w);
            let ekst = e_k(&c3snap.k_stat[c], w);
            println!(
                "    {:<14} {:>9} / {:>9}  n={:.3}  E[K] = {:.3} (static {:.3})  P(K>=4) = {:5.1}%  P(full) = {:5.1}%",
                name,
                w,
                b,
                n_bar,
                ek,
                ekst,
                pct(c3snap.k_ml[c][4..].iter().sum::<u64>(), w),
                pct(c3snap.k_ml[c][(n_bar.round() as usize).min(8)], w)
            );
        }
        println!(
            "  condition-3 walk-class mass: is_match {} bits, rep-decisions {} bits, len {} bits, dist trees {} bits (total match-path trees {} = {:.1}% of rc {})",
            c3snap.bits[spec_attr::C3_IS_MATCH],
            c3snap.bits[spec_attr::C3_REP_DECISION],
            (spec_attr::C3_LEN_CHOICE0..=spec_attr::C3_LEN_HIGH)
                .map(|c| c3snap.bits[c])
                .sum::<u64>(),
            c3snap.bits[spec_attr::C3_DIST_SLOT]
                + c3snap.bits[spec_attr::C3_DIST_SPECIAL]
                + c3snap.bits[spec_attr::C3_DIST_ALIGN],
            c3snap.bits.iter().sum::<u64>(),
            pct(c3snap.bits.iter().sum::<u64>(), rc_bits),
            rc_bits
        );
        println!(
            "TSV\tc3\t{name}\twalks={}\tbits={}\twidth={}\tEKMl={}\tEKstat={}\tEKbit={}\tPkge4={}\tmml={}",
            c3snap
                .walks
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(","),
            c3snap
                .bits
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(","),
            c3snap
                .walks
                .iter()
                .zip(c3snap.bits.iter())
                .map(|(w, b)| if *w == 0 {
                    "0.000".to_string()
                } else {
                    format!("{:.3}", *b as f64 / *w as f64)
                })
                .collect::<Vec<_>>()
                .join(","),
            (0..spec_attr::C3_CLASS_COUNT)
                .map(|c| format!("{:.4}", e_k(&c3snap.k_ml[c], c3snap.walks[c])))
                .collect::<Vec<_>>()
                .join(","),
            (0..spec_attr::C3_CLASS_COUNT)
                .map(|c| format!("{:.4}", e_k(&c3snap.k_stat[c], c3snap.walks[c])))
                .collect::<Vec<_>>()
                .join(","),
            (0..spec_attr::C3_CLASS_COUNT)
                .map(|c| {
                    format!(
                        "{:.4}",
                        if c3snap.bits[c] == 0 {
                            0.0
                        } else {
                            (0..9).map(|k| (k as u64) * c3snap.k_ml[c][k]).sum::<u64>() as f64
                                / c3snap.bits[c] as f64
                        }
                    )
                })
                .collect::<Vec<_>>()
                .join(","),
            (0..spec_attr::C3_CLASS_COUNT)
                .map(|c| format!("{}", c3snap.k_ml[c][4..].iter().sum::<u64>()))
                .collect::<Vec<_>>()
                .join(","),
            (0..spec_attr::C3_CLASS_COUNT)
                .map(|c| {
                    c3snap.ml_match[c]
                        .iter()
                        .map(|n| pct(*n, c3snap.walks[c].max(1)).to_string())
                        .collect::<Vec<_>>()
                        .join(";")
                })
                .collect::<Vec<_>>()
                .join(";;")
        );
    }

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
        t.add(
            &spec,
            &h81snap,
            &c2snap,
            &c3snap,
            rc_bits,
            attr_counts[attr::SLOT_DIST_SPECIAL],
        );
    } else {
        t.add(
            &spec,
            &spec_attr::H81Snapshot::default(),
            &c2snap,
            &c3snap,
            rc_bits,
            attr_counts[attr::SLOT_DIST_SPECIAL],
        );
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
    let c2 = args.iter().any(|a| a == "--c2");
    let c3 = args.iter().any(|a| a == "--c3");
    let paths: Vec<&String> = args
        .iter()
        .filter(|a| a.as_str() != "--h81" && a.as_str() != "--c2" && a.as_str() != "--c3")
        .collect();

    let mut totals = Totals::default();
    if paths.is_empty() {
        let (_, _, _, sample) = compress_sample();
        totals.merge(&run_body("bench_sample", &sample, h81, c2, c3));
        if h81 || c3 {
            // The benches' engineered 2 MiB shape as the second paired
            // reference (`fixtures::mixed`, dict 8 MiB — the ratio gates'
            // body; parsed and adapted in-process like every member above).
            totals.merge(&run_body("bench_mixed_2mib", &mixed_2mib(), true, c2, c3));
        }
    } else {
        for path in &paths {
            let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("read {path}: {e}"));
            let name = std::path::Path::new(path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(path);
            let member = run_body(name, &bytes, h81, c2, c3);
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
    if c2 {
        // Condition-2 pooled arithmetic in the receipt-#11 §4 conventions:
        // B = E[K]·(L − C) − P with L = 9.5 c, C = 3.5..4, P = 8..24 c,
        // baseline 76 c/walk, campaign bar B >= +8.0 c; the wall conversion
        // uses the lanes' actual rc-bit shares (the decode-attr slots this
        // run itself measured). Break-evens: (8.0 + P)/(9.5 − C) per band
        // (the receipted band reads them all at L − C = 6.0).
        const BAR: f64 = 8.0;
        const BASELINE: f64 = 76.0;
        let break_even = |p: f64| (BAR + p) / 6.0;

        let mwalks: u64 = totals.c2_k_ml.iter().sum();
        let nwalks: u64 = totals.k_ml.iter().sum();
        let rc = totals.rcbits;
        let normal_bits = nwalks * 8;
        let matched_bits = mwalks * 8;
        let share_matched = matched_bits as f64 / rc.max(1) as f64;
        let share_both = (normal_bits + matched_bits) as f64 / rc.max(1) as f64;

        let ek_n = e_k(&totals.k_ml, nwalks);
        let ek_m = e_k(&totals.c2_k_ml, mwalks);
        let ek_stat_m = e_k(&totals.c2_k_stat, mwalks);
        // Combined lanes: mass-weighted (mass = walks x 8, so walk-weighted
        // == bit-weighted here — every walk commits the same 8 bits).
        let ek_both =
            (nwalks as f64 * ek_n + mwalks as f64 * ek_m) / (nwalks + mwalks).max(1) as f64;

        println!("== CONDITION 2: matched-lane arithmetic (census weight-mapped) ==");
        println!(
            "  walks: normal {nwalks} ({normal_bits} bits) / matched {mwalks} ({matched_bits} bits); matched = {:.1}% of walks, {:.1}% of rc bits (rc {rc})",
            pct(mwalks, nwalks + mwalks),
            pct(matched_bits, rc.max(1))
        );
        println!(
            "  literal-lane conversion share: normal-lit {:.1}% + matched-lit {:.1}% = {:.1}% of rc bits",
            pct(normal_bits, rc.max(1)),
            pct(matched_bits, rc.max(1)),
            pct(normal_bits + matched_bits, rc.max(1))
        );
        println!(
            "  pooled E[K] (walk-pooled = literal-mass-weighted): matched-lane row-ML = {ek_m:.3}  P(K>=4) = {:.1}%  P(K=8) = {:.1}%  | static zero-info = {ek_stat_m:.3}  | normal-lane row-ML (same decode) = {ek_n:.3}  | both lanes pooled = {ek_both:.3}",
            pct(totals.c2_k_ml[4..].iter().sum::<u64>(), mwalks.max(1)),
            pct(totals.c2_k_ml[8], mwalks.max(1))
        );
        println!(
            "  pooled leading-run agreement per level (matched walks): {}",
            totals
                .c2_agree
                .iter()
                .map(|n| pct(*n, mwalks.max(1)).to_string())
                .collect::<Vec<_>>()
                .join(" ")
        );
        println!(
            "  pooled leading agreement length 0..=8 (8 = byte copies the run exactly): {} (counts)",
            totals
                .c2_lead
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(" ")
        );
        // Chain constants as receipted (#10 §6, #11 §4). (B c, per-walk %,
        // wall %) per reading; wall% = (B/76)·share — exactly as #11 §4's
        // table computed (+4.4c → +5.8%/walk → ×0.477 = +2.8%).
        // Readings: optimistic (C=3.5, P=8) lc=6.0; central (C=3.5, P=20)
        // lc=6.0; pessimistic (C=4, P=24) lc=5.5.
        let walls = |k: f64, lc: f64, p: f64, share: f64| {
            let b_walk = k * lc - p;
            let walk_pct = b_walk / BASELINE * 100.0;
            (b_walk, walk_pct, walk_pct * share)
        };
        let (m_b, m_pw, m_opt) = walls(ek_m, 6.0, 8.0, share_matched);
        let (_, _, m_cen) = walls(ek_m, 6.0, 20.0, share_matched);
        let (_, _, m_pes) = walls(ek_m, 5.5, 24.0, share_matched);
        let (c_b, c_pw, c_opt) = walls(ek_both, 6.0, 8.0, share_both);
        let (_, _, c_cen) = walls(ek_both, 6.0, 20.0, share_both);
        let (_, _, c_pes) = walls(ek_both, 5.5, 24.0, share_both);
        println!(
            "  per-walk B = E[K]·(L−C) − P, wall% = (B/76)·share — matched lane: optimistic (C=3.5,P=8) {m_b:+.2}c → {m_pw:+.1}%/walk → {m_opt:+.1}% wall | central (C=3.5,P=20) {m_cen:+.1}% wall | pessimistic (C=4,P=24) {m_pes:+.1}% wall"
        );
        println!(
            "  both literal lanes pooled (the route the redesign would sell): optimistic (C=3.5,P=8) {c_b:+.2}c → {c_pw:+.1}%/walk → {c_opt:+.1}% wall | central {c_cen:+.1}% wall | pessimistic {c_pes:+.1}% wall"
        );
        println!(
            "  break-even E[K] for B >= +8.0c: {:.2} (P=8 floor) .. {:.2} (optimistic prepare P=16) .. {:.2} (central P=20) .. {:.2} (pessimistic P=24)",
            break_even(8.0),
            break_even(16.0),
            break_even(20.0),
            break_even(24.0)
        );
        let decision = if m_pes >= 5.0 {
            "GO — the matched lane clears the +5% wall bar across the receipted constant band"
        } else if m_opt >= 5.0 {
            "MARGINAL — clears the bar only at the optimistic-prepare reading (P=8/C=3.5), not central/pessimistic"
        } else {
            "NO-GO — the matched lane does not clear the +5% wall bar at any receipted reading"
        };
        println!(
            "GO/NO-GO (receipted conversion, campaign bar >= +5% at wall): matched-lane best-case {m_opt:+.1}% wall (pessimistic {m_pes:+.1}%); both-lanes best-case {c_opt:+.1}% wall (pessimistic {c_pes:+.1}%). DECISION: {decision}"
        );
        println!(
            "TSV\tc2_pooled\tpooled\tmembers={}\twalksn={nwalks}\twalksm={mwalks}\trc={rc}\tsharem={:.4}\tshareb={:.4}\tEKn={ek_n:.4}\tEKm={ek_m:.4}\tEKstat={ek_stat_m:.4}\tEKboth={ek_both:.4}\tws_opt={m_opt:.3}\tws_cen={m_cen:.3}\tws_pes={m_pes:.3}\twb_opt={c_opt:.3}\twb_pes={c_pes:.3}\tdecision={decision}",
            totals.members,
            share_matched,
            share_both,
        );
    }
    if c3 {
        // Condition-3 pooled arithmetic in the receipt-#11 §4 conventions.
        // The window unit here is the match-path tree walk of width n
        // (not the 8-bit literal walk): a class's baseline chain cost is
        // n·L, its weight-map cell is its decoded bits (the walk counts ×
        // width), and the +5% wall conversion is
        // wall% = Σ_class walks·(E[K]·(L−C) − P) / (L · rc) · 100 — the
        // same B/(76)·share arithmetic the receipts compute walk-wise.
        const BAR: f64 = 8.0;
        const L_CHAIN: f64 = 9.5;
        let rc = totals.rcbits.max(1) as f64;

        let bits = |c: usize| totals.c3_bits[c];
        let walks = |c: usize| totals.c3_walks[c];
        let committed =
            |c: usize| -> u64 { (0..9).map(|k| (k as u64) * totals.c3_k_ml[c][k]).sum() };
        let committed_stat =
            |c: usize| -> u64 { (0..9).map(|k| (k as u64) * totals.c3_k_stat[c][k]).sum() };
        let ekw = |c: usize| -> f64 {
            if walks(c) == 0 {
                0.0
            } else {
                committed(c) as f64 / walks(c) as f64
            }
        };
        let ekst = |c: usize| -> f64 {
            if walks(c) == 0 {
                0.0
            } else {
                committed_stat(c) as f64 / walks(c) as f64
            }
        };

        let fam_walks: u64 = (0..spec_attr::C3_CLASS_COUNT).map(walks).sum();
        let fam_bits: u64 = (0..spec_attr::C3_CLASS_COUNT).map(bits).sum();
        let fam_committed: u64 = (0..spec_attr::C3_CLASS_COUNT).map(committed).sum();
        let fam_committed_static: u64 = (0..spec_attr::C3_CLASS_COUNT).map(committed_stat).sum();

        // The tree-window subpool: the classes a K≥4 window could serve at
        // all (multi-bit tree walks). The 1-bit decision classes
        // (is_match, rep decisions, the len choice bits) commit at most
        // their own width and cannot clear even the receipted P=8 floor
        // break-even of 2.67 — they are pooled separately.
        const TREE_CLASSES: [usize; 6] = [
            spec_attr::C3_LEN_LOW,
            spec_attr::C3_LEN_MID,
            spec_attr::C3_LEN_HIGH,
            spec_attr::C3_DIST_SLOT,
            spec_attr::C3_DIST_SPECIAL,
            spec_attr::C3_DIST_ALIGN,
        ];
        let tree_walks: u64 = TREE_CLASSES.iter().map(|c| walks(*c)).sum();
        let tree_bits: u64 = TREE_CLASSES.iter().map(|c| bits(*c)).sum();
        let tree_committed: u64 = TREE_CLASSES.iter().map(|c| committed(*c)).sum();

        let len_bits_total: u64 = (spec_attr::C3_LEN_CHOICE0..=spec_attr::C3_LEN_HIGH)
            .map(bits)
            .sum();
        let dist_bits_total: u64 = bits(spec_attr::C3_DIST_SLOT)
            + bits(spec_attr::C3_DIST_SPECIAL)
            + bits(spec_attr::C3_DIST_ALIGN);
        let recon_attr_special = totals.c3_special_attr as f64;
        let special_bits = bits(spec_attr::C3_DIST_SPECIAL) as f64;

        println!("== CONDITION 3: match-path tree-class arithmetic (census weight-mapped) ==");
        println!(
            "  rc bits {r}; match-path tree classes (decoded bits): is_match {am} ({pam}% of rc), rep-decisions {rp} ({prp}%), len {le} ({ple}%), dist trees {dt} ({pdt}%) — family sum {fam} ({pfam}%)",
            r = rc,
            am = bits(spec_attr::C3_IS_MATCH),
            pam = pct(bits(spec_attr::C3_IS_MATCH), rc as u64),
            rp = bits(spec_attr::C3_REP_DECISION),
            prp = pct(bits(spec_attr::C3_REP_DECISION), rc as u64),
            le = len_bits_total,
            ple = pct(len_bits_total, rc as u64),
            dt = dist_bits_total,
            pdt = pct(dist_bits_total, rc as u64),
            fam = fam_bits,
            pfam = pct(fam_bits, rc as u64),
        );
        println!(
            "  special-footer reconciliation: attr billed Σ 2^m probabilities = {sp:.0}, replay bills decoded bits = {spc:.0} (delta {sd:.0} = Σ(2^m − m), the attr cell's over-billing of tree-walk width)",
            sp = recon_attr_special,
            spc = special_bits,
            sd = recon_attr_special - special_bits,
        );
        // Census weight map rows (this run's attr slots, the receipts'
        // conventions): the two literal lanes (receipted #10-#12), the
        // family's tree classes above, and the out-of-family direct
        // distance (SLOT_DIST_DIRECT, as the residual of the slots).
        let lit_bits = (totals.normal_literals + totals.matched_literals) * 8;
        let direct_bits = totals.rcbits
            - lit_bits
            - bits(spec_attr::C3_IS_MATCH)
            - bits(spec_attr::C3_REP_DECISION)
            - len_bits_total
            - bits(spec_attr::C3_DIST_SLOT)
            - totals.c3_special_attr
            - bits(spec_attr::C3_DIST_ALIGN);
        println!(
            "  census weight map: normal-literal {ln} ({pln:.1}% of rc) + matched-literal {lm} ({plm:.1}%) = {lit} ({plit:.1}%) — receipts #10-#12's measured lanes | is_match + rep/len/dist trees = {fam} ({pfam:.1}%) — THIS receipt's class | direct-distance {direct} ({pdir:.1}%) — out of family, the receipted batched-asm rows",
            ln = totals.normal_literals * 8,
            pln = pct(totals.normal_literals * 8, totals.rcbits),
            lm = totals.matched_literals * 8,
            plm = pct(totals.matched_literals * 8, totals.rcbits),
            lit = lit_bits,
            plit = pct(lit_bits, totals.rcbits),
            fam = fam_bits,
            pfam = pct(fam_bits, totals.rcbits),
            direct = direct_bits,
            pdir = pct(direct_bits, totals.rcbits),
        );

        println!("  per class (row-ML): walks / bits / n-hat / E[K] / P(K>=4) / commit fraction E[K]/n-hat:");
        for (c, name) in C3_NAMES.iter().enumerate() {
            if walks(c) == 0 {
                println!("    {:<14} 0 walks", name);
                continue;
            }
            let nb = bits(c) as f64 / walks(c) as f64;
            println!(
                "    {:<14} {:>10} / {:>10}  n={:.3}  E[K] = {:6.3} (static {:6.3})  P(K>=4) = {:6.1}%  E[K]/n = {:.3}",
                name,
                walks(c),
                bits(c),
                nb,
                ekw(c),
                ekst(c),
                pct(totals.c3_k_ml[c][4..].iter().sum::<u64>(), walks(c)),
                ekw(c) / nb,
            );
        }
        let ek_fam = if fam_walks == 0 {
            0.0
        } else {
            fam_committed as f64 / fam_walks as f64
        };
        let ek_tree = if tree_walks == 0 {
            0.0
        } else {
            tree_committed as f64 / tree_walks as f64
        };
        println!(
            "  pooled family (all classes): walks {famw}, bits {famb} ({pfamb:.1}% of rc), E[K] per walk = {ekf:.3}, per-chain-bit commit fraction = {cf:.3} | tree-window subpool (multi-bit alphabets + dist trees): walks {tw}, bits {tb}, E[K] = {ekt:.3}",
            famw = fam_walks,
            famb = fam_bits,
            pfamb = pct(fam_bits, rc as u64),
            ekf = ek_fam,
            cf = fam_committed as f64 / fam_bits.max(1) as f64,
            tw = tree_walks,
            tb = tree_bits,
            ekt = ek_tree,
        );

        // Walk/wall conversions per class: B_c = E[K]_c·(L−C) − P per walk,
        // wall% = walks·B_c/(9.5·rc)·100 (the receipts' B/76·share form).
        let walls_class = |c: usize, lc: f64, p: f64| -> f64 {
            walks(c) as f64 * (ekw(c) * lc - p) * 100.0 / (L_CHAIN * rc)
        };
        let wall_pooled = |commit: u64, n: u64, lc: f64, p: f64| -> f64 {
            let b_pool = commit as f64 * lc - n as f64 * p;
            b_pool * 100.0 / (L_CHAIN * rc)
        };
        // Readings as receipted: optimistic (C=3.5, P=8, lc=6.0); central
        // (C=3.5, P=20, lc=6.0); pessimistic (C=4, P=24, lc=5.5).
        let fam_opt = wall_pooled(fam_committed, fam_walks, 6.0, 8.0);
        let fam_cen = wall_pooled(fam_committed, fam_walks, 6.0, 20.0);
        let fam_pes = wall_pooled(fam_committed, fam_walks, 5.5, 24.0);
        let tree_opt = wall_pooled(tree_committed, tree_walks, 6.0, 8.0);
        let tree_cen = wall_pooled(tree_committed, tree_walks, 6.0, 20.0);
        let tree_pes = wall_pooled(tree_committed, tree_walks, 5.5, 24.0);
        // Full-commit ceiling (the honest structural cap: E[K] = n on
        // every walk, committed = all of the walk's bits).
        let fam_ceil_opt = wall_pooled(fam_bits, fam_walks, 6.0, 8.0);
        let fam_ceil_cen = wall_pooled(fam_bits, fam_walks, 6.0, 20.0);
        let fam_ceil_pes = wall_pooled(fam_bits, fam_walks, 5.5, 24.0);
        let tree_ceil_opt = wall_pooled(tree_bits, tree_walks, 6.0, 8.0);
        let tree_ceil_cen = wall_pooled(tree_bits, tree_walks, 6.0, 20.0);
        let tree_ceil_pes = wall_pooled(tree_bits, tree_walks, 5.5, 24.0);

        println!("  wall conversions (B = E[K]·(L−C) − P; wall% = Σ walks·B / (9.5·rc)·100):");
        for (c, name) in C3_NAMES.iter().enumerate() {
            if walks(c) == 0 {
                continue;
            }
            println!(
                "    {:<14} optimistic {:+.2}% | central {:+.2}% | pessimistic {:+.2}% wall (share {:.1}% of rc)",
                name,
                walls_class(c, 6.0, 8.0),
                walls_class(c, 6.0, 20.0),
                walls_class(c, 5.5, 24.0),
                pct(bits(c), rc as u64),
            );
        }
        println!(
            "  family pooled: optimistic (C=3.5,P=8) {fam_opt:+.2}% wall | central {fam_cen:+.2}% | pessimistic {fam_pes:+.2}% | tree-window subpool: {tree_opt:+.2}% / {tree_cen:+.2}% / {tree_pes:+.2}%"
        );
        println!(
            "  full-commit ceiling (E[K] = n on every walk — fantasy depth, structural cap): family optimistic {fam_ceil_opt:+.2}% / central {fam_ceil_cen:+.2}% / pessimistic {fam_ceil_pes:+.2}% wall | subpool {tree_ceil_opt:+.2}% / {tree_ceil_cen:+.2}% / {tree_ceil_pes:+.2}%"
        );
        let break_even = |p: f64| (BAR + p) / 6.0;
        println!(
            "  break-even E[K] per walk for B >= +8.0c: {:.2} (P=8 floor) .. {:.2} (P=16) .. {:.2} (P=20) .. {:.2} (P=24) — per-walk gates are width-independent; the WIDTH ceilings cap the classes: n = 1,1,1,1,3,3,8,6,<=5,4",
            break_even(8.0),
            break_even(16.0),
            break_even(20.0),
            break_even(24.0)
        );
        let decision = if fam_pes >= 5.0 {
            "GO — the match-path tree classes clear the +5% wall bar across the receipted constant band"
        } else if fam_opt >= 5.0 {
            "MARGINAL — clears the bar only at the optimistic-prepare reading (P=8/C=3.5), not central/pessimistic"
        } else {
            "NO-GO — the match-path tree classes do not clear the +5% wall bar at any receipted reading"
        };
        println!(
            "GO/NO-GO (receipted conversion, campaign bar >= +5% at wall): family best-case {fam_opt:+.1}% wall (pessimistic {fam_pes:+.1}%); subpool best-case {tree_opt:+.1}% (pessimistic {tree_pes:+.1}%); full-commit ceilings {fam_ceil_opt:+.1}% (fam, opt) / {tree_ceil_opt:+.1}% (sub, opt) / {tree_ceil_pes:+.1}% (sub, pes). DECISION: {decision}"
        );
        println!(
            "TSV\tc3_pooled\tpooled\tmembers={}\trc={rc}\tfamw={famw}\tfamb={famb}\ttreew={tw}\ttreeb={tb}\tEKfam={ekf:.4}\tEKtree={ekt:.4}\tEKfamstat={ekfs:.4}\tcomf={comf}\tcomt={comt}\twf_opt={fam_opt:.3}\twf_cen={fam_cen:.3}\twf_pes={fam_pes:.3}\twt_opt={tree_opt:.3}\twt_cen={tree_cen:.3}\twt_pes={tree_pes:.3}\twceil_opt={fam_ceil_opt:.3}\twsceil_opt={tree_ceil_opt:.3}\twsceil_pes={tree_ceil_pes:.3}\trecon={recon:.0}\tdecision={decision}",
            totals.members,
            rc = rc,
            famw = fam_walks,
            famb = fam_bits,
            tw = tree_walks,
            tb = tree_bits,
            ekf = ek_fam,
            ekt = ek_tree,
            ekfs = if fam_walks == 0 { 0.0 } else { fam_committed_static as f64 / fam_walks as f64 },
            comf = fam_committed,
            comt = tree_committed,
            recon = recon_attr_special - special_bits,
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
