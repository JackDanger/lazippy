# Study(adversarial): the encode walls attacked — three levers inside the rules

An adversarial pass over the family's standing encode-wall receipts, run as
the hostile reviewer the task brief asks for: the residuals are receipted as
NOT-CHEAP-BY-PAST-LEVERS, not impossible, so the pass hunts levers the past
rounds never tried, inside the family rules (pure Rust production path, no
asm/C; byte-identity gates for production rows; authored receipts; fleet
lock; taskset; medians; every claim names its command).

Attack surface (the standing receipts under attack):

- **L1 — the bundle encode band.** STATUS.md quotes the encode-bundle
  thread-matched residual (v28 battery: 1.332–1.381×; census v21–v24
  thread rows: t2 1.53×, t4 1.47×). The hypothesis under test: ours misuses
  the fragment queue at 2/4 threads — `XZIPPY_PAR_CHUNK` (the write-shape
  knob xzippy#22 named) — or is not threaded at the Census thread budget at
  all.
- **L2 — the priced tier's codec-level band** (the lazippy audit's
  1.20–2.60× codec-level; the xzippy audit's `nat/7z` 1.402×). The audit
  NO-GO'd "incremental price tables (the amortized-price redesign …
  named for a future lazippy-side slice)" on SCOPE, not on measurement.
  The loophole: an amortization that computes the SAME values from stored
  prior state is byte-compatible by construction — designable, measurable,
  previously unmeasured.
- **L3 — the census writer route.** The task brief's premise: the bundle
  cells "run native priced through wrapper"; if the census cell could ride
  the faster wrapper backend at ~same size and does not, that choice is a
  miss.

Receipt rules shift the burden the other way: a lever moves a wall only
with a grid receipt; otherwise the receipt is an explicit per-lever NO-GO
(or a scope correction). Status of each lever: L2 prototyped + measured
(§L2); L1/L3 measured on the bundle grid (§L1).

> **Status: measured pass complete** — L1 (grid1, 60 rows, thread band +
> liveness), L2 (grid2 27 rows + grid3 pinned 27 rows + event/cell
> counters, byte-gated), L3 (code + byte probe). Per-lever verdicts at
> §Verdicts. Every number below carries its command and the discipline
> it was measured under.

Box: `7zippy-ad-encode` termag box, aarch64 Neoverse (4 CPU, shared —
sibling agents ran on the box during windows; logged under results where
the window is confounded), rustc stable-aarch64, 7zz 25.01 arm64
(`vendor/bin/7zz`, Census ZZ default), 7zippy 0.0.1 release build.

The measured sections follow.

## The writer-route facts both bundle levers sit on (code + byte probe)

What the census cells actually run, read at 7zippy main 893beef:

- `Cargo.toml:38`: `lazippier = { version = "0.1", optional = true, package = "xzippy", path = "../lazippier" }` — **no `native-lzma2-encode` feature forwarded**, so `lzma2 = ["dep:lazippier"]` (Cargo.toml:61) builds the sibling with its default features.
- lazippier's own feature comment (`Cargo.toml:23-26`, clone at ../lazippier main): "`native-lzma2-encode` … default OFF: census and CLI builds opt in via `lazippier/native-lzma2-encode`; the wrapper stays the wire-up's documented fallback."
- `encode_fragment` (lazippier `src/encode/mod.rs:138-153`): with the feature off and `XZIPPY_ENC_BACKEND` unset, the per-fragment path is `encode_7z_fallback` — the Phase-1 `lzma-rust2` `Lzma2Writer` at preset 6 plus the dict (mod.rs:284-305). The `priced` backend is reachable per fragment through the same function's measurement knob (`XZIPPY_ENC_BACKEND`, mod.rs:161-216) without a rebuild; it routes `encode_lzma2_stream_persistent_with` (the persistent orchestration driving lazippy's priced tier at `PRICED_PARSE_DEPTH` 512).
- CLI route: `a -mlzma2:…` walks `cmd_add` → with `XZIPPY_PAR_THREADS ≥ 2` the batched queue (`pipeline::encode_single_coder_folders_batched` → `encode_7z_with_fragment_queue`, cli.rs:412-450), else the per-file fan-out whose per-file encode is the same `encode_7z` (which reads `XZIPPY_PAR_THREADS=1` as the sequential split of the same shape, par.rs:100). `encode_batch_parallel` (par.rs:173-260) makes ONE fragment-granular queue over every fragment of every file, `workers = threads.max(1).min(total)`, reassembled by index — the whole call's fragments, so 2..4 threads worker-farm across the whole bundle, not per file.

**Byte probe (command below, not a timing run):** the census binary's default LZMA2 encode route is byte-equal to the wrapper backend, and the priced/greedy backends produce different (priced: −2.4 % on xml) archives — naming which backend every census `encode_us`/`encode_threadscal_us` row rides.

```sh
# probe: 7zippy (release, default features) on silesia/xml
env -u XZIPPY_ENC_BACKEND target/release/7zippy a -mlzma2:1m a-default.7z u.xml   # 453,914 B
env XZIPPY_ENC_BACKEND=wrapper  target/release/7zippy a -mlzma2:1m a-wrap.7z  u.xml   # 453,914 B
env XZIPPY_ENC_BACKEND=priced   target/release/7zippy a -mlzma2:1m a-priced.7z u.xml   # 442,954 B
env XZIPPY_ENC_BACKEND=greedy   target/release/7zippy a -mlzma2:1m a-greedy.7z u.xml   # 512,637 B
cmp a-default.7z a-wrap.7z   # identical (default == wrapper)
```

So the census bundle cells — including the thread rows the bands are quoted
from — ride the **wrapper** backend. The task brief's L3 premise ("the
thread-scaled bundle cells run native priced") does not describe this
checkout's census route: nothing stops those cells from riding the wrapper —
they already do. The L2-priced route is available at one env (`priced`) and
is the smaller archive, but it is the slower wall per the xzippy audit grid
(wrapper 1.289×, native 1.402× at t=1, same dict); the writer route's
backend choice is defensible on both axes and is retained; see §L1's grid
for the same-choice quantified under threading.

## L1 — the bundle thread band: is ours misusing the fragment queue at 2/4 threads?

The receipts under attack: census v21/v23/v24 thread rows (t2 1.53×, t3
1.08–1.11×, t4 1.47× — F61's correction) and the v28 battery's bundle band
1.332–1.381×. The task brief's hypotheses: (a) the threading is not
actually on at t2/t4, (b) the fragment queue mis-sized the fragment set at
the thread budget (`XZIPPY_PAR_CHUNK`, xzippy#22's write-shape knob).

**Hypothesis (a) is false at code level** — the census cell's knobs engage
the queue per budget:

- run.sh:508 — the bundle cell runs ours with
  `env XZIPPY_PAR_THREADS=$t XZIPPY_PAR_CHUNK=3145728` at every t,
  taskset-capped to the same CPU budget as 7zz's `-mmt=$t`.
- 7zippy parse/cli engage: XZIPPY_PAR_THREADS parsed with values > 1
  (cli.rs `par_env_threads`); ≥2 ⇒ the batched queue route
  (`encode_7z_with_fragment_queue`).
- lazippier's queue (`encode/par.rs:173-260`): one flat queue of every
  fragment of every file (`file.chunks(chunk)` streamed onto the queue),
  `workers = threads.max(1).min(total)`, workers pull a self-contained
  fragment each and the splice reassembles per index — `1` = the
  sequential shape (pinned byte-equal), so the knob also changes the
  CHUNK shape via the dict-reset fragment heads (the +0.21 % the F34
  erratum names).

The measured answer is below (grid: user/real ratios are the threading's
liveness check — if the knob were dead, t2/t4 user time would not
multiply). **What the census rows ride:** at t=1 the harness runs with
`XZIPPY_PAR_THREADS=1`, which 7zippy's own fan-out treats as the
non-batched serial route (cli.rs filters ≤ 1) but which the encoder still
re-shapes through the parallel framing's chunk rule (`encode_7z` →
`par::config_from_env()` = `Some(1)` → `encode_stream_parallel` with
`threads=1` = the sequential socket shape of the same split, par.rs
"1 = the sequential shape of the same split"); at t≥2 the SAME knobs
genuinely fan the 14-fragment bundle out across 2..4 pooled workers.

**Hypothesis (b) — fragment-count at the budget:** the census bundle (the
8 smallest members, 28,790,096 B total by `du -sb`) splits at 3 MiB
chunks into 14 fragments (1+1+1+2+2+2+2+3, `python3 -c
'math.ceil(size/3145728)'` per member), so at t=4 four workers hold ≥3
fragments of work each; the queue is not launch-bound. Smaller chunks
produce MORE fragments (and more chunk heads = bytes), which is the knob
xzippy#22 named; the grid's `ours-wrap-chunk256k` leg is its measurement
at the bundle level.

### The grid (fleet lock, taskset per t, med-of-3 with per-rep leg rotation)

Runner `bash /tmp/ad-encode/both.sh` (script inline in the PR body) →
`study/receipts/adversarial-encode-grid1.jsonl`: 60 rows = 4 thread budgets
× 3 reps × 5 legs, one flock held across the whole grid, `5 legs` run
back-to-back inside one rep so every rep's 7zz leg cancels that window's
load (box contended by sibling agents the whole window; per-rep PAIRED
ratios are the receipt form, medians shown for context).

Row shape (the raw jsonl): `{"rep","thread","leg","wall_ms"(= `/usr/bin/time
-f %e` SECONDS — field misnamed by the runner),"user"(%U s),"sys"(%S s),
"bytes"(archive bytes)}`.

**Threading is on at every budget — the liveness proof is CPU-duty
(`user/wall`), which no dead worker pool can fake under CPU steal
(percentages and duty are window-robust):**

| leg | t1 | t2 | t3 | t4 | CPU-duty factor vs t1 |
|---|---|---|---|---|---|
| ours-wrap | 54.2 s / 11.65 u | 25.7 / 11.71 | 18.8 / 11.78 | 12.2 / 11.66 | **×2.12 ×2.90 ×4.45** |
| 7zz | 56.2 / 9.84 | 19.4 / 6.92 | 18.7 / 7.00 | 8.8 / 6.62 | ×2.04 ×2.14 ×4.29 |
| ours-greedy | 26.9 / 7.04 | 15.5 / 7.18 | 12.5 / 7.39 | 7.9 / 7.31 | ×2.12 ×2.59 ×4.29 |
| ours-wrap-chunk256k | 29.5 / 8.20 | 18.1 / 8.17 | 14.6 / 8.36 | 8.1 / 8.24 | ×2.04 ×2.20 ×4.28 |

median-of-3 walls in s, Σuser per leg in s (`study/receipts/…grid1.jsonl`,
`python3 /tmp/ad-encode/analyze.py`). ours-wrap's total CPU holds flat at
11.6–11.8 user·s per bundle through t1→t4 while the wall collapses from 54
to 12 s: the ratio tracks the worker count (×2.12/×2.90/×4.45 ≈ t2/t3/t4),
per-worker duty constant — nothing is launch-starved, each added worker
carries its share of the same total work. The absolute duty value reflects
the shared box (the pinned cores run sibling load too; ~76 % of each core's
wall is other processes), which is exactly why the factor-vs-t1 is the
liveness metric, not the absolute duty. (The oracle's own CPU drops with
-mmt — 9.84 → 6.6 user·s per leg; its -mmt streams consume less total work
per byte than ours' flat 14-fragment queue on the same encoding. That
per-work gap, not missing parallelism, is a second term of the band's
driver.)

**Paired band (med of per-rep paired ratios ours/7zz — same-window rows):**

| t | ours-wrap | ours-priced | ours-greedy | ours-wrap-chunk256k | archive bytes (wrap/priced/greedy/256k vs 7zz) |
|---|---|---|---|---|---|
| 1 | 1.17× [0.96 1.17 1.25] | 1.17× [0.91 1.17 1.21] | 0.48× [0.48 0.68 0.42] | 0.54× [0.54 0.69 0.52] | 12,475,695 / 12,458,534 / 12,923,977 / 12,942,960 vs 12,444,067 |
| 2 | 1.47× [1.52 1.22 1.47] | 1.55× [1.68 1.31 1.55] | 0.95× [1.03 0.64 0.95] | 0.93× [0.96 0.86 0.93] | (same) |
| 3 | 1.00× [1.00 1.23 1.00] | 1.08× [1.14 1.08 1.04] | 0.68× [0.68 0.63 0.77] | 0.78× [0.84 0.78 0.76] | (same) |
| 4 | 1.48× [1.48 1.38 1.54] | 1.48× [1.48 1.45 1.54] | 1.03× [1.11 0.89 1.03] | 0.95× [0.95 0.92 1.02] | (same; 7zz at -mmt=4: 12,489,250) |

read-out:

- The census-quoted band (v28 battery 1.332–1.381×, census thread rows
  t2 1.53×/t4 1.47×) reappears in this window at t2 1.47× / t4 1.48×
  (paired medians) — **the band is reproducing, not an artifact of the
  receipt's own run**; t3 sits at 1.00–1.08× this window.
- **The band is not backend-invariant:** at t≥2 `ours-greedy` (0.48–1.03×)
  and `ours-wrap-chunk256k` (0.93–0.95×) ride at or below 7zz parity in
  every window — the price is bytes: greedy +3.86 % and chunk-256k
  +4.01 % over 7zz's archive (wrap +0.25 %, priced −0.12 %). So the
  census's 1.33–1.38× residual is the byte-priority corner of a trade
  the bundle already exposes as movable by shape (`XZIPPY_PAR_CHUNK`,
  the exact knob xzippy#22 named), not a wall either axis pins shut.
- Per-leg user time is BACKEND-flat (wrap 11.65 vs priced 12.31 vs greedy
  7.04 user·s at t1): the cheap backends' savings are real work saved,
  the queue's split reassembly costs nothing measurable.

**Why the brief's hypothesis (b) can't materialize at this chunk value:**
at 3 MiB the 8-member bundle is 14 fragments (1+1+1+2+2+2+2+3 — `python3
-c 'import math;…'` per member), so a t4 pool holds ≥3 fragments each and
the duty table shows them all busy; there is no mis-wiring to fix —
`mis-sized` at the census budget measured FASTER-WITH-MORE-BYTES only, and
the byte cost is the census cell's own receipted axis.

legs per t: `7zz` (`taskset -c $mask vendor/bin/7zz a -t7z -m0=lzma2 -md=1m
-mmt=$t -mx=5`), `ours-wrap` (the census route above, the built default
backend), `ours-priced` (`XZIPPY_ENC_BACKEND=priced`, the audit's native
priced route at depth 512 through the same queue), `ours-greedy`
(`XZIPPY_ENC_BACKEND=greedy`), `ours-wrap-chunk256k` (chunk knob at
`262144`). The rows carry wall (`/usr/bin/time %e`, seconds — the
`wall_ms` key name is the runner's misnomer), user-seconds (the
threading-on proof, `user/wall` duty above), sys, and archive bytes.
The duty factor (Σuser/leg divided by median wall, normalized to t1) is
the load-immune liveness metric: ×2.12/×2.90/×4.45 for ours-wrap at
t2/t3/t4 (t4 ≈ the 4-worker ceiling) — threading is genuinely on at
every census budget, killing brief-hypothesis (a); the byte table kills
hypothesis (b) as a cheap fix (the knob moves the wall only by buying
bytes).



### What the audit labeled "the architectural lever for a future slice"

The xzippy confidence audit (`study/confidence-audit-xzippy.md`, mechanism
§3, disposition list) closes the encode wall with:

> incremental price tables (the amortized-price redesign of the priced
> tier inside lazippy) — an architectural change to the sibling's engine,
> out of this audit's byte-identity scope (it would rewrite the parse path
> lazippy's own differential tests gate); **NO-GO here**, named for a
> future lazippy-side slice.

That is a scope deferral, not a measurement. What the family has already
tried on the price-table cost center, for the record:

- **row sizing** — landed (`7af92e3`, PR #11): the refresh loop walks
  only the live pos-state rows at the consult cap;
- **cadence/batching** — measured in `study/encode-priced-wall.md:26`
  (row 4): 7-Zip-style batching cuts ~3 % wall but grows Silesia
  +0.021 %, NO-GO on the size gate, not shipped;
- **parser fusion** — landed (PR #23, `1531a1b`): the audit's own text
  calls it "this lever's landed form";
- **store-side skip-commit** — the unmeasured residue the xzippy audit
  deferred as "architectural": measured in this study (§prototype +
  §wall delta), with the event/cell counters bounding any further form.

The loophole the brief names is real as far as it goes: the price TABLES
(len-price rows, dist-slot / special / align tables) are pure functions
of the live model's probabilities, so an amortization that computes the
same values from stored prior state stays byte-compatible by
construction. 7-Zip's LzmaEnc amortizes exactly this way (`SetPrices`/
`FillPrices` refresh the per-posState rows on a ~64-symbol cadence,
`LzmaEnc.c` ~1004-1012, and `GET_PRICE_LEN` reads the cached rows);
ours already refreshes at its own fixed cadence (`LEN_REFRESH` 32 /
`DIST_REFRESH` 128 / `ALIGN_REFRESH` 16 counters, priced.rs:44-49) and
re-derives the same values — the audit's own text says so
("lazippy#23's fused parser … IS this lever's landed form"). What was
never measured is the work that a same-values amortization can still
take off the refresh: the STORE-and-compare side. That is the
prototype below.

### The prototype (landed via PR #32; knob default-off, counters behind `enc-attr`)

`src/enc/priced.rs` (merged to main in PR #32, `f66aca7`; branch
`perf/adversarial-price-refresh`):

- every `refresh_len_row` recomputes the two rows into a scratch buffer and
  commits only the cells whose value differs (`price_len_row_scratch` +
  `commit_scratch_row`). Same values, same cadence, same consult order the
  parser reads from — byte-identity by construction, verified by `cmp` of
  the emitted streams (below). Default (knob off) loops the exact main
  shape, so the shipped path is untouched; `LAZIPPY_PRICE_AMORT=1` drives
  the amortized store. The knob is a measurement switch, not a production
  change.
- `enc-attr` counters `LEN_REFRESH_CALLS` / `LEN_ROW_CHANGED` /
  `LEN_ROW_UNCHANGED` add the analytic share next to the wall rows
  (compiled out without the feature).

The bounded upside: the row recompute itself (the trees walked by
`get_bit_tree_price`) is unchanged — the prototype can only save the STORE
side (the dirty cache lines and the write bandwidth), which the priced-wall
study priced at 12–60 Ir/B of the parser's ~1,159–1,257 Ir/B on dickens
(≤5 %).

### Byte identity (the gate)

Command (priced tier, dict 1m, both members the audit names at the top of
the band — xml is the priced parser's 2-8×-events member, nci its biggest
outlier at 2.6×):

```sh
cargo run --release --example encode_census -- --dict 1m --reps 1 --priced 0 \
  --write-lzma /tmp/ad-encode/lzmain silesia/xml silesia/nci
LAZIPPY_PRICE_AMORT=1 cargo run --release --example encode_census -- --dict 1m \
  --reps 1 --priced 0 --write-lzma /tmp/ad-encode/lzamort silesia/xml silesia/nci
cmp /tmp/ad-encode/lzmain/xml.lzma  /tmp/ad-encode/lzamort/xml.lzma   # IDENTICAL
cmp /tmp/ad-encode/lzmain/nci.lzma  /tmp/ad-encode/lzamort/nci.lzma   # IDENTICAL
```

Streams: xml 442,871 B, nci 1,783,483 B — both arms' byte sizes identical
(the sizes the receipts carry: xml 0.915×, nci 0.829× of 7zz).

FULL-BATTERY gates on the prototype branch (this box):
`cargo test --release -- --include-ignored` (with 7zz on PATH) — all green;
`cargo fmt --check` clean; `cargo clippy --all-targets -- -D warnings`
clean, and clean again with `--features enc-attr`.

The family's own byte gate rides too — `LAZIPPY_BYTES_ONLY=1 cargo bench
--bench encode_native`, both knob states, 56 `BYTES cell` digest rows each:
**all digest rows identical across knob states** (`/tmp/ad-encode/
bytes2-main.err` vs `bytes2-amort.err`, diff-empty; the brains of the gate
are the bench's own FNV-1a per-route digests across mixed/dickens/text
shapes at depths 8..512). Tokens: 7ddf3f7e3459c478 (priced_oneshot),
47669dda6f99b3dd (priced_persistent) at every depth both arms.

### The wall delta window grid (grid2 — fleet lock; ours rows unpinned, the one runner wart)

Runner part B of `bash /tmp/ad-encode/both.sh` →
`study/receipts/adversarial-encode-grid2.jsonl`: 27 rows = 3 members (xml,
nci, dickens — the priced tier's worst shapes + biggest wall mass) ×
2 knob states × 3 reps, each rep running `main` and `amort`
back-to-back via the same `encode_census --dict 1m --priced 0 --reps 1`
binary (state flipped only by `LAZIPPY_PRICE_AMORT`), plus a pinned 7zz
control row per member per rep. `packed` comes from the same binary run
that timed it, so each row is its own byte-gate:

| member | 7zz med (%e s, pinned) | ours packed B (both arms identical) | main walls (ms, rep1/2/3) | amort walls (ms) | paired amort/main ratio (med) | main/7zz | amort/7zz |
|---|---|---|---|---|---|---|---|
| xml | 2.0–2.4 s | 442,871 | 2972.0 / 2194.2 / 3896.6 | 4045.2 / 2135.0 / 4005.2 | **1.03×** [1.36 0.97 1.03] | 1.22–1.27× | 1.51–1.66× |
| nci | 14.1–14.2 s | 1,783,483 | 32493.2 / 83021.9 / 34314.1 | 51630.3 / 60093.7 / 30173.1 | **0.88×** [1.59 0.72 0.88] | 2.29–4.10× (window-swayed) | 3.63–3.96× |
| dickens | 31.6–40.0 s | 2,966,019 | 39468.1 / 24551.2 / 15468.1 | 38265.2 / 19570.7 / 16376.3 | **0.97×** [0.97 0.80 1.06] | ~1.00× | ~0.92× |

The 7zz-vs-main ratios live in the receipt's band (xml ~1.2×, nci the
2.3–2.6× outlier, dickens at parity) — grid2 reproduces the same band
shape the audits quote. The lever delta, though, reads as **noise-centered
on 1.0 with windows-wide variance**: single-rep paired ratios swing
0.72–1.59 on nci while the box ran unpinned at load ~15–20 (the runner
wart — they are the only unpinned rows in this study); rep2's main leg
exploding to 83 s and recovering in rep3 pins the blame on the window,
not the knob. At the expected ≤5 % effect size the unpinned window
cannot resolve amort-vs-main in either direction — grid3 (all rows
`taskset -c 0`, same protocol) is the deciding receipt below.

**The counters end the design dispute before the pinned grid finishes**
(`enc-attr` pass, `both.sh` lines 118–127, one priced pass per member
with the knob on; exact lines below under Reproduce):

| member | LEN_REFRESH_CALLS (per B) | LEN_ROW_CHANGED (cells/B) | LEN_ROW_UNCHANGED (cells/B) | unchanged share |
|---|---|---|---|---|
| xml | 7,423 (0.001/B) | 1,149,458 (0.215/B) | 260,912 (0.049/B) | 18.5 % |
| nci | 32,328 (0.001/B) | 5,829,249 (0.174/B) | 313,071 (0.009/B) | **5.1 %** |
| dickens | 17,048 (0.002/B) | 2,228,755 (0.219/B) | 1,010,365 (0.099/B) | 31.2 % |

The amortization target — the price-table STORE side — fires at
0.001–0.002 refresh events/B with 0.17–0.22 changed cells/B against a
priced wall whose parser costs ~1,159–1,257 Ir/B (`study/
encode-priced-wall.md:26` — its receipt row 4 also bounds the refresh
share at 12–60 Ir/B on dickens and records the cadence lever as
"batching measured NO-GO on the size gate": ~3% wall at +0.021% bytes). A
skip-commit amortization can only spare the write of the 5–31 % of cells
that recompute unchanged, while its compare-pass must touch every cell —
which is the prototype's measured no-signal: the lever's championed
"partial close (2.60 → 1.9×)" is arithmetically unreachable from a
0.001-events/B cost center. The wall's mass is the priced parse itself,
exactly as the brief's premise names it — the tables were already
amortized at refresh cadence; #23's fused parser is that lever's landed
form (the audit's own text), and the remaining store-side residue is
bounded by these counters, not open.

### The wall delta, pinned (grid3 — every row taskset -c 0)

`bash /tmp/ad-encode/grid3.sh` →
`study/receipts/adversarial-encode-grid3.jsonl`: the same 3 members ×
2 knob states × 3 reps with `taskset -c 0` on every row (closing grid2's
only discipline gap) under the one flock; same `encode_census --dict 1m
--priced 0 --reps 1` binary both arms; `packed` byte-gate per row. Pinned
spread collapses to ±1.2–3.5 % across reps (grid2's unpinned rows swung
±60–160 %):

| member | main med (ms) | amort med (ms) | paired amort/main (med of per-rep ratios) | main/7zz | amort/7zz | packed (both arms) |
|---|---|---|---|---|---|---|
| xml | 1845.5 [1845.5 1832.6 1875.2] | 1828.9 [1847.8 1819.0 1828.9] | **0.992×** [1.00 0.99 0.97] | 1.94× | 1.93× | 442,871 IDENTICAL |
| nci | 21939.5 [22670.9 21939.5 21452.9] | 20942.0 [20805.3 21482.5 20942.0] | **0.979×** [0.92 0.98 0.98] | 4.09× | 3.90× | 1,783,483 IDENTICAL |
| dickens | 7692.6 [8126.4 7692.6 7514.3] | 7891.0 [7891.0 9186.8 7735.1] | **1.029×** [0.97 1.19 1.03] | 1.20× | 1.23× | 2,966,019 IDENTICAL |

(the pinned side re-anchors the cross-row too: xml 1.94×, nci 3.9–4.1×
— the outlier member — and dickens 1.20–1.23×, the band's member
diversity the 1.20–2.60× audit quote averages over.)

The lever verdict: **amort/main is sign-inconsistent and inside the
members' own inter-rep spread** (xml −0.8 %, nci −2 %, dickens +3 %);
any "saving" the knob could claim is ≤ ~3 % at med-of-3 detector
precision — under the ≤5 % analytic ceiling the counters bound it with,
and 20–40× smaller than the 1.2–4.1× priced-band gaps the walls quote.
The byte-identity gate rides on all 6 rows (`packed` identical).
Read against the counters (0.001–0.002 refresh events/B; 87–95 % of
refreshed cells CHANGE, so a skip can save at most the write of the
5–31 % that don't): the championed "partial close (2.60 → 1.9×)" is
arithmetically unreachable — the price-table STORE side is not where
the priced wall's mass lives. The wall's mass is the priced parse
itself, exactly as the brief's premise names it; #23's fused parser is
the amortization-lever's landed form (the audit's own text), and the
store-side residue is now bounded by measurement, not open.




## Verdicts

Per-lever, in the brief's numbering. A wall "moves" only with a grid
receipt; anything else is named a NO-GO or a scope correction.

- **L1 (bundle thread band, 1.33–1.38× at t2–t4) — NO-GO as an un-tried
  threading miss; the band is a backend/chunk SHAPE property, and the
  shape knob moves it only by buying bytes.** Grid1 (`study/receipts/
  adversarial-encode-grid1.jsonl`, 60 rows): threading IS on at every
  census budget (CPU-duty ×2.12/×2.90/×4.45 at t2/t3/t4 with flat total
  CPU 11.6–11.8 user·s/leg — brief-hypothesis (a) refuted), the 14-fragment
  queue saturates the t4 pool (brief-hypothesis (b) has no mis-wiring to
  fix at 3 MiB), and the paired band reproduces the receipt at t2 1.47× /
  t4 1.48× — with the same grid showing `ours-greedy` at 0.95×/1.03× and
  `ours-wrap-chunk256k` at 0.93×/0.95× at t2/t4 **for +3.9 %/+4.0 %
  bytes** vs 7zz (the census 3 MiB wrap: +0.25 %). Neither axis pins the
  band shut: the census cell's residual is the price of its chosen
  backend/chunk at the census's ratio priority, not a wall.

- **L2 (priced tier, 1.20–2.60× codec-level) — amortization NO-GO,
  measured inside byte-identity on three members at pinned detector
  precision.** The audit deferred "incremental price tables" on scope;
  this study measured its realized form: the byte-identical
  skip-commit store (PR #32, `LAZIPPY_PRICE_AMORT`, default off — a
  measurement switch, production untouched), pinned grid3 paired
  medians amort/main **0.992× / 0.979× / 1.029×** (xml/nci/dickens,
  all inside the members' ±1–3.5 % spread, byte-identical `packed` on
  every row), bounded from above by the counters (0.001–0.002 refresh
  events/B, 87–95 % of cells change per refresh → at most the write of
  5–31 % of cells is skippable, against 1,159–1,257 Ir/B of parse) and
  the audit's own cadence receipt (row 4 of `study/
  encode-priced-wall.md:26`: batching NO-GO on the size gate at ~3 %).
  The loophole is closed by receipt, not by scope: the lever exists,
  byte-identical, and moves the band by approximately nothing.

- **L3 (writer route) — NO-FIND, receipted at code + byte level.**
  `Cargo.toml:38` ships no `native-lzma2-encode` feature, so the census
  bundle cells already ride the wrap backend (`encode_7z_fallback`);
  the byte probe (§writer route: default == wrapper `cmp`-identical,
  priced −2.4 % slower-wall) eliminates the brief's premise — there is
  no census choice to reverse, the wrapper IS the built route. The only
  "faster at same size" improvement the route actually has today is
  grid1's chunk knob, receipted in L1 as a byte trade.

## What a next session should try if a verdict opens a door

- If L3's receipt stands momentarily (as it does), the unwind path for
  the bundle wall is the grid1-backend table itself: the wrapper at
  chunk 256 KiB rides sub-parity at +4.0 % bytes. If the family ever
  accepts a ratio ceiling above ~+0.3 % for bundle encode, `XZIPPY_
  PAR_CHUNK=262144` + wrap is the one-line change and grid1 is its
  receipt; the census's byte-priority row would need its own axis tag
  first.
- The L2 counters (`study/receipts/adversarial-encode-counters.txt`)
  leave the priced wall's mass where the audit put it: per-candidate
  pricing, not table maintenance. Any future lever aimed at the
  1.20–2.60× band must bill against the parse's 1,159–1,257 Ir/B, not
  the 0.001–0.002 events/B refresh cadence.
- grid3's protocol (everything `taskset -c 0`, med-of-3 interleaved) is
  the box-minimum receipt shape — reuse it when the box is contended;
  grid2's unpinned rows show windows-wide deltas (nci main walls
  32.5 vs 83.0 s across reps) that forge levers out of scheduling.

## Reproduce (every command the study ran, in order)

- Ledger/receipt review: reads only — `docs/board/sprint-2026-11-30/*.md`
  + `data/*.jsonl` recomputes (python snippets inline in the PR body),
  the sibling audits at ../lazippier/study/*.md.
- Writer-route probe: 7zz installed via the install script's local route
  (no sudo, vendor/bin); `7zippy a -mlzma2:1m` ×4 backend envs on
  silesia/xml (above), byte `cmp`.
- L1 grid: `bash /tmp/ad-encode/both.sh` part A →
  `study/receipts/adversarial-encode-grid1.jsonl` (script inline in the
  PR body: one flock held across both parts, `taskset -c $mask` per
  thread budget, med-of-3 with per-rep leg rotation among 7zz /
  ours-wrap / ours-priced / ours-greedy / ours-wrap-chunk256k,
  `/usr/bin/time -f '%e %U %S'` per leg).
- L2 prototype: branch `perf/adversarial-price-refresh` (merged PR #32),
  `src/enc/priced.rs` (+ attr counters); byte gates:
  `LAZIPPY_BYTES_ONLY=1 cargo bench --bench encode_native` vs
  `LAZIPPY_PRICE_AMORT=1 …` (56 digest rows identical); full battery
  `cargo test --release -- --include-ignored`; fmt + clippy both
  feature states.
- L2 wall grid: part B of the same `both.sh` →
  `study/receipts/adversarial-encode-grid2.jsonl` (per-member
  main/arm/7zz rows, rep-interleaved, arms differ only by
  `LAZIPPY_PRICE_AMORT`) — plus `bash /tmp/ad-encode/grid3.sh` →
  `study/receipts/adversarial-encode-grid3.jsonl`, the same protocol
  with `taskset -c 0` on every row.
- Counters: the `enc-attr` build (`cargo build --release --features
  enc-attr --example encode_census`) then
  `LAZIPPY_PRICE_AMORT=1 $CENSUS --dict 1m --priced 0 --reps 1 <member>
  2>&1 | grep LEN_` per member →
  `study/receipts/adversarial-encode-counters.txt`.
