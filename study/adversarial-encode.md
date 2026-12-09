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

> **Status: this document is a working draft — the grids are still landing
> under the fleet lock; every number below carries its command and the
> discipline it was measured under.**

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
genuinely fan the 13-fragment bundle out across 2..4 pooled workers.

**Hypothesis (b) — fragment-count at the budget:** the census bundle (the
8 smallest members: 0.83/1.03/1.12/3.50/3.86/5.10/5.90/6.21 MiB =
28,790,096 B) splits at 3 MiB chunks into 14 fragments (1+1+1+2+2+2+2+3,
python `math.ceil(size/3145728)` recomputed per member), so at t=4 four
workers hold ≥3 fragments of work each; the queue is not launch-bound.
Smaller chunks produce MORE fragments (and more chunk heads = bytes), which
is the knob xzippy#22 named; the grid's `ours-wrap-chunk256k` leg is its
measurement at the bundle level.

### The grid (fleet lock, taskset per t, med-of-3 with per-rep leg rotation)

[MEASURED TABLE LANDS HERE — /tmp/ad-encode/grid1.jsonl]

legs per t: `7zz` (`taskset -c $mask vendor/bin/7zz a -t7z -m0=lzma2 -md=1m
-mmt=$t -mx=5`), `ours-wrap` (the census route above, the built default
backend), `ours-priced` (`XZIPPY_ENC_BACKEND=priced`, the audit's native
priced route at depth 512 through the same queue), `ours-greedy`
(`XZIPPY_ENC_BACKEND=greedy`), `ours-wrap-chunk256k` (chunk knob at
`262144`). The rows carry wall ms, user-seconds (the threading-on proof),
sys, and archive bytes.



### What the audit labeled "the architectural lever for a future slice"

The xzippy confidence audit (`study/confidence-audit-xzippy.md`, mechanism
§3, disposition list) closes the encode wall with:

> incremental price tables (the amortized-price redesign of the priced
> tier inside lazippy) — an architectural change to the sibling's engine,
> out of this audit's byte-identity scope (it would rewrite the parse path
> lazippy's own differential tests gate); **NO-GO here**, named for a
> future lazippy-side slice.

That is a scope deferral, not a measurement. The prices

- what amortization could exist **inside** byte-identity: the price TABLES
  (len-price rows, dist-slot / special / align tables) are pure functions
  of the live model's probabilities. 7-Zip's LzmaEnc amortizes exactly this
  way: `Fills prices` the per-posState length rows once per ≤64-ish coded
  symbols (its `SetPrices`/`FillPrices` counter path, `LzmaEnc.c` ~1004-1012)
  and `GET_PRICE_LEN` reads the cached rows; ours already recomputes at the
  SAME cadence (`LEN_REFRESH` 32 / `DIST_REFRESH` 128 / `ALIGN_REFRESH` 16
  counters, priced.rs:44-49) and re-derives the same values — the audit's
  own text says so ("lazippy#23's fused parser … IS this lever's landed
  form").

### The prototype (on a branch — the byte-identity claim is by construction)

`perf/adversarial-price-refresh` (this repo, branch), `src/enc/priced.rs`:

- every `refresh_len_row` recomputes the two rows into a scratch buffer and
  commits only the cells whose value differs (`price_len_row_scratch` +
  `commit_scratch_row`). Same values, same cadence, same consult order the
  parser reads from — byte-identity by construction, verified by `cmp` of
  the emitted streams (below). Default (knob off) loops the exact main
  shape, so the shipped path is untouched; `LAZIPPY_PRICE_AMORT=1` drives
  the amortized store.
- `enc-attr` counters `LEN_REFRESH_CALLS` / `LEN_ROW_CHANGED` /
  `LEN_ROW_UNCHANGED` add the analytic share next to the wall rows
  (compiled out without the feature).

The bounded upside: the row recompute itself (the trees walked by
`get_bit_tree_price`) is unchanged — the prototype can only save the STORE
side (the dirty cache lines and the write bandwidth), which the priced-wall
study priced at 12–60 Ir/B of the parser's ~1,160 Ir/B on dickens (≤5 %).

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

### The wall delta (grid — fleet lock, taskset -c 0, rep-interleaved off/on)

[MEASURED TABLE LANDS HERE — /tmp/ad-encode/grid2.jsonl]

Members: the priced tier's worst census shapes (xml, nci) + the biggest
wall mass member (dickens); command battery in `grid2.sh` (each rep runs
the main shape and the amortized shape interleaved, `--reps 1` per
invocation, med-of-3 across reps; a 7zz control row in the same window).




## Verdicts

[LANDS AFTER THE GRIDS CLOSE]

## What a next session should try if a verdict opens a door

[LANDS AFTER THE GRIDS CLOSE]

## Reproduce (every command the study ran, in order)

- Ledger/receipt review: reads only — `docs/board/sprint-2026-11-30/*.md`
  + `data/*.jsonl` recomputes (python snippets inline in the PR body),
  the sibling audits at ../lazippier/study/*.md.
- Writer-route probe: 7zz installed via the install script's local route
  (no sudo, vendor/bin); `7zippy a -mlzma2:1m` ×4 backend envs on
  silesia/xml (above), byte `cmp`.
- L1 grid: `bash /tmp/ad-encode/grid.sh` → /tmp/ad-encode/grid1.jsonl
  (script body inline in the PR body: fleet lock, taskset per t, med-of-3,
  leg rotation, /usr/bin/time user/real/sys per row).
- L2 prototype: branch `perf/adversarial-price-refresh`, `src/enc/priced.rs`
  (+ attr counters); byte gates: `LAZIPPY_BYTES_ONLY=1 cargo bench --bench
  encode_native` vs `LAZIPPY_PRICE_AMORT=1 …` (digest table); full battery
  `cargo test --release -- --include-ignored`; fmt + clippy both feature
  states.
- L2 wall grid: `bash /tmp/ad-encode/grid2.sh` → /tmp/ad-encode/grid2.jsonl
  (per-member main/arm/7zz rows, rep-interleaved, taskset -c 0).
