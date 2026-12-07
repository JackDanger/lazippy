# Study(decode): child fan-out tree walks — the first decoder-structure change that moved the wall

**Disposition: IMPLEMENTED AND SHIPPED** (this branch, default path), on
the crate's own decode API (`decode`, `decode_7z`, `decode_lzma2`).
**+11.7% geomean** decode wall vs `main` over 36 raw `.lzma` streams and
**+11.7%** over 36 raw LZMA2 streams (12 census members × 0.5/2/8 MiB;
+7.8% … +16.7% per stream, no stream regresses). The criterion 2 MiB
sample goes 128.6 → 145.3 MiB/s (+13.0%) and now ties the lzma-rust2
wrapper (145.7), which `main` trailed by 12%. The per-member gap to 7zz
on raw streams narrows from **1.10–1.45× (geomean 1.275×)** to
**1.00–1.28× (geomean 1.142×)**. **The owner's rule is not met yet**: 7zz is
still faster on 35 of 36 streams. §7 names the residual and the next
levers.

Two scoping facts for the family:

- **7zippy's LZMA2 folders do not ride this engine.** `7zippy t` on
  `-m0=lzma2` archives goes through lazippier (xzippy)'s own forked
  engine (`lazippier/src/decode/engine.rs`), which calls this crate's
  public `RangeDecoder::decode_bit` once per bit, so those CLI rows are
  unchanged (0.999×). The walks are now public on `RangeDecoder`, so a
  lazippier-only follow-up can adopt them.
- **x86_64 perf is not measured.** The x86_64 select is `cmp`+`cmovae`
  asm (compiles with `--target x86_64-unknown-linux-gnu`; the emitted
  asm was checked). No x86 host was available, so the runner-cell census
  is that gate.

## 1. Why this is not receipt #10's family

Receipts #8/#10–#13 priced **speculative** multi-bit decode: guess K bits
against a frozen row, verify, roll back on divergence. The gain scales
with E[K], and the measured E[K] (≈2.1) missed the ≈4 bar. The design
here has **no speculation and no rollback**. Each bit's arithmetic is
exactly the reference's. What changes is *which work sits on the per-bit
dependency chain*, and that applies to every bit, so E[K] doesn't
enter.

The single-bit chain (`decode_bit` per tree level) serializes, per bit:

`compare(code, bound) → bit → node = 2·node + bit → load P[node] → (range >> 11) · P → compare …`

The probability load (4–5 cycles L1) waits on the bit just decoded. Both
children's addresses (`2s`, `2s+1`) depend only on the *current* node,
so the fan-out walk loads **both** child probabilities before the current
bit resolves, and the bit **selects the loaded value**:

`range → (range >> 11) · p → compare → csel(p1, p0)` (the load is off the chain)

This is the "range-decoder bit-tree fan-out over 2 symbols without
re-entering per-bit probability updates on the chain" shape. It is not
the 256-entry per-state table: an adaptive model changes every row on
every walk, so a table would need re-deriving per walk. Receipt #11
measured position-major/run tables as massless, and nothing here needs
one.

**Correctness strategy (named first, as the ask required):** bit-for-bit
identity by construction. Same normalize-before-bit order, same
`bound`, same probability update, same byte pulls. The discarded loads
read padding or unrelated in-bounds slots and are never used. Gated by a
differential test (§5).

## 2. The compiler fights it — the load-bearing detail

Written as `p = if bit { p1 } else { p0 }`, LLVM folds "load both, select
the value" back into "select the *address*, load once" (`csel x17, …;
ldrh w15, [x17]`), which puts the load back on the chain. Measured:
the plain form keeps ~⅓ of the gain (movie.mp4 +4.6% vs +15%).
`select_loaded` pins the value select: `cmp`+`csel` asm on aarch64,
`cmp`+`cmovae` on x86_64, a plain `if` elsewhere (no-`optimization`
builds).

## 3. Design, as shipped (`src/range_coder/decoder.rs`, `src/decode/engine.rs`)

| walk | shape | where |
|---|---|---|
| normal literal (8 bits) | both children loaded per level; fully unrolled; row padded `[u16; 0x400]` so last-level loads stay in bounds | `decode_literal_fanout` |
| matched literal | **two phases**: while bits agree with the match byte, both successors are known from `sym` + match byte (`0x100 + next_mbit + 2s + mbit` / `2s + !mbit`), and the phase exit is a predicted branch at the disagreement; then the normal fan-out tail from that level | `decode_matched_literal_fanout` |
| length low/mid/high, dist slot, align | generic `decode_tree_fanout::<N, REVERSE>`; last-level child indices wrap `& (N-1)` | engine call sites |
| distance footers (slots 4–13) | `decode_reverse_fanout_at` over `dist_special` padded 124 → 256 | engine call site |
| coder state | `decode_exact` / `decode_to_marker` walk a frame-local copy of the `RangeDecoder`, so `range`/`code`/`pos` stay in registers across symbols instead of a store→load forward at every walk boundary (+1.7% geomean on its own) | `Engine::decode_exact` |

The pre-change walks stay compiled behind the `single-bit-chain` feature
(off by default), the A/B instrument. API: only additions (the four walks
are `pub` on `RangeDecoder`). No signature changed; `Dict` is untouched.

### Iterations measured on the way (8 MiB rows, median-of-5; all NO-GO except where marked)

| variant | result | verdict |
|---|---|---|
| normal-literal fan-out, plain `if` select | movie +4.6%, text ±0 | LLVM undid it (§2) |
| + `csel` asm select | movie/photo +15%, mozilla +10%, text +0.2–2% | **kept** |
| matched fan-out with `offset` carried as a selected value | x-ray +0.0% | index chain (csel → 4 ops → load) longer than the arithmetic chain |
| matched with off-chain `V_b` constants + `agree` mask | x-ray +2.4% | superseded |
| matched with grandchild lookahead (4 indices/level) | x-ray **0.93×**, text −2–4% | ~60 instr/bit: issue-bound, not chain-bound |
| matched two-phase (agree phase + normal tail) | x-ray +8.4%, sqlite +6% | **kept** (fully inlined; out-of-line tail: geomean 1.053 vs 1.058) |
| branch-free post-normalize (both candidates normalized, bit selects) | movie **0.81×**, text 0.96–0.99× | the predicted branch is cheaper than 2 extra chain ops |
| asm-opaque mask select (`p0 ^ ((p0^p1) & m)`) instead of `csel` | 0.988× of the chain | the and/xor tail lengthens the chain |
| fan-out on length/slot/align trees | geomean 1.058 → 1.089 | **kept** |
| fan-out on distance footers | 1.089 → 1.092 | **kept** |
| frame-local coder | +1.7% geomean | **kept** |

## 4. Reproduced walls (Neoverse-V2 class, 4 CPU, this box; median-of-7)

Staging: 7-Zip 25.01 arm64 (ASM build) from 7-zip.org, the same release
pin `scripts/install_7zz.sh` uses, installed under /tmp (7zippy checkout
untouched). `make corpora` → silesia + squishy staged; enwik8 fails its
checksum (skipped, as expected); calgary's upstream URL 404s (skipped).
Streams: `xz --format=lzma --lzma1=preset=6,dict=1MiB` (7zz cannot
*create* `.lzma`) and `xz --format=raw --lzma2=preset=6,dict=1MiB` over
0.5/2/8 MiB prefixes. Instrument: `examples/msd_wall.rs` (new; asserts
lazippy == lzma-rust2 == original on every stream before timing). 7zz
column: `7zz e -so` wall minus its measured 2.77 ms process overhead.

### 4a. Raw `.lzma` through `lazippy::decode::decode` (MiB/s of output)

| stream | main | fan-out (this PR) | A/B single-bit-chain | rust2 | 7zz (ovh-corr) | PR/main | 7zz/main | 7zz/PR |
|---|---|---|---|---|---|---|---|---|
| access.log.2048.lzma | 338.9 | 370.2 | 342.1 | 327.2 | 384.9 | 1.092 | 1.136 | 1.040 |
| access.log.512.lzma | 300.4 | 330.7 | 303.7 | 293.3 | 357.0 | 1.101 | 1.188 | 1.079 |
| access.log.8192.lzma | 358.6 | 392.3 | 361.8 | 343.0 | 404.0 | 1.094 | 1.127 | 1.030 |
| aozora.txt.2048.lzma | 110.1 | 120.4 | 111.2 | 106.8 | 137.6 | 1.094 | 1.250 | 1.143 |
| aozora.txt.512.lzma | 94.3 | 103.3 | 95.4 | 93.1 | 119.7 | 1.095 | 1.269 | 1.158 |
| aozora.txt.8192.lzma | 118.1 | 129.0 | 119.3 | 113.7 | 148.2 | 1.092 | 1.255 | 1.149 |
| data.csv.2048.lzma | 196.4 | 212.0 | 200.2 | 190.8 | 243.2 | 1.079 | 1.238 | 1.147 |
| data.csv.512.lzma | 189.5 | 205.2 | 193.1 | 185.0 | 236.7 | 1.083 | 1.249 | 1.154 |
| data.csv.8192.lzma | 209.8 | 226.1 | 213.5 | 203.8 | 261.0 | 1.078 | 1.244 | 1.154 |
| data.sqlite.2048.lzma | 95.8 | 107.0 | 98.2 | 95.2 | 122.7 | 1.117 | 1.281 | 1.147 |
| data.sqlite.512.lzma | 112.8 | 124.7 | 115.1 | 112.3 | 145.8 | 1.105 | 1.292 | 1.169 |
| data.sqlite.8192.lzma | 86.2 | 95.8 | 88.5 | 85.6 | 112.6 | 1.111 | 1.307 | 1.176 |
| ecoli.fastq.2048.lzma | 147.2 | 163.6 | 149.6 | 141.5 | 186.1 | 1.111 | 1.264 | 1.137 |
| ecoli.fastq.512.lzma | 139.1 | 154.9 | 141.4 | 135.5 | 180.0 | 1.114 | 1.294 | 1.162 |
| ecoli.fastq.8192.lzma | 150.1 | 167.0 | 152.9 | 143.2 | 191.1 | 1.113 | 1.273 | 1.145 |
| monorepo.tar.2048.lzma | 171.7 | 186.5 | 173.5 | 167.9 | 200.4 | 1.086 | 1.167 | 1.074 |
| monorepo.tar.512.lzma | 148.8 | 161.7 | 150.1 | 147.1 | 184.1 | 1.087 | 1.237 | 1.138 |
| monorepo.tar.8192.lzma | 180.8 | 196.8 | 182.8 | 175.7 | 218.1 | 1.088 | 1.206 | 1.108 |
| movie.mp4.2048.lzma | 30.6 | 35.7 | 31.2 | 29.0 | 41.4 | 1.167 | 1.354 | 1.161 |
| movie.mp4.512.lzma | 30.7 | 35.7 | 31.2 | 29.1 | 41.0 | 1.163 | 1.335 | 1.148 |
| movie.mp4.8192.lzma | 30.6 | 35.7 | 31.2 | 29.1 | 42.3 | 1.167 | 1.383 | 1.185 |
| mozilla.2048.lzma | 40.2 | 46.7 | 41.0 | 38.2 | 53.7 | 1.162 | 1.336 | 1.150 |
| mozilla.512.lzma | 43.0 | 49.9 | 43.8 | 41.0 | 57.6 | 1.160 | 1.340 | 1.155 |
| mozilla.8192.lzma | 53.9 | 61.8 | 55.0 | 52.0 | 72.9 | 1.147 | 1.352 | 1.179 |
| photo.jpg.2048.lzma | 30.8 | 35.9 | 31.4 | 29.3 | 41.7 | 1.166 | 1.353 | 1.161 |
| photo.jpg.512.lzma | 31.3 | 36.5 | 31.9 | 29.8 | 42.3 | 1.166 | 1.352 | 1.160 |
| photo.jpg.8192.lzma | 30.7 | 35.8 | 31.3 | 29.2 | 42.3 | 1.166 | 1.377 | 1.181 |
| tool.bin.2048.lzma | 71.2 | 78.3 | 72.6 | 70.0 | 89.3 | 1.100 | 1.255 | 1.141 |
| tool.bin.512.lzma | 67.7 | 74.8 | 69.3 | 67.2 | 85.6 | 1.105 | 1.265 | 1.145 |
| tool.bin.8192.lzma | 80.7 | 88.7 | 82.6 | 79.2 | 103.0 | 1.099 | 1.277 | 1.162 |
| x-ray.2048.lzma | 37.4 | 42.2 | 38.3 | 38.4 | 52.9 | 1.128 | 1.415 | 1.254 |
| x-ray.512.lzma | 34.7 | 39.3 | 35.7 | 36.1 | 50.2 | 1.133 | 1.447 | 1.278 |
| x-ray.8192.lzma | 36.9 | 41.8 | 38.0 | 37.9 | 53.7 | 1.133 | 1.455 | 1.284 |
| xml.2048.lzma | 229.5 | 253.0 | 233.0 | 222.5 | 268.5 | 1.102 | 1.170 | 1.061 |
| xml.512.lzma | 603.3 | 664.5 | 609.7 | 591.9 | 662.1 | 1.101 | 1.097 | 0.996 |
| xml.8192.lzma | 285.5 | 315.2 | 289.5 | 277.2 | 334.1 | 1.104 | 1.170 | 1.060 |
| **geomean (36)** | | | | | | **1.117** | 1.275 (1.10–1.45) | 1.142 (1.00–1.28) |

"A/B single-bit-chain" is this branch built with `--features
single-bit-chain`: the old walks plus the frame-local coder. It isolates
the fan-out's share (≈ +9.5%) from the coder-locality share (≈ +1.7%).

### 4b. Raw LZMA2 through `lazippy::decode::lzma2::decode_lzma2`

| stream | main | this PR | rust2 | PR/main |
|---|---|---|---|---|
| access.log.2048.lzma2raw | 335.4 | 368.8 | 328.9 | 1.100 |
| access.log.512.lzma2raw | 298.4 | 328.8 | 296.8 | 1.102 |
| access.log.8192.lzma2raw | 356.4 | 391.7 | 345.6 | 1.099 |
| aozora.txt.2048.lzma2raw | 110.3 | 120.6 | 108.3 | 1.093 |
| aozora.txt.512.lzma2raw | 94.0 | 103.1 | 94.2 | 1.097 |
| aozora.txt.8192.lzma2raw | 117.9 | 129.0 | 115.0 | 1.094 |
| data.csv.2048.lzma2raw | 195.0 | 211.5 | 190.0 | 1.085 |
| data.csv.512.lzma2raw | 187.8 | 204.6 | 184.0 | 1.089 |
| data.csv.8192.lzma2raw | 207.5 | 225.7 | 203.2 | 1.088 |
| data.sqlite.2048.lzma2raw | 95.1 | 106.7 | 95.1 | 1.122 |
| data.sqlite.512.lzma2raw | 112.2 | 124.2 | 112.2 | 1.107 |
| data.sqlite.8192.lzma2raw | 85.6 | 95.7 | 85.0 | 1.118 |
| ecoli.fastq.2048.lzma2raw | 146.4 | 163.1 | 143.1 | 1.114 |
| ecoli.fastq.512.lzma2raw | 137.9 | 154.3 | 137.3 | 1.119 |
| ecoli.fastq.8192.lzma2raw | 149.3 | 166.4 | 144.4 | 1.115 |
| monorepo.tar.2048.lzma2raw | 171.7 | 186.5 | 169.1 | 1.086 |
| monorepo.tar.512.lzma2raw | 148.1 | 161.1 | 148.1 | 1.088 |
| monorepo.tar.8192.lzma2raw | 180.7 | 196.4 | 177.3 | 1.087 |
| movie.mp4.2048.lzma2raw | 115.2 | 133.6 | 108.2 | 1.160 |
| movie.mp4.512.lzma2raw | 32.5 | 37.8 | 30.6 | 1.163 |
| movie.mp4.8192.lzma2raw | 188.1 | 217.7 | 176.9 | 1.157 |
| mozilla.2048.lzma2raw | 42.0 | 48.4 | 39.7 | 1.152 |
| mozilla.512.lzma2raw | 51.4 | 59.2 | 48.7 | 1.152 |
| mozilla.8192.lzma2raw | 54.7 | 62.4 | 52.6 | 1.141 |
| photo.jpg.2048.lzma2raw | 31.0 | 35.8 | 29.2 | 1.155 |
| photo.jpg.512.lzma2raw | 31.5 | 36.5 | 29.6 | 1.159 |
| photo.jpg.8192.lzma2raw | 30.8 | 35.7 | 29.1 | 1.159 |
| tool.bin.2048.lzma2raw | 70.9 | 77.9 | 70.0 | 1.099 |
| tool.bin.512.lzma2raw | 67.3 | 74.5 | 67.1 | 1.107 |
| tool.bin.8192.lzma2raw | 80.4 | 88.3 | 79.2 | 1.098 |
| x-ray.2048.lzma2raw | 37.2 | 42.1 | 38.5 | 1.132 |
| x-ray.512.lzma2raw | 34.4 | 39.3 | 36.1 | 1.142 |
| x-ray.8192.lzma2raw | 36.8 | 41.8 | 38.1 | 1.136 |
| xml.2048.lzma2raw | 228.8 | 252.4 | 224.7 | 1.103 |
| xml.512.lzma2raw | 598.6 | 659.2 | 598.5 | 1.101 |
| xml.8192.lzma2raw | 284.9 | 314.7 | 278.3 | 1.105 |
| **geomean (36)** | | | | **1.117** (1.085–1.163) |

### 4c. End to end: `7zippy t` on 7zz-built archives (full members, `-md=1m -mmt=1`, median-of-5)

7zippy at its current `main`, built twice in a scratch family tree
(`scripts/checkout_siblings.sh` layout under /tmp, fat LTO): once with
lazippy `main`, once with this branch. `t` includes CRC32 verification.

| archive | 7zippy t main (ms) | 7zippy t this PR (ms) | 7zz t (ms) | PR/main speedup | main/7zz | PR/7zz |
|---|---|---|---|---|---|---|
| access.log.lzma.7z | 89.5 | 83.8 | 68.7 | 1.068 | 1.30× | 1.22× |
| access.log.lzma2.7z | 94.5 | 94.9 | 69.1 | 0.996 | 1.37× | 1.37× |
| aozora.txt.lzma.7z | 104.7 | 98.0 | 79.4 | 1.068 | 1.32× | 1.23× |
| aozora.txt.lzma2.7z | 111.0 | 111.3 | 80.1 | 0.998 | 1.39× | 1.39× |
| data.csv.lzma.7z | 143.5 | 135.6 | 105.5 | 1.059 | 1.36× | 1.28× |
| data.csv.lzma2.7z | 150.6 | 151.5 | 105.8 | 0.994 | 1.42× | 1.43× |
| data.sqlite.lzma.7z | 467.6 | 430.7 | 345.2 | 1.086 | 1.35× | 1.25× |
| data.sqlite.lzma2.7z | 491.4 | 491.7 | 345.8 | 0.999 | 1.42× | 1.42× |
| ecoli.fastq.lzma.7z | 178.7 | 166.8 | 130.2 | 1.071 | 1.37× | 1.28× |
| ecoli.fastq.lzma2.7z | 186.9 | 188.1 | 130.7 | 0.994 | 1.43× | 1.44× |
| monorepo.tar.lzma.7z | 291.8 | 273.1 | 218.6 | 1.068 | 1.33× | 1.25× |
| monorepo.tar.lzma2.7z | 308.9 | 308.0 | 219.1 | 1.003 | 1.41× | 1.41× |
| movie.mp4.lzma.7z | 414.2 | 364.7 | 295.3 | 1.136 | 1.40× | 1.24× |
| movie.mp4.lzma2.7z | 124.9 | 124.8 | 83.8 | 1.001 | 1.49× | 1.49× |
| mozilla.lzma.7z | 625.5 | 579.7 | 454.1 | 1.079 | 1.38× | 1.28× |
| mozilla.lzma2.7z | 653.6 | 650.9 | 453.9 | 1.004 | 1.44× | 1.43× |
| photo.jpg.lzma.7z | 209.9 | 185.1 | 150.8 | 1.134 | 1.39× | 1.23× |
| photo.jpg.lzma2.7z | 220.8 | 221.1 | 152.1 | 0.999 | 1.45× | 1.45× |
| tool.bin.lzma.7z | 702.2 | 654.8 | 514.9 | 1.072 | 1.36× | 1.27× |
| tool.bin.lzma2.7z | 733.7 | 730.1 | 514.3 | 1.005 | 1.43× | 1.42× |
| x-ray.lzma.7z | 226.1 | 206.9 | 154.1 | 1.093 | 1.47× | 1.34× |
| x-ray.lzma2.7z | 231.6 | 231.2 | 155.0 | 1.001 | 1.49× | 1.49× |
| xml.lzma.7z | 23.5 | 22.2 | 19.1 | 1.056 | 1.23× | 1.16× |
| xml.lzma2.7z | 24.5 | 24.6 | 19.4 | 0.996 | 1.26× | 1.27× |
| **geomean, lzma (12)** | | | | **1.082** | 1.35× | 1.25× |
| **geomean, lzma2 (12)** | | | | 0.999 | 1.42× | 1.42× |

The LZMA folder rows move by +8.2% geomean (1.35× → 1.25× of 7zz). The
LZMA2 rows don't move, because that route runs lazippier's engine (see
the disposition).

### 4d. criterion `benches/decode.rs` (2 MiB sample)

| | main | this PR |
|---|---|---|
| `native_7z_2mb` | 128.6 MiB/s | **145.3 MiB/s** (+13.0%) |
| `rust2_wrapper_2mb` | 145.8 MiB/s | 145.7 MiB/s |

## 5. Gates run (this branch)

- **Differential walk test** (`range_coder::decoder::tests::fanout_walks_match_single_bit_chain`):
  20,000 random cases. Each fan-out walk (normal, matched with a random
  match byte, 3/4/6/8-bit forward + reverse trees, all ten footer
  slots) runs against the single-bit reference from random coder states
  over random streams, including streams running past their end into
  the zero padding. Symbol, `range`, `code`, `pos` and every
  probability slot must match. Mutation check: pointing the matched
  walk's disagree-child at the wrong node fails it.
- `cargo test --release -- --include-ignored` with 7zz on PATH: 80/80
  (oracle fixtures, 7zz-accepts-our-encode, census-proxy A/B over the
  staged corpora). Also run `--no-default-features` (74 + 6 ignored),
  `--features single-bit-chain` (74 + 6), `--features
  decode-attr,spec-attr` (88 + 6): all green.
- Byte-exact on all 72 measured streams vs lzma-rust2 **and** the
  original bytes (asserted by `msd_wall` before timing).
- `decode_attr` counters byte-identical between fan-out and
  `single-bit-chain` builds (bench sample + x-ray/aozora/movie streams;
  `decode_attr` now also takes a `.lzma` path).
- `LAZIPPY_BYTES_ONLY=1 cargo bench --bench encode_native`: 82 rows,
  identical between the two builds.
- Fuzz (cargo-fuzz, nightly, ASAN, 7zippy's committed corpora, family
  tree wired to this branch): `fuzz_lzma_stream` 16,815 runs /
  `fuzz_lzma2_chunks` 362,138 / `fuzz_decode_chain` 3,661, 120 s each,
  no findings.
- clippy `--all-targets` clean on default, `single-bit-chain`, and
  `decode-attr,spec-attr`; rustfmt clean; x86_64 `cargo check` clean.

## 6. Emit (aarch64, normal literal level, from `--emit asm`)

```
lsr   w17, w16, #11        ; range >> 11
bfi   x12, x13, #1, #2     ; node = 2s + bit (feeds the *next* loads only)
mul   w17, w17, w15        ; bound
add   x13, x8, x12, lsl #2
ldrh  w0, [x13]            ; P[2s]   — issued alongside the mul
ldrh  w2, [x13, #2]        ; P[2s+1]
cmp   w14, w17
csel  w16, w16, w17, hs    ; range'
...
csel  w14, w2, w0, hs      ; p' = selected *value*
cbnz  w3, …                ; normalize (predicted)
```

## 7. Residual classification and the next levers

The residual vs 7zz on raw streams is 1.00–1.28× (geomean 1.142×), and
7zz still wins on literal-heavy members (movie/photo 1.16–1.19×, x-ray
1.25–1.28×). The arithmetic chain per bit is now `lsr → mul → cmp →
csel → (predicted normalize)` ≈ 6 cycles. On movie.mp4 we measure about
8 cycles per range-coder bit against 7zz's ≈7 (at an assumed ~2.8 GHz;
no PMU access on this box, `perf_event_paranoid = 4`), so the remaining cost is
per-symbol overhead and mispredicts, not the tree walk. Named levers,
none built here:

1. **lazippier adopts the walks** (sibling ask, lazippier-only): its
   LZMA2 engine is what 7zippy's lzma2 folders run, and it gains nothing
   from this PR until it calls `decode_literal_fanout` & co. and walks a
   frame-local coder. Expected: the same ≈ +11% on those rows.
2. **Ring-free dictionary for sized decodes** (built: `direct-output-and-gates.md`, shipped, +6.1% `.lzma` / +8.7% LZMA2 / +10.0% `7zippy t`): `Dict` writes every
   byte twice (ring + `out`). For `decode_exact` the output *is* the
   window. Copying matches inside `out` removes a store per byte and the
   ring math. That matters most where match bytes dominate (aozora 63/64
   output bytes come from matches). `Dict` is public API, so this needs
   an internal fast path, not a change to the type.
3. **Per-symbol decision chain** (`is_match` → `is_rep*`; the rep-gate fan-out was built and measured NO-GO in `direct-output-and-gates.md`): single-bit
   decisions with data-dependent branches. x-ray (17 rep + 16 short-rep
   symbols per 64 B) is the worst row. The fan-out has nothing to select
   there, because branch prediction already fans out the predicted
   path. A branch-light state-machine shape is the candidate.
4. **x86_64 measurement** of the `cmovae` select on the runner cells.
