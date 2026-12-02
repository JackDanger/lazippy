# Study(decode): reopening condition 1 measured — position-majored run-keyed freeze rows commit E[K] = 2.07/2.06, NO-GO recorded

**Ledger #11 (`decode-redesign` family) — measurement receipt, no
implementation.** Instrument: `examples/spec_depth.rs` `--h81` +
`src/decode/spec_attr.rs` H81 rows (feature `spec-attr`, the receipt-#10
pattern: the two engine hooks stay compile-to-no-op without the feature,
and the default `cargo run --release --example spec_depth --` census
output is byte-identical to receipt #10's on every staged member — the
instrument mode is opt-in via the flag).

## 0. Disposition (read this first)

**NO-GO.** Receipt #10's §8 reopened the family on condition 1: "a
hypothesis class that lifts the *litter-mass-weighted* E[K] ≥ ~4 on the
census mix (… position-majored tables keyed by the sub-row + a prev-byte
run pattern)". Both named arrangements of that class are now measured on
the census mix (199,622,433 normal-literal walks, 1.597 G normal-lit
bits, 24 members — squishy 19 + 5 silesia representatives), under the
same replay-identical-verify rules as receipt #10's models:

- **H-A (hypothesis class, keys: position bucket × prev-byte run
  class; 40 slots): pooled E[K] = 2.071** (P(K≥4) = 25.5%);
- **H-B (§8.1 exact spec, keys: position bucket × sub-row × prev-byte
  run class; 320 slots): pooled E[K] = 2.062** (P(K≥4) = 24.7%);
- production row-ML (the receipt-#10 (b) model, same walks, same
  instrumentation): **pooled E[K] = 2.127**, P(K≥4) = 25.4%.

The class lands **0.06–0.07 bits below** the row-ML baseline it was
meant to beat — not above the ≥ ~4 gate, and not even above the
baseline. The mechanism, read off the same numbers, is structural, not
a tuning shortfall: (i) the run-pattern key is massless — **99.55% of
census literal walks sit on a fresh previous byte** (r = 1) because the
matched lane already absorbs every run before literals see it, so even
granting every r ≥ 2 walk a full 8-bit commit caps the pooled number at
**2.098**; (ii) on the mass members the gathered rows' ML curves are
level-flat coin flips (movie 51.3% every level, photo 50.4%, parquet
57–60%) — the class's key space is a repartition of contextual
information the production rows already carry, and repartitioning
cannot create skew. The two arithmetic prongs are closed with data
below (§4): measured 2.07/2.06 miss every break-even in receipt-#10
§6's band — the most favorable prepare reading alone (P = 8 c) still
puts the bar at E[K] ≥ 2.67 — let alone the optimistic 4.0, central
≈ 4.7, or pessimistic 5.33. Conditions 2 and 3 remain the family's only
reopening paths (§6).

## 1. NOT-IMPLEMENTED framing, and the legality surface measured

This is a measurement receipt, not an implementation: no production
behavior changed (§5's byte-diff gates). The hypothesis class is
measured under receipt #10's ledger legality:

- **I1 (frozen replay ≡ sequential) is the verify model.** Each walk
  reads its gathered row frozen at walk start; the walk's eight visited
  slots are level-distinct (one per walk bit) and each adapts exactly
  once with the true bit after its measure, so a slot never updates
  mid-walk and the I1 identity carries over to the gathered
  position-major row verbatim (per-walk snapshot = sequential
  decisions). The row is **read** — the probability-blind forms stay
  receipted dead (blind-verify corruption 20.6% of steps, receipt #10
  I4; the mid-band counters re-print identical readings in the same
  run).
- **Replay over the production walk stream.** The parse (which bytes
  walk as literals, in which order/contexts) is the production
  encoder's; the hypothetical arrangement is simulated over the stream
  it produced, adapting with the production shift-5 update equations
  (asserted bit-exact against the live `RangeDecoder::decode_bit` in
  the instrument's unit test). A real prototype would re-derive the
  stream under the new model; that differential is exactly what a
  condition-1 GO would have had to absorb — and with the class failing
  on this side of it, the receipt closes before it matters.
- **Matched-literal walks (52.3% of census rc bits with the other
  out-of-window lanes) are excluded** from both measurement and
  adaptation — receipt #10's declared boundary. The gate arithmetic in
  §4 therefore claims zero dilution credit beyond the measured 47.7%
  normal-literal conversion share (which this run reproduces exactly:
  1,596,979,464 / 3,347,436,072 rc bits = 47.7%).

## 2. The instrument (in-repo, `--h81`)

`src/decode/spec_attr.rs` gains the H81 block (feature-gated like the
rest): two hypothetical rows, `run_class_of` (the prev-byte trailing
equal-run class, r − 1 in 0..=4), `h81_adapt` (the production shift-5
equations), per-walk H81 measurement riding the existing
`literal_begin`/`literal_end` hooks (the hook gains two read-only
arguments: the walk's sub-coder index and run class — both read-only,
no-op-recompiled without the feature), and
`h81_reset`/`h81_take_snapshot` (the read-and-reset pattern).
`examples/spec_depth.rs --h81` prints, per body: both arrangements'
K histograms, P(K≥4), per-level ML curves, run-class occupancy, and a
`TSV h81 …` machine row; the totals block pools the same. The default
run (no flag) is untouched.

Keys (fixed here so no ambiguity survives):

- **H-A**: slot for walk bit level `j` = `(position bucket j, prev-byte
  run class)`. No sub-row — the class with minimal keys.
- **H-B**: slot for walk bit level `j` = `(position bucket j, sub-row =
  prev_byte >> 5, prev-byte run class)` — the receipt-#10 §8.1 exact
  spec's "position-majored tables keyed by the sub-row + a prev-byte
  run pattern". All slots start at the band mid (1024); ML guess = 0
  iff `p ≥ 1024` (the receipted convention).

## 3. Measured distribution (census mix; 24 members; 199,622,433 walks)

Pooled (walk-weighted — and literal-mass-weighted identically: mass =
walks × 8) histograms:

| model | E[K] | K=0 | K=1 | K=2 | K=3 | K=4 | K=5 | K=6 | K=7 | K=8 | P(K≥4) |
|---|---|---|---|---|---|---|---|---|---|---|---|
| row-ML (receipt-#10 baseline, same walks) | **2.127** | 48.6% | 13.0% | 8.7% | 4.3% | 2.3% | 2.4% | 7.3% | 3.1% | 10.3% | 25.4% |
| H-A (pos × run class) | **2.071** | 48.7% | 13.0% | 8.5% | 4.2% | 2.2% | 2.4% | 9.2% | 5.0% | 6.6% | 25.5% |
| H-B (pos × sub-row × run class) | **2.062** | 48.6% | 13.0% | 9.0% | 4.6% | 2.5% | 2.6% | 7.1% | 4.1% | 8.3% | 24.7% |

(count pool-check: the pooled H-B cells sum to 199,622,433.) The
baseline row reproduces receipt #10's census-aggregate histogram exactly
(squishy-19 sub-pool: 198,567,868 walks, 36,743,419 matched walks, K
cells 96.7/25.8/17.2/8.4/4.4/4.8/14.5/6.2/20.6 M, E[K](b) = 2.1256 →
2.13, E[K](a) = 1.0807 → 1.08, P(K≥4) = 25.4%).

Per-member (the mass context that decides the arithmetic — normal-lit
bits as the share of the member's rc bits):

| member | E[K] row-ML | E[K] H-A | E[K] H-B | lit-share |
|---|---:|---:|---:|---:|
| ecoli.fastq | 5.65 | 5.52 | 5.73 | 0.0% |
| data.csv | 4.33 | 3.36 | 4.28 | 0.3% |
| data.json | 4.29 | 2.98 | 4.23 | 1.7% |
| access.log | 3.91 | 3.03 | 3.89 | 2.4% |
| dickens | 3.97 | 3.47 | 3.87 | 0.9% |
| markup.xml | 3.93 | 3.60 | 3.81 | 1.2% |
| webster | 3.84 | 3.60 | 3.78 | 1.7% |
| dickens (silesia) | 3.87 | 3.36 | 3.76 | 1.0% |
| monorepo.tar | 3.47 | 2.86 | 3.42 | 2.5% |
| data.sqlite | 3.20 | 2.76 | 3.12 | 3.0% |
| xml (silesia) | 3.12 | 2.68 | 2.89 | 7.1% |
| minjs.min.js | 3.09 | 2.77 | 3.03 | 7.9% |
| aozora.txt | 2.71 | 2.58 | 2.68 | 1.9% |
| engine.wasm | 2.82 | 2.70 | 2.75 | 11.7% |
| symbols.dwarf | 2.34 | 2.33 | 2.25 | 11.2% |
| tool.bin | 2.32 | 2.24 | 2.26 | 17.6% |
| weights.safetensors | 2.26 | 2.21 | 2.19 | 60.0% |
| armexe.elf | 1.90 | 1.71 | 1.76 | 26.7% |
| winexe.exe | 1.74 | 1.50 | 1.67 | 18.3% |
| ooffice (silesia) | 1.78 | 1.45 | 1.67 | 19.9% |
| data.parquet | 1.57 | 1.52 | 1.55 | 61.7% |
| reymont (silesia) | 1.57 | 1.34 | 1.57 | 2.2% |
| movie.mp4 | 1.07 | 1.06 | 1.05 | 86.4% |
| photo.jpg | 1.05 | 1.01 | 1.03 | 85.3% |

Readings:

- **The mass members do not move.** The 60–86% mass holders (photo,
  movie, parquet, weights) sit at E[K] ≈ 1.0–2.2 under every
  arrangement, no arrangement reaching even 1.6 anywhere on the mass
  lane. H-B sometimes *loses* depth on them (movie 1.066 → 1.045),
  H-A never gains more than noise.
- **The text-side high-K members lose depth under the rearrangement**
  (data.json 4.29 → 2.98 H-A; access.log 3.91 → 3.03; monorepo 3.47 →
  2.86): the production byte-major rows already specialize per
  (prev-byte-top-3, tree-node) — spreading those statistics over a
  position-major table cannot recoup it. Only ecoli.fastq ticks up
  (5.65 → 5.72 H-B) at 0.0% of rc-bit mass.
- **The run-pattern key is massless on the census.** Prior-byte trailing
  run class r = 1 covers **99.55%** of census walks (0.41% r = 2, 0.03%
  r = 3, ~0% beyond; none of the mass members above 0.8% at r ≥ 2).
  LZMA's matched lane absorbs the runs that would create run-key mass;
  what remains to the literal lane is fresh-byte walks. The
  granted-mass cap for the whole class: grant every r ≥ 2 walk a full
  K = 8 commit — pooled E grows only to **2.098**. No reading of the
  class approaches ~4 through the run key.
- **Mass-member ML curves are level-flat under both arrangements**
  (movie 51.3/50.9 — every level; photo 50.4/51.0; parquet 57–60 /
  58–61): the class cannot start a walk with a biased first bit, the
  same "hottest node at mid" shape the receipt opened on, and
  rearrangement pays nothing here because nothing in
  (position × sub-row × run class) correlates with the walk's leading
  bit beyond what the production sub-row already keys.

## 4. The arithmetic (§6 constants, honestly charged)

Measured census share: normal-literal bits are **47.7%** of rc bits
(1,596,979,464 / 3,347,436,072) — the receipt's conversion factor
reproduced exactly. Chain constants as receipted: L ≈ 9.5 c/bit of
serial chain, committed-bit cost C ≈ 3.5–4 c, prepare P priced
8–24 c/bar-8.0 c; baseline 76 c/walk; the +5% wall bar needs B ≥ +8.0 c.

| model | E[K] | optimistic (C=3.5, P=8) | central (C=3.5, P=20) | pessimistic (C=4, P=24) |
|---|---|---|---|---|
| H-A | 2.071 | +4.4c → +2.8% wall | −7.6c → −4.8% wall | −12.6c → −7.9% wall |
| H-B | 2.062 | +4.4c → +2.7% wall | −7.6c → −4.8% wall | −12.7c → −7.9% wall |
| row-ML | 2.127 | +4.8c → +3.0% wall | −7.2c → −4.5% wall | −12.3c → −7.7% wall |

Break-even E[K] for the campaign bar: **4.0** (optimistic prepare,
C=3.5/P=16) .. **5.33** (pessimistic), central ≈ 4.7, and **2.67** even
at the P = 8 c floor — measured 2.07/2.06 clears none of them, the
floor included. The hypothesis gate's two prongs: (2a) mass-weighted
census E[K] ≥ ~4 — **failed with 2.07/2.06 vs 4.0–5.3**; (2b) the
matched lane's dilution stays inside the arithmetic — it does (the
0.477 conversion is unconditional and this run reproduces it exactly),
but that honesty is what makes the miss fatal: a perfect prepare cost
proof could not rescue +2.8%-at-wall. Condition 1 closes with data for
both of its named keys (the loose H-A and the exact H-B spec).

## 5. Gates run (this branch)

- **Baseline reproduction (receipted census-mix E[K] exactness)** —
  default `cargo run --release --example spec_depth --` over the staged
  members squishy-19 + silesia-5:
  - squishy-19 pool: 198,567,868 normal walks, 36,743,419 matched
    (15.6%), K(b) cells 96.7/25.8/17.2/8.4/4.4/4.8/14.5/6.2/20.6 M,
    E[K](b) = 2.1256 → **2.13**, E[K](a) = 1.0807 → 1.08, P(K≥4) =
    25.4% — receipt #10 §5 verbatim, all 24 receipt-table member rows
    within rounding;
  - free-argument bench body stands (normal 129,873 / matched 587 /
    is_match 133,025 / rc total 1,205,509 — the decode-attr numbers).
- **No-perturbation proof** — the 24-member census output of this
  branch's binary (default mode) is byte-identical to the pristine
  `49ff54d` binary's (diffed full-text; the only differing line is the
  `ms=` wall-clock column of each TSV row; the timing column is the one
  non-deterministic cell, and the code path is provably untouched:
  feature-gated H81 folds over read-only captured state).
- `cargo test`: **73 passed / 0 failed** default;
  `cargo test --features decode-attr,spec-attr`: **82 passed / 0
  failed** (78 receipted + 4 new H81 tests: production-rule adaptation
  asserted against the live coder, run-class bucketing, per-walk freeze
  + sub-row key independence, fold/reset).
- `cargo fmt --check` clean; `cargo clippy --all-targets -- -D
  warnings` clean on both feature sets (repo pre-commit pattern).
- `--h81` paired references: bench sample E[K] H-A 1.001 / H-B 0.997
  (row-ML 1.000); the benches' 2 MiB `fixtures::mixed` shape (verbatim
  ported generator) E[K] H-A 0.996 / H-B 0.995 (row-ML 0.994) — the
  class buys nothing on the engineered bodies either, where 99.6% of
  walks are also fresh-prev.

## 6. Ledger entry

```
#11  study(decode) — closing receipt for decode-redesign reopening
     condition 1: position-majored probability tables keyed by the
     (sub-row,) prev-byte run pattern
     instrument: spec_depth --h81 (feature spec-attr, spec_attr H81 rows)
     measure: H-A (pos x run class) E[K] = 2.071, H-B (pos x sub-row x
              run class, the condition-1 exact spec) E[K] = 2.062, vs
              row-ML 2.127 on the same walks; mass-weighted mix share
              47.7% reproduced; run-class mass 0.45% (r>=2) => granted-
              mass cap 2.098; mass members flat at 1.0-2.2 (51-60%
              level curves)
     gate: condition-1 prong E[K] >= ~4 (mass-weighted census mix);
           measured 2.07/2.06 — below the baseline it proposed to beat
           and below even the optimistic-prepare break-even floor 2.67
     decision: NO-GO recorded; decode-redesign reopening conditions
           2 (matched-literal hypothesis lane, 9.0% of rc bits) and 3
           (cross-row legality past I3, or explicit rep/len/dist
           extension with I1/I2 discipline) remain the family's only
           reopening paths. No production code changed: feature-gated
           instrument rows + 2 read-only hook parameters; default
           census output byte-identical (proved by full-text diff).
```

*Reproduction: `cargo run --release --example spec_depth
--features decode-attr,spec-attr -- --h81 <24 members>` — the member
list and per-member `TSV h81` rows summarized above; the
decode-attr-body and `fixtures::mixed(2 MiB)` paired references print
under `spec_depth --h81` with no file list.*
