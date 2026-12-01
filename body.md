# Depth sweep result (`exp/depth-sweep-census`, lazippy c326abb)

Measurement experiment: sweep `with_optimal_parse(depth)` ∈
{8, 16, 32, 64, 512(pinned)} (+ intermediates 96/128/160/224/256 in the
bytes pass) over the two census-representative shapes (census-mixed
5 MiB, staged dickens 5 MiB), wall via criterion (10 samples, one
build/window) + bytes via FNV-1a/counts, mapped onto the xzippy census
ratio bands from `/tmp/lazippier/src/tests/native_{encode,persistent}.rs`.

**Decision: no census-flip config exists in the depth knob's space — the
census encode row stays on the wrapper route; keep
`PRICED_PARSE_DEPTH = 512` wherever the priced route serves
ratio-critical work.**

## The sweep (wall = ratio vs wrapper route; bytes = stream ratio vs `Lzma2Writer` preset 6, dict 8 MiB)

| depth | mixed wall ×wrapper | mixed bytes | dickens wall ×wrapper | dickens bytes |
|---|---|---|---|---|
| 8 | 1.40× (persistent 1.49×) | 0.9993 | **0.47×** | 1.2800 |
| 16 | 1.63× (1.70×) | 0.9993 | 0.58× | 1.2297 |
| 32 | 2.17× (2.22×) | 0.9993 | 0.85× | 1.1816 |
| 64 | 4.03× (4.08×) | 0.9993 | 1.62× | 1.1369 |
| 96 | — | 0.9993 | — | 1.1126 |
| 128 | — | 0.9993 | — | 1.0964 |
| 160 | — | 0.9993 | — | 1.0845 |
| 224 | — | 0.9993 | — | 1.0688 |
| 256 | — | 0.9993 | — | 1.0629 |
| 512 | 34.15× (34.35×) | 0.9993 | **23.75×** | 1.0369 |

Wrapper anchors measured in the same run: mixed 1.0171 s, dickens
3.3065 s (LzmaWriter no-header preset 6, dict 8 MiB). h2-priced-wall's
rows reproduced in-family (priced@512 34.74 s vs their 34.51–36.18;
wrapper 1.017 vs 1.017–1.029; greedy 3.93 vs 3.70–3.88).

## Census-band analysis (7 gates; which depths satisfy)

- mixed_2mib (≤1.02): pass at **every** depth (1.0047/1.0049 flat).
- zeros_5mib (≤1.40): pass at every depth (0.9689 one-shot / 1.3278
  persistent — depth-insensitive).
- random_64kib (≤1.02): pass at every depth (1.0136/1.0137).
- text_600kib synthetic (≤1.30): pass at every depth.
- dickens 5 MiB (≤1.05): fails until **512** (crossing ≈ depth 380–400
  by interpolation; d256 = 1.0629).
- dickens ~600 KiB @1 MiB band ≤1.02: only **512** (1.0063).
- priced-vs-greedy pin ≤0.988 (that cell): holds from **32** on, but the
  cell's band still needs 512.

Only the real-text parity band moves with depth — everything else is
depth-insensitive.

## Decision shape per the task

- (a) deepest depth with ≤1% penalty on both shapes: **none** — dickens
  never reaches 1.01 (512 itself = +3.69%, ≈ saturation; the walk caps
  make deeper depth asymptotic).
- (b) wall at every bands-pass depth: **34.2× (mixed) / 23.8×
  (dickens)** vs the 2× bar. At wall-cheap depths (8–16 = 1.4–1.7×,
  priced even beats the wrapper on text at 8–32: 0.47–0.85×) the text
  ratio penalty is +18…+28%, far outside the parity band.
- Extrapolated census receipt (measured rows only): flipped@d16 ≈
  1.6–1.7× wall + text members +23%; flipped@512 bands hold but wall
  ≈ 24–34×. Neither receipts shape is shippable.

## Best achievable pairs (recorded, not landed)

- depth 16: 1.63× mixed / 0.58× text wall, dickens +23.0%.
- depth 512: all bands pass, 34.15×/23.75× walls.

## Gates

- `cargo fmt --check` ✓ · `cargo clippy --all-targets -- -D warnings` ✓
- `cargo test`: **72 passed / 0 failed / 6 ignored** (the c326abb count;
  zero semantics change — bench + notes only).
- Byte receipts reproduce h2-priced-wall's pinned outputs exactly
  (priced@512 mixed = 1 857 935 B), confirming the instrument's chain of
  custody.
- Attribution correction recorded: the prior experiment's quoted
  1.0063× "wrapper" bytes ratio compared priced vs `lazippy::encode::
  encode`, which on current main routes to the **native greedy tier**
  (1 846 357 B), not lzma-rust2. Against the true lzma-rust2 route the
  priced tier is 0.9993× on mixed (smaller) and 1.0369× on dickens@512.

## Files

- `benches/encode_native.rs` — census_5mib group (ported verbatim from
  h2-priced-wall), depth_sweep_5mib + depth_sweep_text_5mib wall groups,
  LAZIPPY_BYTES_ONLY bytes mode (+LAZIPPY_EXTRA_DEPTHS),
  wrapper_lzma1/lzma2 helpers, gate-cell printer with band constants.
- `NOTES.md` — full log (instrument, gates read, bytes pass,
  intermediate pass, wall pass, decision, residual risk).
- Run artifacts in the tree (untracked): bytes_run.txt,
  bytes_intermediate.txt, bench_wall.txt.
