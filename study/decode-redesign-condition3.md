# Study(decode): reopening condition 3 measured — the match-path tree classes commit row-ML E[K] = 2.03 on the speculable trees, the pooled arithmetic stays under the wall bar, NO-GO recorded

**Ledger #13 (`decode-redesign` family) — measurement receipt, no
implementation.** Instrument: `examples/spec_depth.rs --c3` +
`src/decode/spec_attr.rs` C3 rows (feature `spec-attr`, the receipt-#10/#11
pattern: the new engine hooks compile to no-ops without the feature, and
the default `cargo run --release --example spec_depth --` census output is
byte-identical to receipt #12's on every staged member — the instrument
mode is opt-in via the flag).

## 0. Disposition (read this first)

**NO-GO — with the last unmeasured class of the family's window now on
the books.** Receipt #12 handed the family off with both literal lanes
measured (pooled 2.09 over 56.7% of rc bits) and one class open:
condition 3 — "an explicit extension of the legality matrix to the
rep/len/dist trees (~34% of census rc bits) with the same I1/I2
discipline". Both halves of the question are now answered with data on
the census mix, under the same replay-identical-verify rules:

- **The trees can window — structurally — but the depth lands thinner
  than the mass arithmetic needs.** The measured walk units are the
  production match-path walks themselves: the 1-bit decision classes
  (`is_match` 9.05% of rc bits, the rep-decision chain 3.43%, the length
  choice bits 1.69%) are capped by their own width at E[K] ≤ 1 and
  measure **0.62–0.99 per member (0.74–0.86 pooled)** — under even the 2.67 break-even of the receipted
  band's P = 8 floor. The multi-bit trees are the only speculable
  surface, the **tree-window subpool** (low/mid/high length alphabets +
  dist slot + special footers + align): **129,395,601 walks over
  574,353,804 decoded bits = 17.16% of census rc bits, pooled row-ML
  E[K] = 2.034** — depth is found exactly where the trees are steep
  (len-high 4.39 of 8, dist-slot 2.58 of 6), but the pool sits **0.64
  bits below the 2.67 floor break-even** and 2 bits below the band it
  would need (4.0–5.33).
- **The mix arithmetic fails the bar at every measured reading.** The
  whole family (all match-path tree classes pooled, 603,501,116 walks
  over 1,048,459,319 bits = 31.32% of rc) converts at **−2.60% wall**
  even at the optimistic prepare floor (P = 8 c): the prepare cost ×
  603.5M walks swamps committed depth. Charging only the speculable
  subpool, the best-case reading is **+1.71% wall** (central −3.17%,
  pessimistic −5.21%) — under the ≥ +5% bar everywhere. And the
  structural caps agree: with fantasy full commits (E[K] = n on every
  walk) the family reaches only +4.60% (optimistic; central −18.17%) —
  structurally under even the optimistic bar — and the subpool ceiling is
  +7.58% optimistic but **+0.17% pessimistic**: the only bar-clearing
  number is a fantasy-depth + optimistic-prepare conjuncture the ledger's
  own discount pattern (PGO's +1.9% realization, the boundary work's
  −2.25%) has never once landed above its floor.

The census weight map is therefore fully measured for the first time:
both literal lanes (receipts #10/#12), the match-path trees (this
receipt), and the direct-distance bits — which are **out of family, and
already receipted**: they are the batched-asm'd class of the asm-lane
verdict (no probability row, nothing to freeze; measured mass 10.87% of
rc bits, printed in §4's weight map only as the family's boundary).
Condition 3 closes NO-GO on the tree-class prong; with it the
decode-redesign family has a measured row for **every rc-bit class it
could ever convert** — §5 records the ledger's final state.

## 1. NOT-IMPLEMENTED framing, and the legality surface measured

- **I1 (frozen replay ≡ sequential) is the verify model, extended one
  class over.** Every measured walk is one production tree walk: its node
  chain visits each slot at most once per walk, so the tree row frozen at
  walk start supplies every probability the walk reads, and the replayed
  `(code, range)` equals the sequential decoder's bit for bit.
  Machine-checked: the new
  `match_tree_replay_reproduces_sequential_decode` test encodes 258
  scripted tree walks (forward trees of widths 1/3/6/8, reverse trees
  2/4, deterministic mid-row guards) through the real
  `RangeEncoder`/`RangeDecoder` and asserts the replay's
  `(code, range, bound, decision, node)` per step — including walks that
  pull a byte mid-window — plus exact per-walk depth recomputations from
  the frozen row.
- **The window unit is one tree walk.** The classes keep the family's
  within-window scope (receipt #10 §3: "is_match / rep / len / dist
  trees — in-window only, same shape"): `is_match[state][pos_state]`
  (1 bit); the rep-decision chain `is_rep`/`is_rep0`/`is_rep0_long`/
  `is_rep1`/`is_rep2` (1-bit decisions each, cross-checked against the
  attr receipt's `SLOT_REP_DECISION`); the length coder's two choice
  bits, its low/mid (3-bit) and high (8-bit) alphabets; the 6-bit
  dist-slot tree; the special footers (reverse trees, 1–5 bits); the
  4-bit align footer. A multi-tree span (e.g. is_match → is_rep — both
  read at the same `state` before any update) would need the hypothesis
  to model the *branch between* the trees: its outcome selects which node
  chain comes next — the same data-dependent-row-selection shape I3
  keeps out of the family, one fork deeper. The instrument does not
  credit such spans; the pooled readings are therefore conservative (no
  cross-tree depth is granted anywhere in the arithmetic, and a
  hypothetical GO would have to carry the cross-tree legality question
  itself).
- **The direct-distance bits are out of family, as receipted.**
  `decode_direct_bits` carries no probability row (there is nothing to
  freeze; K is undefined) and is the already-receipted batched-asm family
  (the asm-lane feasibility verdict, aarch64/x86_64; bit-exact vs the
  portable loop). This receipt does not measure, claim, or re-price
  them; their census mass (10.87% of rc bits) is printed in §4's weight
  map only as the boundary of what the family's window can reach. The
  receipted "~34% rep/len/dist" framing (receipt #12) is this receipt's
  attr-billed family mass (32.39% incl. is_match — §4 reconciles the
  attr billing nuance exactly).
- **The row is read.** The probability-blind verify forms stay receipted
  dead (I4, 20.6% step corruption); the tree-walk measurement rides the
  same I1 discipline, reading the frozen tree row per walk.
- **Replay over the production walk stream.** The parse (which trees
  run, their widths and orders) is the production encoder's; the replay
  adapts nothing. A real prototype would re-derive the stream under the
  new arrangement; that differential is exactly what a condition-3 GO
  would have had to absorb — and with the arithmetic failing on this
  side of it, the receipt closes before it matters.

## 2. The instrument (in-repo, `--c3`)

`src/decode/spec_attr.rs` gains the C3 block (feature-gated like the
rest): `MatchTreeWalkState` (frozen tree-row snapshot `(probs, code,
range)` + class + width + bit order), `bit_begin`/`tree_begin` (the new
engine hooks riding the match-path walks — `is_match` and `is_rep` in
`decode_exact`/`decode_to_marker`, the four rep-decision decisions in
`decode_rep_match`, the length choice bits and the low/mid/high trees in
`LengthCoder::decode`, the slot/special/align trees in `decode_match`;
14 sites, compile-to-no-op without the feature), `match_tree_replay`
(the step-exact mirror of `decode_bit`: normalize → bound → decision →
updates, over the walk's own node chain, forward or reverse bit order),
`c3_fold` (per-walk fold into the commit-depth histograms per class +
per-level ML rows + walk/bit cells), `c3_reset`/`c3_take_snapshot` (the
read-and-reset pattern). `examples/spec_depth.rs --c3` prints, per
member: the per-class row-ML and static zero-info E[K] table, P(K≥4),
the full-commit rate, the per-level ML curves, and a `TSV c3 …` machine
row; the totals block pools the classes over the census weight map,
prints the weight-mapped arithmetic and the GO/NO-GO decision in the
receipt-#11 §4 conventions. The default run (no flag) is untouched.

Key definitions, fixed here so no ambiguity survives:

- **row-ML** (the candidate's regime): at each visited node the
  hypothesis guesses 0 iff the frozen probability is ≥ 1024 (the
  receipted convention — `p` models P(bit = 0); ties to 0); K = the ML
  path's leading agreement with the true bits, capped at the walk's
  width `n`. Verified replay-identically (I1).
- **static zero-information**: the all-mid degeneration — commit = the
  walk's leading zero bits in walk order (the model-(a) definition,
  width-capped). Reported as the control the receipts carry per lane.
- **width ceilings**: a walk of `n` bits commits at most `n`; the 1-bit
  classes can therefore never exceed E[K] = 1 — below every break-even
  in the receipted band (2.67 at the P = 8 floor) — a structural bound
  the measured numbers (0.74–0.86) then confirm. The break-even
  E[K]/walk (B = E[K]·(L−C) − P ≥ +8.0 c) is width-independent
  (2.67 / 4.00 / 4.67 / 5.33), exactly the receipts' band; the width
  enters twice otherwise: the walk's baseline (n·L) in its per-walk
  conversion, and the class's rc-bit share (bits/rc) in its wall
  weight.
- **Differential gates inside every measured run** (asserted in-process
  per member, the decode-attr pattern): `c3` is_match walks == engine
  `SLOT_IS_MATCH`; rep-decision walks == `SLOT_REP_DECISION`;
  dist-slot/align bits == `SLOT_DIST_SLOT`/`SLOT_DIST_ALIGN`; the
  length classes sum exactly to the three `SLOT_LEN_*` cells
  (choice0-walk identity, choice1-walk identity, and the pooled-bit
  identity 1·choice0 + 1·choice1 + 3·low + 3·mid + 8·high); the special
  footers reconcile by the attr cell's known billing (below). Decode is
  byte-exact on every member (the assert before the counters are read).

## 3. Measured distribution (census mix; 24 members; 603,501,116 tree walks)

Pooled rows (walk-weighted == bit-mass-weighted per class; the E[K] per
walk and the per-bit commit fraction are the class's own):

| class | walks | decoded bits | n̄ | E[K] row-ML | E[K] static | P(K≥4) | E[K]/n̄ |
|---|---:|---:|---:|---:|---:|---:|---:|
| is_match (1-bit) | 302,787,678 | 302,787,678 | 1.000 | 0.860 | 0.784 | 0.0% | 0.860 |
| rep-decisions (1-bit) | 114,663,366 | 114,663,366 | 1.000 | 0.849 | 0.730 | 0.0% | 0.849 |
| len choice0 (1-bit) | 46,571,027 | 46,571,027 | 1.000 | 0.827 | 0.783 | 0.0% | 0.827 |
| len choice1 (1-bit) | 10,083,444 | 10,083,444 | 1.000 | 0.739 | 0.594 | 0.0% | 0.739 |
| len low (3-bit) | 36,487,583 | 109,462,749 | 3.000 | 2.004 | 0.851 | 0.0% | 0.668 |
| len mid (3-bit) | 5,992,979 | 17,978,937 | 3.000 | 1.705 | 1.359 | 0.0% | 0.568 |
| len high (8-bit) | 4,090,465 | 32,723,720 | 8.000 | 4.391 | 4.284 | 64.9% | 0.549 |
| dist-slot (6-bit) | 41,433,548 | 248,601,288 | 6.000 | 2.582 | 0.682 | 39.6% | 0.430 |
| dist-specials (1–5-bit) | 2,324,727 | 9,321,914 | 4.010 | 1.349 | 0.901 | 14.6% | 0.336 |
| dist-align (4-bit) | 39,066,299 | 156,265,196 | 4.000 | 1.324 | 0.587 | 9.7% | 0.331 |
| **family pooled (all classes)** | **603,501,116** | **1,048,459,319** | 1.737 | **1.105** | 0.785 | — | 0.636 |
| **tree-window subpool (multi-bit)** | **129,395,601** | **574,353,804** | 4.439 | **2.034** | 0.850 | — | 0.458 |

Committed bits census-wide: family 666,836,704 (0.636 per chain bit);
subpool 263,151,841 (0.458 per tree-chain bit).

Per-member (the mass context that decides the arithmetic — family bits
and tree-subpool bits as the share of the member's rc bits; the two
member pools' own E[K]):

| member | rc bits | family share | family walks | family E[K] | subpool share | subpool walks | subpool E[K] |
|---|---:|---:|---:|---:|---:|---:|---:|
| weights.safetensors | 2,199,815,609 | 22.3% | 352,923,539 | 1.065 | 8.2% | 41,822,475 | 2.612 |
| tool.bin | 184,584,272 | 49.3% | 43,516,265 | 1.127 | 33.3% | 14,051,645 | 1.900 |
| data.sqlite | 131,998,680 | 62.3% | 40,071,579 | 1.136 | 42.1% | 13,390,720 | 1.738 |
| webster (silesia) | 109,952,313 | 61.8% | 25,765,510 | 1.148 | 49.2% | 11,864,148 | 1.530 |
| monorepo.tar | 89,470,994 | 63.1% | 21,524,800 | 1.158 | 49.6% | 9,432,462 | 1.643 |
| ecoli.fastq | 45,466,579 | 66.1% | 11,090,057 | 1.434 | 53.5% | 5,380,013 | 1.959 |
| dickens | 41,355,214 | 62.6% | 9,959,466 | 1.221 | 50.0% | 4,740,324 | 1.567 |
| data.csv | 40,030,049 | 68.9% | 10,811,878 | 1.358 | 52.1% | 4,070,865 | 2.279 |
| dickens (silesia) | 34,945,298 | 62.5% | 8,406,738 | 1.226 | 49.9% | 4,008,872 | 1.571 |
| aozora.txt | 34,940,833 | 61.8% | 8,392,951 | 1.181 | 48.8% | 3,859,966 | 1.579 |
| data.parquet | 117,271,472 | 24.7% | 17,854,577 | 1.084 | 12.3% | 3,320,588 | 1.961 |
| access.log | 23,946,231 | 64.8% | 5,200,496 | 1.422 | 52.1% | 2,160,755 | 2.137 |
| markup.xml | 19,619,882 | 62.5% | 4,575,650 | 1.203 | 50.0% | 2,141,018 | 1.605 |
| ooffice (silesia) | 27,488,256 | 45.9% | 6,060,208 | 1.064 | 31.1% | 1,995,090 | 1.740 |
| reymont (silesia) | 17,644,959 | 62.5% | 4,258,170 | 1.193 | 49.4% | 1,945,640 | 1.612 |
| data.json | 13,790,484 | 64.2% | 3,315,521 | 1.185 | 49.8% | 1,337,004 | 1.784 |
| winexe.exe | 13,329,139 | 48.3% | 3,130,027 | 1.108 | 32.3% | 1,001,282 | 1.894 |
| minjs.min.js | 10,266,457 | 56.6% | 2,405,527 | 1.095 | 42.8% | 984,212 | 1.592 |
| xml (silesia) | 5,509,883 | 61.7% | 1,290,637 | 1.239 | 47.9% | 532,487 | 1.829 |
| engine.wasm | 3,879,258 | 53.1% | 876,551 | 1.153 | 39.6% | 355,015 | 1.658 |
| armexe.elf | 5,120,239 | 43.3% | 1,129,307 | 1.230 | 27.7% | 329,742 | 2.407 |
| symbols.dwarf | 3,490,022 | 53.2% | 881,515 | 1.092 | 36.4% | 295,582 | 1.806 |
| movie.mp4 | 115,385,825 | 12.1% | 13,330,394 | 1.001 | 0.8% | 207,023 | 2.008 |
| photo.jpg | 58,134,124 | 12.5% | 6,729,753 | 1.008 | 1.3% | 168,673 | 2.003 |

Readings:

- **The 1-bit classes are structurally out of window, measured.**
  `is_match` carries the single biggest class mass of the whole family
  (302.8M bits = 9.05% of rc) and commits 0.86 of its one bit (member
  range 0.62–0.99: ooffice worst, movie.mp4 best) — a 1-bit window can
  never clear even the 2.67 floor; this is receipt #10's boundary note
  made a number. The rep-decision chain adds 114.7M bits (3.43%) at
  0.849 — same shape. The two length
  choice bits add 46.6M + 10.1M at 0.827/0.739.
- **The speculable trees are deeper exactly where their rows are
  steep.** len-high — the only 8-bit walk in the engine — commits
  **4.39 of 8** (P(K≥4) = 64.9%) because by the time a length is
  high-alphabet, low/mid already committed and the high tree's top
  nodes are the match-length context's most updated rows; dist-slot
  commits **2.58 of 6** (39.6% ≥ 4) — the slot row is the family's
  second-largest tree mass (248.6M bits = 7.43% of rc). The
  reverse-bit footers (specials 1.35, align 1.32) stay shallow: their
  per-bit rows are near-mid (the align row never specializes).
- **The mass is thin exactly where the depth is thin.** The subpool's
  deepest members are the dist-heavy binary shapes — weights.safetensors
  (2.61) and armexe.elf (2.41) — but weights carries the subpool's
  32.3% of walks *at only 8.2% of its own rc bits*: its parse is
  match-dense with short distances, so the trees are steep and the
  share is thin. tool.bin (14.1M walks at 1.900) and data.sqlite
  (13.4M at 1.738) hold the next mass tiers and sit below even the
  floor. No census member's subpool clears 2.67 except…
  **none do: the highest member subpool in the census is
  weights.safetensors at 2.612 — still under the 2.67 optimistic-prepare
  floor.** The class cannot find its break-even even in its best
  member's own numbers.
- **The pooled family number is preparation-dominated.** Mixed widths
  mean 78% of family *walks* are 1-bit decisions; charging a prepare
  cost per walk (the same honest charge the receipts' band makes) puts
  the family pool's B at **−827M c/walk-set** across the census at
  P = 8 — hence −2.60% wall even optimistic. Any real design must
  either exclude the 1-bit classes (they are structurally out of
  window anyway: the subpool reading) or own their cost; the receipts'
  band prices both — both fail.

## 4. The arithmetic (§6 constants, honestly charged)

Measured census (all cells of this run): rc bits **3,347,436,072**
(weight map reproduced exactly: normal-literal 1,596,979,464 = 47.72%,
receipt #10-#12's number; matched-literal 302,079,176 = 9.02%, receipt
#12's number — both re-derived by the same run). Chain constants as
receipted: L ≈ 9.5 c/bit of serial chain, committed-bit cost C ≈ 3.5–4 c,
prepare P priced 8–24 c; bar-B = E[K]·(L−C) − P; baseline n·L per walk
(76 c for the literal 8-bit walks, n·L for a tree walk's own width);
the +5% wall bar needs B ≥ +8.0 c; wall% = Σ walks·B / (L·rc) — the
receipts' B/(n·L)·share form, aggregated per class.

Census weight map, fully measured for the first time (decoded bits; the
attr classes' only billing nuance corrected below):

| class family | bits | % of rc | status |
|---|---:|---:|---|
| normal-literal walks | 1,596,979,464 | 47.72% | measured #10/#11: E[K] 2.127 |
| matched-literal walks | 302,079,176 | 9.02% | measured #12: E[K] 1.877 |
| is_match decisions | 302,787,678 | 9.05% | this receipt: n̄ = 1 cap, 0.86 |
| rep-decision chain | 114,663,366 | 3.43% | this receipt: n̄ = 1 cap, 0.849 |
| length (choices + alphabets) | 216,819,877 | 6.48% | this receipt: low 2.00 / mid 1.71 / high 4.39 |
| distance trees (slot + specials + align) | 414,188,398 | 12.37% | this receipt: slot 2.58 / specials 1.35 / align 1.32 |
| direct-distance bits | 363,997,853 | 10.87% | **out of family — receipted batched-asm class** (asm-lane verdict; no probability row) |
| Σ | 3,347,436,072 | 100.00% | |

(The attr instrument bills the special footers' PROBABILITIES —
45,242,174 = Σ 2^m per walk — where the replay bills their decoded bits,
9,321,914; delta 35,920,260 = 1.07% of rc, split out explicitly in the
printed reconciliation line. The receipts' "~34% rep/len/dist" framing
is this map's attr-billed family mass incl. is_match: 32.39%. Every per
member differential gate asserts the two billings exactly where they are
equal and the reconciliation delta where they are not.)

Per-class wall conversions (B = E[K]·(L−C) − P; optimistic C=3.5/P=8,
central C=3.5/P=20, pessimistic C=4/P=24):

| class | share of rc | optimistic | central | pessimistic |
|---|---:|---:|---:|---:|
| is_match | 9.0% | −2.71% wall | −14.13% | −18.35% |
| rep-decisions | 3.4% | −1.05% | −5.37% | −6.97% |
| len choice0 | 1.4% | −0.44% | −2.20% | −2.85% |
| len choice1 | 0.3% | −0.11% | −0.49% | −0.63% |
| len low | 3.3% | +0.46% | −0.92% | −1.49% |
| len mid | 0.5% | +0.04% | −0.18% | −0.28% |
| len high | 1.0% | +0.24% | +0.08% | +0.00% |
| dist-slot | 7.4% | +0.98% | −0.59% | −1.28% |
| dist-specials | 0.3% | +0.00% | −0.09% | −0.12% |
| dist-align | 4.7% | −0.01% | −1.48% | −2.05% |

| route | pooled E[K] / committed | optimistic (C=3.5, P=8) | central (C=3.5, P=20) | pessimistic (C=4, P=24) |
|---|---|---|---|---|
| whole family (31.32% of rc) | 1.105 / 666.8M | **−2.60% wall** | −25.37% | −34.01% |
| tree-window subpool only (17.16% of rc) | 2.034 / 263.2M | **+1.71% wall** | −3.17% | −5.21% |
| fantasy ceiling: family at E[K] = n̄ (full commits) | 1.737 / 1,048M | +4.60% | −18.17% | −27.41% |
| fantasy ceiling: subpool at E[K] = n̄ | 4.439 / 574.4M | +7.58% | +2.70% | +0.17% |

Break-even E[K] for the campaign bar (per walk, width-independent):
**2.67** (P = 8 floor) .. **4.00** (P = 16) .. 4.67 (P = 20) .. **5.33**
(pessimistic) — the receipt-#10/11 band, reproduced. Measured on the
census mix:

- the subpool's row-ML **2.034** — under every break-even including the
  floor, on the only classes that can window at all;
- the whole-family pool **1.105** — dominated by the structurally
  capped 1-bit classes and the prepare-per-walk charge over 603.5M
  walks;
- the ceiling readings: even fantasy full commits reach **+4.60%**
  (family, optimistic) — under the bar structurally for the whole
  family, because 1-bit walks + prepares eat it; the subpool ceiling is
  the only bar-clearing number (+7.58% optimistic) and it requires
  every dist-slot walk committing all six bits and every len-high walk
  committing all eight, at the most favorable prepare pricing, and
  lands at **+0.17% pessimistic** — inside the noise band the ledger's
  own bench runs measure. The historical discount pattern this ledger
  applies to optimistic upper bounds (PGO's +1.9% realization, the
  boundary work's −2.25%) has never once landed above the floor
  reading.

The +5% bar therefore fails at every measured reading. Honest verdict:
**condition 3 closes NO-GO on the wall arithmetic.**

## 5. Disposition and remaining reopening paths

- **Condition 3: measured NO-GO.** The match-path trees window legally
  (I1 extends verbatim: node-distinct walk chains) and commit real depth
  exactly where the rows are steep (len-high 4.39/8; dist-slot 2.58/6;
  weights' dist trees 2.61) — but the class's pooled arithmetic tops at
  +1.71% wall at the optimistic floor and the preparation mass (603.5M
  walks if the 1-bit classes are charged, 129.4M even if only the
  speculable subpool is charged) cannot amortize it. Same shape as
  receipts #10-#12, one class over: *high-K on thin mass, capped K on
  the rest, and no reading reaches the 2.67 optimistic floor anywhere.*
- **The family is now 100% measured.** Every rc-bit class the window
  could ever reach carries a row:
  - normal-literal lane 47.72% @ E[K] 2.127 (receipts #10/#11);
  - matched-literal lane 9.02% @ E[K] 1.877 (receipt #12);
  - match-path trees 31.32% @ per-walk 1.105 (this receipt; speculable
    subpool 17.16% @ 2.034; 1-bit classes structurally ≤ 1);
  - direct-distance bits 10.87% — out of family, with a receipted
    bit-exact asm implementation (the asm-lane verdict): the only
    already-exploited window in the broad class the task's framing
    named, and priced at implementation, not hypothesis.
  No measurement question remains inside the family's window: any
  future reopening must change the *legality matrix itself* (the
  cross-row/within-fork-chain route past I3 — a legality property, not a
  depth measurement; the matrix's I3 data-dependence argument covers it,
  and this ledger leaves no instrument to cheapen it) or re-derive the
  parse (each receipt's standing differential caveat).
- **What this receipt wants remembered:** the tree-walk hook +
  replay machinery generalizes the receipts' instrument to every
  variable-width window (a `--c3` style measurement for any future
  window class costs one hook + one fold); the per-member tree-class
  ledger (§3) is the artifact any legality-matrix proposal will have to
  reconcile with; and the subpool's fantasy ceiling — +7.58% optimistic
  / +0.17% pessimistic — is the honest boundary of what a perfect
  speculative tree decoder could ever sell, before its own verification
  cost.

## 6. Gates run (this branch)

- **Baseline reproduction (receipts #11/#12's numbers, exact)** — the
  pristine binary (post-#12 main, HEAD `7581a05`) before any of this
  branch's changes, the bench body + the 24-member census:
  - `--h81`: pooled EKA = **2.0710**, EKB = **2.0625**, row-ML baseline
    **2.1269** on 199,622,433 walks — receipt #11 §6's paired numbers,
    exact to the last printed digit;
  - `--c2`: pooled both-lanes **2.0871** (weight map: normal 47.72%,
    matched 9.02%, rc 3,347,436,072), matched-lane row-ML **1.8767 →
    1.877**, static **1.1340** on 37,759,897 matched walks — receipt
    #12's §3/§4 rows, exact; decision NO-GO reproduced;
  - bench body counters stand: normal 129,873 / matched 587 / is_match
    133,025 / rc total 1,205,509; model (b) E[K] = 1.000, P(K≥4) =
    6.3%, blind 4.44%.
- **No-perturbation proof** — this branch's binary in default mode is
  byte-identical to the pristine binary's output on the bench body
  **and the 24-member census** (full-text diffs; the only differing
  cell is the `ms=` wall-clock column of each TSV row), and the
  `--h81 --c2` pair re-run on this branch reproduces the pristine
  pooled TSV rows exactly (same diff, CLEAN). The code path is
  provably untouched: the new hooks compile to nothing without
  `spec-attr`, and with it every fold is measurement-only over captured
  state. Differential gates inside every measured run: the c3 walk/bit
  cells equal the engine's attr slots per member (asserted
  in-process) — is_match walks, rep-decision walks, dist-slot/align
  bits, the three length cells, and the two identities choice0-walks =
  low+mid+high and choice1-walks = mid+high; specials reconciled by
  their billing delta.
- `cargo test`: **73 passed / 0 failed** default;
  `cargo test --features decode-attr,spec-attr`: **87 passed / 0
  failed** (the receipted 85 + 2 new C3 tests: the match-path I1
  identity (`match_tree_replay_reproduces_sequential_decode` — forward
  + reverse trees + decisions, mid-window pulls) and fold/count/reset
  (`c3_counters_fold_count_and_reset`)).
- `cargo fmt --check` clean; `cargo clippy --all-targets -- -D warnings`
  clean on both feature sets (repo pre-commit pattern).

## 7. Ledger entry

```
#13  study(decode) — closing receipt for decode-redesign reopening
     condition 3: the match-path tree classes (is_match, rep-decision
     chain, length alphabets, distance trees)
     instrument: spec_depth --c3 (feature spec-attr, spec_attr C3 rows:
                 MatchTreeWalkState snapshot + bit_begin/tree_begin hooks
                 (14 sites) + match_tree_replay over the walk's own node
                 chain, forward/reverse)
     measure: census (24 members, 603,501,116 tree walks = 1,048,459,319
              decoded bits = 31.32% of rc bits):
              family per-walk E[K] = 1.105 (0.636 committed per chain
              bit); tree-window subpool (low/mid/high + dist trees,
              129,395,601 walks over 574,353,804 bits = 17.16% of rc):
              E[K] = 2.034 (len-high 4.39/8, P(K>=4) 64.9%; dist-slot
              2.58/6, P(K>=4) 39.6%; align 1.32/4, specials 1.35);
              1-bit classes structurally capped (is_match 0.86 @ 9.05%
              of rc, rep-decisions 0.849 @ 3.43%, choice bits 0.83/0.74);
              deepest member subpool still under the floor break-even
              (weights.safetensors 2.612 vs 2.67)
     gate: the subpool on its own 17.16% share = +1.71% wall at the
           optimistic floor (central -3.17%, pessimistic -5.21%) vs the
           >= +5% bar; whole-family pool -2.60%/-25.37%/-34.01%;
           fantasy full-commit ceilings +4.60% (family, opt) /
           +7.58% (subpool, opt) / +0.17% (subpool, pes); break-even
           2.67 floor .. 4.00-5.33 band reproduced
     decision: NO-GO recorded — condition 3 closes on the tree-class
           prong; the decode-redesign family is now 100% measured over
           its window (normal-lit 2.127 @ 47.72%, matched-lit 1.877 @
           9.02%, trees this receipt, direct-distance bits 10.87%
           receipted out of family); reopening requires a legality-
           matrix change (cross-row past I3), not a depth measurement.
           No production code changed: 14 feature-gated hook sites +
           measurement rows in 1 cfg block; default binary output
           byte-identical (bench body + 24-member census + the --h81
           --c2 pair, full-text diffs; specials reconciliation
           attributed).
```

*Reproduction: `cargo run --release --example spec_depth
--features decode-attr,spec-attr -- --c3 <24 members>` — the member
list and per-member `TSV c3` rows summarized above; the
decode-attr bench body prints under `spec_depth --c3` with no file
list, followed by the 2 MiB `fixtures::mixed` paired reference.*
