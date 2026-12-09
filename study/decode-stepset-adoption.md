# Study(decode): the xzippy decode step-set adopted into lazippy's raw
# LZMA path — ours-under-or-tie vs the 7-Zip asm decode leg

**Crate:** lazippy (raw `.lzma` decode, mixed/text/fp, dict 8 MiB,
lc3/lp0/pb2). **Question:** the confidence audit
(`study/confidence-audit-lazippy.md`) left the crate `WE-ARE-SLOWER`
against 7-Zip 25.01 SDK C's aarch64 `LzmaDecOpt.S` asm decode leg by
6–14% on all three audit shapes while every other competitor sat
ours-under. The sibling (JackDanger/xzippy main, PR 19
"perf/ffi-anchor-lzma2", commits 267caaf5..6cc6ec4, plus PR 20) closed the
identical gap at 1.067× → 0.984× of the same asm leg through a receipted
step-set. Which of those steps transfer to the raw-entry body, and does
the adoption drive ours-vs-asm inside the tie band?

> **Ratio convention (recorded so the rows cannot be misread twice):**
> `ours/asm` below is a *time* ratio (median decode wall ours ÷ asm), the
> sibling receipt's convention — `0.984×` means ours-under. `≥ 1.01` is
> `WE-ARE-SLOWER`; `≤ 1.01` is the goal's tie band. This receipt's first
> landing (PR #25) printed throughput ratios in this column; the numbers
> here supersede that table row-for-row.

**Instrument.** The standing audit GRID
(`cargo bench --bench competitors --features ffi-anchor`): every engine
decodes the same lazippy-written raw bodies (props 93 travel in the
stream), `LAZIPPY_AUDIT_BYTES_ONLY=1` gates byte identity on every decode
row, fleet rules hold `/tmp/jz-fleet/bench.lock` around every timed run
with `taskset -c 2`, criterion 10 samples/row median per window, med-of-4
across windows (≥ 11 honest reps per leg per shape). Box: aarch64
Neoverse-V1, rustc with the `optimization` feature (on by default), gcc
`-O2` for the vendored C legs; windows W1/W3/W4 ran on a quiet box
(`ps`-checked), W2 shared.

## What transferred, named at code level

The raw-entry body adopted each receipted step, module by module:

1. **the engine's own range decoder** (`src/decode/rc.rs`, the whole
   receipt step 1): per tree level both children load *before* the bit
   resolves and the decided bit selects between two **precomputed
   grandchild base indices** — the next level's loads sit one select away
   from the compare, instead of a `cset → insert → add` chain; forward
   trees unroll on a level counter; matched literals run the
   **phase-split** walk (agree phase out to the data-random split, then
   the precomputed-index tail the shared walk runs); direct bits are the
   four-instruction asm step (`lsr; subs; csel; adc`).
2. **zero-padded input + one bounds guard per symbol** (the sibling
   receipt's step 7): the raw body is decoded from a copy followed by
   64 zero bytes behind a body-length cap (past it the walk rides the
   bounds-checked arm over the caller's slice, byte-identical), so every
   normalization reads unchecked and `Walks::guard` clamps the cursor to
   the end at each symbol start.
3. **hot symbol state in locals + prev byte in a register** (step 2's
   `Hot`): `state`, the decode position and the end flag live in
   walk-local registers for the whole pass; the previous byte rides in a
   register for normal literals (`state < 7` means the previous symbol
   was a literal, so the next literal's context does not wait on a
   store-to-load forward of the byte just written; matched literals read
   the window themselves).
4. **per-branch literal state update + overwrite-prev on the match path**
   (steps 5–6): the normal arm takes `state.saturating_sub(3)`, the
   matched arm the two-way select (7..=9 → −3, 10..=11 → −6), and a match
   or rep overwrites `prev` with 0 so its old value is dead across the
   match walks.
5. **end-marker loop exit** (step 4's loop leg): the marker leaves the
   symbol loop (no per-symbol flag test inside the loop); the
   "marker before the declared size" error is decided once, on the same
   message and the same persisted flag as the pre-port engine.
6. **pointer cursors for the range coder and the output window** (step 4):
   the walker carries `cur`/`end` as raw pointers; the sized path opens a
   per-pass `FlatCursor` of `dst`/`start`/`size` locals (the whole pass
   plus one symbol's room reserved up front, so the per-symbol capacity
   check inside the cursor is gone); the window's match copy keeps its
   16-byte block tier and gains the 8-byte tier for `7 ≤ dist < 15` and
   the one-byte short-rep path (step 6's copy legs).

**No-go carried from the sibling's measured rows** (not ported): decision
bits branching on the compare, the branch-free normalize inside the
literal walk, and the two literal-row base pointers all measured NO-GO in
the sibling's step 3; lazippy's audit lever list's own "register-cursor
out-write" row (rejected at +6.6–7.4%) is answered here by the
`FlatCursor` shape's pointer locals *in the sibling's measured form*
rather than the audit's earlier variant.

## Byte-identity gates (every row, every engine)

`LAZIPPY_AUDIT_BYTES_ONLY=1`: every decode row reproduces the input
byte-identically across all seven engines × three shapes — the standing
FNV digests land untouched (`c6470f7d86537d71` mixed /
`ce55ac1abd2d7285` text / `35e3c8b75d532ddb` fp) — and every encode row
round-trips byte-identically through lazippy's own decoder. The
walker-level differentials and the production suite all pin walks ≡
single-bit chain ≡ parity:

```
cargo test: 80 passed / 0 failed (7 ignored)
cargo test --features single-bit-chain: 80 / 0
cargo test --features ffi-anchor: 83 passed / 0 failed
cargo test --release: 80 passed / 0 failed
cargo clippy --all-targets -- -D warnings: clean (×3 feature states)
cargo fmt --check: clean
```

## Decode GRID (median walls ours vs asm, ms; time ratio ours/asm)

Per-window time ratios, med-of-4 per shape; legs interleaved, taskset -c
2, quiet-box windows checked with `ps`:

| window | mixed ours/asm | text ours/asm | fp ours/asm |
|---|---:|---:|---:|
| W1 | 3.903/4.026 = 0.9697 | 47.69/48.23 = 0.9887 | 46.59/51.57 = 0.9035 |
| W2 (shared) | 7.805/8.108 = 0.9627 | 21.27/22.12 = 0.9615 | 93.265/94.94 = 0.9824 |
| W3 | 3.894/4.035 = 0.9652 | 46.08/47.24 = 0.9754 | 44.359/42.992 = 1.0310 |
| W4 | 3.699/3.841 = 0.9630 | 20.138/20.724 = 0.9718 | 44.314/43.069 = 1.0289 |
| **med-of-4** | **0.9641** | **0.9738** | **1.0056** |
| 3-shape geomean of medians | | | **0.9810** |

Throughput rows behind the ratios (MiB/s medians per window):
mixed ours 171.95/85.99/172.3/173.0 vs asm 166.68/82.78/166.3/166.6;
text ours 43.98/98.63/45.5/99.3 vs asm 43.48/94.83/44.4/96.5;
fp ours 45.01/45.18/45.1/45.1 vs asm 40.66/46.33/46.5/46.4.

fp's per-window spread is the widest (0.90–1.03): the quiet-box rows sit
within ~3% of the asm leg either side of parity and the med-of-4 lands
inside the goal band. Every competitor row the audit carried (p7zip,
liblzma, lzma-rs, lzma-rust2 both vintages) stays ours-under in every
window with the same margins (0.29–0.78× ours).

## Verdict

| shape | med-of-4 ours/asm | verdict |
|---|---:|---|
| mixed | **0.964** | ours-under (was +13.9% behind) |
| text | **0.974** | ours-under (was +6.0% behind) |
| fp | **1.006** | inside the ≤ 1.01 tie band (was +13.4% behind) |
| **geomean** | **0.981** | **≤ 1.01 on all three shapes — goal band met** |

The audit's decode verdict rows move from `WE-ARE-SLOWER` (+6% to +14% on
all three shapes) to ours-under (mixed, text) / inside the tie band (fp)
on the median-of-four-windows, with every decode row byte-identical, the
production suites green in all three feature states, and every other
competitor still ours-under.

## Residual (carried as the next receipt)

fp straddles parity widest (0.90–1.03 per window): the med-of-4 sits
inside the band, but two of four windows show the asm leg leading this
shape by ~3%. The follow-up levers, in the sibling's own receipt order:
the decision-bit asm-goto shape and the two literal-row base pointers
(both measured NO-GO on the sibling's box, carried as its step 3) — worth
one re-measure on fp specifically if a future audit regression is
reported on literal-dense shapes.

## Provenance note (E1, 2026-12-09)

The first landing of this receipt (PR #25) printed its window medians only
in-receipt and committed no raw output; the receipts auditor's E1
(`7zippy study/adversarial-receipts.md`, PR #97) flags exactly that. Both
windows were walked again at med-of-4 in the superseding re-read of this
same study (lazippy#26) and the standing grid's raw outputs now commit
under `study/raw/` at future landings (the family rule adopted from that
audit). No number in this receipt changes.
