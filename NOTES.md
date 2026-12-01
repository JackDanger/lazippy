# NOTES — priced-tier depth sweep (`exp/depth-sweep-census`)

Question: **is there a priced-tier `with_optimal_parse(depth)` depth where
the census encode row can flip to the priced route** — wall ≤ the census
wall band AND ratio parity vs the wrapper intact — on the
census-representative shapes?

**Answer: NO (measurement, one build/window) — the curve never crosses
the census's wall∩ratio corner.** Depth 8–16 puts the wall at 1.4–1.7×
the wrapper's (and priced beats the wrapper on real text at depth ≤32)
but the real-text ratio stays +18…+28% — the parity bands are
unreachable; the census bands all pass only at depth ≳400–512, where the
wall is 24–34×. Recommendation: no census flip; keep `PRICED_PARSE_DEPTH
= 512` wherever the priced route serves ratio-critical work. See
## Log d2 and the decision block inside.

This is measurement-only. The tree under test is current lazippy main
(c326abb) — zero semantics changed; the "treatment" rows differ from the
pinned route (`PRICED_PARSE_DEPTH = 512` in xzippy `encode/lzma2.rs:92`)
only in the depth argument they pass to `with_optimal_parse`.

Working clone: `/tmp/h2-depth-sweep` @ c326abb (lazippy main HEAD),
branch `exp/depth-sweep-census`. `/home/termag/termag/projects/{7zippy,
lazippy,lazippier}` untouched (read-only); prior experiment trees
`/tmp/h2-{deps…,priced-wall,…}` untouched (their NOTES/body read first;
attribution carried in below).

## What the depth knob actually is (read, verified)

- `StreamingLzmaEncoder::with_optimal_parse(depth)` (src/enc/streaming.rs:172)
  → `OptimalParser::new(nice_len, depth)` → `mf_depth` (src/enc/priced.rs:214,
  229: `0` ⇒ tier default `4 × nice_len` = 384; any other value wins as-is).
- `mf_depth` is the **chain-walk depth of every match search the priced
  window walk makes** — both call sites (`priced.rs:318` fresh-window
  candidates, `priced.rs:434` walk positions). It caps candidate-list
  length: fewer chain steps ⇒ fewer/shorter candidates ⇒ worse ratio, and
  ≈ linearly less walk work (h2-priced-wall carried the ~4.5–5 ns/step
  walk attribution).
- The wrapper route (lzma-rust2 preset 6, the census control) is
  unaffected by the knob — it stays the denominator for both wall and
  bytes ratios at every depth.

## Instrument

`benches/encode_native.rs`, extended on this branch:

- `census_5mib` group: **verbatim port** of the h2-priced-wall D3 bench
  (`priced_512` pinned reference, `priced_persistent` production shape,
  `wrapper` control, `native_v1_greedy` reference) — sample_size 10, same
  census_mixed generator (verified byte-identical to xzippy's
  `tests::fixtures::mixed`). Running it here re-prints its rows in my
  build/window so the sweep pairs against a same-run @512 + wrapper.
- `depth_sweep_5mib` group: priced one-shot `d{8,16,32,64}` +
  `priced_persistent_d{8,16,32,64}` (xzippy budgets `(1<<21)-273` /
  `(1<<16)-26`, 16 KiB pushes) on `census_mixed(5 << 20)`.
- `depth_sweep_text_5mib` group: `priced_text_d{8,16,32,64,512}` +
  `wrapper_text` + `native_v1_greedy_text` on the staged dickens slice,
  first 5 MiB (`/tmp/7zippy-corpora/silesia/dickens`, the xzippy gates'
  method).
- `LAZIPPY_BYTES_ONLY=1`: criterion skipped; one untimed encode per row;
  prints sizes, FNV-1a digests, and ratios vs the wrapper at matched
  settings for the two sweep shapes AND for the census gate cells at
  their exact gated shapes/dicts.

## Gates the ratio half is judged against (lazippier test constants)

| gate | shape / dict | band (from lazippier tests) |
|---|---|---|
| `ratio::mixed_2mib` | `fixtures::mixed(2 MiB)`, dict 8 MiB | ≤ 1.02 (priced measured 1.0050×) |
| `census_dickens_5mib_slice…` | dickens 5 MiB, dict 8 MiB | ≤ 1.05 (measured 1.0372×) |
| `priced_route::…wrapper_ratio_band_on_text` | dickens ~600 KiB, dict 1 MiB | ≤ 1.02 (hard floor 1.03; measured 1.0066×) |
| `ratio::text_600kib` (synthetic periodic) | 600 KiB, dict 8 MiB | ≤ 1.30 (measured ~1.19×) |
| `ratio::zeros_5mib` | 5 MiB zeros, dict 8 MiB | ≤ 1.40 (measured 1.3481×) |
| `ratio::random_64kib` | 64 KiB random, dict 8 MiB | ≤ 1.02 |
| `priced_route::…beats_the_greedy_tier_on_text` | dickens ~600 KiB, dict 1 MiB | priced ≤ 0.988× of `encode_lzma_raw` |

Caveat recorded up front: the lazippier gates ride xzippy's persistent
wire-up (`encode_lzma2_stream_persistent`); my bench measures lazippy's
one-shot tier and the same persistent drive in lazippy (region budgets
mirrored, LZMA2 chunk framing adds its few chunk headers on top). The
notes treat the persistent rows as the gate proxies and the one-shot rows
as the route ceiling; a real flip decision re-runs the xzippy gates at
the chosen depth (that wire-up is xzippy-owned, outside this tree).

## Carry-in from h2-priced-wall (attribution that redefined this experiment)

- The wall lives in the priced-window walk's **chain depth** (~4.5–5 ns
  per candidate step: `walked positions × depth`): @8 ≈ 1.42× wrapper wall
  on mixed 5 MiB (≈ 0.39× on real text — priced@8 beat the wrapper there),
  @32 ≈ 2.13×, @128 ≈ 8.3×, @512 ≈ 34–36× (mixed) / ~22× (dickens). The
  task brief's 47.8× @512 figure predates that experiment's final table;
  everything here is re-measured in one build/window anyway.
- The price-refresh family is NOT a per-symbol multiplier (ruled out by
  counters); row-refresh share of the wall is single-digit percent at
  pinned depth. No refresh lever exists in this sweep's decision space.
- Ratio @512 vs wrapper bytes: 1.0063× (mixed 5 MiB). Whether low work
  stays within the census bands is precisely this sweep's object.

## Log

### d0 — reads complete, instrument written, compilation gate passed

- NOTES + body scaffolds; bench extended (census_5mib group ported
  verbatim from h2-priced-wall + depth_sweep_* groups + bytes mode);
  `cargo bench --bench encode_native --no-run` clean (the port initially
  referenced the group's functions without carrying them over — fixed);
  only remaining warnings none (constants wired into the printed output).
- Box checked quiet (`ps ax | grep -E "cargo|make"` empty) before every
  measurement below.

### d1 — the bytes half (priced stream sizes vs the wrapper route)

`LAZIPPY_BYTES_ONLY=1` pass, one untimed encode per row
(`bytes_run.txt`). Wrapper denominator = lzma-rust2
(`LzmaWriter` no-header LZMA1 with end marker; `Lzma2Writer` preset 6 —
both at dict 8 MiB = 1<<23, the census cells' matched dict). FNV-1a
digests identify output changes across depths.

- **mixed 5 MiB, one-shot: depth-INSENSITIVE in output** — identical
  length AND FNV (`875ebb9f10f568b4`, 1 857 932 B) at depths 8, 16, 32,
  64; depth 512 lands 1 857 935 B (FNV `7ddf3f7e3459c478`) — +3 bytes
  from the pin (see digests row).
- mixed 5 MiB: priced is SMALLER than the wrapper LZMA2 stream at every
  depth (ratio_lzma2 ≈ 0.9993 one-shot / 0.9995 persistent). The
  wrapper's own two shapes straddle: wrapper_lzma1 1 858 961,
  wrapper_lzma2 1 859 229; our greedy engine prints 1 846 357 — note
  this reproduces the h2-priced-wall receipt exactly (their "wrapper"
  1 846 357 B was `lazippy::encode::encode`, which on current main
  routes to the native greedy tier, NOT lzma-rust2 — so their quoted
  bytes-parity 1.0063× was priced-vs-our-greedy; against the true
  lzma-rust2 route the priced tier wins slightly).
- dickens 5 MiB: the sensitive one. Greedy engine 1 836 189 B = 1.2322×
  of wrapper_lzma2; priced one-shot ratios vs wrapper_lzma2:
  **d8 1.2800 / d16 1.2297 / d32 1.1816 / d64 1.1369 / d512 1.0369**
  (persistent tracks within ±0.0005 of one-shot). The 1.05 census band
  holds ONLY at 512; at 64 the penalty is +13.7% — no plausible
  low-depth config is anywhere near the band.
- Gate cells at the pinned depths: mixed_2mib 1.02-band passes at ALL
  depths (1.0047/1.0049 — flat); zeros_5mib 1.40 passes always
  (one-shot 0.9689, persistent 1.3278); random_64kib 1.02 passes always
  (1.0136/1.0137); text_600kib 1.30 passes always. Depth only matters
  for real text.
- dickens ~600 KiB @ dict 1 MiB (the priced_route cell): band 1.02 and
  pin ≤0.988-of-greedy hold ONLY at 512 (1.0063×, 0.8824×); d32 (1.0938×,
  0.9592×) and d64 (1.0568×, 0.9268×) pass the pin but fail the band;
  d8/d16 fail both.

Intermediate depths {96,128,160,224,256} run pending (ratio crossing
bracket). The wall half (criterion) runs after.

### d1b — intermediate depths bracket the real-text band crossing

`LAZIPPY_BYTES_ONLY=1 LAZIPPY_EXTRA_DEPTHS=96,128,160,224,256`
(`bytes_intermediate.txt`), dickens 5 MiB, ratio vs wrapper_lzma2:

| depth | priced one-shot | priced persistent | band 1.05 |
|---|---|---|---|
| 64 | 1.1369 | 1.1363 | NO |
| 96 | 1.1126 | 1.1121 | NO |
| 128 | 1.0964 | 1.0964 | NO |
| 160 | 1.0845 | 1.0847 | NO |
| 224 | 1.0688 | 1.0689 | NO |
| 256 | 1.0629 | 1.0631 | NO |
| 512 | 1.0369 | 1.0371 | yes |

Smooth, roughly logarithmic decay in depth; interpolation puts the 1.05
crossing near depth ~380–400 (≈ the tier's own default, 4× nice_len =
384) and the ≤1.01 bar far beyond it (512 already saturates at +3.69% —
the walk window caps make deeper depth asymptotic).

Mixed stayed flat at every depth: ratio 0.9993 vs wrapper_lzma2
throughout, stream 1 857 932 B at d8..64 → 933 (d96..160) → 934 (d224)
→ 935 (d256..512): total range +3 bytes, FNV stable within plateaus.

### d2 — the wall half (criterion, sample_size 10, one build/window)

`cargo bench --bench encode_native -- --save-baseline depth-sweep`
(`bench_wall.txt`; box quiet before the run). Wall denominator per shape:
`census_5mib/wrapper` = lzma-rust2 `LzmaWriter` no-header, preset 6,
dict 8 MiB — **1.0171 s** (CI [1.0156, 1.0188]) on mixed; text shape
denominator `wrapper_text` **3.3065 s** (CI [3.2744, 3.3431]).

| depth | mixed one-shot (s) | ×wrapper | mixed persistent (s) | ×wrapper | dickens one-shot (s) | ×wrapper_text |
|---|---|---|---|---|---|---|
| 8 | 1.4260 | **1.402** | 1.5103 | **1.485** | 1.5650 | **0.473** |
| 16 | 1.6550 | **1.627** | 1.7309 | **1.702** | 1.9328 | **0.584** |
| 32 | 2.2043 | **2.168** | 2.2555 | **2.218** | 2.8159 | **0.852** |
| 64 | 4.1024 | **4.033** | 4.1445 | **4.075** | 5.3598 | **1.621** |
| 512 | 34.737 | **34.15** | 34.928 | **34.35** | 78.522 | **23.75** |

References in the same run: `native_v1_greedy` (mixed) 3.9293 s =
3.86×wrapper; `native_v1_greedy_text` 1.4320 s = 0.433×wrapper_text.
The pre-existing h2-priced-wall rows reproduced: priced_512 34.737 s vs
their 34.51-36.18 band; persistent@512 34.928 s vs 34.58-37.46;
wrapper 1.017 s vs 1.017-1.029; greedy 3.929 s vs 3.70-3.88 — the
instrument is in family. The task brief's @512 "47.8×" adapted the
h2-priced-wall attribution down the chain — the pinned-route number on
this box/window is **34.15×** (mixed) / **23.75×** (dickens).

Depth→wall slope between measured brackets: (34.737 − 4.102)/(512 − 64)
= **0.0684 s per depth step** on mixed (consistent with the
~4.5–5 ns/step walk attribution: ×≈1M walked positions per depth unit
at 5 MiB). Predicted d128 ≈ 8.5× (h2-priced-wall measured 8.26–8.49× —
the "≈9×" legend), predicted d384 ≈ 24.6 s ≈ 24×.

**Combined pair sorted by depth (both shapes):**

| depth | wall ratio (mixed / text) | bytes ratio punitive (dickens) | census bands |
|---|---|---|---|
| 8 | 1.40–1.49× / 0.47× | +28.0% | text band FAIL |
| 16 | 1.63–1.70× / 0.58× | +23.0% | text band FAIL |
| 32 | 2.17–2.22× / 0.85× | +18.2% | text band FAIL |
| 64 | 4.03–4.08× / 1.62× | +13.7% | text band FAIL |
| 512 | 34.15–34.35× / 23.75× | +3.69% | ALL bands pass |

## Decision

**No census-flip config exists in the depth knob's space.**

- **(a) unanswered:** no swept (nor interpolated) depth keeps the ratio
  penalty ≤1% vs the wrapper on BOTH shapes. Mixed is at −0.07% at every
  depth (priced sits *smaller* than the wrapper stream there), but dickens
  needs depth ≳400 to even enter the 1.05 census band and 512 itself
  still pays **+3.69%** — the ≤1% bar is unreachable (512 ≈ saturation).
- **(b) at every depth where the bands pass** (the 512 family):
  wall = **34.2× the wrapper's (mixed), 23.8× (dickens)** — far above the
  2× bar. At the depths where the wall is cheap (8–16: 1.4–1.7× mixed,
  and priced-beats-the-wrapper on text at 8–32), the text-shaped census
  members run **+18…+28% ratio** — the 1.05 parity band is unreachable
  there by 3–5× its width.
- **Best achievable pairs** (recorded, not landed): depth-16 gives
  1.63× mixed wall / 0.58× text wall with a +23.0% text penalty;
  depth-512 gives all-bands-pass with 34.2×/23.75× walls. The curve
  never crosses the census's wall∩ratio corner.

**Recommended census config: no flip — the census encode row stays on
the wrapper route; keep `PRICED_PARSE_DEPTH = 512` wherever the priced
route serves ratio-critical work** (everything else about the ratio
matrix — mixed/zeros/random cells — is depth-insensitive at ANY depth ≥
8; only the real-text parity band moves, and only deep). If a
mixed-shape-only flip ever makes sense (d8 persistent: wall 1.485×,
ratio 0.9995 — inside every gate), that would need a per-shape route
selector, which the census binary doesn't have.

**Extrapolation (measured rows only):** a census encode row flipped to
the priced route would show — @d16: ≈1.6–1.7× wrapper wall, text ratio
+23% (blown); @d512: ratio receipts ≈ −0.07%..+3.69% (bands hold) but
the encode-row wall ≈ 24–34× the wrapper route's — a 7zz-referenced
encode ratio cell would collapse; there is no wall band that survives.

## Residual risk

- The census gate cells were proxied: lazippy's own persistent drive
  (xzippy's budgets mirrored) without the LZMA2 chunk-framing layer —
  the deltas vs the gated `encode_lzma2_stream_persistent` receipts are
  ≤±0.0005 on every cell measured at 512 (1.0371 vs gate's 1.0372
  dickens-5m; 1.0065 vs 1.0066 text) — direction-safe proxy, but the
  exact xzippy suites re-run at any chosen depth before a flip lands
  (lzma2 orchestration is xzippy-owned anyway).
- The d≈384 wall/pair numbers are interpolated on the linear depth→wall
  plateau (bracketed by measured d64 4.10 s and d512 34.7 s; the d128
  prediction reproduces h2-priced-wall's direct 8.3–8.5× measurement).
  The band-crossing ratio at d384 is interpolated between measured
  d256 (1.0629) and d512 (1.0369).
- Single criterion window per shape (10 samples, CIs in the log); the
  gating deltas are 7×–24× wide, so window wobble (prior notes' ±2.5%
  one-off regime) cannot move any conclusion.
- On mixed the priced tier does NOT beat our greedy engine (1 857 932+
  vs 1 846 357 B) — it only beats lzma-rust2. Any census argument that
  flips encode for ratio would need the wrapper as the comparison, which
  is what the bands encode; noted so the ratio win isn't oversold.
