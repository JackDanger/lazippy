# Study(encode-campaign): the match-finder fix slice (P1) — hypothesis-first

**Status: in progress; the BEFORE rows below are the boundary+binary
corrected pass (2026-12-16**, quiet box, load 0.6–1.4, all windows
pre/post-checked on the standing gate). Every judgment call gets a ledger
row with its measuring command; follow-ups to
`segment-attribution.md` (lazippy#39, `f1da0d09`).

## S1 — the boundary/binary correction to the landed receipt's rows

The landed receipt compared cross-engine P1 rows across two instruments
that were not apples-to-apples; the correction is the slice's first
ledger row, and it changed the premise:

| # | prior state | correction (the command) | corrected rows |
|---|---|---|---|
| B1 | The landed receipt's P1 buckets are not comparable: ours' P1 excludes the insert path (`insert_up_to` = P04), while the twin's P01 regex caught `MatchFinder_*` wholesale — including `MatchFinder_Skip`/`MovePos`/`GetNextAvail` (its insert/move path) | `seg_class26.sh` twin-side regex split (commit `78e83ce`): the C's insert/move symbols bucket to P04 like ours | per-class rows below re-run with the split |
| B2 | The landed receipt's wall rows (145.4/1834.6/1631.6 ms ours) came from the FEATURE binary (the instrument pays +45.1 ms/+52.5% wall, A10) | the BEFORE windows re-run on the **default** binary (`cargo build --release --example encode_census`), same gate discipline, all five windows OK each member | walls: ours mixed 94.95 / text 1467.17 / fp 1069.53 ms; twin26 38.18 / 1238.41 / 833.94 ms → wall ratios **2.49× / 1.18× / 1.28×** (the receipt's 3.97/1.53/1.87 carried the instrument's own wall) |
| B3 | The landed receipt's `P1 = 1.85×/B` ns row came from the FEATURE build's guard span, which includes the instrumentation's own RMW (the `FM_STEPS` bump sits inside the P1 guard) and its `Instant` pairs | ours' P1 clock rows are kept as the feature cross-check only; the cross-engine rows below are the default-build instruction rows | ours P1 Ir/B: mixed **430.7** / text **486.3** vs twin26 285.4 / 632.0 (1.51× / **0.77×**); the wall-share derivation: ours mixed walk-wall 52.7 ms vs twin 27.3 (1.93×), text 557.5 vs 616.7 (**0.90×**), fp 316.6 vs (833.94×46.6%) 388.6 (**0.81×**) |

S1's consequence, stated plainly: **at the pinned dict, the P1 wall is
near or ours-under on text/fp; the mixed shape keeps ours' walk-wall at
~1.93×** — and ours' **P2a (price-table maintenance) now reads 14.9% /
20.3% (mixed/fp) vs the twin's ~0–2%** on the default build. The
"price-recompute folklore was refuted" row stands for the 1 MiB pins;
at the 8 MiB pin the maintenance share re-appears at the top on two of
three members. The fix slice therefore measures before it rewrites
anything from the landed premise.

## S2 — the hypothesis list (each holds a probe; no belief before its measurement)

| # | hypothesis (why the walk was slow at 8 MiB) | measured row / probe | status |
|---|---|---|---|
| H1 | Ours' walk visits MORE candidates/byte than the C BT4 at 8 MiB (hash head structure, chain shapes) | steps/B: ours `FM_STEPS/B` (attr build) vs the twin patched visitor counter (patched twin copy under /tmp, never vendored) | to measure |
| H1b | The landed rows compared unequal walk BUDGETS: ours `--priced 512` (parser mf_depth 512) vs the C's level-5 BT4 (~32 deep). The census tier at the audit's matched `fb 32` pair = ours `--priced 32` | the depth knob (`CAMPAIGN_PRICED_DEPTH`); d32 walls read ours 98.93/1477.62/1079.07 ms (default build) vs d512 94.95/1467.17/1069.53 — the depth knob is worth ≤ +4% wall; the wall gap vs the C is NOT a budget artifact of 512 | **measured — d32 ≈ d512 (the per-member paths change by ≤ 4%); the walk-vs-C gap is not primarily the 512-vs-32 budget** |
| H2 | Ours does more IR per visited step (link layout / aliasing / splice stores) | per-step Ir: (ours P1 Ir/B)/(ours steps/B) vs (twin P01 Ir/B)/(twin steps/B) | to measure (after H1's twin counter) |
| H3 | ns-clock row (1.85×) is the guard's own cost, not the walk's | the class rows (above, B3): 0.77–1.51× by instructions and 0.81–1.93× by wall share | **measured — the landed row was instrument-contaminated; the corrected reads are the release ones** |
| H4 | The maintenance (P2a) dominates ours on mixed/fp at the 8 MiB pin (refresh cadence vs C's amortized fills) | `LEN_REFRESH_CALLS`/B + per-refresh ns from the attr rows vs the twin's `FillDistancesPrices` count via perf record | to measure |
| H5 | The mixed wall's extra 2.49× is init/amortization-shaped (P5/table first-fill on a 671 KB member at dict 8 MiB) vs the twin's same member | P5 rows + the cold-window wall decomposition | to measure |

## S3 — the candidate fix(es) land here, each with its own byte pattern

(prices: the protocol's byte-pin row `133,109 == 133,109` on mixed,
plus the census byte rows and the layer rows — zero diff required)

## S4 — the AFTER rows (post-fix: the same three-member protocol, gated)

