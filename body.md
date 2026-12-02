# Condition-1 class measured (`study/h81-hypothesis`, ledger #11)

Measurement receipt for receipt #10's reopening condition 1 — the
hypothesis class: **position-majored probability tables keyed by the
(sub-row, prev-byte run pattern)**, under which a literal's probability
row could be frozen for consecutive bits. Measurement only: **no
implementation landed**, and the default decode path is untouched
(proof below); the deliverable is the recorded decision with the
instrument that produced it. Full receipt:
`study/decode-redesign-h81.md`.

**Decision: NO-GO — the condition-1 class cannot clear its own gate on
the census mix this repo decodes.**

| arrangement | pooled E[K] (24-member census, 199.6M walks) | P(K≥4) |
|---|---|---|
| H-A: pos × prev-byte run class (40 slots) | **2.071** | 25.5% |
| H-B: pos × sub-row × run class (§8.1 exact spec, 320 slots) | **2.062** | 24.7% |
| row-ML baseline (receipt-#10 (b), same walks, same verify) | 2.127 | 25.4% |

Required for GO: mass-weighted census E[K] ≥ ~4 (condition 1's own
prong), against break-even E[K] ≥ 4.0 (optimistic prepare) .. 5.33
(pessimistic) after the 47.7% wall conversion. Measured **2.07/2.06** —
0.06–0.07 bits *below* the baseline the class proposed to beat, and
still under even the optimistic-prepare floor (break-even 2.67 at
P = 8 c; best reading +2.8% at wall vs the +5% bar).

## Why it fails, from the measured data

- **The run-pattern key is massless on the census**: 99.55% of literal
  walks sit on a fresh previous byte (r = 1) — the matched lane absorbs
  every run before literals see it (none of the mass members above
  0.8% at r ≥ 2). Granting every r ≥ 2 walk a full 8-bit commit caps
  pooled E[K] at **2.098** — no reading of the class reaches ~4
  through the run key.
- **The mass members do not move**: photo 1.05 → 1.01/1.03, movie 1.07
  → 1.06/1.05, parquet 1.57 → 1.52/1.55, weights 2.26 → 2.21/2.19
  (0.01–0.04 deltas). Their level curves stay coin flips under both
  arrangements (movie 51.3% flat, photo 50.4%, parquet 57–60%) — the
  class's key space is a repartition of information the production rows
  already capture; repartition cannot create skew.
- **The text-side high-K members lose depth** under the rearranged
  tables (data.json 4.29 → 2.98 H-A; access.log 3.91 → 3.03;
  monorepo 3.47 → 2.86) — the production byte-major rows already
  specialize per (prev-byte-top-3, tree-node). Only ecoli.fastq gains a
  hair (5.65 → 5.72 H-B) at 0.0% of rc-bit mass.

## Honest framing

- Measurement receipt, not implementation — the replay runs on the
  production walk stream (parse fixed), with the hypothetical rows
  adapting under the **production shift-5 update equations**, asserted
  bit-exact against the live `RangeDecoder::decode_bit` by a new unit
  test. The verify model is receipt #10's I1 (frozen replay ≡
  sequential, carry-over argued in the receipt): the **row is read** —
  probability-blind forms stay receipted dead (20.6% blind-verify
  corruption).
- Matched-literal walks and every other out-of-window lane stay
  excluded (I3): the arithmetic claims zero dilution credit beyond the
  measured **47.7%** normal-literal share, reproduced exactly by this
  run (1,596,979,464 / 3,347,436,072 rc bits).
  `decode-redesign` conditions 2 (matched-literal hypothesis lane) and
  3 (cross-row legality, or rep/len/dist extension with I1/I2) remain
  the family's only reopening paths.

## Instrument

- `src/decode/spec_attr.rs`: H81 measurement block — two hypothetical
  position-major rows (H-A/H-B keys fixed in the receipt), the
  prev-byte run class (`run_class_of`), production-rule adaptation,
  per-walk fold riding the existing feature-gated hooks (+2 read-only
  hook parameters only under `spec-attr`), `h81_reset`/
  `h81_take_snapshot` (read-and-reset), 4 new tests.
- `examples/spec_depth.rs`: `--h81` mode (per-member H-A/H-B rows,
  per-level ML curves, run-class occupancy, `TSV h81` machine rows,
  pooled totals) + a verbatim port of `src/tests/fixtures.rs::mixed`
  for the benches' 2 MiB paired reference.
- Nothing else changed; `src/decode/engine.rs` passes two already-
  computed values into the existing instrument hook (compiles to
  no-ops without the feature).

## Gates

- **No-perturbation proof**: the default census output of this branch's
  binary is byte-identical to the pristine `49ff54d` binary's
  (full-text diff over all 24 members; only the `ms=` wall-clock cell
  of each TSV row differs).
- **Baseline reproduction (exact)**: squishy-19 pool reproduces receipt
  #10 §5 verbatim — 198,567,868 normal walks, 36,743,419 matched,
  K(b) cells 96.7/25.8/17.2/8.4/4.4/4.8/14.5/6.2/20.6 M, E[K](b) =
  2.1256 → 2.13, E[K](a) = 1.0807 → 1.08, P(K≥4) = 25.4%; every
  receipt-table member row within rounding; bench body counters
  129,873 / 587 / 133,025 / 1,205,509 stand.
- `cargo test` **73 / 0** (default) · **82 / 0** (`decode-attr,spec-attr`;
  78 receipted + 4 new H81 tests) · `cargo fmt --check` ✓ ·
  `cargo clippy --all-targets -- -D warnings` ✓ on both feature sets.

## Files

- `study/decode-redesign-h81.md` — the receipt (measured distributions,
  arithmetic, closing ledger entry).
- `src/decode/spec_attr.rs`, `examples/spec_depth.rs` (+`engine.rs`
  2 read-only hook parameters), `title.txt`/`body.md` — this receipt,
  in the prior experiment-PR's shape.
- Reproduction: `cargo run --release --example spec_depth
  --features decode-attr,spec-attr -- --h81 <members…>` (no file list =
  bench body + `fixtures::mixed(2 MiB)` paired references).
