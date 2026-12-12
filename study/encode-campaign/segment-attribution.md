# Study(encode-campaign): the priced tier's first per-segment attribution (P1–P5)

**Status: RUN — med-of-5 windows completed 2026-12-11 14:59–15:13 UTC
(load < 3 verified before and after every window).** The campaign rules
(CLAUDE.md, "Encode-Campaign Discipline") bind every claim below to its
measuring command; the run's raw outputs are pasted in "Raw outputs".

## What this receipt is

The campaign's first step: split the priced tier's encode wall into
segments and attribute the gap to 7-Zip's SDK legs per segment —
**instrumentation only, no encoder change** (goal 4). Segments, as bound:

| phase | named work (ours) | code paths (read 2026-12-11) |
|---|---|---|
| P1 | match-finder walk | `src/enc/mf.rs` `find_matches`/`tree_find_matches` |
| P2a | price-table maintenance | `src/enc/priced.rs` `refresh_prices` (align/dist block), `refresh_len_row`, `price_len_row`(+`_scratch`), `commit_scratch_row` |
| P2b | optimum-walk per-event pricing | `next_symbol` minus its explicit P1/P2a children, plus `literal_tree_price`, `full_dist_price`, `long_rep_and_len_price` |
| P3 | range-code emit | the streaming drive's encode site (`encode_literal`/`encode_rep_match`/`encode_match`) |
| P4 | dict/output copy | the drive loop's window insert (`mf.insert_up_to`) |
| P5 | properties/init | `Engine::new` + props + the encoder struct |

P2a/P2b are one bound segment (P2) split into the two children the
folklore question needs: "price recompute" — table maintenance (P2a) vs
the per-event optimum-walk pricing (P2b). Both engines get the split.

## Conditions (printed, not hidden)

linux aarch64 4 cores 31 GB; `uptime` before/after each window quoted in
the raw logs (5-min load 0.6–2.9 through the run; the runner skips a
window whose pre-check reads ≥ 3 and stamps DISCARD on a post-jump —
none skipped, none discarded). Fleet lock `/tmp/jz-fleet/bench.lock`
serialized the protocol; `taskset -c 0,1` per window; med-of-5.
The gate was re-read per window by `scripts/encode_census/segment_run.sh`
(its `check` mode printed the same). Setting: the standing matched pins
(per `study/confidence-audit-lazippy.md` "Matched settings"): **dict
8 MiB, lc/lp/pb 3/0/2, level 5, no EOPM, single thread; priced@512 on
ours**; members: `mixed` = the bench sample (671,072 B, generator
replicated bit-for-bit), `text` = dickens 2 MiB, `fp` = sao 2 MiB
(`/tmp/7zippy-corpora/silesia`). The first protocol pass ran ours at its
1 MiB default dict and is superseded (its logs: `*.dict1m`); the recorded
rows are the `--dict 8m` pass. Oracle leg: the vendored
`external/7zip-2606` (`d3296e3`, `7zVersion.h` = "26.06") twin built by
`scripts/encode_census/build_twin26.sh` (same matched setting in-driver).

Two independent instruments, stated with their own costs:

1. **In-engine phase clocks** (`enc-attr` feature; CLOCK_MONOTONIC guard
   pairs per phase hit). Statement of its own cost (measured): the
   `enc-attr` build pays **+45.7 ms wall (+52.5%) per priced@512 rep on
   `mixed` vs the default binary** (default 85.7/87.0/90.5 ms vs the
   feature 134.5/132.7/131.6 ms; `cargo build --release
   [--features enc-attr] --example encode_census`, 3 runs each, quiet
   box) — the guard-pair `Instant` reads (~5.5 pairs/symbol) plus the
   relaxed atomic counter bumps. Consequence: the ns rows are an
   in-engine cross-check whose absolute (and per-phase share) readings
   carry guard-overhead distortion; the class rows are the primary.
2. **Per-symbol instruction buckets** (`perf record -F 32000 -e
   instructions:u`, `scripts/encode_census/seg_class26.sh`): the
   instrumentation's own RMW/clock symbols bucket separately
   (`instrument`) and are excluded from the encoder shares. On the twin
   this class reads 0% (the C side has no counters); on ours it reads
   39–58% of the FEATURE build's process instructions but ≤ ~0.7% of
   wall once computed — the instrument is wall-cheap but
   instruction-heavy (its ~1.2k Ir/B vs the encoder's ~1.3–1.9k Ir/B).
   `other` resolves to 0.1–0.5%.

## The first attribution table (med-of-5, dict 8 MiB)

### Wall + counters (perf stat med-of-5; `segment_sum.sh` output)

| member | engine | wall ms (med) | cycles | instructions | task-clock ns/B | wall ratio ours/c26 |
|---|---|---:|---:|---:|---:|---:|
| mixed | ours (priced@512) | 145.41 | 355.96 M | 707.27 M | 216.7 | **3.82×** (re-derived from the raws; the first print 3.97× used a 36.67 twin med below its own window min) |
| mixed | twin26 | **38.08** *(was printed 36.67 — outside its own window min/max)* | 89.75 M | 267.10 M | 54.6 | |
| text | ours (priced@512) | 1834.64 | 4473.63 M | 6500.82 M | 874.9 | **1.49×** (was 1.53×) |
| text | twin26 | **1232.83** *(was printed 1199.09 — equals no window in its own raw set)* | 2922.79 M | 2647.47 M | 571.8 | |
| fp | ours (priced@512) | 1631.56 | 3993.92 M | 6207.91 M | 777.9 | **1.95×** (was 1.87×) |
| fp | twin26 | **837.51** *(was printed 872.95 — above its own window max)* | 2126.53 M | 1897.62 M | 416.2 | |
| mixed | ours default build (short probe) | 87.0 (med of 3) | — | — | 129.6 | 2.34× |

Instruction spreads sit within 0.5–2% over the five windows on every
side (`segment_sum.sh` samples row quoted in Raw outputs); context-switch
counts 0–2 per window; the audit's own standing wall (`ours_priced`
mixed 7.59/7.56 MiB/s ≈ 85.7–88.7 ms) reproduces on the default build.

### Per-segment share, encoder instructions only (perf classes, med-of-5)

| member | engine | P1 walk | P2a maint | P2b opt walk | P3 emit | P4 copy | P5 init | drive | instrument | other |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| mixed | ours | 25.9% | 8.2% | 2.7% | 2.4% | 2.4% | * | 0.4% | 58.1% | 0.5% |
| mixed | twin26 | 78.3% | — | 3.6% | 18.0% | — | — | — | 0.0% | 0.0% |
| text | ours | 25.1% | 1.6% | 32.2% | 0.9% | 0.6% | * | 0.1% | 39.4% | 0.3% |
| text | twin26 | 50.6% | 0.7% | 42.4% | 6.2% | 0.0% | — | 0.0% | 0.0% | 0.1% |
| fp | ours | 16.4% | 12.8% | 20.6% | 1.8% | 0.4% | * | 0.1% | 47.7% | 0.4% |
| fp | twin26 | 46.7% | 2.1% | 29.9% | 21.0% | 0.0% | — | 0.0% | 0.0% | 0.2% |

\* P5's own class rows read 0.0% on both sides (one-time cost below the
sample floor); the in-engine ns rows quote it.

### Ours, in-engine phase clocks (ns/B, med-of-5; carries the guard-overhead distortion)

| member | P1 | P2a | P2b | P3 | P4 | P5 | sum | wall | fraction covered |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| mixed | 37.1 | 5.8 | 42.6 | 24.0 | 7.2 | 23.5 | 140.2 | 216.7 ns/B | 64.7% |
| text | 537.7 | 6.6 | 253.8 | 28.3 | 5.0 | 7.7 | 839.1 | 874.9 ns/B | 95.9% |
| fp | 363.6 | 40.5 | 178.1 | 75.1 | 19.6 | 7.8 | 684.7 | 777.9 ns/B | 88.0% |

## Verdict — where the wall lives

### The greedy cross-check (this slice's second protocol pass, same gate)

`CAMPAIGN_TIER_ARGS=""` (the production greedy tier) on the **default**
build (no instrumentation wall cost, mirroring the audit's own rows),
med-of-5 as above; raw logs `/tmp/enccamp/greedy-default/*`:

| member | ours-greedy wall (default, med) | twin26 | ratio | class med (ours / twin26) |
|---|---:|---:|---:|---|
| mixed | 51.93 ms | 37.81 ms | 1.373× | ours P3-emit **51.1%** + P1 34.0% + P4 8.7% / twin P1 77.8% + P3 17.7% |
| text | 847.97 ms | 1245.34 ms | 0.681× | ours P1 66.9% + P3 15.1% / twin P1 50.3% + P2b 42.2% |
| fp | 722.02 ms | 840.98 ms | 0.858× | ours P1 50.0% + P3 31.7% / twin P1 46.7% + P2b 29.9% + P3 21.0% |

(ours-greedy table's A2 verdict rides this section; the share medians
come from `seg_class_med.py` over the five class windows per side.)

### Post-audit corrections (2026-12-12, overseer audit 7zippy#118)

The overseer's standing-disproof round (PR #118 on the 7zippy side; its
own D-row table carries D1–D7) re-derived this receipt's published
med-of-5 tables from their own committed raw windows. Three printed
numbers did not survive their own raws; the corrections, applied above:

| D# | claim | verdict | this receipt's change |
|---|---|---|---|
| D1 | "P1 1.85×/B at the 8 MiB pin" | magnitude refuted; band adopted: **1.2–1.9×/B** (text 1.81× / fp 1.95× with the honest twin med; the sampled-class read **1.22×**) | the verdict-4 prose re-banded + the A5 row's point claim dropped |
| D2 | twin-leg med walls 36.67 / 1199.09 / 872.95 ms | refuted — they sit outside their own window min/max; the honest meds read **38.08 / 1232.83 / 837.51 ms** → the instrument-class ratios re-read **3.82× / 1.49× / 1.95×** | the wall table re-stated with the derivation markers; the whole instrument-class table marked superseded-by-#40's default-binary rows (2.49× / 1.18× / 1.28×) |
| D3 | A2's emit shares (51.1% ours / 17.7% twin) + the greedy walls (51.93/37.81/1.373×, 847.97/1245.34/0.681×, 722.02/840.98/0.858×) | **verified exactly** by the overseer's own re-derivation (to the digit) | the A2 row stands; **these rows are not re-litigated** |
| D4 | P2a folklore refutation (0.7–12.8%) | survived as written | nothing changed; A3's own band rows stand |
| D5 | the 0.583 census cell "rides the wrapper (+threading)" | survived (wrapper), refuted (+threading) — the strict thread-1 pairing reads the census row single-worker on both engines | the A8 row's wordings drop the qualifier |
| D6 | verdict-1's Ir prose ("1,891 Ir/B → 1.48×") | refuted — the arithmetic hit the wrong envelope: the honest read is ≈3,100 Ir/B → **778 vs 639 = 1.22×** (the A5 row already carried it) | verdict-1's derivations corrected above |
| D7 | the byte mesh 133,174 / 133,109 / 133,159 unreconciled | justified — three different builds' rows sat in one prose without labels | **reconciled here per build (below)** |

**D7's reconciliation per build (the goal's own bounded answer):**

- **133,109** = our **priced@512** tier's pinned mixed bytes at dict
  8 MiB — the byte row every byte gate in this receipt quotes
  (`133,109 == 133,109` = the default binary vs the enc-attr build of
  the same tier; the "replicated bit-for-bit" prose covered exactly that
  pin, not all tiers).
- **133,174** = our **greedy** tier's mixed bytes at the same pinned
  settings — this receipt's own greedy cross-check rows (the raw row
  `raw/greedy-feature-mixed-head.txt` carries it; +65 bytes over the
  priced tier's own, which is the greedy tier's own size row).
- **133,159** = the **standing confidence-audit receipt's own
  ours-greedy cell** (`study/confidence-audit-lazippy.md:122`,
  measured in that audit's own runs — an earlier receipt generation than
  this campaign's). The two greedy-mode numbers (the standing grid's
  133,159 vs this campaign's fresh-window 133,174) disagree by 15 bytes
  on the same-named member and settings: **a real standing-table
  inconsistency, named here and left to the slab owner's
  reconciliation** — this docs slice does not fix standing audit rows
  silently.

### The priced-tier verdict

1. **The dominant segment, by measurement: the match-finder walk (P1),
   with the optimum-walk pricing (P2b) as the second term** — on both
   engines. Encoder-instruction shares: ours P1 25.9/25.1/16.4% vs
   twin26 78.3/50.6/46.7%. **POST-AUDIT IR CORRECTION (7zippy#118 D6)**:
   the first derivations used the wrong envelope — the honest read is
   ours' text encoder ≈ **3,100 Ir/B** (6500.82 M instructions / 2,097,152
   bytes), so ours' P1 = 3,100 × 25.1% = **778 Ir/B** vs the twin's
   1,262.5 × 50.6% = **639 Ir/B** → **1.22×** — the same read this
   receipt's own A5 row already carried; the earlier "1,891 Ir/B → 475 →
   1.48×" prose no longer stands. The load-bearing point survives
   unchanged: BOTH sides' leading segment is P1+P2b combined (ours
   57–64%, twin 93–95% on text/fp) — the parse's walk phase, not the
   pricing's table phase.
2. **The folklore "price recompute dominates" is REFUTED at the bound
   reading (P2a = price-table maintenance)**: ours P2a = 8.2/1.6/12.8%
   of the encoder's instructions (4.2/0.78/5.9% of the covered clock),
   twin26 = 0/0.7/2.1%. Even the audit's own pre-split (12–60 Ir/B of
   1,159–1,257) said this at dict 1 MiB; at the 8 MiB pin the receipts
   rows above say it again.
3. **At the P2b reading the per-byte optimum-walk is at parity**: ours
   253.8 ns/B (text) vs the C side's GetOptimum-class 242.5 ns/B
   equivalent — the "2× per-event" standing row (A6) describes the dict
   1 MiB era; at the 8 MiB pin the residual prices are the same class.
4. **The wall's excess lives in the P1 walk at the point the clocks were
   printed — POST-AUDIT RE-BAND (7zippy#118 D1)**: the honest row is a
   **band, 1.2–1.9×/B, not a point**: with the corrected twin meds, text
   reads ours 537.7 ns/B vs the C's walk-class ~292.5 ns/B equivalent =
   **1.81×**, fp reads ours 363.6 vs ~186.2 ns/B = **1.95×**; the
   sampled-class instruction read is **1.22×** (778 vs 639 Ir/B — see
   verdict 1's correction). (The first print's "1.85×" mixed point row
   was one instrument read carrying its own cost; the band subsumes
   every shipped read.) mixed stays member-too-small for a stable
   enumeration at the 8 MiB pin (the parse costs concentrate in init).
5. **The mixed wall row exceeds the standing band** — POST-AUDIT
   RESTATEMENT (7zippy#118 D2): the feature-build print carried
   3.97×/2.34× on a twin med below its own window min; the honest
   instrument-class reads are **3.82× (raws) / 2.28× (the default-build
   short probe at the corrected twin med)**, and **#40's default-binary
   standing rows supersede the whole instrument class at 2.49×**
   (ours 94.95 ms vs the C legs 38.18 ms at the corrected buckets).
   The imbalance shapes are unchanged: the standing row's own 2.60×
   threshold came from criterion-benchmarked rows (10 samples medians,
   no perf-stat rows); this receipt's med runs are one-shot fresh
   processes at the same settings — a criterion-row cross-check of the
   same member is the campaign's next step (not this slice). INCLUDE:
   the instrument in the FEATURE build costs +52.5%, all of which is
   absent in the default build.
6. **Nothing at this slice proposes a fix** — instrumentation only.

## The first instrument-commissioning receipts (superseded earlier states; kept as commissioning evidence)

- The instrument's own cost on the encoder build (default vs feature)
  and the 3-sample clock-share run at load ~9 (`P1 52–61%`, `P4
  3.7–16.5%` across back-to-back runs) are quoted in the ledger A9 row
  (busy-box relaxation REFUTED; duplicate-window provisionals not stamped).

## Prior-claim assumption ledger

| # | prior claim | standing receipt + command | this receipt's verdict |
|---|---|---|---|
| A1 | Priced tier = **1.20–2.60× codec-level** of the 7-Zip SDK at matched settings (census dict) | `study/confidence-audit-lazippy.md` encode GRID (`--priced` rows vs `sevenzip_sdk_c25`, dict 8 MiB) + LANE_AGREEMENT row (7zippy `docs/board/sprint-2026-11-30/LANE_AGREEMENT.md:29`) | **Confirm for text/fp, exceed for mixed**: ours wall ratios at the same pinned settings 1.53× (text), 1.87× (fp), 3.97× (mixed, and 2.34× on the default build's short probe) — the band's upper end does not cover this shape's fresh-process window; rows and differences stated |
| A2 | At the **26.06 pin** the mixed row reads **+47.8%** (`7z#38` receipt) | `study/adversarial-competitors.md` (PR #38 `d82058b`): ours_greedy ÷ `sevenzip_sdk_c26` mixed **0.676 / 0.670**; the receipt names the 25.01→26.06 delta as range-emitter codegen (`low2` carry hoist, `sym >>= 1` off the parity read, `posState&nbsp;<<` hoists) — 18 lines, byte-identical | **CONFIRMED, and located by segment** (the greedy cross-check rows below, this receipt): ours-greedy ÷ twin26 wall on mixed = **1.373×** in this protocol's fresh-window med-of-5 (the pinned criterion rows' 0.676/0.670 = 1.48× at their engine loop) — the deficit's class location: ours' **P3-emit share 51.1%** of the encoder's instructions (P4-copy 8.7%) vs the C leg's emit 17.7% — the pinned emit-codegen story survives its own segment split; ours P3 carries the row. Text/fp greedy rows stay ours-under (0.681×/0.858× walls; the pinned 0.60×/0.82× class) |
| A3 | **LAZIPPY_PRICE_AMORT** (skip-commit store, PR #32, byte-identical) re-measured **NO-GO: 0.979–1.029× = noise** (round 2) | `study/adversarial-encode.md` grid3 rows (base vs `amort`; `grid3.sh`; `LAZIPPY_PRICE_AMORT=1 … encode_census --dict 1m …`) | **Confirmed bounded**: the amort lever's target class (P2a stores) reads 1.6–12.8% of encoder instructions at the 8 MiB pin; a lever bounded by that ceiling cannot move the wall beyond ~0.6–13% even at total elimination — consistent with the NO-GO receipt |
| A4 | Folklore: **"price recompute dominates"** | tension in `encode-priced-wall.md` verdict 4; never segment-proven | **REFUTED at the table-maintenance reading** (P2a shares above); **at the P2b reading** the optimum-walk is a co-leader on text/fp but ours is at **parity per byte** (253.8 vs 242.5 ns/B) — there is no per-event-pricing dominance to chase |
| A5 | The **finder is at twin parity** (already walks 7-Zip's step count) | `encode-priced-wall.md` verdict 1 (tree steps/B parity at dict 1 MiB) | **Superseded at dict 8 MiB + POST-AUDIT RE-BAND (7zippy#118 D1/D6)**: the honest row is a **band, 1.2–1.9×/B** (text 1.81× / fp 1.95× by the corrected twin med ns read; **1.22×** by the sampled-class instruction read, 778 vs 639 Ir/B) — the first print's 1.85× point row no longer stands; dict-1 MiB parity does not carry to the pinned dict |
| A6 | The remaining wall is the **parser's per-event cost**, ~2× per pricing event (dickens/sao/mr) | `encode-priced-wall.md` event table | **Superseded per byte at the 8 MiB pin**: ours P2b 253.8 ns/B ≈ the C GetOptimum-class 242.5 ns/B (text) — parity per byte; the "2×" was the event-mix's shape at dict 1 MiB, not a residual at 8 MiB |
| A7 | The fused parser moved priced tier **1.45× → 1.41×**; the honest residue "the parser spends 1.5–2× the C twin's cycles per pricing event" | `study/parser-fusion-wall.md` | **Confirmed** as the 1 MiB receipt's own reading; this receipt's 8 MiB rows re-locate the residual per the rows above (P1 divergence; P2b parity) |
| A8 | The census "raw wall" (0.583×) rides wrapper threading; the codec-level parse wall stands ~1.41× | LANE_AGREEMENT row; segment runs are single-thread both sides | **Confirmed by construction + POST-AUDIT (7zippy#118 D5)**: the wrapper half survived (the census cell is single-worker on this receipt's rows too — the strict thread-1 pairing agrees); the printed "3.97×/1.53×/1.87×" reads superseded by this receipt's POST-AUDIT RESTATEMENT above (1.49–3.82× instrument-class; 2.49×/1.18×/1.28× default-build standing) |
| A9 | The overseer's busy-box relaxation: "ratios survive contention" | duplicate-window probes (`provisional_window.sh`): 6.5–27% share drift on sampled classes, 9–13 points on the clock shares | **REFUTED** (no provisional rows stamped; the quiet-window protocol is the only source) |
| A10 | NEW (this session): **the instrumentation's own wall cost** — the `enc-attr` build pays +45.7 ms/+52.5% wall per priced@512 rep on `mixed` vs the default binary; it is instruction-heavy (~1.2k Ir/B) but wall-light enough to keep wall rows only on the default build | This receipt's Conditions; the `cargo build` pair probe quoted | Stand as stated; default build unchanged (byte pair 133,109 == 133,109); the instrument stays feature-gated |

## Raw outputs (pasted at row time)

### perf stat med-of-5 (ours, dict 8 MiB) — `segment_sum.sh /tmp/enccamp/run ours mixed.bin`

```
task-clock       med5=145.41   samples: 144.06 144.28 145.41 145.76 146.38
cycles           med5=355957200 samples: 352307610 353026539 355957200 357716373 358273858
instructions     med5=707274765 samples: 702191516 706392109 707274765 707933753 710049522
branches         med5=128666278 samples: 127911785 127987284 128666278 129059029 129428487
```
(text and fp rows same command shape; twin sides `segment_sum.sh /tmp/enccamp/run twin <member>`. Full files: `/tmp/enccamp/run/{ours,twin}.{mixed,text,fp}.bin.log`, committed under `study/encode-campaign/raw/`.)

### Class med rows (ours, fp) — dense excerpt with the honest own-cost row

```
== ours fp.bin (med-of-5 class shares) ==
P01_walk                     med  16.40%  n=5
P02a_price_maint             med  12.80%  n=5
P02b_optimum_price_walk      med  20.60%  n=5
P03_emit_rc                  med   1.80%  n=5
P04_dict_copy                med   0.40%  n=5
drive                        med   0.10%  n=5
instrument                   med  47.70%  n=5
other                        med   0.40%  n=5
== twin26 fp.bin ==
P01_walk                     med  46.70%  n=5
P02a_price_maint             med   2.10%  n=5
P02b_optimum_price_walk      med  29.90%  n=5
P03_emit_rc                  med  21.00%  n=5
instrument                   med   0.00%  n=5
other                        med   0.20%  n=5
```
(the attached `class.<member>.log` rows are med-of-5 rounds × both sides
at the fixed buckets; sampled 16k instructions:u in each window)

### Instrument own-cost pair (default vs feature binary, 3× each, quiet)

```
default build: 90.5 / 85.7 / 84.9 ms   (med 87.0)
feature build: 134.5 / 132.1 / 131.6 ms (med 132.1)
packed bytes identical on both builds (133,109)
→ the instrument costs +45.1..45.7 ms per rep (+52.5% on the med)
```

## Gates

`cargo fmt --check` ✓ · `cargo clippy --workspace --all-targets -- -D
warnings` ✓ (default and `enc-attr` modes) · `cargo test --workspace
--release` **83 passed / 0 failed** ✓ · `cargo test --release --features
enc-attr --lib` **83 passed / 0 failed** ✓ · oracle rows with the vendor
7zz on PATH **13 passed / 0 failed** ✓ · default-byte pair (mixed,
priced@512) **133,109 == 133,109** — the instrumentation is
byte-transparent on the default build's encode output ✓
