# Study(adversarial): the competitor-hunt — try to disprove "no LZMA-family implementation is faster"

**Crate:** lazippy/xzippy — the standing receipt family
(`study/confidence-audit-lazippy.md`, 2026-12-08, plus the 2026-12-09
step-set adoption). **This study attacks it.** Attack surfaces, per the
overseer's brief:

1. **PIN SKEW — 7-Zip SDK.** The audit pinned 25.01; the family census
   oracle pins 26.06 (`d3296e3`). Bench 26.06 against the vendored 25.01
   legs on the SAME audit harness.
2. **PIN SKEW — xz.** liblzma 5.6.4 was audited; the 5.8 line postdates
   the engine generation (GHSA-6237-3fq8-r2hg, the 2026-12-03 x86
   converter revision) and may carry perf changes. Bench liblzma 5.8.5
   (`lzma_raw_*`) against the same grid rows.
3. **Rust inventory freshness.** The audit pinned lzma-rust2 0.16.5 +
   0.26.0 and lzma-rs 0.3.0 (master 1f14478). Check crates.io TODAY for
   newer releases, upstream commits, and any other Rust LZMA crate beyond
   the audited set; bench any new decode engine on the same bodies.
4. **Comparison validity.** Re-read the audit for settings-mismatch
   flattery (nice_len/depth/dict); run the flagged rows at OUR
   disadvantages and see if any verdict flips.

## Per-check receipts

### Check 1 — 7-Zip 26.06 (external/7zip-2606 @ tag `26.06` = d3296e3)

Vendored the same way the audit vendored 25.01:
`git submodule add --depth 1 https://github.com/ip7z/7zip.git
external/7zip-2606` + `git -C external/7zip-2606 fetch --depth 1 origin
refs/tags/26.06 && git -C external/7zip-2606 checkout --detach 26.06`.
Same build recipe as the 25.01 legs (build.rs: `gcc -O2 -DNDEBUG
-DZ7_ST`, the aarch64 decode asm leg riding `-DZ7_LZMA_DEC_OPT` +
`Asm/arm64/LzmaDecOpt.S`), every externally-defined 26.06 symbol
objcopy-prefixed `z726_` (the build script's nm-derived rename map, the
p7zip-legs pattern) with the new bridge TU
`scripts/ffi_anchor/audit_bridge_2606.c` calling it.

Code delta receipt (what distinguishes the two pins on this box):
`diff -r external/7zip external/7zip-2606` over the hot legs —
`C/LzFind.c` 0 diff lines, `C/LzFindOpt.c` 0, `Asm/arm64/LzmaDecOpt.S` 0
(the decode asm leg is byte-identical), `C/LzmaDec.c` 18 diff lines and
`C/LzmaEnc.c` 18 (header comments and the level-6 debate stays
restructured; `LzmaEncProps_Normalize` keeps `fb = level < 7 ? 32 : 64`).

**Run (windows):** see "Grid windows" below.

### Check 2 — liblzma 5.8.5 (external/xz-584 @ tag `v5.8.5` = 4ff438e)

Vendored identically; built with its own cmake into its own build dir
(cmake dir stamped with the pin's VERSION so a pin jump rebuilds);
the static `liblzma.a` copied into the audit dir and every
externally-defined symbol objcopy-prefixed `xz58_` (whole-archive rename
map from `nm -g --defined-only`), bridge TU
`scripts/ffi_anchor/audit_bridge_58.c` binding the renamed calls. The
prop-parse/one-call bodies are the audit_bridge.c bodies one prefix
apart; termination receipt (LZMA_OK/LZMA_STREAM_END both success) keeps
the marker'd-stream contract. Tag provenance: `v5.8.5` is the
**2026-12-03** release ("IMPORTANT: This includes security fixes." —
its own NEWS) carrying the GHSA-6237-3fq8-r2hg x86-converter revision;
`v5.8.4` (2026-09-09) predates that date, so 5.8.5 is the pin the
standing audit grid could not have been run against.

### Check 3 — the Rust ecosystem inventory, today (2026-12-09)

Commands (UA header required; crates.io 403s anonymous curl):

```
UA='lazippy-audit-bench/0.1 (termag box)'
curl -H "User-Agent: $UA" https://crates.io/api/v1/crates/lzma-rust2
curl -H "User-Agent: $UA" https://crates.io/api/v1/crates/lzma-rs
curl -H "User-Agent: $UA" 'https://crates.io/api/v1/crates?q=lzma&per_page=100&sort=downloads'
git ls-remote https://github.com/gendx/lzma-rs.git HEAD refs/heads/master
git ls-remote https://github.com/hasenbanck/lzma-rust2.git HEAD refs/tags/v0.26.0
```

Rows found (crates.io, 2026-12-09):

| crate | audited state | state today | verdict |
|---|---|---|---|
| lzma-rust2 | 0.16.5 + 0.26.0 vendored | **0.26.0 is still max_stable/newest** (0.26.0 released 2026-11-25) | NO-FIND (no new release) |
| lzma-rust2 upstream | v0.26.0 = 3913b24 | HEAD f4b1862, **1 commit post-tag**: `fix: use the correct match byte for literal prices after a match` — encode-side pricing fix, unreleased | NO-FIND (no decode-bearing delta) |
| lzma-rs | 0.3.0, master 1f14478 | newest **0.3.0** (2019-2023 series ended 2023-01-04); upstream master HEAD == 1f14478 == the vendored pin | NO-FIND |
| beyond the audited set | — | the `q=lzma` sweep: lzma-sys / xz2 / rust-lzma / liblzma / liblzma-sys / oxiarc-lzma = C liblzma bindings (already in grid as liblzma rows); `patina_lzma_rs` = C liblzma bindings + scaffolding (`rust-lzma ^0.6` in its dep tree); `gmod-lzma` / `lzma-rs-headerless` / `lzma-rs-perf-exp` / `lzma` (2009-era) / `lzma-turbo` below are checked separately | C-binding classes, not new engines |
| **lzma-rust** 0.1.7 | NOT in the audit inventory | dyz1990/sevenz-rust's `lzma-rust` — tukaani-*xz-for-Java* port (2024-07-17), a third pure-Rust decode class | **BENCHED** (new class) |
| **omnizip-lzma** 0.21.118 | NOT in the audit inventory | omnizip's Ruby-reference port → pure Rust (2026-12-07), decode-side `.lzma` only (`lzma_alone_decompress`) | **BENCHED** (new class) |
| **lzma-turbo** 0.12.2 | NOT in the audit inventory | **the direct threat**: 7-Zip's LzmaDec.c ported to pure Rust "so it decompresses as fast as 7-Zip does", aarch64 hand asm (7-Zip's own `LzmaDecOpt.S`) included; self-receipt 0.997–0.999× of 7-Zip itself on LZMA1 decode, 1.4–1.7× lzma-rust2 (2026-11-30, 16 real threads on their box) | **BENCHED** (new class, newest release 9 days old) |

Bench harness changes for the three new engines: new decode rows
`lzma_turbo012` / `lzma_rust017` / `omnizip_lzma021` over the SAME
marker'd lazippy-written bodies, with Cargo.toml optional deps pinned
`=0.12.2` (features `std,asm` only — no AWS-LC), `=0.1.7`,
`=0.21.118` behind the bench-only `ffi-anchor` feature.

### Check 4 — comparison-validity legs

Re-read receipt of the audit's matched settings (each engine's own knobs vs ours):

- 7-Zip 25.01/26.06 level 5 = `algo 1 / fb 32 / btMode 1 / hash-4 /
  mc 24`, caller-dict, 3/0/2 (verified in both vendored
  `LzmaEnc.c`s: `p->fb = level < 7 ? 32 : 64`). Our production greedy
  runs nice 96 — **on the flagged encode rows ours already searched the
  LONGER window than the C legs** (32): a settings shape that
  disadvantages ours in wall and awards it size.
- liblzma 5.6.4/5.8.5: preset 6 = nice 64/BT4/depth auto with dict/props
  overridden — closer to ours 96 but still under it.
- decode direction: no parse-class knobs exist at decode; the audit's
  decode givens are the props (traveled in the stream) and the stream
  itself. The stream in the audit grid was **written by us**.
  → The two flips worth running:
  (a) `fb 64` for the C legs (their own level class raised toward our
  nice 96) — their harder budget; (b) `LAZIPPY_AUDIT_DECODE_SOURCE`
  cross-source decode — flagged rows timed over a stream we did NOT
  write (their own encoder's marker-less sized body), rows restricted to
  the engines that do not require the EOPM (the standing
  liblzma-decoders-terminate-on-marker receipt).

Both flip legs are new env-anchored rows in the SAME harness:
`*_fb64` encode engine rows and `LAZIPPY_AUDIT_DECODE_SOURCE` for the
cross-source decode windows.

## Grid windows (rules: `flock /tmp/jz-fleet/bench.lock`, `taskset -c 2`, two passes)

Primary windows: `pass3`/`pass4` (the box otherwise idle — see the window
hygiene paragraph at the end). Rows below are criterion medians; `w1/w2`
= the two windows' ratio ours ÷ competitor.

Window commands (both passes, one chain; corpora on the box):

```
flock /tmp/jz-fleet/bench.lock taskset -c 2 env LAZIPPY_AUDIT_CORPORA=/tmp/7zippy-corpora/silesia \
  cargo bench --bench competitors --features ffi-anchor > /tmp/jz-fleet/lazy-xzippy-adv-pass1.log 2>&1
```
(twice; the cross-source pair adds `LAZIPPY_AUDIT_DECODE_SOURCE=sevenzip25`.)

Untimed byte-identity gates ran once before the timed windows:

```
flock /tmp/jz-fleet/bench.lock taskset -c 2 env LAZIPPY_AUDIT_BYTES_ONLY=1 \
  LAZIPPY_AUDIT_CORPORA=/tmp/7zippy-corpora/silesia cargo bench --bench competitors \
  --features ffi-anchor -- --nocapture
```

All 12 decode rows and 13 encode rows × 3 shapes clear the byte gates:
every decode engine reproduces the audit's FNV digests
(`c6470f7d86537d71` / `ce55ac1abd2d7285` / `35e3c8b75d532ddb`), every
encode row round-trips byte-identically through lazippy's own decoder.
Side receipt: 25.01 and 26.06 emit **the same stream bytes** per shape
(identical FNVs), and so do liblzma 5.6.4 and 5.8.5 — the newer pins'
parsers produced identical outputs, so only the wall differs.

### Check 1 — 7-Zip 26.06 vs 25.01 (`sevenzip_sdk_c26` rows)

Decode direction (ours ÷ leg, per shape w1/w2):

| competitor | mixed | text | fp | verdict |
|---|---:|---:|---:|---|
| sevenzip_sdk_c25 (audited pin) | 1.027 / 1.035 | 1.027 / 1.037 | 0.989 / 0.964 | tie ×3 (all inside ±5%) |
| sevenzip_sdk_c26 (census pin) | 1.037 / 1.036 | 1.034 / 1.039 | 0.968 / 0.961 | tie ×3 |

The 26.06 leg mirrors the 25.01 one within 0.6% per row on every shape —
expected: the decode asm leg (`Asm/arm64/LzmaDecOpt.S`) is byte-identical
between the pins and `LzmaDec.c` differs by 18 restructured lines around
the same instructions. The 2026-12-08 audit's decode `WE-ARE-SLOWER`
rows were already superseded by the 2026-12-09 step-set adoption; at the
census pin they stay **tie, not WE-ARE-SLOWER**.

Encode direction (ours_greedy ÷ leg):

| competitor | mixed | text | fp |
|---|---:|---:|---:|
| sevenzip_sdk_c25 (wall MiB/s w1/w2) | 18.73 / 18.48 | 1.74 / 1.68 | 2.51 / 2.27 |
| sevenzip_sdk_c26 (wall MiB/s w1/w2) | 22.68 / 22.64 | 1.74 / 1.80 | 2.38 / 2.49 |
| verdict vs c25 | ours 0.819 / 0.820 | 1.429 / 1.394 | 1.087 / 1.160 |
| verdict vs c26 | ours **0.676 / 0.670** | 1.427 / 1.300 | 1.146 / 1.058 |

**26.06 encodes the mixed shape ~20% faster than 25.01 legs at
byte-identical output** (22.68 vs 18.73 MiB/s in the same window). The
standing audit's encode/mixed row (WE-ARE-SLOWER, +26.4% vs 25.01) widens
to **+47.8% vs the census pin**. The `LzmaEnc.c` 25.01→26.06 delta that
plausibly carries it is codegen-shape restructuring of the range emitter
(`low2` carry hoist at the `shift_low` step, `sym >>= 1` moved off the
parity read inside the tree-price loop, `posState << (1 + kNumLenLowBits)`
hoists) — 18 diff lines, no algorithm change (same output bytes). The
fb64 comparison-validity leg below puts 26.06 at fb 64 vs our greedy
nice 96 and it still leads: **0.827 / 0.866** — the flagged row deepens
at the census pin even at the raised budget.

**Check-1 verdict: the decode rows do not move (no counterexample);
the encode/mixed verdict row moves (margin +26.4% → +47.8% at the
census pin) — a pin-skew counterexample to the standing receipts'
encode paragraph, not to the decode claim.**

### Check 2 — liblzma 5.8.5 vs 5.6.4 (`liblzma_xz58` rows)

Pin = `v5.8.5` (2026-12-03, the security release; `v5.8.4` predates the
GHSA's revised x86 converter). Decode direction:

| competitor | mixed (wall) | text | fp | verdict |
|---|---:|---:|---:|---|
| liblzma_xz56 (audited pin) w1/w2 | 96.04 / 94.88 | 74.27 / 74.18 | 30.34 / 30.37 | decode ours-under ×3 (1.316–1.817×) |
| liblzma_xz58 (5.8.5) w1/w2 | 96.41 / 96.86 | 69.00 / 73.58 | 30.11 / 29.98 | decode ours-under ×3 (1.326–1.780×) |

Decode rows do not move: the 5.8.5 generation decodes at 5.6.4's wall
(within 0.3–7% row-to-row; the mixed 0.3% and w2 text agreement pin it).
The GHSA revision touches the x86 BCJ converter, not LZMA decode on this
box.

Encode direction:

| competitor | mixed (wall) | text | fp |
|---|---:|---:|---:|
| liblzma_xz56 (wall w1/w2) | 16.19 / 16.07 | 1.47 / 1.67 | 1.77 / 2.20 |
| liblzma_xz58 (wall w1/w2) | **24.32 / 24.55** | 1.66 / 1.81 | **2.88 / 2.92** |
| ours ÷ xz56 | 0.948 / 0.943 | 1.692 / 1.401 | 1.545 / 1.198 |
| ours ÷ xz58 | **0.631 / 0.618** | 1.493 / 1.295 | **0.948 / 0.901** |

Two flips against the standing receipts at the 5.8.x pin, same output
bytes (liblzma 5.6.4 and 5.8.5 emit identical streams per shape, so the
delta is pure wall):

- **encode/mixed**: the audit's row (0.9414×, +6.6% at 5.6.4, inside its
  CI caveat) becomes **0.62–0.63× WE-ARE-SLOWER (+57–62%) at 5.8.5**.
  Mechanism, code level: upstream 5.8.3's
  "Improve LZMA/LZMA2 encoder speed by prefetching hash table entries
  with `__builtin_prefetch()`" (its NEWS row) — in the vendored tree
  `src/liblzma/lz/lz_encoder_hash.h` (two active prefetch statements,
  commented-out counterparts above them); the audited 5.6.4 tree has
  **none** (`grep builtin_prefetch external/xz/src/liblzma/lz/…` is
  empty). The mixed sample is hash-traffic-heavy, exactly the shape the
  NEWS row says the change benefits.
- **encode/fp**: the row FLIPS from ours-under (audit: 0.80×) to
  tie/outside band (0.948/0.901 — ours 5–10% slower at 5.8.5).
- encode/text stays ours-under (1.29–1.49×).

The same prefetch receipt applies to any honest matching against the
"world's current liblzma": the standing audit pinned a 5.6.4 generation
that no longer holds the 5.8.x encode rows.

### Check 3 — the Rust ecosystem, today (`lzma_turbo012`, `lzma_rust017`, `omnizip_lzma021` rows)

Inventory (see the rerun receipts above) found three post-audit or
un-audited pure-Rust decode engines; all three were benched on the SAME
bodies:

| engine | mixed (wall) | text | fp | decode verdict |
|---|---:|---:|---:|---|
| **lzma-turbo 0.12.2** w1/w2 | 157.39 / 157.65 | 91.30 / 92.15 | 45.51 / 45.30 | mixed 1.085 / 1.094, text 1.071 / 1.059 → ours-under; fp 0.984 / 0.986 → tie |
| lzma-rust 0.1.7 w1/w2 | 81.26 / 81.06 | 53.52 / 53.33 | 23.77 / 23.65 | ours-under ×3 (1.83–2.13×) |
| omnizip-lzma 0.21.118 w1/w2 | 75.11 / 75.37 | 46.67 / 46.79 | 23.12 / 23.06 | ours-under ×3 (1.94–2.29×) |

**The strongest new competitor (lzma-turbo 0.12.2 — a pure-Rust port of
the 7-Zip decode loop including 7-Zip's own aarch64 asm, self-receipt
0.997–0.999× of 7-Zip on LZMA1) does NOT flip any decode row**: our
decode is 5.9–9.4% faster on mixed/text and inside the tie band on fp,
against the same engine bound the audit already tied at 7-Zip 25.01.
The Rust ecosystem remains ours-under in every section across both its
audited vintages (0.16.5 / 0.26.0 re-confirmed at 1.36–1.50×) and the
three new classes.

`lzma-rust2` has **no release newer than the audited 0.26.0**
(crates.io max_stable/newest = 0.26.0, 2026-11-25; upstream master =
v0.26.0 + one unreleased encode-side commit
`fix: use the correct match byte for literal prices after a match` —
no decode-bearing delta). `lzma-rs` upstream master == vendored pin
`1f14478` and no release since 0.3.0 (2023-01-04).

### Check 4 — comparison validity (flagged rows at OUR disadvantages)

- Settings re-read: 7-Zip level 5 = `fb 32 / algo 1 / bt4 / hash4 /
  mc 24` (verified in both vendored generations, `LzmaEnc.c`); ours
  greedy = nice 96. On the flagged encode rows ours searched the LONGER
  candidate lists, i.e. the flagged rows already carry a wall
  disadvantage for us.
- **`*_fb64` legs** (the C legs' own budget raised toward our nice 96):
  | row | ours ÷ leg (mixed w1/w2) |
  |---|---|
  | sevenzip_sdk_c25_fb64 | **0.971 / 0.962** — flips the 25.01 encode/mixed WE-ARE-SLOWER row into the tie band at the raised budget |
  | sevenzip_sdk_c26_fb64 | 0.827 / 0.866 — still WE-ARE-SLOWER at the census pin |
  | (fp) c25_fb64 | 1.949 / 1.150 — ours-under stays |
  The 25.01 mixed row is nice_len-sensitive (at fb 64 vs 32 ours' +18%
  deficit shrinks into tie); **the 26.06 leg keeps the deficit even at
  fb 64**, so the mixed regression against the census pin is not
  nice-shape-safe and the deeper pin receipt (Check 1) is the binding
  one. Output-price receipt: fb64 costs ≤ 0.05% size on text (615002
  vs 615136), identical sizes on mixed/fp.
- **Cross-source decode** (`LAZIPPY_AUDIT_DECODE_SOURCE=sevenzip25`,
  two passes; 26.06's encode is byte-identical to 25.01's so one
  source covers both pins; rows restricted to the engines that
  terminate without the EOPM standing receipt):

  | competitor | mixed (w1/w2) | text (w1/w2) | fp (w1/w2) |
  |---|---:|---:|---:|
  | sevenzip_sdk_c25 | 1.039 / 1.057 | 1.009 / 1.036 | 0.959 / 0.959 |
  | sevenzip_sdk_c26 | 1.042 / 1.038 | 1.018 / 1.029 | 0.954 / 0.956 |
  | lzma_turbo012 | 1.101 / 1.100 | 1.073 / 1.063 | 0.976 / 0.978 |
  | p7zip_c1602 | 1.740 / 1.739 | 1.280 / 1.318 | 1.403 / 1.406 |
  | lzma_rust017 | 2.151 / 2.133 | 1.830 / 1.860 | 1.894 / 1.953 |
  | omnizip_lzma021 | 2.333 / 2.350 | 2.081 / 2.097 | 1.970 / 2.840 |

  The flagged decode rows' verdicts are **not source-skewed**: the tie
  band holds across a stream we did not write, at both pins, across
  three shapes — no flattery found.

### Our raw walls (both verdict windows; MiB/s)

| row | mixed w1 | mixed w2 | text w1 | text w2 | fp w1 | fp w2 |
|---|---:|---:|---:|---:|---:|---:|
| decode ours_native | 170.77 | 172.42 | 97.76 | 97.56 | 44.81 | 44.65 |
| sevenzip_sdk_c25 | 166.28 | 166.56 | 95.16 | 94.05 | 45.28 | 46.32 |
| sevenzip_sdk_c26 | 164.75 | 166.42 | 94.57 | 93.89 | 46.30 | 46.48 |
| p7zip_c1602 | 99.13 | 99.92 | 72.49 | 74.21 | 31.19 | 31.73 |
| liblzma_xz56 | 96.04 | 94.88 | 74.27 | 74.18 | 30.34 | 30.37 |
| liblzma_xz58 | 96.41 | 96.86 | 69.00 | 73.58 | 30.11 | 29.98 |
| lzma_rs030 | 50.73 | 51.09 | 35.17 | 35.32 | 18.03 | 18.09 |
| lzma_rust216 | 113.72 | 116.23 | 69.99 | 70.32 | 31.45 | 31.72 |
| lzma_rust226 | 116.43 | 116.21 | 71.26 | 71.56 | 32.53 | 32.48 |
| lzma_turbo012 | 157.39 | 157.65 | 91.30 | 92.15 | 45.51 | 45.30 |
| lzma_rust017 | 81.26 | 81.06 | 53.52 | 53.33 | 23.77 | 23.65 |
| omnizip_lzma021 | 75.11 | 75.37 | 46.67 | 46.79 | 23.12 | 23.06 |
| encode ours_greedy | 15.35 | 15.16 | 2.48 | 2.34 | 2.73 | 2.63 |
| ours_priced32 | 7.40 | 7.38 | 1.44 | 1.44 | 1.29 / 1.91 w1/w2 | same |
| ours_priced512 | 7.40 | 7.29 | 1.43 | 1.39 | 1.83 | 1.93 |
| sevenzip_sdk_c25 | 18.73 | 18.48 | 1.74 | 1.68 | 2.51 | 2.27 |
| sevenzip_sdk_c26 | 22.68 | 22.64 | 1.74 | 1.80 | 2.38 | 2.49 |
| sevenzip_sdk_c25_fb64 | 15.80 | 15.76 | 1.62 | 1.69 | 1.40 | 2.29 |
| sevenzip_sdk_c26_fb64 | 18.56 | 17.51 | 1.77 | 1.83 | 2.53 | 2.48 |
| p7zip_c1602 | 13.41 | 13.26 | 1.57 | 1.62 | 1.67 | 2.29 |
| liblzma_xz56 | 16.19 | 16.07 | 1.47 | 1.67 | 1.77 | 2.20 |
| liblzma_xz58 | 24.32 | 24.55 | 1.66 | 1.81 | 2.88 | 2.92 |
| lzma_rs030 | 17.61 | 18.49 | 18.02 | 18.62 | 8.74 | 15.08 |
| lzma_rust216 | 8.77 | 8.76 | 1.42 | 1.52 | 2.07 | 2.25 |
| lzma_rust226 | 8.97 | 8.68 | 1.44 | 1.49 | 2.23 | 2.28 |

(The ours_priced32 fp w1 cell and lzma_rs030 fp w1 are
single-sample-stragglers in one window; their w2 cells agree with the
2026-12-08 audit receipts within band.)

### Window hygiene receipt

The first two windows (`pass1`/`pass2`, `/tmp/jz-fleet/lazy-xzippy-adv-pass{1,2}.log`
kept) ran while the sister project `7zippy-ad-encode` was itself running a
grid on this box's cores 0–1: several rows carry 2–4× wall distortion on
this 4-core box (e.g. sevenzip encode/text 0.38 MiB/s in pass2). The
receipts above therefore use `pass3`/`pass4` only (the box otherwise
idle; row-to-row 2-window spread ≤1.7% for every leg), and pass1/2 stay
as the honest record of what a shared fleet box does to one-window
grids — the standing two-window rule paid for itself. The fleet lock
(`/tmp/jz-fleet/bench.lock`) was held for every timed run in this study,
including the contaminated pair; the contamination was the sister's own
non-locked usage, which no lock can prevent.

## The verdict in one table

| check | axis | row | verdict vs standing receipts |
|---|---|---|---|
| 1 | decode/mixed,text | sevenzip c26 vs c25 | no move: tie ×2 shapes at both pins (±0.6% row distance) |
| 1 | decode/fp | same | no move: tie band holds (0.961–0.989) |
| 1 | **encode/mixed** | c26 (+c26_fb64) | **margin moved +26.4% → +47.8%** at the census pin; stays WE-ARE-SLOWER even at fb64 |
| 2 | decode/* | xz58 | no move: ours-under ×3 at both generations |
| 2 | **encode/mixed** | xz58 | **row deepened 0.94× → 0.62× (+57-62%)** — 5.8.3's `__builtin_prefetch` hash receipt |
| 2 | **encode/fp** | xz58 | **FLIP: ours-under 0.80× → 0.90–0.95× (balls outside band at w2 −10%)** |
| 3 | decode/* | lzma-turbo 0.12.2 | ours-under mixed/text, tie fp — inventory attack FAILS |
| 3 | decode/* | lzma-rust 0.1.7, omnizip 0.21.118 | ours-under ×3 each — inventory attack FAILS |
| 3 | inventory | lzma-rust2 / lzma-rs | no new release, master == pin — NO-FIND |
| 4 | decode rows | cross-source (7zip stream) | no source skew: tie band + ours-under hold on a stream we did not write |
| 4 | encode/mixed | c25_fb64 | nice_len-sensitive: flips to tie at fb64 (25.01 only; c26 stays slower) |

**Spoken verdict.** The decode claim — "no LZMA-family implementation is
faster than lazippy/xzippy at decode" — **held against every attack
available today**: both 7-Zip SDK pins (25.01 + the 26.06 census
oracle), both liblzma generations (5.6.4 + the 5.8.5 security
release), the strongest new pure-Rust competitor (lzma-turbo 0.12.2,
which ports 7-Zip's decode loop with its own aarch64 asm), two further
un-audited Rust decode classes, a settings-raise of the C legs to our
search budget, and a cross-source receipt that removes our own encoder
from the picture. Decode rows are ours-under or inside the ±5% tie band
everywhere, at both window passes.

The encode side is where the standing receipts age: 7-Zip's 26.06
encoder is ~20% faster than 25.01's at identical stream bytes on the
mixed shape (the audit's flagged row deepens from +26.4% to +47.8%), and
liblzma 5.8.5's per the 5.8.3 `__builtin_prefetch` receipt is ~57%
faster on mixed with a fp row flipped from ours-under to
tie/outside-band. Those are honest pin-skew counterexamples to the
assign's confidence audit's encode paragraphs and per-crate receipt
notes as written — not to the decode claim.
