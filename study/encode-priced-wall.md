# Study(encode): the priced tier's wall against 7zz -mx5

Follow-up to the 2026-12-06 encode census (STATUS, "Encode census").
The re-census named the BT4 finder's "false-candidate cascade" as the
priced tier's wall: 1.61× of 7zz single-thread, at 0.983× of its size.
This session measured all four levers it listed. **The premise does not
hold:** the tree finder already walks 7-Zip's step count, and its cycles are
within 4–7% of the C finder on non-repetitive data. The remaining wall is
the **parser's cost per pricing event**. Byte-identical work took the
priced tier from **1.60× to 1.45×** of 7zz on Silesia. Sizes are identical
by construction (0.983×). Every tuning knob that buys more wall costs bytes.

Box: Neoverse-V1 aarch64, cores pinned. 7zz 25.01 `a -t7z -m0=lzma -md=1m
-mmt=1 -mx=5`. The C twin is 7-Zip's own `LzmaEnc.c`/`LzFind.c` at level
5, dict 1 MiB, one thread (`scripts/encode_census/build_twin.sh`). The event
counts on the twin come from a patched copy of those two files in /tmp,
never vendored. Slices are the first 2 MiB of each Silesia member.

## Verdicts

| lever | verdict | evidence |
|---|---|---|
| 1. hash-chain → tree cascade / depth-32 width / dedup | **measured NO-GO: already at 7-Zip's structure** | tree steps/B, ours vs twin: dickens **8.04 / 8.03**, sao **3.54 / 3.55**; xml 9.13 / 6.46 (nice 96 vs 32). Same cut (32) and same splice. No duplicate candidates: a binary-tree walk visits each node once. |
| 2. screen tails by a secondary hash | **does not apply** | in a binary tree every visited node's compare is what re-links it under the new root. Skipping one breaks the search-tree invariant: the false matches from the 12-06 aliasing bug are exactly what an unsound skip produces. |
| 3. SIMD screening across the candidate list | **does not apply; measured the nearest analogue NO-GO** | a BT walk has no candidate list. Each step is one dependent load. The analogue is software prefetch of both children's bytes and link pairs one step ahead: **+10–30% wall** (dickens 952 → 1051 ms, xml 513 → 663), reverted. |
| 4. price-table batching; churn vs walk | **named; batching measured NO-GO on the size gate** | table refresh is 12–60 Ir/B (dickens) of the parser's 1,159–1,257. The rest is per-candidate pricing (below). 7-Zip's cadence (match tables per 64 matches, rep-length per 64 reps, literals never count) cuts ~3% wall but grows Silesia **+0.021%** (0.9832× → 0.9834×; dickens +0.16%), so it did not ship. |

## Where the wall is (cycles per input byte, `perf record -e cycles:u`)

| 2 MiB slice | finder: main → new / twin | parse+emit: main → new / twin | total: main → new / twin |
|---|---|---|---|
| dickens | 851 → 829 / 796 | 447 → 389 / 198 | 1298 → 1219 / 995 |
| sao | 708 → 667 / 625 | 348 → 337 / 155 | 1055 → 1004 / 781 |
| xml | 356 → 362 / 283 | 394 → 291 / 67 | 750 → 653 / 349 |
| mr | 570 → 539 / 454 | 336 → 296 / 152 | 907 → 835 / 606 |

Instructions per input byte, using the `ir_class.sh` buckets. The finder
bucket matches `MatchFinder::*`, so it also holds the parser's rep probes
while those were out-of-line calls in `main`:

| slice | finder Ir/B main → new / twin | parse+price Ir/B main → new / twin |
|---|---|---|
| dickens | 1239 → 947 / 712 | 1257 → 1159 / 440 |
| sao | 807 → 736 / 565 | 1039 → 983 / 189 |
| xml | 1197 → 923 / 602 | 1402 → 1110 / 171 |
| mr | 1342 → 1005 / 714 | 1039 → 943 / 293 |

On the parser, the event counts (per input byte, ours / twin) show the
same work:

| event | dickens | sao | mr | xml |
|---|---|---|---|---|
| positions walked | 0.98 / 0.97 | 0.58 / 0.60 | 0.73 / 0.73 | 0.62 / 0.29 |
| normal lengths priced | 6.67 / 6.59 | 2.15 / 2.20 | 4.84 / 4.78 | 9.27 / 1.81 |
| rep lengths priced | 0.97 / 0.81 | 0.33 / 0.33 | 0.39 / 0.31 | 7.66 / 1.14 |
| literal + rep0 / match + lit + rep0 probes | 0.034 / 0.033 | 0.027 / 0.026 | 0.168 / 0.157 | 0.265 / 0.032 |
| literal-tree pricings | 0.98 → **0.44** / 0.35 | | 0.73 → 0.43 / 0.34 | |

So on dickens, sao and mr the parser does the same pricing work as 7-Zip's
`GetOptimum` at about **2× the cycles per event**. That is not instruction
count: hoisting the sweep's slices cut instructions with no wall change,
and so did compacting `Optimum` (56 → 40 B). On xml (and nci) every row runs
2–8× more events because nice 96 against 7-Zip's 32 makes the length
sweeps and the windows longer. That same nice is what buys xml 0.915× and
nci 0.829× of 7zz's size.

## What shipped (all byte-identical)

Checked three ways: all 12 Silesia priced streams `cmp`-equal to `main`'s;
all 82 `LAZIPPY_BYTES_ONLY` rows equal; and the 7zz `e -so` round trip.

- `mf.rs` tree walk over disjoint local borrows (`TreeWalk`). Link stores
  no longer force reloads of the window header. The walk's indexing is
  unchecked under two up-front asserts, and the prefix bound stays a
  `debug_assert`. Children are loaded once per node.
- 2/3-byte head probes compare up to nice only; the longest entry is still
  extended to its real reach afterwards.
- `rep_len` inlined. New `rep_len_capped` for the parser's probes (they only
  ever need ≤ nice). The 4-byte-chain compare is inlined too.
- `dist_slot` as a bit scan (`leading_zeros`). The shift cascade is kept as
  its test oracle over every distance below 2^21 plus the high edges.
- `Optimum` compacted (u32 window indices, hot fields first).
- The literal-tree prune: skip the eight-edge walk when the decision bit
  alone already prices the literal out of the next node (each edge ≥ 1
  unit). It is still priced lazily when the literal + rep0 recipe needs it.

## Tuning frontier (measured, not shipped: each one costs bytes)

| knob | Silesia size ×7zz | Silesia wall ×7zz | note |
|---|---|---|---|
| shipped (nice 96, depth 32) | **0.9832** | **1.45** | per-member table in STATUS |
| nice 64 | 0.9867 | 1.38* | |
| nice 48 | 0.9918 | 1.35* | |
| nice 32 (= 7zz's) | 0.9998 | 1.31* | mr still 1.72*, so nice alone does not close it |
| window fast-exit 64 (sweeps at 96) | xml +1.3%, nci +4.1% | xml −17%, nci −32% | |
| tree splice limit 32 (parser at 96) | xml +2.7%, nci +2.0% | ±2% | NO-GO both axes |
| 7-Zip price-batch cadence | +0.021% | ≈ −3% | NO-GO on the size gate |

\* sweep run on the pre-prune binary (1.48× at nice 96 there), so read
these as relative.

## Next (the honest remaining design)

The finder is done to parity. Closing the last ~1.45× → 1.0× needs the
parser's per-event cost halved. That is a rewrite of the window loop, not
a tweak:

1. **One fused per-position pass** over `opts` in 7-Zip's order (LIT,
   SHORT_REP, LIT:REP0, REP[:LIT:REP0], MATCH[:LIT:REP0]) with the state,
   reps and prices of `cur` held in registers. Ours splits it across
   `calc1_byte_prices` / `calc_long_rep_prices` / `calc_normal_match_prices`,
   each re-reading `opts[cur]` (and cloning it twice) and re-deriving
   `any_match`/`any_rep` prices through `Engine` accessors.
2. **Flat length-price tables** indexed `[pos_state * span + len]` with the
   rep row sharing the match row's layout, as 7-Zip's `prices[posState][]`
   does (ours is `Vec<Vec<u32>>`).
3. **Adaptive nice**: run nice 32 sweeps by default and raise to 96 only
   when the window's longest match hits 32 (the repetitive shapes, xml/nci,
   where 96 buys 8–17%). The size gate decides; prototype it against the
   per-member table.
