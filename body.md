# Condition-3 measured (`study/cond3-match-trees`, ledger #13)

Measurement receipt for receipt #10's reopening condition 3 — the
**match-path tree classes** (`is_match`, the rep-decision chain, the
length alphabets, the distance trees; the last unmeasured class of the
family's window). Measurement only: **no implementation landed**, and the
default decode path is untouched (byte-diff proof below); the instrument
mode is opt-in (`spec_depth --c3`). Full receipt:
`study/decode-redesign-condition3.md`.

**Decision: NO-GO — condition 3 closes on the tree-class prong; the
decode-redesign family is now 100% measured over its window.**

## What was measured (census mix, 24 members, one run each)

The window unit is one production tree walk (`is_match[state][pos_state]`
– 1 bit; `is_rep`/`is_rep0`/`is_rep0_long`/`is_rep1`/`is_rep2` – 1-bit
decisions; length choice bits + low/mid (3-bit)/high (8-bit) alphabets;
6-bit dist-slot tree; special footers (1–5-bit reverse); 4-bit align).

| route | walks / decoded bits | pooled E[K] | best-case wall (P=8) | central | pessimistic |
|---|---|---|---|---|---|
| whole family, 31.32% of rc bits | 603,501,116 / 1,048,459,319 | 1.105/walk (0.636/bit) | **−2.60%** | −25.37% | −34.01% |
| tree-window subpool (speculable trees), 17.16% of rc | 129,395,601 / 574,353,804 | **2.034** | **+1.71%** | −3.17% | −5.21% |
| fantasy ceiling: family at full commits | — | 1.737 (E[K]=n̄) | +4.60% | −18.17% | −27.41% |
| fantasy ceiling: subpool at full commits | — | 4.439 | +7.58% | +2.70% | +0.17% |

Break-evens for the ≥ +5% bar (receipted band, per walk,
width-independent): 2.67 (P=8 floor) .. 4.00–5.33. Measured 2.03 on the
speculable subpool misses all of them — the only bar-clearing cell is a
fantasy full-commit ceiling at the optimistic-prepare reading, which
lands at +0.17% pessimistic.

Per class (row-ML, replay-identical verify):

| class | bits (% of rc) | E[K] | note |
|---|---:|---:|---|
| is_match | 302.8M (9.05%) | 0.860 | 1-bit walk: structurally capped, below every break-even |
| rep-decisions | 114.7M (3.43%) | 0.849 | same shape |
| len choice0/choice1 | 56.7M (1.69%) | 0.827 / 0.739 | same shape |
| len low / mid | 127.4M (3.81%) | 2.004 / 1.705 | width-3 windows, below the floor |
| len high | 32.7M (0.98%) | **4.391** | P(K≥4) 64.9% — depth is real, mass is 1% of rc |
| dist-slot | 248.6M (7.43%) | 2.582 | the family's real preparation problem: 7.4% of rc, still under the floor |
| dist specials / align | 165.6M (4.95%) | 1.349 / 1.324 | reverse-footer rows stay near-mid |

## The honest finding: the trees can window, the arithmetic still fails

- **The legality carries over verbatim.** Every measured walk visits each
  node at most once, so the I1 frozen-replay identity (receipt #10)
  extends to the match-path trees with no new legality: machine-checked
  against the live `RangeDecoder` per step `(code, range, bound,
  decision, node)` — forward and reverse trees, mid-window pulls
  included. The row is read (probability-blind forms stay receipted
  dead, I4).
- **The window unit is one tree walk, held conservatively.** A multi-tree
  span (is_match → is_rep reads the same `state` before any update) would
  need the hypothesis to model the branch *between* the trees — I3's
  data-dependent-row-selection shape, one fork deeper. Not credited
  anywhere; a hypothetical GO would have to carry that legality question
  itself.
- **Depth is found exactly where the rows are steep, and the mass is
  thin exactly where the depth is thin.** len-high (the engine's only
  8-bit tree) commits 4.39 of 8; dist-slot 2.58 of 6;
  weights.safetensors is the subpool's deepest member (2.612) — *still
  under the 2.67 optimistic-prepare floor* — at 8.2% of its own rc
  bits. No census member's speculable surface breaks the floor.
- **The 1-bit classes are measured out structurally** (E[K] 0.62–0.99
  per member, 0.74–0.86 pooled): a 1-bit walk cannot clear a 2.67
  break-even no matter what its row looks like.
- **The census weight map is now fully measured**: normal-literal
  47.72% @ 2.127 (#10/#11) · matched-literal 9.02% @ 1.877 (#12) ·
  match-path trees 31.32% @ 1.105/walk (this receipt; speculable subpool
  17.16% @ 2.034) · direct-distance bits 10.87% — out of family, and
  already receipted (the batched-asm'd class of the asm-lane verdict;
  no probability row to freeze). The receipts' "~34% rep/len/dist"
  framing reconciles as the attr-billed family mass (32.39% incl.
  is_match; the special footers' attr cell bills probabilities Σ2^m,
  35.9M delta vs decoded bits, printed per run).
- **Every reading is logged in the printed pooled block** (per class,
  pools, ceilings, decision) and in per-member `TSV c3` rows.

## Honest framing

- Measurement receipt, not implementation — the replay runs on the
  production walk stream (parse fixed); the verify is I1, and the
  parse-re-derivation differential a real prototype would absorb is
  journaled, not absorbed.
- With #13 the decode-redesign family has a measured row for every
  rc-bit class its window could ever reach. What remains is not a
  measurement question but a legality question: the cross-row
  (within-fork-chain) route past I3 — a property of the matrix, already
  argued by I3's data-dependence, with no instrument left to cheapen.
- The reusable artifact: the tree-walk hook + replay machinery
  generalizes the receipts' instrument to any variable-width window
  (one hook + one fold per new class), and the per-member tree-class
  ledger (§3 of the receipt) is what any legality-matrix proposal must
  reconcile with.

## Instrument

- `src/decode/spec_attr.rs`: C3 block — `MatchTreeWalkState` (frozen
  tree-row snapshot + width + bit order), `bit_begin`/`tree_begin`
  hooks, `match_tree_replay` (the step-exact `decode_bit` mirror over
  the walk's own node chain, forward/reverse), `c3_fold`
  (commit-depth histograms per class + per-level ML rows + walk/bit
  cells), `c3_reset`/`c3_take_snapshot` (read-and-reset), 2 new tests.
- `examples/spec_depth.rs`: `--c3` mode (per-member per-class rows,
  ML curves, `TSV c3` machine rows) + the weight-mapped totals block
  (per-class and pooled wall arithmetic at the receipted band, fantasy
  ceilings, GO/NO-GO decision) + the census weight-map print.
- `src/decode/engine.rs`: 14 feature-gated hook sites riding the
  match-path walks (compiles to no-ops without `spec-attr`; attr bump
  placement unchanged).
- Nothing else; default output byte-identical to the pristine binary.

## Gates

- **Baseline reproduction (receipt-#11/#12 numbers, exact)** — pristine
  `7581a05` binary: `--h81` H-A **2.0710** / H-B **2.0625** / baseline
  **2.1269** on 199,622,433 walks; `--c2` both-lanes **2.0871**
  (normal 47.72% + matched 9.02%, rc 3,347,436,072) / matched-lane
  **1.8767** / static **1.1340** on 37,759,897 matched walks; bench body
  counters 129,873 / 587 / 133,025 / 1,205,509 verbatim.
- **No-perturbation proof** — this branch's binary in default mode is
  byte-identical to the pristine binary's on the bench body **and** the
  24-member census, and the `--h81 --c2` pair re-run on this branch
  reproduces the pooled TSV rows exactly (full-text diffs; the only
  differing cell is `ms=`). In-run differential gates: c3 walk/bit cells
  equal the engine's attr slots per member (is_match walks,
  rep-decision walks, dist-slot/align bits, the three length cells, the
  choice0/choice1 walk identities); decode is byte-exact per member
  before the counters are read.
- `cargo test` **73 / 0** (default) · **87 / 0** (`decode-attr,
  spec-attr`; receipted 85 + 2 new C3 tests: the match-path I1 identity
  incl. mid-window pulls and reverse-tree bit order, fold/count/reset)
  · `cargo fmt --check` ✓ · `cargo clippy --all-targets -- -D warnings`
  ✓ on both feature sets.

## Files

- `study/decode-redesign-condition3.md` — the receipt (legality
  surface + the 14-site hook map, measured per-class/per-member
  tables, the weight-map arithmetic incl. the attr-billing
  reconciliation, ceilings, closing ledger entry).
- `src/decode/spec_attr.rs`, `examples/spec_depth.rs`
  (+`src/decode/engine.rs` hook sites), `title.txt`/`body.md`.
- Reproduction: `cargo run --release --example spec_depth
  --features decode-attr,spec-attr -- --c3 <members…>` (no file list =
  the decode-attr bench body, then the 2 MiB `fixtures::mixed` paired
  reference).
