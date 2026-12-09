# lazippy STATUS

**Adversarial competitor hunt (2026-12-09):**
`study/adversarial-competitors.md` — the confidence audit re-run at the
pins it could not have been run against: 7-Zip 26.06 (the census oracle
pin), liblzma 5.8.5 (the 2026-12-03 security release), plus three
post-audit pure-Rust decode engines (lzma-turbo 0.12.2, lzma-rust 0.1.7,
omnizip-lzma 0.21.118), the C legs raised to our search budget (fb 64),
and cross-source decode (their stream, not ours). Decode claim holds
everywhere: tie vs 7-Zip's asm leg at both pins, ours-under against
liblzma generations (1.33–1.78×), lzma-turbo is ours-under on
mixed/text and tie on fp, all Rust classes ours-under. The encode rows
aged: 7-Zip 26.06 encodes mixed ~20% faster than 25.01 at identical
stream bytes (the flagged row deepens +26.4% → +47.8%) and liblzma
5.8.5 carries a +57% mixed and a fp-row flip (upstream's
`__builtin_prefetch` hash rows, absent in 5.6.4) — receipted with the
code-level mechanism and the noisy-window story (two-window rule held
only after a sole-tenant re-run).

**Confidence audit (2026-12-08):** `study/confidence-audit-lazippy.md` —
the audit GRID (decode + encode) against the 7-Zip 25.01 C SDK legs,
liblzma 5.6.4, p7zip 16.02, lzma-rs 0.3.0 and lzma-rust2 (0.16.5 + 0.26.0),
all vendored depth-1 under `external/` behind the bench-only `ffi-anchor`
feature. Verdicts: ours-under everywhere except 7-Zip's asm decode leg
(+6–14%) and the greedy tier vs 7zip-C/liblzma on the synthetic mixed
shape (+26.4%/+6.6%); slower rows carry code-level mechanisms, lever
lists and NO-GO receipts (or the census's own lever carry-forwards).

**Decode step-set adoption (2026-12-09, `perf/decode-xzippy-steps` +
`study/decode-stepset-medof4`):**
`study/decode-stepset-adoption.md` — xzippy's receipted decode step-set
(the engine's own pointer-cursor range decoder, zero-padded input with one
guard per symbol, hot symbol state in locals + prev in a register,
per-branch literal state updates + overwrite-prev, end-marker loop exit,
pointer cursor + block-copy tiers) ported into the raw `.lzma` decode
path. The audit's decode verdict rows move from `WE-ARE-SLOWER` vs
7-Zip 25.01's asm leg (+6–14% on all three shapes) to **ours-under, goal
band met**: med-of-4 time ratios ours/asm = mixed 0.964, text 0.974,
fp 1.006, geomean **0.981 ≤ 1.01** on all three shapes (four windows,
quiet-box W1/W3/W4 checked with `ps`; time ratios, throughput ratios do
NOT read as the verdict — see the receipt's convention note). Every other
competitor row stays ours-under in every window. Byte-identity green on
every decode row (`LAZIPPY_AUDIT_BYTES_ONLY` + all three feature states
of `cargo test` at 80/0 + release 80/0), clippy `-D warnings` and fmt
clean in all three feature states.

**Adversarial cross-arch round (2026-12-09):**
`study/adversarial-arch.md` — the family bands re-read on the GitHub
runners per-architecture (two census windows on x86_64 + M1, commit
`893beef` + the standing sibling pins): no x86_64 counterexample found
(all 12 decode lanes at-or-under oracle parity, worst member row +6.7%,
per-lane runner-noise-band median 1.1%); macos M1 datapoints carry
19–28% window-to-window bands and its window-1 `engine.wasm` 2.0–2.2×
rows do not repeat (informational, escalated). The v8-era x86 decode
rows (1.15–1.21×) are era-stale — the post-v28 rails flipped them
ours-under. Ships `.github/workflows/bench-notes.yml`
(dispatch-only, informational) + the `LAZIPPY_AUDIT_REPS` bench knob
so the runner GRID can be re-run at refs 5 in one click.

**Current focus:** native encode is the production path (`src/encode` routes to
`src/enc`; the lzma-rust2 wrapper remains only as a fallback for regimes the
native v1 explicitly rejects), 7zz-gated via `src/tests/oracle.rs`. Decode bench:
v1 native ~104 MiB/s vs lzma-rust2's ~116.5 MiB/s on the 2 MB bench sample —
the lzma-rust2 `decode_direct_bits` aarch64/x86_64 asm fast path is ported
(`optimization` feature, default on) and bit-exact, but that sample exercises
only 59 direct-bits calls per decode, so the remaining native-vs-wrapper gap is
engine-side (literal/match/dict inner loops), not range-coder direct bits.
Decode attribution (2026-12-01, `decode-attr` counters + whitebox taps,
`examples/decode_attr.rs`): the normal literal tree walk is 86% of all
range-coder bits on the bench sample (is_match decision 11%, everything else
<3%), and the identical tap costs 2.18 ns/hit inside the native walk vs
1.96 ns/hit in the reference wrapper's — a per-bit codegen texture delta,
not an equation or bookkeeping delta (the register-cursor out-write experiment
was rejected at 6.6-7.4 ms vs the 6.07 ms baseline, and window bookkeeping taps
sit at ~0.1-0.3 ns/hit in both engines).
Encode bench: superseded by the 2026-12-06 encode census below — production
greedy now runs at 0.50× of `7zz -mx5`'s Silesia wall (was 0.75×, with sao at
1.50×) at 1.084× its size (was 1.151×); the priced tier reaches 0.983× of
7zz's size at 1.45× its wall (2026-12-07; was 1.60×).

**Priced (optimal-parse) tier, 2026-12-01 (`feat/priced-parse`):** opt-in via
`with_optimal_parse(depth)` on the streaming encoder or
`enc::encode_lzma_raw_optimal(..., depth)` — the greedy default is unchanged.
A 2/3-byte hash-head candidate finder rides in `enc/mf.rs` (the greedy path's
bytes are unchanged) and the parser itself lives in `enc/priced.rs` (opts
window, live-model price caches in 1/16-bit units, back-trace with the rep0
literal stiches; rep rotations audited against the decode twin every push).
Cross-impl decode compatibility (lazippy + lzma-rust2 + `7zz e -so`) is
proven over all in-repo samples at depth 0/128/512 plus census-real slices
(`src/tests/census_proxy.rs`, `cargo test --release -- --ignored census_proxy`).
A/B vs the wrapper (lzma-rust2 Normal mode, preset 6) on 1-2 MiB slices with
lc/lp/pb = 3/0/2, dict 4 MiB:

| member | unpacked | greedy | priced@512 | wrapper | priced/wrapper |
|---|---|---|---|---|---|
| synth:text_repeat | 1 080 000 | 268 | 267 | 273 | 0.978 |
| synth:all_zero | 1 048 576 | 218 | 218 | 224 | 0.973 |
| synth:mixed_random | 1 048 576 | 397 544 | 383 829 | 383 681 | 1.000 |
| silesia/dickens (1 MiB slice) | 1 048 576 | 361 094 | 313 302 | 309 963 | 1.011 |
| squishy/markup.xml (1 MiB slice) | 1 048 576 | 260 593 | 228 814 | 228 557 | 1.001 |
| squishy/data.parquet (1 MiB slice) | 1 048 576 | 517 712 | 500 016 | 499 534 | 1.001 |
| squishy/access.log (2 MiB slice) | 2 097 152 | 175 863 | 140 750 | 144 716 | 0.973 |

Every member clears the ≤1.05× census bar (worst 1.011× on dickens), priced
parsing lands 3-20% smaller than the greedy tier, and wrapper parity is
cracked (below 1.0×) on the text/RLE shapes (access.log, text_repeat,
all_zero). Speed rows on the 2 MB bench sample: priced tier ~8.9 MiB/s vs
wrapper ~9.0 MiB/s (wall 1.013× wrapper, well inside a 1.15× ceiling) with
the greedy tier at ~11.2 MiB/s (1.27× the priced tier).

## Encode census, 2026-12-06 (`perf/encode-census`)

**Question:** why did the lzma lane encode at ~1.4× of 7zz's wall per member
and ~1.15× its size? **Answer: the match finder on both axes.** The 4-byte
hash head held 2^11 slots for a 1 MiB window, so chains mixed unrelated
prefixes; on `silesia/sao` the greedy walk took **53 chain steps per input
byte, 95% of them byte-0 rejects (hash-collision false candidates), 97% of
walks exhausting depth 96**. Separately, the opt-in priced tier was 8-16×
slower than 7zz because its hash-chain walk carried 87% of its instructions.

**Instruments** (all in-repo): `examples/encode_census.rs` (per-member
wall + size, median-of-N, `--priced`, `--write-lzma` for the 7zz round
trip); the `enc-attr` feature (`src/enc/attr.rs`: chain steps,
byte-0/prefix rejects, compare bytes, depth exhaustion, range-coder bits,
`shift_low` emits); `scripts/encode_census/` (`build_twin.sh` builds a C twin
of 7zz's LZMA encoder from 7-Zip 25.01's own `LzmaEnc.c`/`LzFind.c` at
level 5 / dict 1 MiB / 1 thread, whose sizes equal 7zz's archives minus the
122-byte 7z header; `census_7zz.sh`; `ir_class.sh` buckets
`perf record -e instructions:u` by symbol into matchfinder / parse+price /
emit+drive). Box: Neoverse-V1 aarch64, 4 cores, pinned with `taskset`;
7zz 25.01 arm64 `a -t7z -m0=lzma -md=1m -mmt=1 -mx=5`; ours `encode_7z(_, 1 MiB)`.

### Instruction rows (Ir per input byte, 2 MiB slices)

| encoder | dickens: MF / parse+price / emit = total | sao: MF / parse+price / emit = total |
|---|---|---|
| 7zz C twin (BT4 + optimal parse) | 708 / 441 / 72 = **1221** | 563 / 192 / 136 = **891** |
| ours greedy, before | 688 / — / 114 = 803 | 1799 / — / 154 = **1955** |
| ours greedy, after | 491 / — / 130 = 621 | 532 / — / 231 = 763 |
| ours priced, before (HC walk) | 8572 / 1153 / 108 = **9835** | 7623 / 984 / 157 = 8764 |
| ours priced, after (tree) | 1214 / 1293 / 98 = 2615 | 791 / 1073 / 174 = 2044 |

(Greedy decisions are inlined into the drive, so the greedy "emit" column
includes the decision rules. On the greedy tier Ir is not wall: the
dict-scaled head turns cheap cache-hot collision rejects into real, far
candidates, so dickens drops 23% in Ir but its wall rises — see below.)

Event rows (`enc-attr`, per input byte): greedy before — dickens 13.1 chain
steps (8.4 byte-0 rejects), sao 50.9 (48.4); greedy after — dickens 9.1
candidate steps with 0.70 full compares, sao 6.3 / 0.42; priced after —
8.0 / 3.5 tree steps. Range-coder bits and `shift_low` emits per byte move
by <10% across all rows: **the emit loop is not where any gap lives.**

### What landed

1. **Dict-scaled 4-byte hash head** (`mf.rs`, `1 << clamp(log2(window)-1,
   16, 24)` slots, 7-Zip's sizing class) + quick reject at the current best
   length + 8-byte-at-a-time compare. Pure win on the collision rows.
2. **Lazy greedy decisions** (`streaming.rs::greedy_decision`): one-step
   look-ahead, the shorter-but-128×-nearer pair trim, rep near-tie
   preference, dropping 3-byte matches ≥ 1024 back (swept 256 … never;
   1024 won). This is the non-optimal-mode rule set of the LZMA family,
   phrased over this crate's candidate lists. `CHAIN_DEPTH` 96 → 48 (swept
   96/48/24; 48 keeps every member under 7zz's wall).
3. **Binary-tree match finder for the priced tier** (`mf.rs::tree_walk`,
   opt-in via `with_optimal_parse`; default depth 32 = 7-Zip's `-mx5` cut).
   Two tree-soundness bugs were found and fixed before landing: (a) with a
   power-of-two dict the slot ring is exactly `dict` long, so a candidate
   exactly `dict` back aliased the inserting slot (false matches on
   `mozilla`/`mr`, caught by the 7zz round trip;
   `priced_tree_survives_exact_dict_distance` pins it); (b) chunked pushes
   inserted tree nodes with truncated compare limits (caught by the new
   `enc_smoke_fuzz`); the priced tier now holds back `WINDOW_CAP + 273`
   bytes mid-stream.

### Walls and sizes (Silesia, ms median-of-2; priced median-of-1)

7zz size = archive − 122 B header. Ratios are ours / 7zz.

| member | 7zz size | 7zz ms | greedy before: size (×) / ms (×) | **greedy after (production)** | priced@32 after (opt-in) |
|---|---|---|---|---|---|
| dickens | 2,972,582 | 3657 | 3,586,118 (1.206) / 1695 (0.46) | 3,408,962 (1.147) / 2602 (0.71) | 2,966,019 (0.998) / 5562 (1.52) |
| mozilla | 13,995,632 | 10556 | 16,083,637 (1.149) / 10602 (1.00) | 14,927,438 (1.067) / 4613 (0.44) | 13,928,767 (0.995) / 17481 (1.66) |
| mr | 2,776,280 | 1943 | 3,094,496 (1.115) / 1631 (0.84) | 2,993,012 (1.078) / 1145 (0.59) | 2,780,316 (1.001) / 3473 (1.79) |
| nci | 2,152,517 | 3723 | 2,477,857 (1.151) / 1575 (0.42) | 2,187,106 (1.016) / 963 (0.26) | 1,783,483 (0.829) / 12651 (3.40) |
| ooffice | 2,462,292 | 1624 | 2,842,795 (1.155) / 1491 (0.92) | 2,616,727 (1.063) / 949 (0.58) | 2,463,167 (1.000) / 2438 (1.50) |
| osdb | 2,939,351 | 2342 | 3,287,903 (1.119) / 2171 (0.93) | 3,183,090 (1.083) / 1229 (0.52) | 2,907,942 (0.989) / 3918 (1.67) |
| reymont | 1,392,027 | 2213 | 1,805,900 (1.297) / 976 (0.44) | 1,687,944 (1.213) / 755 (0.34) | 1,374,162 (0.987) / 3399 (1.54) |
| samba | 4,111,069 | 3459 | 4,729,952 (1.151) / 2887 (0.83) | 4,385,672 (1.067) / 1585 (0.46) | 4,023,347 (0.979) / 6089 (1.76) |
| sao | 4,437,782 | 2041 | 4,843,286 (1.091) / 3054 (**1.50**) | 4,834,550 (1.089) / 1851 (0.91) | 4,440,369 (1.001) / 3026 (1.48) |
| webster | 9,588,888 | 12098 | 11,314,702 (1.180) / 6083 (0.50) | 10,559,024 (1.101) / 5999 (0.50) | 9,321,030 (0.972) / 18696 (1.55) |
| x-ray | 4,491,798 | 2886 | 4,999,338 (1.113) / 2849 (0.99) | 4,883,557 (1.087) / 1919 (0.67) | 4,501,842 (1.002) / 3398 (1.18) |
| xml | 484,060 | 709 | 546,746 (1.130) / 303 (0.43) | 512,079 (1.058) / 158 (0.22) | 442,871 (0.915) / 1225 (1.73) |
| **total** | 51,804,278 | 47251 | 59,612,730 (**1.151**) / 35317 (0.75) | 56,179,161 (**1.084**) / 23769 (**0.50**) | 50,933,315 (**0.983**) / 81355 (1.72) |

Samples (ms median-of-3): `bench_sample` (the encode bench's sample,
671 072 B) greedy 133 193 → 133 159 B, ~35 → ~18 ms; 2 MiB dickens slice:
greedy 730 090 B / 344 ms → 698 743 B / 417 ms; priced 629 348 B / 14 575 ms
→ 617 149 B / 995 ms (14.6× faster, now below the twin's 617 909 B at 770 ms).

Size never grew vs before on any Silesia member or sample in the production
route. `LAZIPPY_BYTES_ONLY=1` gauge: greedy rows all smaller (mixed_5mib
1 846 357 → 1 809 101; dickens_5mib 1 836 189 → 1 740 006); every
dickens priced cell now passes its band (depth 16+, was 512 only); the one
growth is priced mixed_5mib +3 B (1 857 932 → 1 857 935, +0.0002%,
equal-length candidates picked from a different finder).

Greedy wall rises on the text members (dickens 0.46 → 0.71×, reymont flat)
because real candidates cost cache misses that collision rejects did not;
it stays under 7zz on every member, and the biomedical/binary members
(sao, x-ray, mozilla, osdb, ooffice) all got faster.

**Gates run:** `cargo test --release -- --include-ignored` with 7zz 25.01 on
PATH (81 passed, incl. the 7zz acceptance oracle and `census_proxy`; its
squishy/calgary rows skip — their downloads failed on this box); 7zz
`e -so` round trip of every Silesia member for both tiers (priced run with
debug assertions verifying every emitted match and every tree prefix
bound); `enc_smoke_fuzz` 4 000 seeded cases (both tiers, dict 4-64 KiB,
random push chunking) with debug assertions; clippy `-D warnings` with and
without `enc-attr`.

### Where the remaining gap lives (the design for the next session)

The production route is now faster than 7zz on every member but still
~8% bigger, because 7zz `-mx5` is an optimal parse and greedy is not. The
priced tier closes size (0.983×) but sits at 1.18-3.40× of 7zz's wall. The
instruction rows name it: **match finder 1.4-1.7× of the twin's Ir, parse +
price 2.9-5.6×**. So, in order:

1. **Parser instruction diet** (`priced.rs::next_symbol`, 1 073-1 293 Ir/B
   vs 192-441): rep-length sweeps and `calc_normal_match_prices` run for
   every length and every walked position; 7zz prunes by `numAvail` and
   skips rep sweeps once a longer rep is known, and refreshes price tables
   on counters, not per window. Bounds checks on the `opts` window are the
   other visible cost.
2. **`nice_len` 32 for the matched-settings route** (7zz `-mx5` uses 32;
   ours is 96). Measured on the tree finder: xml lands at 483 567 B (7zz
   484 060) in 710 ms (7zz 709); across dickens-2 MB/sao/x-ray/ooffice the
   wall falls 3-10% for ≤0.11% more bytes. xml pays +9% (nice 96 is what
   buys its 0.915×), so this is a per-shape trade, not a free win.
3. **Tree walk codegen** (1 214 vs 708 Ir/B): unchecked window/son indexing
   inside the walk, and a 16-bit pair-compare fast path before the full
   compare.
4. Then route `encode_7z` through the priced tier at matched settings once
   its wall is ≤ 7zz's on every member — not before (it would trade the
   wall axis for the size axis).

Also found: on `json_repeat` (a counter in a fixed template) the lazy
greedy tier beats the priced one (973 vs 1 103 B; 7zz: 2 582 B) — a priced
parser weakness on very short-period text, recorded in
`priced_parse_beats_greedy_where_it_can`.

## Priced-tier wall, 2026-12-07 (follow-up; study: `study/encode-priced-wall.md`)

**Result:** priced tier **1.60× → 1.45×** of 7zz's Silesia wall, with the
output **byte-identical** to `main` (size stays **0.983×** of 7zz). Every
member got faster (0.82–0.97× of `main`'s wall). It still sits above 7zz
on every member, so the both-axes rule is **not met yet**.

**What the levers measured.** The tree finder is not the wall.
- Its step count matches 7-Zip's BT4: tree steps/B, ours vs twin, are
  dickens 8.04 / 8.03 and sao 3.54 / 3.55.
- Its cycles are within 4–7% of the C finder on dickens and sao (829 vs
  796, 667 vs 625 cyc/B).
- Secondary-hash screening and SIMD screening do not apply to a binary-tree
  walk: there is no candidate list, and every compare re-links a node. The
  nearest analogue, child prefetch one step ahead, measured +10–30% and was
  reverted.

The wall is the **parser**, at ~2× the twin's cycles per pricing event
(parse+emit dickens 389 vs 198 cyc/B, sao 337 vs 155, mr 296 vs 152). Its
event counts match `GetOptimum`'s on dickens, sao and mr. On xml and nci
nice 96 multiplies them 2–8×, and that same nice buys those members'
0.915× / 0.829× sizes.

**Price-table churn vs walk:** table refresh is 12–60 Ir/B of the
parser's ~1,160 on dickens; the rest is per-candidate pricing. 7-Zip's
batching cadence (per 64 matches / 64 reps) saves ≈3% wall but grows
Silesia +0.021%, so it did not ship.

Instruction rows (Ir per input byte, 2 MiB slices, `main` → new / twin):
finder dickens 1239 → 947 / 712, sao 807 → 736 / 565, xml 1197 → 923 / 602,
mr 1342 → 1005 / 714; parse+price dickens 1257 → 1159 / 440, sao 1039 → 983
/ 189, xml 1402 → 1110 / 171, mr 1039 → 943 / 293.

**Shipped (byte-identical):**
- the tree walk over disjoint borrows with unchecked indexing (asserts up
  front, prefix bound kept as a `debug_assert`);
- head probes capped at nice;
- inlined and capped rep probes;
- bit-scan `dist_slot`, with the old cascade kept as its test oracle;
- `Optimum` compacted from 56 to 40 B;
- the literal-tree prune (0.98 → 0.44 literal pricings/B; the twin does
  0.35).

Walls (ms, median-of-2, interleaved per member on one pinned core; 7zz
size = archive − 122 B):

| member | 7zz size | 7zz ms | priced `main` ms (×7zz) | **priced new** ms (×7zz) | new/main | priced size (×7zz, identical before/after) | greedy size (×) / ms (×) |
|---|---|---|---|---|---|---|---|
| dickens | 2,972,582 | 4523 | 5656 (1.25) | 5397 (1.19) | 0.954 | 2,966,019 (0.998) | 3,408,962 (1.147) / 2856 (0.63) |
| mozilla | 13,995,632 | 11738 | 17696 (1.51) | 16214 (1.38) | 0.916 | 13,928,767 (0.995) | 14,927,438 (1.067) / 5482 (0.47) |
| mr | 2,776,280 | 2380 | 3477 (1.46) | 3142 (1.32) | 0.904 | 2,780,316 (1.001) | 2,993,012 (1.078) / 1232 (0.52) |
| nci | 2,152,517 | 3882 | 12728 (3.28) | 10411 (2.68) | 0.818 | 1,783,483 (0.829) | 2,187,106 (1.016) / 953 (0.25) |
| ooffice | 2,462,292 | 1825 | 2472 (1.35) | 2333 (1.28) | 0.944 | 2,463,167 (1.000) | 2,616,727 (1.063) / 1141 (0.63) |
| osdb | 2,939,351 | 2663 | 3982 (1.50) | 3658 (1.37) | 0.919 | 2,907,942 (0.989) | 3,183,090 (1.083) / 1394 (0.52) |
| reymont | 1,392,027 | 2484 | 3394 (1.37) | 3065 (1.23) | 0.903 | 1,374,162 (0.987) | 1,687,944 (1.213) / 875 (0.35) |
| samba | 4,111,069 | 3786 | 6226 (1.64) | 5573 (1.47) | 0.895 | 4,023,347 (0.979) | 4,385,672 (1.067) / 1731 (0.46) |
| sao | 4,437,782 | 2436 | 3127 (1.28) | 3017 (1.24) | 0.965 | 4,440,369 (1.001) | 4,834,550 (1.089) / 2063 (0.85) |
| webster | 9,588,888 | 12619 | 19141 (1.52) | 17532 (1.39) | 0.916 | 9,321,030 (0.972) | 10,559,024 (1.101) / 6833 (0.54) |
| x-ray | 4,491,798 | 2654 | 3546 (1.34) | 3443 (1.30) | 0.971 | 4,501,842 (1.002) | 4,883,557 (1.087) / 2245 (0.85) |
| xml | 484,060 | 632 | 1253 (1.98) | 1084 (1.72) | 0.865 | 442,871 (0.915) | 512,079 (1.058) / 169 (0.27) |
| **Silesia total** | 51,804,278 | 51622 | 82698 (1.60) | 74867 (1.45) | 0.905 | 50,933,315 (0.983) | 56,179,161 (1.084) / 26975 (0.52) |

**Gates:**
- All 12 priced Silesia streams are `cmp`-identical to `main`'s, and all
  round-trip through `7zz e -so`.
- `LAZIPPY_BYTES_ONLY=1`: all 82 rows are identical to `main`'s.
- `cargo test --release -- --include-ignored` with 7zz on PATH: 86 passed.
- `enc_smoke_fuzz`: 8,000 cases with debug assertions (tree prefix bound
  plus every emitted match verified).
- clippy `-D warnings` passes with and without `enc-attr`.

**Next:** a fused per-position parser pass with flat length-price tables,
then adaptive nice (32 by default, 96 when the window's longest reaches 32).
The study doc has the frontier table and the design.

## Priced parser fused, 2026-12-08 (follow-up; study: `study/parser-fusion-wall.md`)

**Result:** priced tier **1.45× → 1.41×** of 7zz's Silesia wall
(1.474× → 1.414× in the same interleaved window; `fused/main` 0.959), with
the output **byte-identical** to `main` (12/12 Silesia streams
`cmp`-equal; size stays **0.983×**). Both items of the prior study's
"Next" design landed; adaptive nice was prototyped behind
`LAZIPPY_ADAPTIVE_NICE`, measured **NO-GO at that shape** (+0.203% bytes
at 1.006× the fused wall — the sweeps cap at the candidates' natural
lengths anyway, and the drive's immediate early-outs, where the committed
nice-32 row found its wall, stay keyed to the full nice to protect the
repetitive members' 8–17% size edge), and left unshipped.

**Shipped (byte-identical):**
- `enc/priced.rs` length-price boards are flat `Vec<u32>` rows indexed
  `[pos_state * span + (len − 2)]` (7-Zip's `prices[posState][]` layout),
  replacing the per-pos-state `Vec<Vec<u32>>` tiers;
- the three per-class passes (`calc1_byte_prices`, `calc_long_rep_prices`,
  `calc_normal_match_prices`) fuse into one `price_position` — the walked
  position's cost/state/reps in registers instead of re-read (and cloned)
  per pass, the same `GetOptimum` decision sequence statement for
  statement so ties keep arriving identically.

Walls (ms, median-of-3 interleaved same-window runs; this box-day's 7zz
sum 68.6 s vs the 12-07 receipt's 51.6 — ratios within-window):

| member | main ms (×7zz) | **fused ms (×7zz)** | fused/main |
|---|---|---|---|
| dickens | 9,680 (1.28) | 8,279 (1.09) | 0.855 |
| mozilla | 20,435 (1.39) | 20,214 (1.38) | 0.989 |
| mr | 4,184 (1.36) | 4,103 (1.33) | 0.981 |
| nci | 13,328 (2.70) | 13,029 (2.64) | 0.978 |
| ooffice | 3,235 (1.38) | 3,062 (1.30) | 0.947 |
| osdb | 4,939 (1.38) | 4,752 (1.32) | 0.962 |
| reymont | 3,943 (1.20) | 3,904 (1.19) | 0.990 |
| samba | 8,168 (1.58) | 7,308 (1.41) | 0.895 |
| sao | 4,024 (1.33) | 4,100 (1.36) | 1.019 |
| webster | 23,070 (1.40) | 22,149 (1.34) | 0.960 |
| x-ray | 4,773 (1.34) | 4,783 (1.35) | 1.002 |
| xml | 1,374 (1.67) | 1,368 (1.66) | 0.996 |
| **Silesia total** | 101,153 (1.474) | **97,051 (1.414)** | 0.959 |

**Gates:** the 12 `cmp`-identical streams; `cargo test --release` 79/0;
`enc_smoke_fuzz` green; `cargo fmt` + `clippy --all-targets -D warnings`
clean both feature configs.

**Still above 7zz on every member** — the both-axes flip rule is **not
met**; the xzippy-side census rides exactly this landed shape.

| Piece | Status |
|---|---|
| range decoder | ✅ (native, src/range_coder/decoder.rs) |
| literal decoder | ✅ (native, engine.rs) |
| match decoder | ✅ (native, engine.rs) |
| dictionary | ✅ (ring window, decode/dict.rs) |
| range-coder encoder | ✅ (native, src/range_coder/encoder.rs) |
| header parsing | ✅ |
| encoder (native) | ✅ (`crate::enc` behind `crate::encode`); priced (optimal) parse tier opt-in via `with_optimal_parse`/`encode_lzma_raw_optimal` ✅ |
| encoder (wrapper) | 🟡 fallback only (lzma-rust2 backend, explicit-unsupported regimes) |
| decoder (wrapper) | ✅ (lzma-rust2 backend) |
| streaming | ✅ (streaming.rs: persistent window+state pushes; priced tier opt-in) |
| oracle (round-trip) | ✅ (+ 7zz encode-direction acceptance incl. the priced-tier stream, src/tests/oracle.rs) |
| decode bench | 🟡 (A/B vs rust2 wrapper in benches/decode.rs: native ~104 vs wrapper ~116.5 MiB/s; direct-bits asm landed bit-exact; 2026-12-01 attribution counters + taps in `src/decode/attr.rs` — literal walk is 86% of rc bits, codegen-texture delta ~10% per tapped bit, bookkeeping excluded by measurement) |
| encode bench | 🟡 (2026-12-06 encode census above: production greedy 0.50× of 7zz's Silesia wall at 1.084× size; priced tier 0.983× size at 1.72× wall; `examples/encode_census.rs` + `scripts/encode_census/`) |
| fuzz | 🟡 (encode: `src/tests/enc_smoke_fuzz.rs` seeded smoke fuzz, both tiers; decode fuzz lives in 7zippy's cargo-fuzz targets) |

**Phase 1 backend:** `lzma-rust2 v0.16` (pure-Rust LZMA encoder + decoder).
**Phase 2:** Replace with lazippy's own range-coder implementation.

Symbols: ⬜ not started, 🟡 in progress, ✅ done, ❌ blocked.
