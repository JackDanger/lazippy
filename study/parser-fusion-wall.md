# Study(enc): the priced parser fused — flat tables, one pass per position

Follow-up to [the priced-wall study](./encode-priced-wall.md), which named
the parser's cost per pricing event (~2× the C twin at equal event counts)
as the remaining wall after the finder reached parity. This session landed
the two byte-identical halves of that follow-up design, prototype-measured
the third, and moved the priced tier's Silesia wall from 1.45× to
**1.41×** of 7zz at the same bytes.

Box: Neoverse-V1 aarch64, 4 cores, vendor 7zz 25.01 `a -t7z -m0=lzma
-md=1m -mmt=1 -mx=5`. Base = `main` with lazippy#22 (`ca198ca`). Rows =
the 12 Silesia members at 1 MiB dict, priced tier at the default depth 32,
one thread, median of three interleaved same-window runs on a
verified-quiet box. This session's box ran 7zz ~33% slower in absolute
terms than the 12-07 receipt's box-day (68.6 s vs 51.6 s of Silesia);
every ratio below is within-window, and the `main` rows reproduce the
receipted 1.45× to within that drift.

## What shipped (byte-identical)

Checked over all 12 priced `.lzma` streams (13-byte header, props 93,
dict 1 MiB): `cmp`-identical to `main`'s on every member — 12/12 — so
sizes and every ratio below run on `main`'s exact output (50,933,315 B,
0.9832× of 7zz's Silesia size, unchanged).

1. **Flat length-price tables.** The two `Vec<Vec<u32>>` row boards
   (`match_len_prices` / `rep_len_prices`, one row per pos-state) become
   one flat `Vec<u32>` each, indexed
   `[pos_state * span + (len - MATCH_LEN_MIN)]` — the layout 7-Zip's
   `prices[posState][]` walks. One allocation per tier; the row base is a
   multiply already in a register.

2. **The fused per-position pass.** `calc1_byte_prices`,
   `calc_long_rep_prices` and `calc_normal_match_prices` were three passes
   over the same walked position, each re-deriving the position's cost,
   state and reps through fresh `opts[cur]` reads (and cloning the
   `Optimum` twice per position). Merged into
   [`OptimalParser::price_position`]: one pass in the reference
   `GetOptimum`'s order — the one-byte moves (literal, short rep), then
   the rep sweeps with their literal+rep0 recipes, then the fresh matches
   with theirs — with `cur`'s cost/state/reps carried in registers. The
   decision comparisons are preserved statement for statement: every
   `set1/set2/set3` carries the same values in the same arrival order, so
   ties resolve identically (the 12/12 identity above is the proof).

### Walls, Silesia, 1 m dict (median of 3 interleaved)

| member | 7zz ms | main ms | fused ms | fused/main |
|---|---:|---:|---:|---:|
| dickens | 7,589 | 9,680 | 8,279 | 0.855 |
| mozilla | 14,709 | 20,435 | 20,214 | 0.989 |
| mr | 3,086 | 4,184 | 4,103 | 0.981 |
| nci | 4,943 | 13,328 | 13,029 | 0.978 |
| ooffice | 2,347 | 3,235 | 3,062 | 0.947 |
| osdb | 3,592 | 4,939 | 4,752 | 0.962 |
| reymont | 3,285 | 3,943 | 3,904 | 0.990 |
| samba | 5,165 | 8,168 | 7,308 | 0.895 |
| sao | 3,017 | 4,024 | 4,100 | 1.019 |
| webster | 16,509 | 23,070 | 22,149 | 0.960 |
| x-ray | 3,549 | 4,773 | 4,783 | 1.002 |
| xml | 825 | 1,374 | 1,368 | 0.996 |
| **Silesia total** | 68,616 | 101,153 (1.474×) | **97,051 (1.414×)** | **0.959** |

The one regression (sao, +1.9%) is one member out of twelve inside the
session's window drift; the two largest wins (dickens, samba) carry the
whole improvement.

## Adaptive nice (measured prototype; NOT shipped)

The study's third item — sweep 32 by default, raise to 96 only when the
window's longest match hits 32 — is prototyped behind
`LAZIPPY_ADAPTIVE_NICE` (same binary, env-gated, off by default so the
shipped cause stays byte-identical). Measured over the same members and
window discipline:

| member | fixed (fused) ×7zz | adaptive ×7zz | adaptive/fixed | size delta vs fixed |
|---|---:|---:|---:|---:|
| dickens | 1.18 | 1.14 | 0.965 | +0.16% |
| mozilla | 1.37 | 1.38 | 1.008 | +0.23% |
| mr | 1.33 | 1.29 | 0.968 | −0.01% |
| nci | 2.65 | 2.66 | 1.001 | +1.02% |
| ooffice | 1.31 | 1.28 | 0.979 | +0.04% |
| osdb | 1.32 | 1.33 | 1.002 | +0.57% |
| reymont | 1.19 | 1.18 | 0.994 | +0.06% |
| samba | 1.44 | 1.43 | 0.992 | +0.24% |
| sao | 1.27 | 1.27 | 1.002 | ±0.00% |
| webster | 1.37 | 1.43 | 1.048 | +0.18% |
| x-ray | 1.35 | 1.30 | 0.963 | ±0.00% |
| xml | 1.66 | 1.66 | 0.998 | +0.72% |
| **Silesia total** | **1.436×** / 0.9832× | **1.444×** / 0.9852× | **1.006** | **+0.203%** |

**Decision: NO-GO at this shape, not shipped.** It gives up +0.203%
bytes (0.9832 → 0.9852 of 7zz) and still runs 1.006× the fused wall. The
reason sits in the measurement itself: the price sweeps already stop at
the candidates' natural lengths, the finder's walks are depth-capped, and
the *drive's* immediate early-outs — which is where the committed
nice-32-everywhere row found its wall (its ≥32 match ends the position
outright) — stay keyed to the full nice length in this shape, because
there is the one place the repetitive members' 8–17% size edge lives.
Raising the sweeps but not the drive buys neither axis.

## The honest residue

- The parser still spends roughly 1.5–2× the C twin's cycles per pricing
  event on the repetitive members; the fused pass removed the per-event
  overhead (the cloned state, the re-derived price chains, the row-table
  indirection), not the per-event count. Halving what remains is another
  window-loop rewrite (7-Zip price-batch cadence measured NO-GO on the
  size gate in the prior study).
- Mixed-precision trees: the adaptive-nice prototype splices 32-precision
  nodes next to 96-precision ones (insertions carry the window's own
  cap). Candidates stay byte-verified end to end (no false matches; the
  smoke fuzz and the full test suite stay green), and since the shape is
  NO-GO the mixture never ships.
- The price rows stay sized to the parse's full `nice_len` span even when
  a window sweeps 32; the refresh rewrites rows that no window consults.
  Bounding the refresh to the swept span repeats the 7-Zip cadence
  experiment's +0.021% Silesia cost, so it is left alone.
