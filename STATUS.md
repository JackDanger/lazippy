# lazippy STATUS

**Current focus:** native encode is the production path (`src/encode` routes to
`src/enc`; the lzma-rust2 wrapper remains only as a fallback for regimes the
native v1 explicitly rejects), 7zz-gated via `src/tests/oracle.rs`. Decode bench:
v1 native ~104 MiB/s vs lzma-rust2's ~116.5 MiB/s on the 2 MB bench sample —
the lzma-rust2 `decode_direct_bits` aarch64/x86_64 asm fast path is ported
(`optimization` feature, default on) and bit-exact, but that sample exercises
only 59 direct-bits calls per decode, so the remaining native-vs-wrapper gap is
engine-side (literal/match/dict inner loops), not range-coder direct bits.
Encode bench: native v1 ~12 MiB/s
vs lzma-rust2 ~9 MiB/s (1.35×) on the bench sample, and ~0.08% larger output
(ratio parity is the next wire-up knob).

| Piece | Status |
|---|---|
| range decoder | ✅ (native, src/range_coder/decoder.rs) |
| literal decoder | ✅ (native, engine.rs) |
| match decoder | ✅ (native, engine.rs) |
| dictionary | ✅ (ring window, decode/dict.rs) |
| range-coder encoder | ✅ (native, src/range_coder/encoder.rs) |
| header parsing | ✅ |
| encoder (native) | ✅ (`crate::enc` behind `crate::encode`) |
| encoder (wrapper) | 🟡 fallback only (lzma-rust2 backend, explicit-unsupported regimes) |
| decoder (wrapper) | ✅ (lzma-rust2 backend) |
| streaming | ⬜ |
| oracle (round-trip) | ✅ (+ 7zz encode-direction acceptance, src/tests/oracle.rs) |
| decode bench | 🟡 (A/B vs rust2 wrapper in benches/decode.rs: native ~104 vs wrapper ~116.5 MiB/s; direct-bits asm landed bit-exact, gap is engine-side) |
| encode bench | 🟡 (A/B in benches/encode_native.rs: native vs wrapper, plus the production `encode_7z` row) |
| fuzz | ⬜ |

**Phase 1 backend:** `lzma-rust2 v0.16` (pure-Rust LZMA encoder + decoder).
**Phase 2:** Replace with lazippy's own range-coder implementation.

Symbols: ⬜ not started, 🟡 in progress, ✅ done, ❌ blocked.
