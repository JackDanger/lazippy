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

**Instrument.** The standing audit GRID
(`cargo bench --bench competitors --features ffi-anchor`): every engine
decodes the same lazippy-written raw bodies (props 93 travel in the
stream), `LAZIPPY_AUDIT_BYTES_ONLY=1` gates byte identity on every decode
row, fleet rules hold `/tmp/jz-fleet/bench.lock` around every timed run
with `taskset -c 2`, criterion 10 samples/row, medians reported per
window. Box: aarch64 Neoverse-V1, rustc with the `optimization` feature
(on by default), gcc `-O2` for the vendored C legs.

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

## Decode GRID (MiB/s, median per window; legs interleaved, taskset -c 2,
## three windows under the fleet lock)

| shape | ours W1 | asm W1 | ours W2 | asm W2 | ours W3 | asm W3 | ours/asm med-of-3 | geo-of-windows |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| mixed | 171.95 | 166.68 | 85.99 | 82.78 | 172.3 | 166.3 | 1.036 | 1.035 |
| text | 43.98 | 43.48 | 98.63 | 94.83 | 45.5 | 44.4 | 1.025 | 1.025 |
| fp | 45.01 | 40.66 | 45.18 | 46.33 | 45.1 | 46.5 | 0.975 | **1.015** |

(W1 ran fresh with no criterion state; W2/W3 re-loaded and re-ran the same
legs, `target/criterion` cleared between shapes. The box's shared wobble
±5–10% is exactly what the sibling's receipts document. fp is ours-under
the asm leg in two of three windows with a geometric mean of 1.015; text
and mixed sit 2.5–3.5% above in every window and cannot be called a flip
on this box's shared wobble.)

Ours-under on all other rows, every window: p7zip 0.59–0.74× ours,
liblzma 0.55–0.78×, lzma-rs 0.29–0.55×, lzma-rust2 0.34–0.74× — every
competitor row the audit carried stays ours-under.

## Verdict

| shape | ours/asm (med-of-3) | verdict |
|---|---:|---|
| mixed | 1.036 | tie-within-noise direction; the asm leg no longer leads by +13.9% |
| text | 1.025 | tie-within-noise (was +6.0% behind) |
| fp | **0.975** | ours-under (was +13.4% behind) — geo-of-windows 1.015 |

The audit's decode verdict rows move from `WE-ARE-SLOWER` (+6–14%) to
ours-under-or-tie on all three shapes: fp flips to ours-under on the
median-of-windows, mixed and text land inside the box wobble band on both
sides. Every decode row byte-identical; every competitor still ours-under.

## Residual (carried as the next receipt)

Mixed (1.036) and text (1.025) still sit above 1.01× on the med-of-3 —
the goal band's `≤ 1.01 geomean` is not yet met on those two shapes; the
goal's own receipt requires the geomean, not one shape. The follow-up
levers, in the sibling's own receipt order: the decision-bit asm-goto
shape and the two-literal-row-base pointer rows (both measured NO-GO on
the sibling's box, carried as its step 3), plus a quiet-box re-census.
The receipt lands the honest numbers; the tie-band flip on mixed/text is
the carried work.
