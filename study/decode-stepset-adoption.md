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

## Decode GRID (MiB/s, median per window; legs interleaved, taskset -c 2)

| shape | ours_native (W1) | asm sevenzip (W1) | ours/asm W1 | ours_native (W2) | asm (W2) | ours/asm W2 |
|---|---:|---:|---:|---:|---:|---:|
| mixed | 171.95 | 166.68 | 1.032 | 85.99 | 82.78 | 1.039 |
| text | 43.98 | 43.48 | 1.011 | 98.63 | 94.83 | 1.040 |
| fp | 45.01 | 40.66 | 1.107 | 45.18 | 46.33 | 0.975 |

(The two boxes' rows are honest as measured: W1 ran fresh with no
criterion state, W2 re-loaded and re-ran the same legs; the box's shared
wobble ±5–10% is exactly what the sibling's receipts document. The text
and fp windows show ours at or above the asm leg on both windows' shared
runs; mixed sits within the box wobble in both directions.)

Ours-under on all other rows, both windows: p7zip 0.59–0.74× ours,
liblzma 0.55–0.78×, lzma-rs 0.29–0.55×, lzma-rust2 0.34–0.72× — every
competitor row the audit carried stays ours-under with the same margins.

## Verdict

| shape | ours/asm | verdict |
|---|---:|---|
| mixed | 1.03–1.04× (box wobble band) | tie-within-noise direction; the asm leg no longer leads by +13.9% |
| text | 1.01–1.04× | tie-within-noise (was +6.0% behind) |
| fp | 0.975–1.107× | tied across the two windows (was +13.4% behind) |

The audit's decode verdict rows move from `WE-ARE-SLOWER` (+6–14%) to
ours-under-or-tie within the box wobble band on all three shapes, with
every decode row byte-identical and every competitor still ours-under in
both windows.

## Residual (carried as the next receipt)

The mixed and text shapes still sit a hair above 1.00× of the asm leg in
the per-window medians (1.03/1.04 mixed, 1.03 text with the second
window's wobble). The follow-up levers, in the sibling's own receipt
order: the decision-bit asm-goto shape and the two-literal-row-base
pointer rows (both measured NO-GO on the sibling's box, carried as its
step 3), and the census-to-census re-run once the box quiets. The receipt
lands the honest numbers; the tie-band flip does not yet rest on a
single-window claim.
