# Condition-2 measured (`study/cond2-matched-lane`, ledger #12)

Measurement receipt for receipt #10's reopening condition 2 — the
**matched-literal lane**: is the dilution the census arithmetic carried
(9.0% of rc bits outside the normal-lane window; 56–92% of walks on text
members) liftable by the lane's own speculative-family depth? Measurement
only: **no implementation landed**, and the default decode path is
untouched (byte-diff proof below); the instrument mode is opt-in
(`spec_depth --c2`). Full receipt: `study/decode-redesign-condition2.md`.

**Decision: NO-GO — condition 2 closes on the wall arithmetic; only
reopening condition 3 remains for the decode-redesign family.**

## What was measured (census mix, 24 members, one run each)

| route | pooled E[K] | best-case wall (P=8) | central | pessimistic |
|---|---|---|---|---|
| matched-lane row-ML, @ 9.02% of rc bits | **1.877** | +0.4% | −1.0% | −1.6% |
| normal-lane row-ML (same decode, receipt #10/11) @ 47.7% | 2.127 | +3.0% | −4.5% | −7.7% |
| both literal lanes pooled @ 56.7% of rc bits | **2.087** | +3.4% | −5.6% | −9.3% |

Break-evens for the ≥ +5% bar (receipted band): 2.67 (P=8 floor) ..
4.00–5.33. Measured 2.09 misses all of them — the matched lane lands
*0.25 bits below the normal lane it was meant to rescue*, and the
whole-route arithmetic tops out under the bar at every prepared reading.

## The honest finding: the mechanism is real, the mass is not

- **The matched-lane mechanism the condition asked about is CONFIRMED.**
  The matched walk (match-biased chain over the same `0x300` sub-row
  table, biased by the `dict.get_byte(reps[0])` leading-run byte) is
  replay-legal (I1 carries over — node ids stay distinct; new test
  machine-checks the replay against the live `RangeDecoder`). Where the
  stream truly continues a run, the match-biased slots commit deep and
  the depth is exactly the leading-run prefix: data.csv agreement per
  level 100/96.8/96.3/85.8/67.5% (row-ML E[K] = **5.26**), ecoli 5.95,
  data.json 5.13, data.sqlite 4.85, access.log 4.72 — all *above* the
  normal lane on the same members (sqlite 4.85 vs 3.20).
- **But the lane's mass sits where the run byte predicts nothing.**
  79.9% of all 37,759,897 census matched walks are
  `weights.safetensors`, whose matched lane commits E[K] = 1.61 with a
  *below-coin* level-0 agreement (47.7% — in aligned float rows the
  rep-0 probe byte's MSB anti-correlates with the next byte). The 8
  members with E[K] ≥ 4.0 hold 4.63% of matched mass. Granting every
  ≥ 4.0-member walk a fantasy full K = 8 commit lifts the pooled lane
  only to **2.024** — still under the 2.67 floor. Same shape as receipt
  #10's normal-lane finding, one lane over: high-K where there is no
  mass, no depth where the mass is.
- **Ceiling check:** on its own 9.0% share the matched lane cannot carry
  the +5% bar even at perfect commits (E[K] = 8 everywhere → +4.75%
  ceiling); the both-lanes pool is not structurally capped (+29.9% at
  fantasy depth) — what fails is the *measured* depth.
- Static zero-information form: dead again (pooled E[K] = 1.134; the
  matched bytes' leading-zero shape carries no lane-specific skew).

## Honest framing

- Measurement receipt, not implementation — the replay runs on the
  production walk stream (parse fixed); the verify is receipt #10's I1
  (frozen replay ≡ sequential, now machine-checked for the matched
  chain); the **row is read** — probability-blind forms stay receipted
  dead (I4, 20.6%).
- The match-byte context is decode-time dict state read *before* the
  walk (`dict.get_byte(reps[0])`) — no I3 cross-symbol fork is opened;
  the lane selection (`is_match`, rep decision) stays out of window
  exactly as in receipt #10.
- The within-window ledger is now closed on **both** literal lanes
  (pooled 2.09 over the family's reachable 56.7% of census rc bits vs
  the ≥ 4.0–5.33 break-even band). Reopening condition 3 — cross-row
  legality past I3, or the rep/len/dist trees (~34% of rc bits) with the
  same I1/I2 discipline — is the family's only remaining named path.

## Instrument

- `src/decode/spec_attr.rs`: C2 block — `MatchedWalkState` (frozen
  full-row snapshot), `matched_begin` hook, `matched_replay` (the
  matched chain's step-exact `decode_bit` mirror), `fold_matched`
  (commit depths + per-level leading-run agreement + leading-agreement
  length), `c2_reset`/`c2_take_snapshot` (read-and-reset), 3 new tests.
- `examples/spec_depth.rs`: `--c2` mode (per-member matched-lane rows,
  ML curve, leading-run profiles, `TSV c2` machine rows) + the
  weight-mapped totals block that prints the census arithmetic and the
  GO/NO-GO decision in the receipt-#11 §4 conventions.
- `src/decode/engine.rs`: one hook call in the matched branch (compiles
  to a no-op without `spec-attr`).
- Nothing else; default output byte-identical to the pristine binary.

## Gates

- **Baseline reproduction (receipt-#11 numbers, exact)** — pristine
  `e72ada7` binary: census row-ML E[K] = **2.127**, P(K≥4) = 25.4%,
  199,622,433 normal / 37,759,897 matched walks, 3,347,436,072 rc bits,
  blind 20.62%, bench body counters 129,873 / 587 / 133,025 /
  1,205,509; `--h81` reproduces H-A **2.0710** / H-B **2.0625** /
  baseline 2.1269 on the same walk histograms.
- **No-perturbation proof** — this branch's binary in default mode is
  byte-identical to the pristine binary's on the bench body **and** the
  24-member census (full-text diffs; only the `ms=` wall-clock cell
  differs). In-run differential gates: `c2walks == engine
  SLOT_LIT_MATCHED/8` asserted per body; walk-count gates unchanged.
- `cargo test` **73 / 0** (default) · **85 / 0**
  (`decode-attr,spec-attr`; receipted 82 + 3 new C2 tests: the matched
  I1 identity incl. mid-window pulls and full-biased-lane walks, the
  lane-decay node-chain shape, fold/count/reset) · `cargo fmt --check`
  ✓ · `cargo clippy --all-targets -- -D warnings` ✓ on both feature
  sets.

## Files

- `study/decode-redesign-condition2.md` — the receipt (measured
  distributions incl. the 24-member matched-lane table, arithmetic,
  ceiling/granted-mass caps, closing ledger entry).
- `src/decode/spec_attr.rs`, `examples/spec_depth.rs`
  (+`engine.rs` one hook call), `title.txt`/`body.md`.
- Reproduction: `cargo run --release --example spec_depth
  --features decode-attr,spec-attr -- --c2 <members…>` (no file list =
  the decode-attr bench body).
