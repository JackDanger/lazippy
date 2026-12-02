# Study(decode): speculative multi-bit decode — legality matrix, measured divergence, and the recorded NO-GO

**Ledger #10 (`decode-redesign` family) — design receipt, no implementation.**
Instrument: `examples/spec_depth.rs` + `src/decode/spec_attr.rs` (feature
`spec-attr`, the `decode-attr` family pattern: measurement hooks that compile
to no-ops without the feature, zero production-behavior change).
Branch `study/decode-redesign-design`; everything below is reproducible from
the committed instrument (`cargo run --release --example spec_depth
--features decode-attr,spec-attr -- [files…]`, no args = the bench sample).

## 0. Disposition (read this first)

**NO-GO.** The arithmetic-coder speculative multi-bit decode family is
measured out at the *census-weighted mix this repo decodes*: the row-informed
(replay-identical-verify) hypothesis commits **E[K] = 2.13 bits** per
normal-literal walk over the squishy census + 5 silesia representatives
(P(K≥4) = 25.4%), against a break-even of **≈ E[K] ≥ 4.0–5.3** once the
candidate's own target surface is priced honestly — on the census mix the
normal-literal walk is only **47.7% of rc bits** (the 86.2% bench reading is
a random-tail artifact), so the campaign's +5% bar needs a *per-walk* gain
near +10.5% before conversion. The zero-information static form is doubly
dead: its commit expectation is E[K] = **1.08**, and its probability-*blind*
verification arithmetic corrupts **20.6%** of decoded decision steps —
reading the row is not optional. Compounding it, the measured surface is
self-defeating per member: high-E[K] members carry almost no normal-literal
mass (ecoli.fastq E[K] = 5.65 at 0.0% of its rc bits; dickens 3.97 at 0.9%),
while the mass-carrying members do not speculate (movie.mp4 86.4% of rc bits
at E[K] = 1.07; photo.jpg 85.3% at 1.05). The receipt closes the named
candidate with data instead of an open question; the reopening conditions
are stated in §8.

## 1. Receipted position at review time

- The decode-lever ledger stands at nine receipts (the 7zippy board's
  sprint-2026-11-30 record): the structural family (literal-loop adoption
  −4.7%, call boundaries −2.25%), the write/byte-source family
  (register-cursor writes −6.6..−7.4% wall, dict/out bulk flush +0.45%,
  rc byte source +0.60%), the profile family (LTO, PGO +1.9%), and the
  asm-lane feasibility verdict — plus the decode-attr attribution itself.
  All measured wins sit at or under the campaign's +5% bar.
- Emitted decode code is instruction-for-instruction identical to the
  lzma-rust2 wrapper's; the residual per-member gap vs `7zz` (census decode
  wall 1.41× aarch64 / 1.17–1.21× x86_64; engine bench ~104 vs ~116.5 MiB/s)
  is route-specific and not reachable without a decoder-structure change —
  which is exactly what this family proposes.
- Decode attribution (`decode-attr` counters, reproduced by this instrument
  bit-exactly in §4 gates): the normal-literal tree walk is the dominant rc
  class — bench sample: 1,038,984 of 1,205,509 rc bits (86.2%); is_match
  decision bits 133,025 (11.0%); everything else ≤3%.

## 2. The named candidate

Speculative multi-bit decode against the *current* probability row (the
JPEG2000/JBIG speculative family): decode K bits speculatively against the
row snapshot, verify by replaying the arithmetic, commit while verify holds,
and on divergence discard the tail and restart from the diverged bit's true
output. Arithmetic weight per the task's sketch:
`E[speedup] ≈ E[K]·(saved work per committed bit) − E[mispricing cost ×
P(rollback)]`, gated at the campaign's ≥ +5% bar.

Formally, for one *normal-literal* window (the 8-bit tree walk):

- state at walk start: `(code₀, range₀)` and the frozen row (nodes `1..=255`
  of the `0x300` literal row);
- true walk bits `t₀..t₇` at node chain `n₀=1, nⱼ₊₁ = 2nⱼ + tⱼ`;
- hypothesis bits `h₀..h₇` (the model's guess);
- replay step `j`: normalize if `rangeⱼ < 2²⁴`, then
  `boundⱼ = (rangeⱼ >> 11) · P[frozen node]`, require
  `dⱼ = (codeⱼ ≥ boundⱼ) = hⱼ`, else roll back to the true output of bit `j`
  and continue sequentially.

## 3. Legality matrix

| bit class | speculable within the family? | arithmetic identity required |
|---|---|---|
| direct-distance bits (`decode_direct_bits`) | out of scope — already batched | none (no probability; asm'd on aarch64/x86_64; bit-exact vs portable loop) |
| probability tree bits, *within* one normal-literal walk | **yes** — I1 + I2 below | frozen replay ≡ sequential decode; catch-at-first-mispricing |
| `is_match` / rep / len / dist trees | in-window only, same shape | same I1 (their rows are small; the walk depth is 1–10 bits) — unmeasured here, see boundary notes |
| cross-symbol windows (literal→`is_match`→literal…) | **no** — I3 | next symbol's row *selection* is data-dependent (is_match[state][pos_state], literal sub-row from the just-decoded byte, `global_pos` advance by match length) — a K-window crossing symbol forks replays a model of the output it has not decoded |
| matched-literal walks (`lit-matched`) | yes *within* the walk (I1 holds: node ids stay distinct) | hypothesis needs the match-byte context (`dict.get_byte(reps[0])` probe) — **unmodeled here**, the instrument's declared boundary (§4) |

**I1 — frozen replay ≡ sequential (the legality core).** While the
hypothesis agrees with the truth on all prior bits, the replayed `(code,
range)` equals the decoder's: the update equations
(`range ← bound` / `range−bound`, `code −= bound` on 1-bits) are local to
`(code, range)` and the probability the decoder reads at node `j` equals the
frozen value — each node is visited at most once per walk, so nothing has
updated it in between. Decisions are deterministic functions of the state,
so the replayed decision at the *first* `hⱼ ≠ tⱼ` bit equals `tⱼ ≠ hⱼ` — the
verify catches every divergence **exactly at the first mispriced bit, never
before or after**, and the commit prefix is always correct. Neither the
normalization check (`range < 2²⁴` → one byte pull, in the same order as
`decode_bit`) nor the pulled byte changes a decision; a pulled byte shifts
`(code, range)` identically in both. Machine-checked: `spec_attr.rs`'s
`frozen_replay_reproduces_sequential_decode` re-decodes 256 scripted walks
through the real `RangeDecoder` and asserts the replay's `(code, range,
bound, decision)` per step — including walks that pull a byte mid-window —
against the sequential pass.

**I2 — single-compare fast path (what an implementation would actually
sell).** For a *same-side* hypothesis run (all-0 or all-1), the bounds form a
strictly decreasing chain (`boundⱼ₊₁ < boundⱼ` for `p < 2048`), so "all K
bits on the guessed side" composes into **one** top-level comparison — but
only until the window's first normalization (every normalizing step may
serve a new byte, re-forming the interval), which on real census members is
frequent: 0.60–0.89 byte pulls per 8-bit window, 60–89% of windows ≥1 pull.
The general-pattern verify remains the replay (mul-chain per bit). Honest
consequence for §6: only same-side runs sell the O(1) compare; the measured
depth distribution includes them (§5).

**I3 — the fork is not speculable.** The literal context row itself depends
on the previous decoded byte (`prev >> (8 − lc)` with `lp = 0`); `is_match`
depends on `(state, pos_state)`; a match advances `global_pos` by its
length. A window crossing any of these replays probabilities the preceding
bits have not yet produced. The family's reachable set is therefore
*within-symbol* trees, and the only tree with mass is the normal-literal
8-bit walk — 86.2% of bench rc bits; on the census mix only **47.7%**
(the census's rest: matched-literal walks 9.0%, is_match 9.0%, and ~34%
rep/length/distance trees — match-dominant parses are normal on real text).

**I4 — the zero-read verify is illegal on real data.** The naive static
form (verify against the mid-band geometry without reading the row,
decision = `code ≥ (range >> 11) × 1024`) disagrees with the true decision
at **20.6%** of replayed steps (census aggregate; per member 9.0–31.3%). Any
candidate must read the frozen row; the correctness of the *guess* is a free
parameter, the correctness of the *verify* is not.

## 4. The instrument

`src/decode/spec_attr.rs` rides the production walk with two hooks (no-ops
without `spec-attr`): `literal_begin` snapshots the frozen row + `(code,
range)`, `literal_end` gets the byte (whose bits are the true sequence) and
replays per walk:

- **model (a) static / zero-information** — every node treated as mid
  (`2048/2`), the degenerate ML path = all-zero walk; commit length =
  leading zero bits. Both .0 the zero-read *verify* variant measured via the
  mid-band geometry test (I4's corruption rate).
- **model (b) row-ML / "dot-product"** — the candidate's regime: hypothesis
  = frozen-row maximum-likelihood path (`p ≥ 1024 → 0`, ties to the wider
  half); commit length = ML match length under the replay-identical verify.
- **model (c) adversarial** — divergence at bit 0; null control for the
  rollback term (K ≡ 0), not counted per walk.
- Decision-band shape: per-step margin `|code−bound|/range` (steps from the
  first in-window pull drop out of code-side stats — counted as skipped),
  node-probability buckets per level, normalization pulls per window.

Boundaries recorded: matched-literal walks are counted (against the
engine's counter, exactly) but not replayed; cross-symbol windows are
out of scope by I3. The replay identity is checked synthetically (the test
above); on real data the instrument derives K from the pre-captured true
walk, so "the verify never misses" is evidenced by construction plus the
differential test, and the GO prototype's added differential gate would re-check it
on production streams.

## 5. Measured divergence distribution

Bench sample (the receipted decode-attr body; differential gate below), and
the census: 19 squishy members (JackDanger Squishy-2026 core, the census
corpus) + 5 silesia representatives, encoded through the in-crate native
encoder at the bench props (`lc=3 lp=0 pb=2`, 8 MiB dict — the same one-shot
path decode_attr exercises; this measures the engine's row behavior on real
models, not the census binary's wrapper-written streams):

**Bench sample** (129,873 normal walks; is_match 133,025 bits; matched
walks 587). Share framing: normal-literal bits alone are 86.2% of rc bits;
with the matched-literal bits included (the board receipt's "literal walks
86.6%" framing) 86.6% — on this engineered body the walk lane dominates
either way, which is exactly why the census run below is the load-bearing
one:

- model (a) E[K] = **0.99**, P(K≥4) = 6.2%;
- model (b) E[K] = **1.00**, P(K≥4) = 6.3%;
- ML match per level: **50.1 / 50.1 / 50.1 / 49.8 / 49.8 / 50.2 / 50.3 /
  50.1%** — every level a coin flip;
- node-probability buckets at level 0: ~50% of rows sit in `512–1023`,
  ~49% in `1025–1535`, ~0% elsewhere — the top node hovers at mid;
- blind-verify corruption 4.4% (its smallest reading — an engineered
  top-level-skewed body); normalization 0.887 pulls/window (88.6% of
  windows ≥1 pull).

**Squishy 19 members**, 198,567,868 normal-literal walks (1,588,542,944
code/range steps replayed across them; matched walks total
36,743,419 = 15.6% of walks, up to 56–64% of walks on text members):

| model | E[K] | K=0 | K=1 | K=2 | K=3 | K=4 | K=5 | K=6 | K=7 | K=8 | P(K≥4) |
|---|---|---|---|---|---|---|---|---|---|---|---|
| (a) static | **1.08** | 49.0% | 13.3% | 28.4% | 4.2% | 2.3% | 1.3% | 0.7% | 0.4% | 0.3% | 5.0% |
| (b) row-ML | **2.13** | 48.7% | 13.0% | 8.6% | 4.2% | 2.2% | 2.4% | 7.3% | 3.1% | 10.4% | 25.4% |

(counts: (b) K₀..K₈ = 96.7M / 25.8M / 17.2M / 8.4M / 4.4M / 4.8M / 14.5M /
6.2M / 20.6M walks.)

- Aggregate ML curve (P(commit ≥ level+1)): **51.3 / 74.6 / 71.0 / 71.6 /
  71.7 / 69.2 / 58.1 / 63.8%**. The level-0 loss is structural: the top tree
  node is the *hottest* probability in the row (every walk updates it), so
  it drifts to the member's byte-MSB balance — ~mid — and the first bit is a
  near coin flip on mixed loads; deeper nodes specialize by
  previous-byte context and match 60–75%.
- Blind-verify corruption (I4): **20.6%** of steps (per member 9.0–31.3%,
  worst on structured text: data.csv/dickens/webster ≈ 26–31%).
- Normalization: 0.74 pulls/window mean on the census (range 0.60 xml …
  0.89 bench-like mix; 60–89% of windows ≥1 pull);
  the per-step margins are loose for most steps (≥0.25 margin for ~49% of
  bench steps) — the band rarely hugs the boundary tightly enough to make
  the ROW-INFORMED guess self-evidently wrong; it is simply unskewed.

Per-member shape under model (b) (with the mass context that decides the
arithmetic — normal-literal bits as a share of the member's rc bits, and
matched-walk share of the member's walks):

| member | E[K(b)] | normal-lit bits / rc | matched walks | blind miss |
|---|---:|---:|---:|---:|
| ecoli.fastq | 5.65 | 0.0% | 91.7% | 34.2% |
| data.csv | 4.33 | 0.3% | 74.7% | 31.3% |
| data.json | 4.29 | 1.7% | 70.0% | 30.6% |
| access.log | 3.91 | 2.4% | 43.2% | 28.9% |
| dickens | 3.97 | 0.9% | 64.3% | 29.3% |
| markup.xml | 3.93 | 1.2% | 64.0% | 29.8% |
| webster | 3.84 | 1.7% | 63.7% | 29.0% |
| dickens (silesia) | 3.87 | 1.0% | 63.5% | 29.0% |
| monorepo.tar | 3.47 | 2.5% | 54.5% | 26.1% |
| data.sqlite | 3.20 | 3.0% | 73.5% | 26.4% |
| xml (silesia) | 3.12 | 7.1% | 31.4% | 26.2% |
| minjs.min.js | 3.09 | 7.9% | 48.7% | 24.5% |
| aozora.txt | 2.71 | 1.9% | 56.7% | 22.2% |
| engine.wasm | 2.82 | 11.7% | 43.3% | 21.9% |
| symbols.dwarf | 2.34 | 11.2% | 55.4% | 17.4% |
| tool.bin | 2.32 | 17.6% | 41.4% | 17.8% |
| weights.safetensors | 2.26 | 60.0% | 15.4% | 22.6% |
| armexe.elf | 1.90 | 26.7% | 32.8% | 14.8% |
| winexe.exe | 1.74 | 18.3% | 42.8% | 14.7% |
| ooffice (silesia) | 1.78 | 19.9% | 41.5% | 15.3% |
| data.parquet | 1.57 | 61.7% | 8.5% | 11.7% |
| reymont (silesia) | 1.57 | 2.2% | 37.9% | 9.0% |
| movie.mp4 | 1.07 | 86.4% | 1.1% | 5.2% |
| photo.jpg | 1.05 | 85.3% | 1.3% | 5.5% |

(bench sample: E[K] = 1.00, normal-lit share 86.2%.) Range 1.00–5.65 and
the surface is **self-defeating**: the members whose rows would sustain
K ≥ 4 bill ~0–3% of their rc bits as normal-literal walks (their parses are
match-dominated), while the members carrying normal-literal mass (photo,
movie, parquet: 60–86%) sit at E[K] ≈ 1–1.6. Matches the fingerprint risk
list: mid-valued probability rows do not speculate; text-heavy sources do
but don't walk; the is_match lane is outside the window by I3.

## 6. Cost model arithmetic (the campaign gate)

Receipted per-bit basis (asm-lane verdict): the emitted literal walk is
**19 instructions/bit, no spills, no per-bit bounds checks**; the per-bit
serial chain is **≈ 9–10 cycles** on the ~4-wide Neoverse-V1 core against
~4.5–5 c of true work — the loop is **latency-bound**, and only off-chain
deletions pay. Model the window (chain-time domain):

- baseline: `8 × L`, `L ≈ 9.5 c/bit` → **76 c/walk** of critical path;
- speculative: prepare `P` (the hypothesis walk over the frozen row: load +
  skew-compare per bit, ~2–3 c/bit serialized by the node-address →
  `P ≈ 16–24 c`; floor 8 c for a fully pipelined form) — hash-chain-free,
  all row loads are cache-resident — then `K × C` for committed bits
  (`C ≈ 3.5–4 c/bit`: the bound multiply + range update stay serial, but the
  compare/branch/class and the node-address load chain move off the critical
  path under hypothesis-known addresses), then `(8 − K) × L` for the
  sequential restart tail, plus commit administration `R` (batched prob
  stores sit off-chain; R→0 as a design target, held as risk here).
- order: `B = K · (L − C) − P`; the +5% campaign bar converts through the
  candidate's actual target surface — on the census mix normal-literal bits
  are **47.7% of rc bits**, and rc-loop chain time is the tier the asm-lane
  receipt measured latency-bound — so a walk win `b_walk` lands at the wall
  as ≈ `0.477 × b_walk` at best; the bar therefore needs
  `b_walk ≥ +10.5%` per walk, i.e. `B ≥ +8.0 c`.

With the measured census aggregate **E[K] = 2.13**:

- optimistic (`C = 3.5`, `P = 16`): `B = 2.13 × 6.0 − 16 = −3.2 c` →
  **−4% per walk, ≈ −2% at the wall**;
- pessimistic (`C = 4`, `P = 24`): `B = 2.13 × 5.5 − 24 = −12.3 c` →
  **−16% per walk, ≈ −8% at the wall**;
- the most favorable reading of the prepare cost (`P = 8`): `B = +4.8 c`
  ≈ **+6% per walk, ≈ +3% at the wall** — still below the +5% bar *before*
  rollback administration, before the statistical noise band this ledger's
  own bench runs measure (±0.1–0.8%), and before the conversion discount
  every prior latency-bound lever in this ledger measured (PGO's
  upper-bound optimism realized at +1.9%; asm-lane off-chain deletions
  landed in stall slack). In instruction-weight terms (the task's
  `17 ins/bit` shorthand): the batched path saves ~6–8 instructions per
  committed bit against a ~150-instruction 8-bit walk, spending a ~30–45
  instruction hypothesis pass — at E[K] = 2.13 that is a net −20..−30
  instructions per walk. Both readings agree.

**GO arithmetic**: solving `K(L − C) − P ≥ 8.0 c` for K gives the
threshold ⇒ **E[K] ≥ 4.0** (optimistic prepare) / **5.3** (pessimistic),
central **≈ 5**. Measured on the census mix: **2.13** — a factor-2 miss,
with the optimism floor still below the bar after conversion. And the
per-member surface above is self-defeating in mass terms (§5): the only
members clearing the per-walk threshold (ecoli 5.65, csv/json 4.3) bill
≤1.7% of their rc bits as normal-literal walks, so even a perfect
implementation of them moves the census wall by ~0.1%. Under this ledger's
precedent for optimistic upper bounds, the honest verdict is NO-GO.

## 7. Implementation plan surface (recorded, if ever reopened)

- `src/decode/engine.rs::decode_literal`: a second, batched walk over the
  frozen row — hypothesis pass (`spec_attr`-style capture already proves the
  row/state capture shape), committed-run fast path (I2 single-compare for
  same-side runs), per-step verify-replay (I1) with restart at the diverged
  bit. Range coder: **untouched** (`code()`/`range()` accessors already
  landed for the instrument); dict/prob-row writes happen on the same
  equations, batched at commit.
- Test gates (differential, mirroring the asm-gate style):
  1. the existing `frozen_replay_reproduces_sequential_decode` extended to
     the implementation's actual commit path (same script harness);
  2. bit-exact corpus battery (72+ tests) untouched;
  3. per-member byte-exactness + `attr` counter equality (the
     `spec_depth` gate re-run with the implementation's decode counts) on
     squishy + silesia;
  4. `7zz`-decoder interop unchanged (the output stream is untouched by
     decode structure).
- Fingerprint risks (from the data): mid-valued top nodes (51% aggregate
  level-0 match — no speculation room on mixed/binary census mass); the
  matched-literal lane (56–64% of text members' walks) needs its own
  context-probing hypothesis or the win never reaches text; normalization
  density (0.6–0.9 pulls/window) caps the I2 single-compare shortcut;
  is_match-lane windows are legally out of the family (I3).

## 8. GO/NO-GO decision

- **Measured E[K] (row-ML, replay-identical verify), census mix: 2.13.**
  Required for the campaign's +5% wall bar after conversion: **E[K] ≥ 4.0**
  (optimistic prepare) … **5.3** (pessimistic) per walk.
- **Zero-information static form: dead twice** (E[K] = 1.08 on the census;
  a probability-blind verify corrupts 20.6% of steps — I4).
- **The surface is mass-limited per member**: normal-literal bits are 47.7%
  of census rc bits in aggregate, ~0–3% on the members that clear the
  per-walk threshold (ecoli 0.0%, csv 0.3%, dickens 0.9%), 60–86% only on
  members that don't (photo 1.05, movie 1.07, parquet 1.57).
- **Reopening conditions** (name them so the family stays closed honestly):
  1. a hypothesis class that lifts the *litter-mass-weighted* E[K] ≥ ~4 on
     the census mix (the instrument now exists to test any new hypothesis in
     minutes — e.g. position-majored tables keyed by the sub-row + a
     prev-byte run pattern), with a prepare-cost proof below ~2.5 c/bit onto
     the actual codegen — the bar is only met in the optimistic floor of
     §6 — AND
  2. a matched-literal hypothesis model covering its census share (9.0% of
     rc bits; 56–92% of walks where it is the dominant lane), since I3 keeps
     cross-symbol windows out of the family and the normal-literal walk
     alone cannot carry the wall, AND
  3. either a cross-row (within-fork-chain) legality route past I3, or an
     explicit extension of the legality matrix to the rep/len/dist trees
     (~34% of census rc bits) with the same I1/I2 discipline.
- **Prediction on receipted numbers**: per-walk −4%..−16% (optimistic-bound
  ceiling ≈ +6% at prepare = 8) → wall ≈ **−8% .. +3%**, below the campaign's
  ≥ +5% bar in every reading. **NO-GO recorded.** The receipt — instrument,
  legality identities, measured distribution, and the reopening conditions —
  is the deliverable; the ledger's #10 entry closes the named candidate
  with data instead of an open question.

## 9. Gates run (this branch)

- `cargo test` (default features, debug): **73 passed / 0 failed**;
  `cargo test --features decode-attr,spec-attr` (debug): **78 / 0** — the
  instrument's 5 tests included (replay identity incl. mid-window pulls,
  mid-row exactness, skew/ML behavior, adversarial control, fold/reset).
- `cargo fmt --check` clean; `cargo clippy --all-targets -- -D warnings`
  clean on both feature sets. Pre-commit/pre-push hooks (repo pattern) run
  the same.
- Differential gate (decode_attr vs spec_depth, same body, same encode):
  decode_attr prints `literal bits (normal) 1,038,984`,
  `is_match decision bit 133,025`, `literal bits (matched) 4,696`,
  `total rc bits 1,205,509` — the 9-receipt's numbers verbatim; spec_depth's
  in-process assertion matches its walk counts to those slots exactly
  (`normal=1038984 matched=4696 is_match=133025`), on every census member
  run. Output decode is byte-exact against the source body on all members
  (asserted per member before the counters are read).
- No production behavior change: the two engine hooks compile to empty
  functions without `spec-attr`; the two `RangeDecoder` accessors are pure
  getters; default-feature decode is untouched (the whole battery runs
  against it).

## 10. Ledger entry

```
#10  study(decode) — speculative multi-bit decode (decode-redesign family)
     instrument: spec_attr + spec_depth (feature spec-attr, decode-attr style)
     measure: E[K] = 2.13 (census mix; row-ML/replay-identical verify),
              static zero-info E[K] = 1.08, blind-verify corruption 20.6%,
              normalization 0.74/8-bit window, P(K>=4) = 25.4%,
              normal-literal mass on the census wall: 47.7% of rc bits
              (0-3% on the members that clear the per-walk threshold)
     gate: campaign +5% bar after wall conversion; break-even E[K] >= 4.0
           (optimistic) .. 5.3 (pessimistic), central ~5
     decision: NO-GO recorded; reopening conditions in §8. No production
     code changed: 2 feature-gated instrument hooks + 2 read accessors.
```

*Comparison instrument: run `cargo run --release --example decode_attr
--features decode-attr` (no-arg battery body) and the same `spec_depth`
command with a file list; reproduction numbers from this receipt are
tabulated in the PR body blocks.*
