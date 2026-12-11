# Study(encode-campaign): the priced tier's first per-segment attribution (P1–P5)

**Status: DRAFT — telemetry pending.** The campaign rules (CLAUDE.md,
"Encode-Campaign Discipline") bind every claim below to a measuring
command; the timed rows run only inside the standing window gate
(`uptime` 5-min load < 3 re-checked immediately before and after each
window; if the load jumps mid-window the window is discarded).

## What this receipt is

The campaign's first step: split the priced tier's encode wall into
segments and attribute the gap to 7-Zip's SDK legs per segment —
**instrumentation only, no encoder change** (goal 4). Segments, as bound:

| phase | named work (ours) | code paths (read `2026-12-11`) |
|---|---|---|
| P1 | match-finder walk | `src/enc/mf.rs` tree/chain walk (`find_matches`) |
| P2a | price-table maintenance | `src/enc/priced.rs` `refresh_prices:612`, `refresh_len_row:669`, `price_len_row:750`, `commit_scratch_row:726` |
| P2b | optimum-walk per-event pricing | `next_symbol:290` + `literal_tree_price:533`, `full_dist_price:581`, `long_rep_and_len_price:593` |
| P3 | range-code emit | greedy drive's symbol coding (`src/enc/engine.rs` + `range_coder/encoder`) |
| P4 | dict/output copy | window splice/copy in `mf.rs`; output buffer extend |
| P5 | properties/init | `Engine` + props byte + price-table init |

P2a/P2b are one bound segment (P2) split into the two children the
folklore question needs: "price recompute" — table maintenance (P2a) vs
per-event optimum pricing (P2b). Both sides get the split; see Method.

## Conditions (standing, before any row)

Printed per run, not assumed: `uname -a` (linux aarch64), `nproc`,
`uptime` before/after each window, `perf stat` availability
(`perf_event_paranoid`), box id. Fleet lock `/tmp/jz-fleet/bench.lock`
+ `taskset -c 0,1` per receipt standing form; med-of-5. Oracle: the
vendored SDKs under `external/` — 25.01 (`external/7zip`, `5e96a82`) and
the adversarial **26.06 leg** (`external/7zip-2606`, `d3296e3`, verified
`7zVersion.h` `MY_VERSION_NUMBERS "26.06"`), bound through the existing
`ffi-anchor` bridge (`build.rs` compiles `LzmaEncode` legs;
`benches/competitors.rs` routes `sevenzip_sdk_c25`/`c26`).

## Prior-claim assumption ledger

Every prior claim the bound slice names, with its standing receipt, its
measuring command, and this receipt's pending judgment (measured rows
replace `PENDING` when the windows run):

| # | prior claim | standing receipt + command | this receipt's verdict |
|---|---|---|---|
| A1 | Priced tier = **1.20–2.60× codec-level** of the 7-Zip SDK at matched settings (census dict) | `study/confidence-audit-lazippy.md` encode GRID (`--priced` rows vs `sevenzip_sdk_c25`, dict 8 MiB) + LANE_AGREEMENT row (7zippy `docs/board/sprint-2026-11-30/LANE_AGREEMENT.md:29`) | PENDING — re-anchored per segment; the wall does not move this slice, its per-segment shape is what is measured |
| A2 | At the **26.06 pin** the mixed row reads **+47.8%** (`7z#38` receipt, pins-2606-xz585) | `study/adversarial-competitors.md` (landed PR #38 `d82058b`): "encode/mixed verdict row margin +26.4% → **+47.8% at the census pin**" — ours_greedy ÷ `sevenzip_sdk_c26` mixed **0.676 / 0.670** (two windows; criterion per-confidence-audit rows); decode rows stay ties. The receipt names the only 25.01→26.06 `LzmaEnc.c` delta: **range-emitter codegen restructuring** (`low2` carry hoist at `shift_low`, `sym >>= 1` moved off the parity read in the tree-price loop, `posState << (1+kNumLenLowBits)` hoists) — 18 diff lines, byte-identical output | PENDING — the segment table splits exactly these lines' classes; at the matched pinned setting ours_priced vs c26 |
| A3 | **LAZIPPY_PRICE_AMORT** (skip-commit store, PR #32, byte-identical) re-measured **NO-GO: 0.979–1.029× = noise** (round-2) | `study/adversarial-encode.md` grid3 rows (base vs `amort`, e.g. xml 0.992× med; `grid3.sh`; `LAZIPPY_PRICE_AMORT=1 … encode_census --dict 1m …`) | PENDING — ledger cites; not re-derived this slice |
| A4 | Composite folklore: **"the price recompute dominates"** — never segment-proven | tension inside `encode-priced-wall.md` Verdicts (lever 4: refresh 12–60 Ir/B of the parser's 1,159–1,257 Ir/B on dickens ⇒ maintenance alone ≲5%) vs round-2's pricing-out NO-GO cycles | PENDING — the P2a/P2b cycle split answers this directly |
| A5 | The **finder is at twin parity** (already walks 7-Zip's steps; 4–7% of trials) | `encode-priced-wall.md` verdict 1 (tree steps/B: dickens 8.04/8.03, sao 3.54/3.55) | PENDING — P1 couch rows re-derive per segment |
| A6 | The remaining wall is the **parser's per-event cost**, ~2× per pricing event (dickens/sao/mr) | `encode-priced-wall.md` event table (normal lengths priced ≈ parity; ~2× cycles/event) | PENDING — P2b cycles vs 26.06 `GetOptimum` equivalent |
| A7 | The fused parser landed byte-identically and moved the priced tier **1.45× → 1.41× of 7zz's Silesia wall**; the fused pass removed per-event *overhead*, not the per-event **count** — the honest residue still reads "the parser spends roughly 1.5–2× the C twin's cycles per pricing event" | `study/parser-fusion-wall.md` ("the honest residue" list; med-of-3 interleaved rows, 12 Silesia members at 1 MiB dict, quiet box) | PENDING — the per-event loop's segments; matches A6's row |
| A8 | The census "raw wall" row (0.583×) rides the wrapper's **threading**; the codec-level parse wall stays ~1.41× — the lane row splits these two readings ("census cell rides the wrapper (+threading); the priced tier's parser wall is codec-level") | LANE_AGREEMENT `7zippy/docs/board/sprint-2026-11-30/LANE_AGREEMENT.md:29` + census dict; segment runs are single-thread (as is the C leg's `LzmaEncode` st twin) | PENDING — the table's segment split tells where the 1.41× minus 1.0× lives at codec level |
| A9 | The overseer's busy-box relaxation: "ratios survive contention" — duplicate back-to-back windows at high load with ±3% share agreement would let provisional rows land | The duplicate-window probes (`provisional_window.sh`, mixed.bin, least-busy-core pinning, perf -F 32000 sampled class pairs × 16 reps AND the in-engine clock-share pairs): worst relative share drift **6.5–27% across sampled classes (twin26 emit class 6.5–7.3%; ours P04_copy/drive up to 27%) and 9–13 points on the deterministic clock shares (P1 52–61%, P4 3.7–16.5%)** — the ±3% bound holds on neither side at any achieved density | **REFUTED** for the busy box (2026-12-11): no provisional rows claimed; the wall rows stay gated at load < 3; the quiet-window med-of-5 re-run is the only compliant source — the gate (per this row's own rule: "the quiet number wins") is the standing one |

## Method (the instrument, designed here — measured `2026-12-11`)

1. **Ours, in-engine (feature `enc-attr` extension):** per-phase
   cumulative ns counters (CLOCK_MONOTONIC) accumulated around the code
   paths named in the table above; guards: `PhaseGuard` on
   `find_matches` (P1), the three length-row leaves + the align/dist
   fixup block of `refresh_prices` (P2a), `OptGuard` on `next_symbol`
   (P2b = window elapsed minus its explicit P1/P2a children), the
   streaming drive's encode site (P3) and window insert (P4), and the
   encoder builder (P5). Gated `#[cfg(feature = "enc-attr")]`; default
   build unchanged (checked both modes + the 83-test lib battery under
   the feature).
2. **The C SDK side, identical mechanism:** the vendored 26.06 leg built
   as a bare twin binary (`scripts/encode_census/build_twin26.sh` —
   `/tmp/7zdrv26/lzenc26` `-O2` and `lzenc26_attr`
   `-fno-inline-functions-called-once`, which keeps `GetOptimum`, the
   price fills and the `Bt*_MatchFinder_GetMatches` walk as separate
   symbols; `twin_drv26.c` = the matched setting: level 5, dict 8 MiB,
   3/0/2, no EOPM, single thread). Segment attribution = `perf record -e
   instructions:u` + symbol buckets (`scripts/encode_census/
   seg_class26.sh`, per-engine class tables; ours gets the same perf
   run as the cross-check over the same member). No vendored source is
   patched and the production build never links the twin.
3. **Windows:** the load-gated runner (`scripts/encode_census/
   segment_run.sh` — gate `< 3` re-checked immediately before AND after
   each window, DISCARD on a mid-window load jump, fleet lock +
   `taskset -c 0,1`) runs interleaved ours↔twin26 rounds: per side a
   `perf stat -x, -e task-clock,cycles,instructions,branches,
   branch-misses,context-switches,page-faults` window and a
   `instructions:u` classification window, med-of-5 (segments read as
   **Ir/B medians**; the in-engine ns rows ride along as the second
   read).

### Instrument commissioning (2026-12-11, loaded box — shape checks only, not receipt walls)

Both instruments printed on the `src/enc/priced.rs` member (53,877 B,
priced@512, loaded box — walls ignored):

```
[enc-attr] ours(53,877 B): P1 35.29 M ns (655/B) · P2a 4.65 M ns (86/B)
  · P2b 34.37 M ns (638/B, P2B_CALLS 7,549) · P3 1.35 M ns (25/B)
  · P4 3.16 M ns (59/B) · P5 2.27 M ns (42/B)
./seg_class26.sh → ours: P1 309 Ir/B · P2a 57 · P2b 1,238 · P3 42
  (other 373) — total 2,036 Ir/B
./seg_class26.sh → twin26: P1 527 Ir/B · P2a 67 · P2b 291 · P3 73
  (other 1) — total 959 Ir/B
```

The clock counters and the perf symbol classes agree on the primes
(ours P2b 1,238 Ir/B ↔ 638 ns/B; ours P2a 57 ↔ 86 ns/B) — the two reads
of the same segment; the receipt tables use the gated med-of-5 rows.

## Members (the bound three)

| shape | file | note |
|---|---|---|
| mixed-class | (census member, pinned at row time) | the row A2 names |
| text-class | (census member) | |
| floating / class-with-huge-window | fp member | |

## Attribution table (runs pending — rows fill when load-gated windows run)

| member | side | P1 walk | P2a table maint | P2b event pricing | P3 emit | P4 copy | P5 init | total | commands |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| (pending) | ours | | | | | | | | |
| (pending) | 7-Zip 26.06 leg | | | | | | | | |

## Raw outputs (pasted at row time)

## Verdict (pending)

## Gates

`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D
warnings`, `cargo test --workspace --release` battery; default build
byte-unchanged (in-tree battery rows pin the same digests both
with/without `enc-attr`).
