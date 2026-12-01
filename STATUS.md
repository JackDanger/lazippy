# lazippy STATUS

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
Encode bench: native v1 ~12 MiB/s
vs lzma-rust2 ~9 MiB/s (1.35×) on the bench sample, and ~0.08% larger output
(ratio parity is the next wire-up knob).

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
| encode bench | 🟡 (A/B in benches/encode_native.rs: native greedy ~11.2 MiB/s, priced tier ~8.9 MiB/s, wrapper ~9.0 MiB/s, plus the production `encode_7z` row; A/B ratio table in src/tests/census_proxy.rs above) |
| fuzz | ⬜ |

**Phase 1 backend:** `lzma-rust2 v0.16` (pure-Rust LZMA encoder + decoder).
**Phase 2:** Replace with lazippy's own range-coder implementation.

Symbols: ⬜ not started, 🟡 in progress, ✅ done, ❌ blocked.
