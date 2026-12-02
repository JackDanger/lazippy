# Study(decode): reopening condition 2 measured — the matched-literal lane commits row-ML E[K] = 1.88 pooled, the pooled arithmetic stays under the wall bar, NO-GO recorded

**Ledger #12 (`decode-redesign` family) — measurement receipt, no
implementation.** Instrument: `examples/spec_depth.rs --c2` +
`src/decode/spec_attr.rs` C2 rows (feature `spec-attr`, the receipt-#10/#11
pattern: the new engine hook compiles to a no-op without the feature, and
the default `cargo run --release --example spec_depth --` census output is
byte-identical to receipt #11's on every staged member — the instrument
mode is opt-in via the flag).

## 0. Disposition (read this first)

**NO-GO — with a real measured fact on the books.** Receipt #10 §8
condition 2 names the matched-literal lane: "a matched-literal hypothesis
model covering its census share (9.0% of rc bits; 56–92% of walks where it
is the dominant lane), since I3 keeps cross-symbol windows out of the
family and the normal-literal walk alone cannot carry the wall". Condition
2 is now measured on the census mix under the same replay-identical-verify
rules (I1, the receipt-#10 model pair) with the matched walk's own frozen
row snapshot, and both halves of the question are answered with data:

- **The lane is real and its depth is real.** The engine's matched-literal
  walk (match-biased node chain over the same `0x300` sub-row table the
  normal lane reads, biased by the `dict.get_byte(reps[0])` leading-run
  byte read before the walk) visits each node at most once per walk, so
  the I1 frozen-replay identity carries over verbatim — machine-checked
  against the live `RangeDecoder` by the instrument's new test. On the
  run-dominated text members the matched lane's row-ML E[K] runs **4.7–5.9
  (data.csv 5.26, data.json 5.13, data.sqlite 4.85, ecoli.fastq 5.95,
  access.log 4.72)** — *deeper than the normal lane on the same members*
  (4.3 there) — and the commit demonstrably rides the leading-run
  structure: on the members where the stream truly continues a run, the
  walk's first bits are the run byte's bits (data.csv per-level agreement
  100/96.8/96.3/85.8%, ecoli 100/99.8/100.0/95.9%), the match-biased slots
  have memorized exactly that continuation, and the commit length tracks
  the leading-run prefix. The mechanism the condition asked about — "the
  leading run dominates as the divergence source" — is confirmed, not
  refuted.
- **The mix arithmetic fails the bar anyway — decisively.** The census
  matched-lane mass sits on the members that do not speculate: 79.9% of
  all 37,759,897 matched walks belong to `weights.safetensors` alone
  (row-ML E[K] = 1.61, level-0 agreement 47.7% — the run byte is
  anti-correlated with the next byte in aligned float rows), and the 8
  members with row-ML E[K] ≥ 4.0 hold only
  **4.63%** of matched-walk mass. Pooled at the mix, the matched lane
  commits **E[K] = 1.877** — *below the normal lane it was meant to rescue*
  (2.127 on the same decode) and under every break-even in the receipted
  band, the 2.67 optimistic-prepare floor included. The whole condition-2
  route (both literal lanes at their measured depths over their real
  conversion share, 56.7% of census rc bits) lands at **+3.4% wall at the
  optimistic floor and −5.6% (central) / −9.3% (pessimistic)** against the
  ≥ +5% bar. And the lane is structurally incapable of carrying the bar
  on its own share even at perfect commits: E[K] = 8 on every matched walk
  converts to only **+4.75% wall** (9.0% share; the both-lanes
  perfect-commit ceiling is +29.9%, so the pool arithmetic is not
  structurally capped — the measured depths are).

Condition 2 closes with data exactly as receipts #10/#11 did. The lane
keeps a measured-depth ledger (§3) for any future reopening route; what
remains open is condition 3 only — with the added footnote that the
family's within-window surface is now fully measured on both literal
lanes (56.7% of rc bits at pooled E[K] = 2.09), so a condition-3 route
must earn its mass from the rep/len/dist trees (~34% of census rc bits)
under the same I1/I2 discipline.

## 1. NOT-IMPLEMENTED framing, and the legality surface measured

This is a measurement receipt, not an implementation: no production
behavior changed (§6's byte-diff gates). The matched-lane models are
measured under receipt #10's ledger legality:

- **I1 (frozen replay ≡ sequential) is the verify model.** Each matched
  walk reads the full `0x300` row frozen at walk start — the same row the
  normal-lane hook captures: the matched walk reuses the
  `literal_probs[sub]` table the previous byte selected, exactly as the
  normal lane does; its content is one table, and the difference vs the
  normal walk is only WHICH slots are visited. The engine's matched chain
  visits each node at most once per walk: while-agreeing levels read
  `0x100 + 0x100·m_j + symbol_j` (keyed by the run byte's bit `m_j`,
  symbol strictly growing), and after the first divergent bit the walk
  decays onto the normal-tree slots `symbol_j` (all below `0x100`) — both
  regimes level-distinct, so a slot never updates mid-walk and the frozen
  replay reproduces the sequential decisions bit for bit. Machine-checked:
  the new `matched_replay_reproduces_sequential_decode` test encodes 256
  scripted matched walks plus two deterministic guards through the real
  `RangeEncoder`/`RangeDecoder` and asserts the replay's
  `(code, range, bound, decision, node)` per step — including walks that
  pull a byte mid-window and walks that stay in the biased lanes
  throughout.
- **The match-byte context is decode-time state, not a fork.** The walk's
  bias (the leading-run byte) is `dict.get_byte(reps[0])` — read by the
  engine BEFORE the walk (engine `decode_literal`'s matched branch), a
  dictionary lookup on already-decoded state. No cross-symbol fork is
  opened: the window stays one 8-bit walk whose lane selection
  (normal-vs-matched via `is_match`, and the rep decision) is out of
  window to exactly the same extent it was in receipt #10 (I3 unchanged).
- **Replay over the production walk stream.** The parse (which bytes walk
  the matched lane, in what order/contexts) is the production encoder's;
  the replay observes the production rows and adapts nothing. A real
  prototype would re-derive the stream under the new model; that
  differential is what a condition-2 GO would have had to absorb — and
  with the pooled arithmetic failing on this side of it, the receipt
  closes before it matters.
- **The row is read.** The probability-blind verify forms stay receipted
  dead (I4, 20.6% step corruption); the matched-lane measurement rides
  the same I1 discipline, reading the frozen row.

## 2. The instrument (in-repo, `--c2`)

`src/decode/spec_attr.rs` gains the C2 block (feature-gated like the
rest): `MatchedWalkState` (frozen full-row snapshot `(probs[0x300], code,
range, match_byte)`), `matched_begin` (one new engine hook riding the
matched branch, compile-to-no-op without the feature), `matched_replay`
(the matched chain's step-exact mirror of `decode_bit`: normalize →
bound → decision → updates, over the match-biased node chain),
`fold_matched` (per-walk fold into the commit-depth histograms plus the
leading-run columns), `c2_reset`/`c2_take_snapshot` (the read-and-reset
pattern). `examples/spec_depth.rs --c2` prints, per body: the
matched-lane row-ML and static zero-info E[K] histograms, P(K≥4), the
matched-lane ML curve, the per-level leading-run agreement curve, the
leading-agreement-length histogram, and a `TSV c2 …` machine row; the
totals block pools the same and prints the weight-mapped arithmetic and
the GO/NO-GO decision in the receipt-#11 §4 conventions. The default run
(no flag) is untouched.

Key definitions, fixed here so no ambiguity survives:

- **matched-lane row-ML** (the candidate's regime): at each true node the
  hypothesis guesses 0 iff the frozen probability at that node is ≥ 1024
  (the receipted convention — `p` models P(bit = 0)); the commit length is
  the ML path's leading agreement with the true bits, read on the
  match-biased chain. Verified replay-identically (I1).
- **matched-lane static zero-information**: the all-mid degeneration —
  commit = the walk's leading zero bits (the byte's shape formula,
  unchanged by the lane).
- **leading agreement length** (`lead`): the first level at which the
  walk's bit disagrees with the run byte's bit (8 = the byte copies the
  run exactly) — the statistic that answers "what does the leading-run
  structure buy": a run-byte-continuation hypothesis would commit exactly
  this.

## 3. Measured distribution (census mix; 24 members; 37,759,897 matched walks)

Pooled rows (walk-weighted == literal-mass-weighted; mass = walks × 8,
every walk commits the same 8 bits):

| model | pooled E[K] | K=0 | K=1 | K=2 | K=3 | K=4 | K=5 | K=6 | K=7 | K=8 | P(K≥4) |
|---|---|---|---|---|---|---|---|---|---|---|---|
| matched-lane row-ML (replay-identical verify) | **1.877** | 42.8% | 17.7% | 12.2% | 7.1% | 4.3% | 3.1% | 4.2% | 1.8% | 6.7% | 20.2% |
| matched-lane static zero-info | **1.134** | 46.9% | 20.3% | 19.7% | 5.9% | 3.4% | 1.9% | 1.0% | 0.5% | 0.4% | 7.2% |
| normal-lane row-ML (same decode; receipt-#10/#11) | 2.127 | 48.6% | 13.0% | 8.7% | 4.3% | 2.3% | 2.4% | 7.3% | 3.1% | 10.3% | 25.4% |
| both literal lanes pooled (the whole route) | **2.087** | 47.7% | 13.8% | 9.2% | 4.7% | 2.6% | 2.5% | 6.8% | 2.9% | 9.8% | 24.6% |

(counts for the matched-lane row: 16.2M / 6.7M / 4.6M / 2.7M / 1.6M /
1.2M / 1.6M / 0.7M / 2.5M walks; both-lanes pool = 237,382,330 walks over
1,899,058,640 literal bits.)

The matched-lane ML curve: **(level 0) 57.2 / 66.1 / 61.2 / 60.7 / 60.2 /
59.2 / 56.4 / 58.7%** — the top node is better than a coin flip (the
normal lane's is 51.4% on the same decode) but the deeper levels never
build the skew the receipted normal-lane curve shows on its
commit-carrying members (74.5–71.7% at levels 2–5); the pooled
leading-run agreement curve is
**53.8 / 62.6 / 61.2 / 59.6 / 58.7 / 56.1 / 50.1 / 49.3%**, and the pooled
leading-agreement-length histogram is 46.2 / 19.4 / 10.8 / 7.1 / 4.5 /
4.2 / 5.4 / 2.3 / 0.0% (mean 1.50 bits — a run-byte-continuation
hypothesis would commit E[lead] = 1.50, *shallower* than the row-ML
1.877; the biased slots buy more than the raw run byte does).

Per-member (the mass context that decides the arithmetic — matched walks
and their member walk share; normal-lane row-ML E[K] from receipt #10/11
on the same decode):

| member | matched walks | matched walk share | E[K] row-ML | E[K] static | normal-lane E[K](b) |
|---|---:|---:|---:|---:|---:|
| ecoli.fastq | 25,739 | 91.7% | **5.945** | 1.879 | 5.65 |
| data.csv | 39,081 | 74.7% | **5.258** | 1.618 | 4.33 |
| data.json | 67,373 | 70.0% | **5.129** | 1.665 | 4.29 |
| data.sqlite | 1,370,051 | 73.5% | **4.853** | 1.392 | 3.20 |
| access.log | 55,531 | 43.2% | **4.720** | 1.562 | 3.91 |
| reymont (silesia) | 29,174 | 37.9% | 4.650 | 1.505 | 1.57 |
| aozora.txt | 109,197 | 56.7% | 4.229 | 0.018 | 2.71 |
| markup.xml | 51,615 | 64.0% | 4.081 | 1.183 | 3.93 |
| dickens | 84,333 | 64.3% | 3.999 | 1.162 | 3.97 |
| xml (silesia) | 22,195 | 31.4% | 3.976 | 1.395 | 3.12 |
| dickens (silesia) | 73,610 | 63.5% | 3.875 | 1.225 | 3.87 |
| webster (silesia) | 406,032 | 63.7% | 3.828 | 1.179 | 3.84 |
| minjs.min.js | 96,562 | 48.7% | 3.501 | 1.386 | 3.09 |
| monorepo.tar | 341,205 | 54.5% | 3.458 | 1.336 | 3.47 |
| engine.wasm | 43,510 | 43.3% | 2.892 | 2.328 | 2.82 |
| data.parquet | 842,145 | 8.5% | 2.350 | 2.049 | 1.57 |
| symbols.dwarf | 60,552 | 55.4% | 2.159 | 1.644 | 2.34 |
| tool.bin | 2,874,429 | 41.4% | 2.077 | 1.423 | 2.32 |
| winexe.exe | 227,152 | 42.8% | 2.034 | 1.098 | 1.74 |
| ooffice (silesia) | 485,467 | 41.5% | 1.975 | 1.281 | 1.78 |
| movie.mp4 | 135,369 | 1.1% | 1.755 | 1.254 | 1.07 |
| armexe.elf | 83,481 | 32.8% | 1.722 | 1.439 | 1.90 |
| weights.safetensors | **30,153,966** | 15.4% | **1.610** | 1.060 | 2.26 |
| photo.jpg | 82,128 | 1.3% | 1.338 | 0.895 | 1.05 |

Readings:

- **The text/high-K members are where the condition's hypothesis lives —
  and the data agree with it.** Where the stream continues runs
  (structured text, logs, the AGCT runs of ecoli), the match-biased slots
  commit deep: per-level agreement starts at 91–100% and decays with the
  run (data.csv **100 / 96.8 / 96.3 / 85.8 / 67.5 / 52.6 / 45.8 / 40.6%**
  — the commit length lands exactly where the run prefix ends; ecoli
  **100 / 99.8 / 100.0 / 95.9 / 73.9 / 50.5 / 43.6 / 39.9%**; data.sqlite
  **91.6 / 84.8 / 78.1 / 70.1 / 61.4 / 52.4 / 47.0 / 42.0%**), and the
  row-ML E[K] tops the normal lane's on the same members (sqlite 4.85 vs
  3.20; access.log 4.72 vs 3.91; markup.xml 4.08 vs 3.93; aozora 4.23 vs
  2.71). The matched lane is the *deeper* literal lane wherever runs
  matter. (Notably the lead histogram's full-copy bucket is **0
  everywhere** — the census encoder never leaves a byte==run-byte literal
  on the matched lane; a short rep match already took it, receipt-#11's
  finding again. The K=8 tail is the row-ML committing through the
  adapted biased slots, not a literal copy of the run.)
- **But the mass sits where the run byte predicts nothing.** 79.86% of
  census matched-walk mass is `weights.safetensors`, whose matched lane
  commits E[K] = 1.61 with a *below-coin* level-0 agreement
  (**47.7%** — in aligned float rows the rep-0 probe byte's MSB
  anti-correlates with the next byte's MSB); its agreement curve never
  exceeds 60.5%. `tool.bin` (2.87M walks) commits 2.08; `data.parquet`
  (0.84M) 2.35. The 8 members with row-ML E[K] ≥ 4.0 hold
  **1,747,761 walks = 4.63%** of matched mass (their pooled
  E[K] within the clearers' pool is 4.82 — the arithmetic works exactly
  where the runs are real).
- **The whole-window reading follows.** Both literal lanes pooled over
  their real shares: E[K] = 2.087 (normal 2.127 on 47.7%, matched 1.877
  on 9.0% of rc bits). The matched lane *dilutes* the pooled literal
  number rather than lifting it.
- **The granted-mass cap (the same corrective reading #11 used):** grant
  every walk on a ≥ 4.0-EKml member a full K = 8 commit — pooled E[K]
  lifts only to **2.024**. Even at fantasy depth on the clearers plus
  measured depth everywhere else, the lane cannot reach the 2.67
  optimistic-prepare floor.

## 4. The arithmetic (§6 constants, honestly charged)

Measured census (all cells of this run): rc bits
**3,347,436,072**; normal-literal bits 1,596,979,464 (47.7% — receipt
reproduced exactly); matched-literal bits **302,079,176 (9.02% — the
receipt's 9.0% reproduced)**; combined literal-lane conversion
**1,899,058,640 = 56.7% of rc bits**. Chain constants as receipted:
L ≈ 9.5 c/bit of serial chain, committed-bit cost C ≈ 3.5–4 c, prepare P
priced 8–24 c/bar-B = E[K]·(L−C) − P; baseline 76 c/walk; the +5% wall
bar needs B ≥ +8.0 c.

| route | pooled E[K] | optimistic (C=3.5, P=8) | central (C=3.5, P=20) | pessimistic (C=4, P=24) |
|---|---|---|---|---|
| matched lane alone (share 9.02%) | 1.877 | +3.3c → +4.3%/walk → **+0.39% wall** | −1.04% wall | −1.62% wall |
| both literal lanes (share 56.7%) | 2.087 | +4.5c → +6.0%/walk → **+3.38% wall** | −5.6% wall | −9.3% wall |
| matched lane at fantasy depth E[K] = 8 (share 9.02%) | 8.0 | +40c → +52.6%/walk → **+4.75% wall** — still under the +5% bar | +3.3% wall | +2.4% wall |
| both lanes at fantasy depth E[K] = 8 (share 56.7%) | 8.0 | +29.8% wall | +20.9% wall | +14.9% wall |

Break-even E[K] for the campaign bar: **2.67** (P = 8 floor) .. **4.00**
(optimistic prepare, P = 16), central ≈ 4.67, **5.33** (pessimistic) —
the receipt-#10/11 band, reproduced. Measured on the census mix:

- matched-lane row-ML **1.877** — under every break-even including the
  floor, and 0.25 bits *below the normal lane it was meant to rescue*;
- the whole condition-2 route (both lanes pooled) **2.087** — also under
  every break-even; best-case wall +3.38% vs the +5% bar;
- the granted-mass cap for the ≥ 4.0-EKml members: 2.024, floor-rejected
  as above.

The +5% bar therefore fails at every measured reading, and the
desperation readings fail too: the matched lane cannot carry the wall on
its own 9.0% share even at perfect commits (+4.75% ceiling), a both-lanes
route misses at +3.38% optimistic with negative central/pessimistic
readings, and the historical discount pattern this ledger applies to
optimistic upper bounds (PGO's +1.9% realization, the boundary work's
−2.25%) has never once landed above the floor reading. Honest verdict:
**condition 2 closes NO-GO on the wall arithmetic.**

## 5. Disposition and remaining reopening paths

- **Condition 2: measured NO-GO.** The matched-literal hypothesis lane
  exists and works (I1, replay-identical verify, confirmed leading-run
  mechanism), reaches row-ML E[K] = 4.7–5.9 exactly on run-dominated
  text — but that surface holds 4.63% of the lane's mass; the
  mass-carrying 79.9% (weights.safetensors) commits 1.61; the mix-level
  lane sits at 1.877 across 9.0% of rc bits. The exit arithmetic is the
  same shape as receipt #10's normal-lane finding, one lane over:
  *high-K where there is no mass, no depth where the mass is.*
- **The within-window ledger is now closed on both lanes.** Normal lane
  2.127 @ 47.7% (receipt #10), matched lane 1.877 @ 9.0% (this receipt);
  pooled within-window E[K] = 2.09 over the family's entire reachable
  56.7% of census rc bits — the receipted band needs ≥ 4.0–5.33. A
  future reopening cannot find its missing depth inside either literal
  window with a row-informed hypothesis; the only named reopening path
  left is **condition 3** — a cross-row (within-fork-chain) legality
  route past I3, or an explicit extension of the legality matrix to the
  rep/len/dist trees (~34% of census rc bits) with the same I1/I2
  discipline — and this receipt hands it the committed-depth instrument
  (`--c2` generalizes: any new hypothesis class can be replayed in
  minutes on the census walk stream).
- **What this receipt wants remembered:** the matched-lane measurement
  machinery (hook + replay + leading-run statistics) is the reusable
  piece; the lane's per-member depth ledger (§3) is the artifact any
  condition-3 proposal will have to reconcile with.

## 6. Gates run (this branch)

- **Baseline reproduction (receipt #11's numbers, exact)** — the pristine
  binary before any of this branch's changes, default mode over the
  staged members squishy-19 + silesia-5: **199,622,433** normal walks,
  E[K](b) = **2.127**, P(K≥4) = **25.4%**, blind-verify corruption
  20.62%, ML curve 51.4/74.5/71.0/71.6/71.7/69.2/58.2/63.8, matched
  walks 37,759,897 (the pool rows above re-derive them); every receipt
  per-member row within rounding (§3's table carries the values);
  3,347,436,072 rc bits (47.7% + 9.0% + 43.3% other lanes — the #11
  weight map, exact). Bench body counters stand: normal 129,873 /
  matched 587 / is_match 133,025 / rc total 1,205,509 (the decode-attr
  numbers verbatim; model (b) E[K] = 1.000, P(K≥4) = 6.3%, blind 4.44%).
- **Condition-1 receipt (h81) reproduction, exact** — `--h81` over the
  same 24 members on the pristine binary: H-A pooled E[K] = **2.0710**,
  H-B = **2.0625**, row-ML baseline 2.1269, on the identical walk counts
  and histograms the receipt tabulates (all three within the receipt's
  last printed digit).
- **No-perturbation proof** — this branch's binary in default mode is
  byte-identical to the pristine `e72ada7` binary's output on the bench
  body **and the 24-member census** (full-text diffs; the only differing
  cell is the `ms=` wall-clock column of each TSV row; the code path is
  provably untouched: the matched hook compiles to nothing without
  `spec-attr`, and with it the fold is measurement-only over captured
  state). Differential gates inside every measured run:
  `c2walks == engine SLOT_LIT_MATCHED/8` per body (asserted in-process),
  and the existing normal/matched walk-count gates unchanged.
- `cargo test`: **73 passed / 0 failed** default;
  `cargo test --features decode-attr,spec-attr`: **85 passed / 0 failed**
  (the receipted 82 + 3 new C2 tests: the matched I1 identity
  (`matched_replay_reproduces_sequential_decode`), the match-biased
  chain's lane-decay shape
  (`matched_chain_walks_the_run_then_falls_to_the_normal_tree`), and
  fold/count/reset (`c2_counters_fold_count_and_reset`)).
- `cargo fmt --check` clean; `cargo clippy --all-targets -- -D warnings`
  clean on both feature sets (repo pre-commit pattern).

## 7. Ledger entry

```
#12  study(decode) — closing receipt for decode-redesign reopening
     condition 2: the matched-literal hypothesis lane
     instrument: spec_depth --c2 (feature spec-attr, spec_attr C2 rows:
                 MatchedWalkState snapshot + matched_begin hook +
                 matched_replay over the engine's match-biased chain)
     measure: pooled census (24 members, 37,759,897 matched walks =
              15.9% of walks / 302,079,176 bits = 9.02% of rc bits):
              matched-lane row-ML E[K] = 1.877 (P(K>=4) = 20.2%),
              static zero-info E[K] = 1.134, E[leading-run] = 1.50;
              normal-lane row-ML on the same decode = 2.127 (@47.7%),
              both-lanes pooled = 2.087 (@56.7%);
              mechanism CONFIRMED: high depth exactly on run text
              (data.csv 5.26 @ 100/96.8/96.3/85.8% per-level agreement,
              sqlite 4.85, ecoli 5.95), mass anti-correlated with depth
              (weights.safetensors = 79.9% of matched mass @ E[K] = 1.61,
              level-0 agreement 47.7%); clearers (EKml>=4) hold 4.63% of
              mass, granted-mass cap 2.024
     gate: the matched lane on its own share cannot carry the +5% wall
           bar even at perfect commits (E[K]=8 -> +4.75% ceiling); the
           whole condition-2 route (both lanes, 56.7% share) = best-case
           +3.4% wall, central -5.6%, pessimistic -9.3% vs the >= +5% bar
           (break-even 2.67 floor .. 4.00-5.33 receipted band)
     decision: NO-GO recorded — within-window arithmetic closes on both
           literal lanes (pooled 2.09 vs >= 4 band); reopening condition
           3 (cross-row legality past I3, or rep/len/dist extension with
           I1/I2 discipline) is the family's only remaining path; the
           --c2 instrument + the per-member depth ledger (§3) are the
           handoff artifacts. No production code changed: 1 feature-gated
           hook + measurement rows; default binary output byte-identical
           (bench body + 24-member census, full-text diff).
```

*Reproduction: `cargo run --release --example spec_depth
--features decode-attr,spec-attr -- --c2 <24 members>` — the member list
and per-member `TSV c2` rows summarized above; the decode-attr bench body
prints under `spec_depth --c2` with no file list.*
