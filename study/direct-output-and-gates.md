# Study(decode): output-backed window + the rep-gate fan-out

Follow-up to `decode-fanout-walk.md` §7: that receipt named levers 2 and 3.
This session built both.

| lever | verdict | wall (aarch64, median-of-7, vs `main` = the fan-out walks) |
|---|---|---|
| **A. decode straight into the output** (§7 lever 2) | **IMPLEMENTED AND SHIPPED** (default path) | `.lzma` **1.061×** geomean (36 streams), raw LZMA2 **1.087×** (36), 2 MiB criterion sample **+20.5%**, `7zippy t` lzma folders **1.100×** (12 full members) |
| **B. rep-chain gate fan-out** (§7 lever 3) | **measured NO-GO**, reverted | 0.997× / 0.998× geomean (two runs); x-ray, the rep-heavy member it targets, **0.991×** both runs |

Against 7zz (raw `.lzma`, process overhead subtracted), the per-stream
gap goes from geomean **1.136×** (0.98–1.31) to **1.071×** (0.90–1.20).
This branch now beats 7zz on 7 of 36 streams: access.log at all three
sizes, monorepo.tar at 0.5 and 2 MiB, and xml at 2 and 8 MiB.
End to end, `7zippy t` on 7zz-built lzma archives goes from 1.25× to
**1.14×** of 7zz. The owner's rule is still not met: literal-heavy members
(movie/photo/mozilla 1.13–1.18×) and x-ray (1.13–1.16×) remain.

## A. The output-backed window

### Shape

Every decode entry point of this crate keeps the whole output in memory
(`decode`, `decode_7z`, `decode_lzma2`). Before this change, each one
still decoded through the fixed ring `Dict`. Each literal was written to
the ring and then pushed to `out`. Each match was copied inside the ring
(`copy_within` in wrap-sized pieces) and then flushed to `out`. On top of
that the ring paid the wrap bookkeeping (`pos == size`, `full.min(size)`,
`start`) on every write, and the ring buffer itself was an allocation of
the full dictionary size.

The engine walks are now generic over a crate-internal `Window` trait
(`get_byte`, `push_literal`, `repeat`, `out_len`, `ensure_room`). There are
two shapes:

- `RingWindow { dict, out }` is the old path, unchanged. The public `Dict`
  API and `Engine::decode_exact(rc, dict, out, n)` keep it. It is the
  `ring-window` A/B feature and the differential test's reference.
- `FlatWindow { out, base, size }` makes the output **the dictionary's
  backing store**. A match reads `out[len - 1 - dist]` and copies inside
  `out`; every byte is written once. `base` is the output offset of the
  last dictionary reset (LZMA2 `0x01`/`0xE0..` chunks). The readable
  window is `min(len - base, size)`, the same `full` the ring tracks, so
  distance validation (`dist >= full` is an error, with the same message)
  and the zero reads before the window's first byte are identical.
  Ring-aliased reads at `dist >= size` are unreachable: every distance
  the engine reads was validated by a `repeat` first.

Of the two shapes the ask offered, "output as the dict's backing store"
is the right one for these callers. The ring only earns its keep when the
output streams out of memory, which no lazippy entry point does (xzippy's
engine keeps using `Dict` directly).

### The write path (where the wall came from)

| variant | 8 MiB geomean vs the ring, same tree | note |
|---|---|---|
| flat v1: `Vec::push` + `extend_from_within` | 1.052× | movie/photo −1.2%: capacity check + length round-trip on every literal |
| **flat v2: room-reserved cursor** | **1.060×** | **shipped** |
| v2 + cached last byte (ring-style `last_byte` field) | 1.051× | reverted: the extra store per write costs more than the `out[len-1]` load saves |

v2: `ensure_room()` at every symbol boundary keeps `SYMBOL_ROOM = 273 +
16` bytes of spare capacity, one predicted compare with a cold `reserve`.
One LZMA symbol writes at most 273 bytes, so literals and matches then
write unchecked. A short non-overlapping match (`len <= 16`,
`dist >= 15`) is one 16-byte block copy into the room. Overlapping
(`dist + 1 < len`, RLE-style) matches copy forward byte by byte. Sized
callers reserve `n + SYMBOL_ROOM` up front, so the last symbols never
reallocate the whole output.

Cost: pure-literal members (movie/photo, ~99% normal literals) read
0.989–0.997× on raw streams. The ring's two stores per literal were never
the bottleneck there; the literal walk is. End to end they still gain
(+2.6% / +3.2% on `7zippy t` full members), which this receipt attributes,
unmeasured, to the dropped dictionary-size ring allocation and flush.

### Walls: raw `.lzma` through `lazippy::decode::decode` (MiB/s)

`main` here is the merged fan-out walks (#19, plus #20's encoder,
which doesn't touch decode). "A/B ring-window" is this branch built
with `--features ring-window`. 7zz: `7zz e -so` minus its measured
3.09 ms process overhead (at 0.5 MiB the overhead dominates and that
cell is noisy).

| stream | main | this PR | A/B ring-window | 7zz (ovh-corr) | PR/main | PR/ring | 7zz/main | 7zz/PR |
|---|---|---|---|---|---|---|---|---|
| access.log.2048.lzma | 370.1 | 403.8 | 370.0 | 362.6 | 1.091 | 1.091 | 0.980 | 0.898 |
| access.log.512.lzma | 330.4 | 359.1 | 330.5 | 339.4 | 1.087 | 1.087 | 1.027 | 0.945 |
| access.log.8192.lzma | 389.7 | 422.8 | 390.8 | 403.6 | 1.085 | 1.082 | 1.036 | 0.955 |
| aozora.txt.2048.lzma | 119.5 | 131.6 | 120.4 | 133.7 | 1.101 | 1.093 | 1.119 | 1.016 |
| aozora.txt.512.lzma | 102.6 | 113.2 | 103.5 | 115.9 | 1.103 | 1.094 | 1.130 | 1.024 |
| aozora.txt.8192.lzma | 127.9 | 141.1 | 129.0 | 148.2 | 1.103 | 1.094 | 1.159 | 1.050 |
| data.csv.2048.lzma | 211.0 | 228.4 | 211.5 | 236.1 | 1.082 | 1.080 | 1.119 | 1.034 |
| data.csv.512.lzma | 204.7 | 219.7 | 204.9 | 231.8 | 1.073 | 1.072 | 1.132 | 1.055 |
| data.csv.8192.lzma | 225.3 | 243.4 | 226.0 | 260.3 | 1.080 | 1.077 | 1.155 | 1.069 |
| data.sqlite.2048.lzma | 106.7 | 114.1 | 107.0 | 121.6 | 1.069 | 1.066 | 1.140 | 1.066 |
| data.sqlite.512.lzma | 124.4 | 131.5 | 124.6 | 141.6 | 1.057 | 1.055 | 1.138 | 1.077 |
| data.sqlite.8192.lzma | 95.7 | 102.7 | 95.8 | 112.8 | 1.073 | 1.072 | 1.178 | 1.098 |
| ecoli.fastq.2048.lzma | 162.8 | 172.6 | 163.4 | 181.1 | 1.060 | 1.056 | 1.113 | 1.049 |
| ecoli.fastq.512.lzma | 154.3 | 165.1 | 154.6 | 173.2 | 1.070 | 1.068 | 1.122 | 1.049 |
| ecoli.fastq.8192.lzma | 166.3 | 174.2 | 166.9 | 190.8 | 1.048 | 1.044 | 1.147 | 1.095 |
| monorepo.tar.2048.lzma | 185.0 | 202.6 | 186.9 | 199.4 | 1.095 | 1.084 | 1.078 | 0.984 |
| monorepo.tar.512.lzma | 160.7 | 175.6 | 162.1 | 160.6 | 1.093 | 1.083 | 0.999 | 0.915 |
| monorepo.tar.8192.lzma | 195.4 | 212.7 | 197.1 | 218.2 | 1.089 | 1.079 | 1.117 | 1.026 |
| movie.mp4.2048.lzma | 35.7 | 35.5 | 35.8 | 41.4 | 0.994 | 0.992 | 1.159 | 1.165 |
| movie.mp4.512.lzma | 35.7 | 35.6 | 35.9 | 40.4 | 0.997 | 0.992 | 1.133 | 1.136 |
| movie.mp4.8192.lzma | 35.7 | 35.6 | 35.8 | 42.1 | 0.997 | 0.994 | 1.179 | 1.183 |
| mozilla.2048.lzma | 46.6 | 46.7 | 46.8 | 53.9 | 1.002 | 0.998 | 1.156 | 1.154 |
| mozilla.512.lzma | 49.8 | 50.0 | 50.0 | 56.7 | 1.004 | 1.000 | 1.139 | 1.134 |
| mozilla.8192.lzma | 61.7 | 63.0 | 61.9 | 72.8 | 1.021 | 1.018 | 1.180 | 1.155 |
| photo.jpg.2048.lzma | 35.8 | 35.4 | 36.0 | 41.6 | 0.989 | 0.983 | 1.161 | 1.174 |
| photo.jpg.512.lzma | 36.5 | 36.4 | 36.6 | 41.8 | 0.997 | 0.995 | 1.146 | 1.149 |
| photo.jpg.8192.lzma | 35.7 | 35.6 | 35.9 | 41.9 | 0.997 | 0.992 | 1.174 | 1.178 |
| tool.bin.2048.lzma | 78.1 | 82.4 | 78.1 | 89.1 | 1.055 | 1.055 | 1.141 | 1.081 |
| tool.bin.512.lzma | 74.7 | 79.5 | 74.8 | 84.8 | 1.064 | 1.063 | 1.135 | 1.066 |
| tool.bin.8192.lzma | 88.5 | 93.4 | 88.7 | 103.0 | 1.055 | 1.053 | 1.163 | 1.102 |
| x-ray.2048.lzma | 42.0 | 46.5 | 42.1 | 53.0 | 1.107 | 1.105 | 1.262 | 1.140 |
| x-ray.512.lzma | 39.1 | 43.8 | 39.2 | 49.6 | 1.120 | 1.117 | 1.268 | 1.132 |
| x-ray.8192.lzma | 41.6 | 46.2 | 41.6 | 53.5 | 1.111 | 1.111 | 1.286 | 1.158 |
| xml.2048.lzma | 251.7 | 271.0 | 252.8 | 267.6 | 1.077 | 1.072 | 1.063 | 0.987 |
| xml.512.lzma | 662.0 | 726.2 | 662.4 | 869.5 | 1.097 | 1.096 | 1.313 | 1.197 |
| xml.8192.lzma | 314.2 | 337.7 | 315.3 | 326.7 | 1.075 | 1.071 | 1.040 | 0.967 |
| **geomean (36)** | | | | | **1.061** (0.989–1.120) | 1.057 | 1.136 (0.98–1.31) | **1.071** (0.90–1.20) |

### Walls: raw LZMA2 through `lazippy::decode::lzma2::decode_lzma2`

| stream | main | this PR | A/B ring-window | rust2 | PR/main | PR/ring |
|---|---|---|---|---|---|---|
| access.log.2048.lzma2raw | 368.7 | 410.0 | 368.9 | 328.8 | 1.112 | 1.111 |
| access.log.512.lzma2raw | 330.0 | 369.2 | 330.7 | 296.4 | 1.119 | 1.116 |
| access.log.8192.lzma2raw | 389.7 | 433.6 | 390.8 | 344.2 | 1.113 | 1.110 |
| aozora.txt.2048.lzma2raw | 120.1 | 135.2 | 119.8 | 107.3 | 1.126 | 1.129 |
| aozora.txt.512.lzma2raw | 102.8 | 116.0 | 102.4 | 94.3 | 1.128 | 1.133 |
| aozora.txt.8192.lzma2raw | 128.4 | 144.1 | 128.3 | 114.7 | 1.122 | 1.123 |
| data.csv.2048.lzma2raw | 211.3 | 234.5 | 211.6 | 190.1 | 1.110 | 1.108 |
| data.csv.512.lzma2raw | 204.3 | 226.5 | 204.8 | 183.9 | 1.109 | 1.106 |
| data.csv.8192.lzma2raw | 225.1 | 249.7 | 225.7 | 202.9 | 1.109 | 1.106 |
| data.sqlite.2048.lzma2raw | 106.7 | 117.8 | 106.9 | 94.9 | 1.104 | 1.102 |
| data.sqlite.512.lzma2raw | 124.2 | 135.9 | 124.5 | 112.2 | 1.094 | 1.092 |
| data.sqlite.8192.lzma2raw | 95.6 | 105.9 | 95.7 | 85.2 | 1.108 | 1.107 |
| ecoli.fastq.2048.lzma2raw | 163.0 | 177.3 | 162.9 | 142.8 | 1.088 | 1.088 |
| ecoli.fastq.512.lzma2raw | 153.9 | 169.2 | 154.0 | 137.5 | 1.099 | 1.099 |
| ecoli.fastq.8192.lzma2raw | 166.0 | 178.9 | 166.2 | 143.7 | 1.078 | 1.076 |
| monorepo.tar.2048.lzma2raw | 186.4 | 208.0 | 185.8 | 168.7 | 1.116 | 1.119 |
| monorepo.tar.512.lzma2raw | 161.0 | 180.3 | 161.2 | 147.7 | 1.120 | 1.118 |
| monorepo.tar.8192.lzma2raw | 196.3 | 217.7 | 196.1 | 176.8 | 1.109 | 1.110 |
| movie.mp4.2048.lzma2raw | 133.0 | 134.4 | 133.7 | 108.1 | 1.011 | 1.005 |
| movie.mp4.512.lzma2raw | 37.6 | 37.9 | 37.8 | 30.6 | 1.008 | 1.003 |
| movie.mp4.8192.lzma2raw | 217.4 | 219.7 | 218.3 | 176.9 | 1.011 | 1.006 |
| mozilla.2048.lzma2raw | 48.4 | 48.9 | 48.5 | 39.7 | 1.010 | 1.008 |
| mozilla.512.lzma2raw | 59.2 | 60.1 | 59.4 | 48.6 | 1.015 | 1.012 |
| mozilla.8192.lzma2raw | 62.3 | 64.7 | 62.6 | 52.6 | 1.039 | 1.034 |
| photo.jpg.2048.lzma2raw | 35.7 | 36.1 | 35.9 | 29.1 | 1.011 | 1.006 |
| photo.jpg.512.lzma2raw | 36.4 | 36.7 | 36.5 | 29.6 | 1.008 | 1.005 |
| photo.jpg.8192.lzma2raw | 35.6 | 35.9 | 35.7 | 29.1 | 1.008 | 1.006 |
| tool.bin.2048.lzma2raw | 77.9 | 85.2 | 78.1 | 69.9 | 1.094 | 1.091 |
| tool.bin.512.lzma2raw | 74.4 | 81.7 | 74.7 | 67.0 | 1.098 | 1.094 |
| tool.bin.8192.lzma2raw | 88.2 | 96.3 | 88.5 | 78.4 | 1.092 | 1.088 |
| x-ray.2048.lzma2raw | 42.0 | 48.1 | 42.2 | 38.4 | 1.145 | 1.140 |
| x-ray.512.lzma2raw | 39.1 | 45.2 | 39.3 | 36.2 | 1.156 | 1.150 |
| x-ray.8192.lzma2raw | 41.6 | 47.7 | 41.8 | 38.0 | 1.147 | 1.141 |
| xml.2048.lzma2raw | 252.6 | 278.4 | 252.1 | 224.4 | 1.102 | 1.104 |
| xml.512.lzma2raw | 658.6 | 751.2 | 659.5 | 595.5 | 1.141 | 1.139 |
| xml.8192.lzma2raw | 314.7 | 345.7 | 314.5 | 278.9 | 1.099 | 1.099 |
| **geomean (36)** | | | | | **1.087** (1.008–1.156) | 1.085 |

### End to end: `7zippy t` on 7zz-built lzma archives (full members, `-m0=lzma -md=1m -mmt=1`, median-of-5)

7zippy at its current `main`, built twice in a scratch family tree
(`scripts/checkout_siblings.sh` layout under /tmp, fat LTO): once against
lazippy `main`, once against this branch. 7zippy's lzma coder calls
`lazippy::decode::decode_7z`, which now takes the flat window. LZMA2
folders are left out: they still run lazippier's own engine
(`decode-fanout-walk.md`, disposition).

| archive | 7zippy t main (ms) | 7zippy t this PR (ms) | 7zz t (ms) | PR/main speedup | main/7zz | PR/7zz |
|---|---|---|---|---|---|---|
| access.log.lzma.7z | 84.4 | 75.1 | 69.0 | 1.123 | 1.22× | 1.09× |
| aozora.txt.lzma.7z | 98.6 | 87.8 | 79.7 | 1.123 | 1.24× | 1.10× |
| data.csv.lzma.7z | 136.9 | 122.9 | 105.6 | 1.113 | 1.30× | 1.16× |
| data.sqlite.lzma.7z | 433.1 | 389.5 | 345.2 | 1.112 | 1.25× | 1.13× |
| ecoli.fastq.lzma.7z | 167.6 | 152.1 | 130.1 | 1.102 | 1.29× | 1.17× |
| monorepo.tar.lzma.7z | 275.5 | 247.5 | 219.1 | 1.113 | 1.26× | 1.13× |
| movie.mp4.lzma.7z | 364.8 | 355.4 | 295.3 | 1.026 | 1.24× | 1.20× |
| mozilla.lzma.7z | 581.1 | 529.5 | 455.4 | 1.097 | 1.28× | 1.16× |
| photo.jpg.lzma.7z | 185.9 | 180.2 | 151.6 | 1.032 | 1.23× | 1.19× |
| tool.bin.lzma.7z | 657.5 | 596.9 | 515.7 | 1.102 | 1.27× | 1.16× |
| x-ray.lzma.7z | 208.2 | 179.8 | 155.0 | 1.158 | 1.34× | 1.16× |
| xml.lzma.7z | 22.9 | 20.7 | 19.8 | 1.108 | 1.15× | 1.04× |
| **geomean (12)** | | | | **1.100** | 1.25× | 1.14× |

### criterion `benches/decode.rs` (2 MiB sample)

| | main | this PR |
|---|---|---|
| `native_7z_2mb` | 146.5 MiB/s | **176.5 MiB/s** (+20.5%) |
| `rust2_wrapper_2mb` | 145.8 MiB/s | 145.7 MiB/s |

The sample is short-match text plus noise, the shape where the ring's
per-match flush bookkeeping weighed most.

## B. The rep-chain gate fan-out: NO-GO

### What was built

The decision gates after `is_match` form one real two-child probability
tree, the rep chain. After `is_rep0[state]`, the next decision reads
`is_rep0_long[state][pos_state]` (bit 0) or `is_rep1[state]` (bit 1). A
`RangeDecoder::decode_bit_gate2(sel, slot0, slot1)` loaded both slots,
selected the probability *value* with the first bit (`cmp`+`csel` asm on
aarch64, `test`+`cmovne` on x86_64, the fan-out ordering), decoded the
second bit branch-free, stored both slots back so no store address
depended on the bit, and then branched once on the 2-bit outcome.
Bit-identical by construction, with the same `attr` and `spec_attr` events.

The other gates are not probability trees. `is_match`'s children are a
literal walk and the rep gate, two different code paths, and
`is_rep2` has one predecessor. A value select has nothing to fan out
there; only a branch can choose between code paths.

### Measured

| 8 MiB row | run 1 | run 2 |
|---|---|---|
| geomean (12) | 0.997× | 0.998× |
| x-ray (rep-heavy: 33 rep/short-rep symbols per 64 B) | 0.991× | 0.991× |
| data.sqlite | 0.991× | 0.991× |
| data.csv | 0.993× | 0.993× |
| best member | 1.002× (monorepo) | 1.004× (aozora) |

### Why it lost

The branch it removed (`if rep0_bit == 0`) is mostly predicted. Under a
correct prediction the CPU already issues the right slot's load ahead,
which is the same overlap the fan-out buys, except that prediction gets
it without a select on the chain. Going branch-free added a `csel` and a
second store, and still left a branch, on the 2-bit outcome, right
after. A mispredict there costs what the removed one did. The tree
walks paid because their child *index* was data-dependent arithmetic
with no branch to predict. A gate's successor is a control-flow choice,
and the predictor already fans those out. The patch is not kept; this
receipt is the record.

## Gates run (this branch)

- **Window differential test** (`src/tests/window_shapes.rs`, new):
  every input decodes through `RingWindow` and `FlatWindow` and must
  produce the same bytes, or the same error message.
  - 48 valid `.lzma` bodies at 4 props sets (lc/lp/pb incl. lc=8,
    lp=2), lengths 0–80 KB, with 4 KiB and 64 KiB dictionaries. The ring
    wraps hundreds of times and matches reach the window edge. 24
    corrupted / truncated / wrong-declared-size variants of each.
  - 4,000 garbage bodies at random declared sizes.
  - 24 raw LZMA2 streams from the reference writer: two streams
    concatenated for a mid-stream dictionary reset, 8 KiB independent
    chunks for repeated resets, incompressible tails for uncompressed
    chunks, plus 16 corruptions each.
  - Mutation checks: dropping the `min(size)` window cap fails it, and so
    does dropping the zero read before the reset base.
- The previous PR's fan-out differential test still passes (the walks are
  untouched).
- `cargo test --release -- --include-ignored` with 7zz on PATH: 85/85.
  `--no-default-features`, `single-bit-chain` and `ring-window` each
  78 + 7 ignored; `decode-attr,spec-attr` 92 + 7.
- Byte-exact on all 72 measured streams vs lzma-rust2 **and** the
  originals (asserted by `msd_wall` before timing).
- `decode_attr` counters byte-identical between the flat and
  `ring-window` builds (bench sample, x-ray / aozora / movie / xml
  streams). They also match `main` on the bench sample and the previous
  receipt's hashes on the member streams. The ring's overlapping copy
  counts a `get_byte` per byte; the flat window bumps the same counter
  for parity.
- `LAZIPPY_BYTES_ONLY=1 cargo bench --bench encode_native`: identical
  to `main` (the encoder is untouched).
- Fuzz (cargo-fuzz, nightly, ASAN, 7zippy's committed corpora, family
  tree wired to this branch): `fuzz_lzma_stream` 10,592 runs (249 s) /
  `fuzz_lzma2_chunks` 762,536 / `fuzz_decode_chain` 3,921, no findings.
- clippy `--all-targets` clean on default, `ring-window`,
  `single-bit-chain` and `decode-attr,spec-attr`; rustfmt clean; x86_64
  `cargo check` clean (x86_64 perf is still unmeasured, as before).

## API

No public signature changed. `Dict`, `Engine::decode_exact` /
`decode_to_marker` (ring) and every `decode*` function keep their
signatures and results. New items are crate-internal: `Window`,
`RingWindow`, `FlatWindow`, `SYMBOL_ROOM`, and the `ring-window` feature
(off by default). Memory: sized decodes no longer allocate a
dictionary-sized ring next to the output.

## What is left vs 7zz

1. **Literal-heavy members** (movie/photo/mozilla at 1.13–1.18×, ~99%
   normal literals): per-bit chain plus per-symbol overhead. Neither the
   window nor the gates touch them.
2. **x-ray** (1.13–1.16×): the rep decision mispredicts. Lever B shows
   that branch-free selection is not the answer. A different symbol-type
   prediction shape would be (unmeasured).
3. **lazippier's LZMA2 engine** still doesn't ride either receipt's
   walks or this window. That is a sibling ask.
