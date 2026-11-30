# lazippy STATUS

**Current focus:** native decode path landed (range coder + literal/match decode + dictionary); native encode is next. Decode bench: v1 native 91 MB/s vs lzma-rust2's 117 MB/s on the 2 MB bench sample — v2 optimization targets the tree/rc inner loops.

| Piece | Status |
|---|---|
| range decoder | ✅ (native, src/range_coder/decoder.rs) |
| literal decoder | ✅ (native, engine.rs) |
| match decoder | ✅ (native, engine.rs) |
| dictionary | ✅ (ring window, decode/dict.rs) |
| range-coder encoder | 🟡 (stub; wrapper still serves encode) |
| header parsing | ✅ |
| encoder (wrapper) | ✅ (lzma-rust2 backend) |
| decoder (wrapper) | ✅ (lzma-rust2 backend) |
| streaming | ⬜ |
| oracle (round-trip) | ✅ |
| decode bench | 🟡 (A/B vs rust2 wrapper in benches/decode.rs; native v2 pending) |
| encode bench | ⬜ (wrapper) |
| fuzz | ⬜ |

**Phase 1 backend:** `lzma-rust2 v0.16` (pure-Rust LZMA encoder + decoder).
**Phase 2:** Replace with lazippy's own range-coder implementation.

Symbols: ⬜ not started, 🟡 in progress, ✅ done, ❌ blocked.
