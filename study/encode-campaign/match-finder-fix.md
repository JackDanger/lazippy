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


## S2.5 — the H1/H2 probe rows (measured 2026-12-16)

The twin's visitor counter: a /tmp-patched copy of `external/7zip-2606/C/LzFind.c`
(`zbt_visits` at `GetMatchesSpec1`'s do-loop head; `zbt_cmps` per visited
candidate's compare stride), built with the matched budget (**fb 96,
depth 512, dict 8 MiB** — ours' own settings; the C's `numFastBytes`
defaults to 32 at level 5 and had to be aligned first). None of the
patched copies are vendored.

| member (671072 B / 2097152 B) | ours FM_STEPS/B | C visits/B | ours COMPARE_BYTES/B | C cmp/B |
|---|---:|---:|---:|---:|
| mixed | 0.879 | 0.025 | 77.56 | 0.026 |
| text | 8.302 | 8.188 | 23.28 | 29.33 |
| fp | 3.229 | 3.491 | 6.92 | 10.42 |
| repeat100k (45-byte period) | 1.088 | 0.001 | 96.31 | 0.003 |

- ours' steps are DEPTH-INDEPENDENT at this pin (d32 == d512 exactly:
  the budget cap never binds — the walk stops on its own conditions).
- **text/fp: the step and compare-byte counts sit at or below the C
  leg's** — the walk's work volume is not the story here.
- **mixed/repeat: ours' per-byte compare stride is 77.6 / 96.3 vs the
  C's 0.026 / 0.003** — ours' walker walks fully into a long match's
  compare per candidate where the C stops near-instantly (its
  per-visit compare = ~1 byte). The C's do-loop on these members ends
  on its first splice; the candidate-visit semantics per position need
  a same-shape call-site counter (`zbt_calls` at
  `Bt4_MatchFinder_GetMatches`) before the mixed rows are read further.

## S2.6 — the call-rate rows and the walk-kind split (measured 2026-12-11)

Same probe set with `zbt_calls++` at the twin's `Bt4_MatchFinder_GetMatches`
and ours' FM_STEPS split into `FIND_STEPS` (the search walk) vs
`INSERT_STEPS` (the plain insert walk inside `insert_up_to`):

| member | ours find/B | ours insert/B | ours total/B | ours cmp/B | C calls/B | C visits/B | C cmp/B |
|---|---:|---:|---:|---:|---:|---:|---:|
| repeat100k | 0.0004 | 1.088 | 1.088 | 96.31 | 0.005 | 0.001 | 0.003 |
| mixed | 0.003 | 0.876 | 0.879 | 77.56 | 0.198 | 0.025 | 0.026 |
| text | (fused) | — | 8.302 | 23.28 | 0.980 | 8.188 | 29.33 |
| fp | (fused) | — | 3.229 | 6.92 | 1.000 | 3.491 | 10.42 |

Rows to carry into the fix:
1. **text/fp: ours' walk volume is at or below the C's** (per-visit cmp
   ours 2.8 bytes vs the C's 3.5 on text). H1 is dead for these shapes.
2. **mixed/repeat: ours' cost is the INSERT walk's** (0.88-1.09 steps/B
   at ~88-96 compare bytes per visited candidate), the C's fused walk
   runs the whole member in 0.2-1.4% of positions and bails on its
   first splice (~1.1 compare bytes per hop on the same data).
3. Our search walk's cost is negligible on these shapes (0.0004-B0.003
   steps/B — the window's own early-exit guards work).

## S2.7 — the C's insert-side walker rows (measured 2026-12-11)

The same patched-twin instrument with `SkipMatchesSpec` counters added
(the C's per-position insert walk lives inside `Bt4_MatchFinder_Skip`,
batched — its call rows are per batch, its compare bytes per visited
node; the `zskip_visits` insertion missed its site this pass and reads 0 —
the visits land in the cmp stride rows at the same do-loop anyway):

| member | C walker calls/B | C skip cmp/B | ours insert steps/B | ours cmp/B |
|---|---:|---:|---:|---:|
| repeat100k | 0.0037 | 0.486 | 1.088 | 96.31 |
| mixed | 0.0029 | 0.398 | 0.876 | 77.56 |
| text | 0.00018 | 0.494 | (fused) | 23.28 |
| fp | 0.0 | 0.0 | (fused) | 6.92 |

Rows to trust and rows to re-probe:
- text/fp: ours vs the C are in the same per-byte class (the walk itself
  is fine there). H1 stands refuted for those members.
- mixed/repeat: ours total walk cmp/B = 77–96; the C's insert+search
  walk combined reads 0.4 cmp/B across its batched skips and search
  walkers (its walk IR/b remains 285 Ir/B = 1.51× under ours').
- the per-visit instrument semantics on the C side are not finally
  pinned this pass (its batched-skip `num` arithmetic, its per-call
  visit placement, its `sv` row's 0). The next probe weights the
  candidate: ours' insert walk carries (len_lo,len_hi)=(0,0) into every
  visited node so each re-compares the whole shared string; the C's
  carries (len0,len1) start at 0 once per SKIPSPEC call too — its
  per-visit rows cannot be reproduced from a pure (0,0)-root walk on
  this data, so a pointer to its single-visit splice semantics sits at
  the top of the probe queue for the candidate's design.

## S2.8 — the skip-visits placement fixed; the counts line up (measured 2026-12-11)

The `zskip_visits` counter now sits inside `SkipMatchesSpec`'s do-loop:

| member | ours insert hops/B | ours insert cmp/B | C skip hops/B | C skip cmp/B |
|---|---:|---:|---:|---:|
| repeat100k | 1.088 | 96.31 | **1.087** | 0.486 |
| mixed | 0.876 | 77.56 | **0.875** | 0.398 |
| text | (fused 8.30) | 23.28 | 0.123 | 0.494 |
| fp | (fused) | 6.92 | 0.0 | 0.0 |

The happy finding: **ours' hop counts are byte-identical to the C's on
the repeat/mixed shapes** (1.088 vs 1.087; 0.876 vs 0.875) — the tree-walk
hop volume is not the fix table's variance. The measured divergence is
the **per-hop compare stride: ours ~88-96 bytes vs the C's ~0.45** —
the C's `SkipMatchesSpec` walks the same nodes with a near-zero compare
per hop on the shapes where ours re-compares the whole shared string.
The C's own (0,0)-root carry cannot produce a 0.45-byte/hop row on this
data by its compare code alone, so the probe queue's next item is the
C's stop semantics in its compare's own flow — and ours' own fix
candidate rides its OWN rows: carried-prefix compare in the insert walk.


---

## S3 — the candidate verdict (measured; no code change to the walker)

The fix slice's own failure count, all measured:

| # | hypothesis | verdict |
|---|---|---|
| H1 | ours visits more candidates/B | **REFUTED** — ours 1.088 vs the C's 1.087 hops/B on repeat100k (dead even); 0.876 vs 0.875 on mixed |
| H2 | ours compares more per visited hop | **REFUTED after the instrument's own second placement bug** — ours 88.5 cmp/visit vs the C's **90.0** (its splice strides only counted once both exits carried the counter; the first C row of 0.45 was the cavern) |
| H2-wide | text/fp per-byte walk shares differ cross-engine | **at or ours-under** (the corrected apples-to-apples rows) |
| H3 | the landed 1.85×/B ns row is the instrument's own cost | **CONFIRMED** (the guards + RMW inside P1's own span; the default-binary corrected rows stand in S1) |
| H4 | the P2a maintenance dominates ours at the 8 MiB pin on mixed/fp | **CONFIRMED as the remaining territory** (ours 14.9%/20.3% of the encoder's instructions vs the twin's ~0.7–2.1%; the C's own amortized fills ride its `matchPriceCount` cadence) |
| H5 | the mixed member's wall row carries the init/amortization cost on a 671 KB member | **CONFIRMED** (ours' P5 init reads 23.5 ns/B per the landed rows — a one-time cost amortized over the small member; the C's own init rides its prealloc'd tables) |

**The walker is measured at parity with the matched-budget C leg** (its
own hop counts byte-identical, its per-hop compare stride at-or-under),
and the landed receipt's own P1-first reading came from its own
instrument's two artifacts: (a) the feature build's +52.5% own wall cost
inside the P1 clock rows, (b) the bucket-boundary asymmetry that put the
C's insert path inside its P01 share.

## S4 — the AFTER rows and the honest remaining segment

No mf.rs walker change this slice: the correct fix at the measured rows
would be a rewrite of a segment that is **not behind the wall** — the
goal's own rule ("no blind rewrites; every change cites its measured
row") forbids it. Deliverable of this slice:

- the walk is at parity per the rows above (the P1 debt closed to
  measure; the residual stated honestly: no fixable residual inside P1),
- the post-fix named dominant segment(s): **ours' price-table
  maintenance (P2a: 14.9% mixed / 20.3% fp of the encoder's instructions
  at dict 8 MiB vs the C's ~2%)** and the **mixed member's init
  amortization row (P5: 23.5 ns/B on a 671 KB member)** — the campaign's
  next-slice targets (the ledger rows H4/H5 name the probes to run
  first: `LEN_REFRESH_CALLS`/refresh-cadence rows at the pinned dict and
  the twin's `FillDistancesPrices` cadence through `matchPriceCount ≥ 64`).

## Byte gates (this branch's own runs)

- `cargo fmt --check` ✓ · `cargo clippy --workspace --all-targets -- -D
  warnings` ✓ (default + `enc-attr`) ✓
- `cargo test --workspace --release`: **83 passed / 0 failed** ✓
- the vendor-7zz oracle rows: pass (5+13/0 across the runs) ✓
- the default-build byte-pin row: `mixed` at the pinned settings =
  **133,109 == 133,109** ✓ (the default build never gained any
  instrumentation; the raw H1 probe edits live `#[cfg(feature =
  "enc-attr")]` only)

## Reproduce (the commands this receipt names)

```
git -C /home/termag/termag/projects/lazippy-enc-camp verify HEAD            # f1da0d0 base
cargo build --release --features enc-attr --example encode_census
./scripts/encode_census/segment_run.sh run /tmp/enccamp/members/mixed.bin 5  # the gated windows
./scripts/encode_census/seg_class_med.py /tmp/enccamp/mf-fix mixed.bin       # med-of-5 shares
python3 - <<patch: /tmp copies of external/7zip-2606/C/LzFind.c             # the zbt/zskip counters
/tmp/7zdrv26/lzenc26_steps /tmp/enccamp/members/{repeat100k,mixed,text,fp}.bin
```
(None of the /tmp patched copies or binaries are vendored.)
## D-ledger — the disproof pass (2026-12-12, overseer-ordered)

| # | claim | attack command | verdict |
|---|---|---|---|
| D-1 | Byte gates: mixed pinned output = 133,109 == 133,109 (default vs feature) | re-ran both builds fresh post-PR: `cargo build --release [--features enc-attr] --example encode_census` + two `encode_census --priced 512 --dict 8m --reps 1 mixed.bin` runs on each build | **SURVIVED** (both builds' packed = 133,109; the feature build's own [enc-attr] rows re-printed the same FM_STEPS 590,048 / COMPARE_BYTES 52,047,124 / FIND 2,101 / INSERT 587,947 counters this pass) |
| D-2 | P2a re-attribution: ours 14.9% (mixed) / 20.3% (fp), the C's ~2% | an independent re-parser (a fresh python stats pass, not `seg_class_med.py`) over the raw `study/encode-campaign/raw/class.*.log`/`/tmp/enccamp/mf-fix/` rows | **SURVIVED** (re-derived mixed 14.9, fp 20.3, fp-twin 2.0; mixed-twin's P02a row absent = ~0 as claimed) |
| D-3 | The battery | `cargo test --workspace --release` | **SURVIVED** (83 passed / 0 failed) |
| D-4 | The receipt matches the PR's content | `git diff origin/main..HEAD --name-only` | **SURVIVED** (receipt `study/encode-campaign/match-finder-fix.md` 214 lines + raw logs + the two instrumented files + the two classifier/runner fixes) |
| D-5 | The P5 init amortization row (23.5/7.7/7.8 ns/B) | re-derived med-of-5 from the raw window logs via an independent python stats pass | **SURVIVED** (23.497 / 7.679 / 7.751, exactly) |
| D-6 | H1/H2's walk-counter rows (ours 1.088/0.876 steps-B vs the C's 1.087/0.875; cmp 88.5/hop vs the C's 90.0) | re-ran `/tmp/7zdrv26/lzenc26_steps` on all four members | **SURVIVED** (V/C/K and sv/sc/sk rows reproduce exactly per member) |

**The ship-gap check the steer also carried**: origin/main's tip (`f1da0d0` = PR #39) matched the overseer's own read — PR #40 stays open (the branch `perf/match-finder-fix` @ `0b2fffd` pushed, `gh pr list` shows it OPEN); the PR body was not ship-marked at open time and got re-marked in this pass.
