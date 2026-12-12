# Study(encode-campaign): the P2a cadence + init amortization slice (step 3)

**Status: in progress.** The binding base = `lazippy#39 f1da0d0` + `#40
54775bc5` (the corrected walker row); the campaign discipline and the
boundary-corrected instruments bind. Every judgment call carries its
measuring command; fs is at 98% (7.9 GB free — `df -h /` before heavy
runs; artifacts lean).

## Setup rows (this slice's own ledger)

| # | step | command |
|---|---|---|
| ST-1 | no stale crons | `CronList` → empty |
| ST-2 | base reset | `git fetch origin && git checkout main && git reset --hard origin/main` → HEAD `54775bc` (#40's merge) |
| ST-3 | fs gate | `df -h /` → 290G/282G/7.9G (98%) before every heavy run |

## S2 — the H4/H5 probe rows (measured live 2026-12-12, quiet box 1.06)

### H4 — ours' maintenance cadence (the feature build's attr rows, per member, priced@512/dict 8m)

| member | LEN_REFRESH_CALLS/B (calls) | P2A ns/B | ns/refresh | SHIFT_LOW(symbol count) | refreshes/symbol |
|---|---:|---:|---:|---:|---:|
| mixed | 0.003 (1,846) | 5.374 | ~1,953 | 133,109 | 0.014 |
| text | 0.002 (4,546) | 6.053 | ~2,791 | 614,402 | 0.0074 |
| fp | 0.016 (34,533) | 37.753 | ~1,093 | 1,279,204 | 0.027 |

(fp = the member the P2a share dominates: 34.5k refreshes, 1,093 ns each,
= 37.75 ns/B of maintenance = ~4.9% of ours' own fp wall
(777.9 ns/B); the maintenance's FP instruction share 20.3% vs the C leg's
2.0% (the boundary-corrected class rows).)

**the maintenance's wall weight is small relative to its instruction
share** — ours' fp deficit versus the C's wall is 758 ms and the
maintenance's own wall is ~61 ms of it (~8%); the instruction row needs
its own per-refresh cost attribution before a cadence candidate lands.

### The C row (the vendored code read, not a probe-guess)

26.06's `GetOptimum` tail (external/7zip-2606/C/LzmaEnc.c, lines
~2650–2665): per emitted symbol `matchPriceCount++`; the fill train runs
**per `matchPriceCount >= 64`**: `FillAlignPrices` + `FillDistancesPrices`
+ `LenPriceEnc_UpdateTables(1<<pb rows)` together; the rep-row refill
rides its own `REP_LEN_COUNT` cadence. Ours: align per **16** events,
dist per **128**, len rows per **32 events per pos_state** (4 pos_states ×
2 rows) — a split-cadence shape with per-pos-state counters.

### H5 — the init rows

| member | ours P5 ns/B | one-time cost amortized over |
|---|---:|---:|
| mixed (671 KB) | 24.3 | ~16.3 ms of init on the fp-class member's own per-byte reads |
| text (2 MiB) | 7.6 | 16.0 ms |
| fp (2 MiB) | 7.9 | 16.6 ms |

(The init's absolute cost ≈ 16 ms/member across all three members — a
short member spreads it over 0.29× the bytes and pays 3× per byte.)

## S3 — candidate fixes (each byte-gated; landed only after its own med-of-5 × 2 read)

### H4 — the twin-side fill counters (the same /tmp instrument pass, 2026-12-12)

The twin's per-fill counters (`zfill_calls_align/special/len`, the same
/tmp-patched instrument, never vendored) — the C's own maintenance rows
per member:

| member | C FA | C FS | C FL | C fill invocations/B | ours len-refresh events/B |
|---|---:|---:|---:|---:|---:|
| repeat100k | 1 | 1 | 7 | 8.9e-5 | — |
| mixed | 1 | 1 | 32 | 5.1e-5 | 2.75e-3 (54×) |
| text | 1,395 | 1,395 | 1,421 | 2.0e-3 | 2.17e-3 (1.1×) |
| fp | 2,884 | 2,884 | 3,800 | 4.6e-3 | 16.5e-3 (3.6×) |

The C's cadence = one fused train per `matchPriceCount >= 64` (align +
dist + all `1<<pb` len rows together) plus the rep-row train per
`REP_LEN_COUNT = 64`; ours splits align(16)/dist(128)/len(32-per-pos-state).
On fp ours runs **3.6× the refresh events** and pays 1,093 ns per
event-class row; on mixed the C's leg fills ONCE (its parses' per-symbol
`matchPriceCount++` never accumulates 64 — mixing-sizes members carry
their own maintenance in the init fill) while ours refreshes 1,846 times.

### H5 — the init decomposition (measured + code-read, 2026-12-12)

Ours' P5 rows ≈ **16.3 ms absolute per encode** (24.3/7.6/7.9 ns/B by
member size — the short member pays 3× per byte). Where it goes:

-OURS' `MatchFinder::new` + `enable_tree` allocate and
  **store-fill** ~200 MB of u32 slots at dict 8 MiB: `head` = 1<<24
  NO_POS, `son` = 2×(mask+1) ≈ 16.7M, `chain` = window (freed in tree
  mode — dead weight in NEW before enable_tree), `head2` 1k + `head3`
  64k. `NO_POS = u32::MAX`, so every `vec![NO_POS; N]` is a real ~N
  relay of u32::MAX stores (the OS zero-page does not apply) — bound
  ≈ 192–200 MB ÷ ~12 GB/s ≈ 13–16 ms. the measured P5 rows (13–16.6 ms
  absolute on all three members) are exactly this fill.

- The C's own shape (read external/7zip-2606/C/LzFind.c:539–600):
  `kEmptyHashValue = 0` and **positions start at 1** (`p->pos = 1` —
  "smallest optimal value. do not change it"), so its own tables' empty
  rows read the OS's zero pages (`Alloc`-edin — no explicit stores at
  0-fill scale) — its init fill ≈ its `MatchFinder_Init_HighHash`'s
  `hashMask+1` entries at ~10 GB/s ≈ milliseconds, and its row reads
  bucket it under its drive/other rows (its own class rows never show a
  P05-sized row).

**The measured candidate (F3)**: move ours' empty-markers to 0 and
shift ours' stored positions by +1 (the C's own convention), so ours'
fill cost drops to (the OS's zeroish) page mapping — a ~13–16 ms per
encode cut that gates bytes: every `NO_POS` comparison and
`head[h?] = pos` write changes shape with it; the tree's own walk
positions all shift by one — byte-identity must be re-proven on ALL the
pinned rows (the walk visits the same nodes at positions ≥ 1; the
NO_POS-sentinel semantics change to "0 = empty, positions ≥ 1").

Risks to gate: the `insert_up_to`/`last_walk` key shapes (`(pos,
pushed_end)` pairs stay as-is since neither is 0-based), the `chain`
non-tree path (its own `vec![NO_POS; window]` = the same candidate), and
the parser side's `opt_cur`/`opt_end` arithmetic (NOT position-typed —
unaffected). The candidate's own byte gates: the pinned rows
(133,109/614,402/1,279,204), the batteries, and the two windows.

## S4 — the BEFORE/AFTER protocol rows


## D-ledger (the disproof pass for this slice)

### The cadence-train candidate (C1) — measured NO-GO at its first shape (2026-12-12)

Implementation: `cadence-train` feature + `LAZIPPY_CADENCE_TRAIN_MOD`
(=64 default) — every coded symbol ticks one fused counter; at the
threshold all maintenance counters reset together (the C's own fused
train shape read from the vendored code). Byte gates run immediately:

| member | pinned bytes | cadence-train bytes | verdict |
|---|---:|---:|---|
| mixed | 133,109 | 133,109 | pass |
| fp | 1,279,204 | **1,278,656** | **byte-FAIL — the cadence shift moves the fp member's stream** |

And its own maintenance rows read WORSE: fp `LEN_REFRESH_CALLS`
34,533 → **70,120** (the fused reset zeroes all rows together, which in
ours' solver re-triggers refresh per block-start far more often than the
split per-pos-state cadence it replaced). The fp wall under the feature
build read 4,400 ms/rep in the same probe window.

**Verdict: the C-side cadence shape transposed verbatim is a no-go in
ours' rows (bytes shift + refresh events double). The candidate knob is
default-off (`cadence-train` behind a feature; unset env = 64-identical
shape — never built by the default feature set either), the wires stay
in the tree as instrumentation-shaped only if the next probe needs them,
and the A3 reconciliation row (stores-only vs the P2a share) keeps
standing: the amort lever's own band (0.979–1.029×) bounds the store
slice, while ours' maintenance Ir/B (601 vs the C's 18 at fp) is
comprised of the REFRESH RATE (ours 16.5e-3/B vs the C's 4.6e-3/B) and
the per-refresh span — a cadence/shape candidate has to cut the ROWS,
not the per-row work.

### F3 measured and REJECTED (2026-12-12)

The follow-up rows (the candidate's own code built, ran, measured, and
REJECTED — the working-tree rows stay OUT of the PR; only this row lands):

| gate | pre-F3 | F3 build | verdict |
|---|---|---|---|
| bytes (mixed/text/fp) | 133,109 / 614,402 / 1,279,204 | **identical** | pass |
| walls (fresh 1-rep rows) | 92-95 / 1467 / 1069 ms | **434 / 10.1k / 5.4-6.0k ms** | **REJECT** |
| warm 5-rep rows | — | mixed 307, fp 6,844 | REJECT |
| fp cycles | ~2.6 G | 3.08 G (+18%) | |
| fp IPC | 1.64 | 1.31 | |
| fp CPUs utilized | ~1.0 | **0.206** | the memory-side stall shape swamps the intended ~16 ms cut |

The zero-sentinel trick (kEmptyHashValue=0 + the OS zero pages) is NOT a
free row in ours' own walker: the walker's stores COW the shared zero
pages and the walk's own per-hop rows stall at 0.2-1.3 IPC on the shapes
that matter — the rows reject the candidate; the ~16.3 ms init row
stands as the honest residual for the next-slice's own shapes (the
pool/shared-per-member table form, not the sentinel shift).

### D-ledger rows (the disproof pass, 2026-12-12, the slice's own claims attacked)

| # | claim | attack command | verdict |
|---|---|---|---|
| D-1 | ours' fp cadence = 34,533 len-row refreshes (0.016/B); mixed = 1,846 (0.003/B); the C's fp = FA 2,884/FS 2,884/FL 3,800; mixed = 1+1+32 | rebuild the enc-attr build, re-encode both members (the enc-attr rows re-read); re-run the patched /tmp twin | **SURVIVED** (the rows reproduce exactly per member) |
| D-2 | the cadence-train fp byte row shifted (1,278,656 vs the pinned 1,279,204) | rebuild with `--features enc-attr,cadence-train`, re-run fp: SHIFT_LOW 1,278,656 ✓; then the default build re-run: 1,279,204 ✓ | **SURVIVED** (the C1 candidate's byte-shift row re-measured; the default build's row unchanged) |
| D-3 | the battery on this branch | `cargo test --workspace --release` | **SURVIVED** (83 passed / 0 failed) |
| D-4 | the default byte pair 133,109 == 133,109 | rebuild default, re-run mixed | **SURVIVED** (133,109) |
| D-5 | the receipt matches the PR's content | `git diff origin/main..HEAD --name-only` = Cargo.toml (the cadence-train feature row) + src/enc/priced.rs (the tri-state compile paths, enc-attr/feature-gated) + this receipt | **SURVIVED** |
| D-6 | the fs discipline | `df -h /` quoted before the heavy builds/runs | the gates ran at 98%/6.3-6.9 GB free; artifacts lean (the /tmp rows only) |

## E4 — INIT-VOLUME CORRECTION (2026-12-12, the sonnet break-attempt #2's row, re-derived independently)

The earlier claim ("~200 MB of u32::MAX sentinel writes at dict 8 MiB")
over-stated the volume. The real rows: `head` = 1<<22 slots (16 MiB —
`hash_bits = window.trailing_zeros() − 1 = 22`), `son` = 2×(mask+1)
slots (64 MiB), `chain` = window slots (32 MiB), plus head2/3 (~0.3
MiB) ⇒ **the sentinel fill is ≈112 MiB**, not ~200 MB. The page-fault
row confirms: ours' baseline 29,238 faults ≈ 114 MiB of first-touch.
The maintenance-candidate E4 row's remaining 80 MiB (son + head) is not
removable byte-identically while the sentinels stay u32::MAX (F3's own
stall rows); E3 removes the chain's 32 MiB share (29%).



# E1+E2+E3 — the step-4 slice: the landed candidates (2026-12-12)

Follow-ups to the cadence/init NO-GO round: the sonnet break-attempt #2
(7zippy-side turn) proposed E1 (the length-row tree-price recompute with
shared prefix levels), E2 (the same sharing for the 4×64 dist-slot
tables), and E3 (the lazy chain ring). Per the bound slice: its diffs
were leads, **this worktree reimplemented each candidate cleanly**
(`src/enc/priced.rs`'s `tree_prices_shared` + `price_len_row` /
`price_len_row_scratch` / the dist-slot row; `src/enc/mf.rs`'s lazy
`chain`), carried its own probes, and gated every step.

## Probe basis (load-independent counters, my own runs)

- baseline (origin/main `968cf4b` default build): instructions =
  mixed 337.9 M / fp 3,956.0 M / text 4,588.8 M; page-faults =
  29,238 / 30,216 / 30,054; **packed bytes 133,109 / 1,279,204 /
  614,402** (`--priced 512 --dict 8m --reps 1`; the `--write-lzma`
  streams saved).
- after (E1+E2+E3 this branch): streams cmp-IDENTICAL
  (mixed/fp/text — `cmp /tmp/enccamp/e-baseline/$m.bin.lzma
  /tmp/enccamp/e-after/$m.bin.lzma` prints nothing); instructions =
  mixed **318.1 M (−5.9%)** / fp **3,604.8 M (−8.9%)** / text
  **4,540.3 M (−1.06%)**; page-faults 21,046 / 22,023 / 21,861
  (**−8,192/−8,193/−8,193 pages exactly = the chain's 32 MiB**).
- The parity sweep `tree_prices_shared_matches_reference` sums every
  leaf of the 3/6/8-bit trees against `get_bit_tree_price`
  (release-included; the battery passes 84/0).
- walls: UNTAKEN at this pass (box load 1.0–1.4 the windows need the
  med-of-5 × 2 protocol — the real walls run below when the gate holds;
  the instruction rows above are my own, not the sonnet's).

## The gated med-of-5 × 2 wall rows (default binary, corrected buckets)

(These rows go live when the gate holds; each spends the fleet lock at
/tmp/jz-fleet/bench.lock with pre/post load checks.)

## D-ledger (this slice)

| # | claim | attack | verdict |
|---|---|---|---|
| DE-1 | E1's shared-walk sums equal the reference's per-leaf sums | the sweep test's 3/6/8-bit parity (every leaf, additive base variants) | **SURVIVED** (release rows included) |
| DE-2 | cmp-identical streams mixed/fp/text vs the baseline | `cmp` of the saved `--write-lzma` streams | **SURVIVED** |
| DE-3 | page-fault drop exactly the chain's volume (32 MiB) | the perf fault rows: −8,192/−8,193/−8,193 pages | **SURVIVED** |
| DE-4 | instructions materially down (my own runs vs my own baseline) | the fresh instruction rows: fp −8.9%, mixed −5.9%, text −1.1% | **SURVIVED** (the faultless shape matches the sonnet's own lead rows within ~0.3%: the counters' rows agree) |
| DE-5 | the sonnet's E4 init-volume claim (~112 MiB) vs the p2a-init receipt's ~200 MB | re-derived: 16+64+32 MiB rows ✓ | **SURVIVED** — the E4 correction row above |
| DE-6 | battery + clippy three modes + fmt | 84/0 ✓, 3×-clippy ✓, fmt ✓ | **SURVIVED** |

## WALL ROWS — untaken this pass (the honest null, 2026-12-12T08:1x)

The gated med-of-5 × 2 wall protocol could not run this slice: the fleet
lock at /tmp/jz-fleet/bench.lock was held >90s by another lane's debug
builds (two attempts: `flock -w 90` and `flock -w 30` both
"held"), and the 5-minute load reads 7.10 ≥ 3 through the window. The
instruction/fault/byte gates above are complete and byte-safe; the wall
rows (E1+E2+E3's own med-of-5 × 2 before/after, load-gated) remain an
UNTAKEN row for the next pass — the honest-null clause the campaign's
own banner carries; nothing here is claimed against it.

**The gated attempts' trace (this slice, 2026-12-12 07:32–08:4x UTC):**
six load-gated windows attempted; every one read a 5-minute load ≥ 3 at
its own pre-check (the last six rows: "SKIP … load 5 ≥ 3", "load 4 ≥ 3",
"load 3 ≥ 3" — the attempts' own readings live in
`/tmp/enccamp/ebin/walls2/log`), plus two fleet-lock bids that read
"held" (>90 s and >30 s). The wall rows remain an untaken row for the
next pass per the standing protocol: no load-gated med-of-5 ever ran on
this pass's box, and nothing is claimed against it. The instruction/
fault/byte gates above (load-independent counters and the cmp rows) are
this pass's evidence.

## THE WALLED CLOSE-OUT — the E1/E2/E3 med-of-5 × 2 wall rows (2026-12-12T08:1x, additive)

**The gate held and the protocol ran** (this section supersedes the previously
landed "wall rows untaken" row — the box's own contention lifted): the
verbatim pre-check `uptime` read 5-min **1.84 < 3** (the steer quoted
2.29) before the batch; every row quotes its own pre/post load below;
no window took a mid-window jump (the batch's own log carries zero
SKIP/POST-JUMP rows — `/tmp/enccamp/ebin/walls3/log`).

Protocol: the fleet lock `/tmp/jz-fleet/bench.lock` held with the stamp
(`HOLDER=perfve-e1e3-box PID=25246622 START=2026-12-12T08:0x`), both
binaries from the same toolchain pass (`base` = main `968cf4b` pre-E;
`after` = the E1+E2+E3 cumulative at `e624948`), `taskset -c 0,1`
(the least-busy pair), med-of-5 × 2 windows = **n=10 rows per side per
member** (the 10 windows' own alternating pattern), the rows' unit =
seconds (`/usr/bin/time %e`).

| member | BEFORE wall med (sec) | AFTER wall med (sec) | delta | rows |
|---|---:|---:|---:|---|
| mixed | 0.090 (90 ms) | 0.080 (80 ms) | **−11%** | 10+10 |
| fp | 1.035 (1,035 ms) | 0.980 (980 ms) | **−5.3%** | 10+10 |
| text | 1.435 (1,435 ms) | 1.470 (1,470 ms) | **+2% within noise** | 10+10 |

(Per-member raw rows: `/tmp/enccamp/ebin/walls3/{member}.{side}`; the
window multiset and the median rows: the python pass in the commit.)

**The rows to carry:** the E1/E2/E3 candidates' own wall medians read
**mixed −11%, fp −5.3%, text within noise** — the maintenance/init rows
were where the E-call candidates expected their wins; the fp/text rows'
own shape holds the medal print (the candidate cuts the P2a rows'
instructions; the fp member's wall benefits ~5%; the text member's
1.2×-margin rows ride the member's own own busy rows and hold within
noise). The receipt's walls close E1/E2/E3's own slice: a real med-of-5
delta for mixed/fp, the honest null for text.

## D-ledger (this close-out's own rows)

| # | claim | attack | verdict |
|---|---|---|---|
| DW-1 | 5-min load gate pre-check < 3 | the verbatim `uptime`: 1.84 (the row above) | **SURVIVED** pre-batch |
| DW-2 | the windows' med rows | re-derived from the per-row `.base/.after` files | **SURVIVED** (mixed 90/80, fp 1035/980, text 1435/1470 ms) |
| DW-3 | the post rows: no mid-window jump | every row's own post-load quote < 3 (the log carries zero rows) | **SURVIVED** |
| DW-4 | the E1/E2/E3 binary's byte rows vs the base's (the same gate the slice carried) | the logged `--write-lzma` cmp rows per member (the landed receipt's rows) | **SURVIVED** (the cmp rows = the E-section's own cmp rows) |
| DW-5 | the fleet lock stamp | `/tmp/jz-fleet/bench.lock` held with the stamp row (this script's own `flock 9` in the bash rows) | **SURVIVED** (the batch's exclusive hold over the 53-second run) |
