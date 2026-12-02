# Spec decode study result (`study/decode-redesign-design`, ledger #10)

Design receipt + measurement instrument for the decode family's named
candidate — **speculative multi-bit decode against the current probability
row** (the arithmetic-coder speculative family from the JPEG2000/JBIG
literature). Measurement only: **no implementation landed**; the deliverable
is the recorded decision with the instrument that produced it.

**Decision: NO-GO — the row-ML (replay-identical-verify) hypothesis commits
E[K] = 2.13 bits per normal-literal walk on the census mix against a
break-even of E[K] ≥ 4.0–5.3 after wall conversion; the zero-information
static form is dead twice over (E[K] = 1.08; a probability-blind verify
corrupts 20.6% of decoded steps).** Full receipt:
`study/decode-redesign-msd.md` (legality matrix, identities I1–I4, measured
divergence distribution, cost arithmetic, reopening conditions).

## Instrument (in-repo, `decode-attr` family style)

- `src/decode/spec_attr.rs` (feature `spec-attr`): two feature-gated hooks on
  `decode_literal`'s normal walk — snapshot the frozen row + rc state at
  walk start, fold the walk's models at literal end — plus three hypothesis
  models (static zero-info / row-ML "dot-product" / adversarial null), the
  mid-band blind-geometry test, per-step decision-band margins,
  per-level node-probability buckets, and normalization-pull accounting.
- `examples/spec_depth.rs`: stamps every input at the receipted bench props
  (lc=3 lp=0 pb=2, 8 MiB dict), asserts byte-exact decode, diffs the
  instrument's walk accounting against the engine's `attr` counters, and
  prints per-member blocks + machine-readable TSV rows.
- Two read-only getters on `RangeDecoder` (`code()`/`range()`); without the
  feature everything compiles to no-ops.

## Measured divergence (squishy 19 members + 5 silesia; 198.6M normal walks)

| model | E[K] | P(K≥4) |
|---|---|---|
| (a) static zero-info | **1.08** | 5.0% |
| (b) row-ML, replay-identical verify | **2.13** | 25.4% |
| (c) adversarial | 0 | 100% rollback |

- Aggregate ML curve: 51.3 / 74.6 / 71.0 / 71.6 / 71.7 / 69.2 / 58.1 /
  63.8% — the walk's top node is the hottest probability and hovers at mid
  (~51% match), structural, so the first bit burns half the windows.
- Blind-verify corruption (row-blind mid-band test at the true state):
  **20.6%** of steps (9.0–31.3% per member) — the verify must read the row.
- Normalization: 0.74 pulls per 8-bit window (60–89% of windows ≥1 pull);
  the I2 single-compare shortcut dies at the first pull.
- The per-member surface is self-defeating: normal-literal bits are 47.7%
  of census rc bits (bench's 86.2% is a random-tail artifact); members
  clearing the per-walk threshold carry ~0–3% of their rc bits there
  (ecoli E[K] = 5.65 at 0.0%, csv 4.33 at 0.3%, dickens 3.97 at 0.9%),
  while mass members (photo/movie 85–86%) sit at E[K] ≈ 1.
- Matched-literal walks (15.9% of census walks, 56–92% on text) are counted
  exactly but not replayed — the instrument's declared boundary.

## Cost arithmetic on the receipted per-bit chain

The asm-lane verdict (19 ins/bit, 9–10 c serial chain, latency-bound)
prices the window: baseline 76 c/walk; speculative = prepare (16–24 c) +
committed bits at ≈3.5–4 c + sequential restart tail. The +5% wall bar
converts through the 47.7% surface to a per-walk requirement of ≈ +10.5%
(⇒ E[K] ≥ 4.0 optimistic / 5.3 pessimistic). Measured 2.13 → predicted
wall **−8% .. +3%**. Below the bar in every reading; NO-GO recorded.

## Gates

- `cargo test`: **73 passed / 0** (default) and **78 / 0**
  (`--features decode-attr,spec-attr`; the instrument's five unit tests
  included — frozen-replay identity incl. mid-window pulls, mid-row
  exactness, skew/ML, adversarial control, fold/reset).
- `cargo fmt --check` ✓ · `cargo clippy --all-targets -- -D warnings` ✓
  on both feature sets.
- Differential gate vs `decode_attr` (same body, same encode): normal
  1,038,984 / is_match 133,025 / matched 4,696 / total 1,205,509 — the
  9-receipt's numbers reproduced bit for bit; asserted in-process on every
  census member; decode byte-exact everywhere.
- No production behavior change (two no-op hooks + two pure getters).

## Files

- `study/decode-redesign-msd.md` — the receipt (legality matrix, measured
  distribution, GO/NO-GO arithmetic, reopening conditions, ledger entry).
- `src/decode/spec_attr.rs`, `examples/spec_depth.rs` (new).
- `src/decode/engine.rs` (+2 gated hooks), `src/range_coder/decoder.rs`
  (+2 getters), `src/decode/mod.rs` (+1 module), `src/decode/attr.rs`
  (+`snapshot()`), `Cargo.toml` (+`spec-attr`).
- `title.txt`/`body.md` — this receipt, in the prior experiment-PR's shape.
