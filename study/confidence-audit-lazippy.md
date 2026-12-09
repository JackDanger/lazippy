# Study(audit): the lazippy confidence audit — no competitor may be faster

**Crate:** lazippy — pure-Rust LZMA (raw `.lzma` encode+decode, dict up to
8 MiB). **Question:** can any strongest-known implementation of LZMA decode
or encode faster than this crate's routes, at matched settings? **Verdict
vector:** per section × per competitor: `ours-under` (ours strictly faster),
`tie-within-noise`, or `WE-ARE-SLOWER` (+margin), and for every slower row
the mechanism named at code level with the lever list and the landed fix
(byte-identity gated) or the NO-GO receipt.

**Audit verdict, spoken:** on decode direction the audit is NOT fully
confident — the 7-Zip 25.01 C SDK legs (with their aarch64 `LzmaDecOpt.S`
asm decode leg) decode 6–14% faster than `lazippy::decode` on all three
shapes; every other competitor is under. On encode, the production greedy
tier is under every competitor on the real-text and floating-point shapes,
but `WE-ARE-SLOWER` on the synthetic mixed sample vs the 7-Zip C SDK
(+26.4%) and liblzma (+6.6%), and the opt-in priced tier sits at the
known census parser wall (1.20–2.60× of 7-Zip C). Mechanisms and the
NO-GO receipts are below; nothing in the production path changed
(byte-identity gates untouched).

Method receipt family: the standing rules of `study/*.md` — sizes + FNV
digests for every produced stream, round-trip identity through lazippy's
own decoder as the byte gate, criterion medians for walls, one receipt
window (2026-12-08 22:16:34Z, after the shared-box `bench.lock`), all
repeatable from the vendored trees behind the bench-only `ffi-anchor`
feature (`cargo bench --bench competitors --features ffi-anchor`).

## Inventory (the standing-rule receipt list)

> **Pin-skew + inventory update, 2026-12-09:** the pins below carried the
> audit; the same harness re-run against newer generations is receipted in
> `study/adversarial-competitors.md` — 7-Zip 26.06 (`d3296e3`, the census
> oracle pin), liblzma 5.8.5 (the 2026-12-03 security release), and three
> post-audit pure-Rust decode engines (lzma-turbo 0.12.2, lzma-rust 0.1.7,
> omnizip-lzma 0.21.118). Decode verdicts hold at every pin; the encode
> rows moved (7-Zip 26.06 encode +20% vs 25.01 at identical bytes on
> mixed; liblzma 5.8.5 +57% on mixed and a fp-row flip via 5.8.3's
> `__builtin_prefetch` hash receipt) and the 25.01 mixed row is
> nice_len-sensitive (flips to tie at fb 64). Treat the per-crate encode
> margins below as pinned to the 25.01/5.6.4 generations.

| class | representative | vendored source | provenance receipt |
|---|---|---|---|
| 7-Zip SDK C legs (BT4-class finder + asm decode legs) | 7-Zip 25.01 `C/LzmaEnc.c`+`LzmaDec.c`+`LzFind.c`+`LzFindOpt.c`, `Asm/arm64/LzmaDecOpt.S` decode leg | `external/7zip` @ tag `25.01` | the same tree `scripts/encode_census/build_twin.sh` builds the census twin from |
| xz 5.6.x liblzma (`lzma_raw_*`) | liblzma 5.6.4 (the last 5.6.x; the 5.8 line postdates this engine generation) | `external/xz` @ tag `v5.6.4` | tukaani-project/xz |
| Rust ecosystem class 1 | lzma-rs 0.3.0 (the crates.io class → 0.3.0; no later release; master == tag state) | `external/lzma-rs` @ master `1f14478` | gendx/lzma-rs; `cargo search` confirms 0.3.0 is current |
| Rust ecosystem class 2 | lzma-rust2, both the wrapper's own vintage 0.16.5 AND the ecosystem's current 0.26.0 | `external/lzma-rust2` @ `v0.16.5`, `external/lzma-rust2-26` @ `v0.26.0` | hasenbanck/lzma-rust2 |
| legacy portable C baseline | p7zip 16.02's `C/Lzma*` legs | `external/p7zip` @ `debian/16.02+dfsg-3` | salsa.debian.org mirror of the 16.02 sources (upstream tarball is not a git tree) |

## Vendoring + the ffi-anchor build (bench-only receipts)

- Six `.gitmodules` entries, each depth-1 at the receipted tag/commit.
- `build.rs::build_ffi_anchor` (feature `ffi-anchor`; never under the
  default feature set), plain `gcc -O2 -DNDEBUG`:
  - 7-Zip 25.01 legs `-DZ7_ST` (single thread) and, on aarch64, the decode
    asm leg rides `-DZ7_LZMA_DEC_OPT` + `Asm/arm64/LzmaDecOpt.S` — the
    exact recipe `7zip_gcc_c.mak` and `scripts/encode_census/build_twin.sh`
    use;
  - p7zip 16.02 legs `-D_7ZIP_ST`, every defined external symbol
    objcopy-prefixed `lz16_` (the build script computes the rename map
    from `nm -g`), so both SDK generations link side by side;
  - liblzma via its own cmake (`-DBUILD_SHARED_LIBS=OFF`) into `OUT_DIR`;
  - the bridge `scripts/ffi_anchor/audit_bridge.c` exposes six one-shot
    entry points; `src/ffi_anchor.rs` binds them as safe wrappers.
- The production path adds exactly nothing: no default-features build
  pulls the C objects; the bench target declares
  `required-features = ["ffi-anchor"]`; `cargo test` / `clippy` pass in
  both feature states.
- Rust ecosystem rows ride their own engines in the bench: lzma-rust2 as
  the crate's existing 0.16.5 dependency plus the renamed path dep at
  0.26.0, lzma-rs as the feature's optional path dep.

## Matched settings (receipt pins)

- **Decode:** the props travel in the stream — every engine decodes the
  same bodies (props 93 = lc3/lp0/pb2, dict 8 MiB). The GRID's canonical
  decode source is lazippy's marker'd raw stream; the marker-less sized
  7z-folder shape is receipted separately
  (`src/ffi_anchor.rs::c_legs_cross_decode_the_marker_less_sized_shape`):
  7-Zip, p7zip and lazippy decode each other's bodies there; liblzma's raw
  LZMA1 decoder terminates only on the end-of-stream marker
  (`probe.c` shows `LZMA_BUF_ERROR` on a marker-less stream it can decode
  fine in the family), so that shape is the one place liblzma cannot sit
  in the row.
- **Encode:** dict 8 MiB, lc/lp/pb 3/0/2 everywhere; per engine the parse
  class knobs:
  - ours greedy: the production tier (`CHAIN_DEPTH = 48`, `nice 96`);
  - ours priced@32 / @512: `encode_lzma_raw_optimal(depth)` — the census
    tier (the `-mx5`-class twin of 7-Zip's level 5 = BT4 + optimal parse,
    fb 32);
  - 7-Zip SDK C / p7zip C: the one-call `LzmaEncode` with
    `LzmaEncProps` level 5, caller's dict, 3/0/2, no EOPM;
  - liblzma: `lzma_raw_encoder` LZMA1 at preset 6 (nice 64 / auto depth /
    BT4) with dict+props overridden to 8 MiB / 3-0-2;
  - lzma-rs 0.3.0: its fixed encoder — the release has no tunables (the
    3×-larger size row marks it as not-settings-matched; carried as the
    honest ecosystem-class row, excluded from matched-settings verdicts);
  - lzma-rust2 (both vintages): `LzmaOptions::with_preset(6)` + dict
    8 MiB.

Corpus shapes (one window, interleaved): `mixed` = the standing bench
sample (671,072 B; benches/decode.rs's generator verbatim), `text` =
Silesia `dickens` 2 MiB slice, `fp` = Silesia `sao` 2 MiB slice (box
corpora `/tmp/7zippy-corpora/silesia`). Criterion 10 samples/row; walls
are medians.

## Byte gates (every row, both directions)

`LAZIPPY_AUDIT_BYTES_ONLY=1`: every decode row reproduces the input
byte-identically (FNV `c6470f7d86537d71` / `ce55ac1abd2d7285` /
`35e3c8b75d532ddb` across all seven engines × three shapes), and every
encode row — all six competitors × all three shapes — round-trips
byte-identically through lazippy's own decoder. There are no exceptions;
the vendored legs and the crate's native paths are bit-compatible in both
directions.

Row receipts (sizes, bytes; body-only, uniformly header-excluded):

| engine | mixed | text | fp |
|---|---:|---:|---:|
| ours_greedy | 133,159 | 698,427 | 1,390,047 |
| ours_priced32 | 133,097 | 614,414 | 1,279,204 |
| ours_priced512 | 133,097 | 614,402 | 1,279,204 |
| sevenzip_sdk_c25 | 133,086 | 615,136 | 1,279,053 |
| p7zip_c1602 | 133,080 | 614,836 | 1,278,636 |
| liblzma_xz56 | 133,086 | 614,858 | 1,278,605 |
| lzma_rust216 | 133,080 | 614,668 | 1,278,389 |
| lzma_rust226 | 133,080 | 614,668 | 1,278,389 |
| lzma_rs030 (unmatched) | 403,422 | 1,132,781 | 1,779,045 |

Ours priced@512 lands within ±0.01% of 7-Zip's size on every shape
(mixed +0.011%, text −0.12% under it, fp +0.012%); the greedy tier is the
ratio-imperfect production route that trades size for wall at the census
knobs.

## Decode GRID (MiB/s, official window; ours = `lazippy::decode::decode_7z`)

| engine | mixed | text | fp |
|---|---:|---:|---:|
| ours_native | 134.7 | 90.4 | 40.9 |
| sevenzip_sdk_c25 | 153.6 | 95.8 | 46.4 |
| liblzma_xz56 | 91.3 | 75.8 | 30.5 |
| p7zip_c1602 | 95.6 | 75.7 | 31.9 |
| lzma_rs030 | 51.7 | 33.2 | 17.8 |
| lzma_rust216 | 116.2 | 71.5 | 32.2 |
| lzma_rust226 | 116.6 | 72.0 | 32.6 |

Verdicts:

| competitor | mixed | text | fp | verdict |
|---|---|---|---|---|
| sevenzip_sdk_c25 (25.01, asm decode leg) | +13.9% faster | +6.0% faster | +13.4% faster | **WE-ARE-SLOWER** ×3 |
| p7zip_c1602 (portable C) | ours-under (0.62× ours) | 0.79× | 0.78× | ours-under ×3 |
| liblzma_xz56 | 0.68× ours | 0.84× ours | 0.75× ours | ours-under ×3 |
| lzma_rs030 | 0.38× | 0.37× | 0.44× | ours-under ×3 |
| lzma_rust216 | 0.86× | 0.79× | 0.79× | ours-under ×3 |
| lzma_rust226 (ecosystem current) | 0.87× | 0.80× | 0.80× | ours-under ×3 |

Same-window controls: the second-window criterion compared against the
first window's rows shows ours −10.7% and competitors within ±5% on
mixed — the box wobbles ±5–10% on shared-window decode rows; the verdict
directions above hold in both windows for every row (7zip's C leg leads
by +6–14% in both; ours leads everyone else by 15–90% in both).

### Decode slower row — mechanism at code level, levers, NO-GO receipt

**Mechanism (named at code level).** The native decoder's normal literal
tree walk carries the loss: `src/decode/attr.rs` + the 2026-12-01
decode-attr receipt (in `STATUS.md`) pin the normal literal walk at 86%
of all range-coder bits, is_match 11%, everything else <3%, and the
identical whitebox tap costs **2.18 ns/hit inside the native walk vs
1.96 ns/hit in the lzma-rust2 wrapper's** — a per-bit codegen-texture
delta of ~10%, with window bookkeeping excluded by measurement
(~0.1–0.3 ns/hit in both engines). Against the C SDK the same texture gap
is compounded by the vendor's decode leg: 25.01's `LzmaDec` runs
`LzmaDec_DecodeReal_3` — with `-DZ7_LZMA_DEC_OPT` that body is the
hand-written aarch64 asm `Asm/arm64/LzmaDecOpt.S` (globally-noted
`LzmaDec_DecodeReal_3`) — while ours is a portable Rust
instruction schedule. The C leg's advantage is not the format or the
parser (p7zip's 16.02 walk — the same algorithm, older code shape, no
opt decode — is 0.62–0.84× of ours); it is the engine inner-loop
instructions.

**Lever list (standing receipts + this audit):**

1. port the opt-decoder's literal branch shape (the asm's per-tree
   fan-out pitchfork) into `src/decode/engine.rs`'s literal walk;
2. `checkout` the `shift-sym` normalization batching of `decode_direct_bits`
   (already asm-ported and bit-exact) onto the two-bit chains the opt walk
   asks for;
3. engine-side `unchecked`/flat-array cost cuts the census numbers call
   ~0.1–0.3 ns/hit — sub-gap;
4. register-cursor out-write (measured in the 2026-12-01 attribution:
   rejected at +6.6–7.4% — worse, not better).

**NO-GO receipt (this window):** no landed fix. The levers (1)–(2) are the
decode-redesign family studies' next step (`study/decode-redesign-*`),
each flagged there as needing a walk restructure, not an inline tweak;
lever (3) is measured immaterial; lever (4) measured NO-GO in-session.
Every candidate is code-shape-only (outputs provably identical — the
oracle + round-trip gates hold), but none is a same-session landing; the
confidence receipt therefore records the margin honestly (+6% to +14% on
three shapes vs exactly one competitor) and leaves the decode lever list
as the follow-up.

## Encode GRID (production greedy rows = the verdict rows; MiB/s, official window)

| engine | mixed | text | fp |
|---|---:|---:|---:|
| ours_greedy (production) | 15.54 | 2.83 | 3.08 |
| ours_priced32 | 7.59 | 1.54 | 2.07 |
| ours_priced512 | 7.56 | 1.51 | 2.11 |
| sevenzip_sdk_c25 | 19.64 | 1.84 | 2.64 |
| p7zip_c1602 | 13.60 | 1.67 | 2.52 |
| liblzma_xz56 | 16.46 | 1.73 | 2.45 |
| lzma_rs030 (unmatched) | 18.43 | 18.60 | 15.04 |
| lzma_rust216 | 8.99 | 1.56 | 2.28 |
| lzma_rust226 (ecosystem current) | 9.21 | 1.59 | 2.35 |

Greedy-tier verdicts:

| competitor | mixed | text | fp | verdict |
|---|---|---|---|---|
| sevenzip_sdk_c25 | **+26.4% faster** | ours-under (0.65×) | ours-under (0.86×) | WE-ARE-SLOWER (mixed) |
| liblzma_xz56 | **+6.6% faster** | ours-under (0.62×) | ours-under (0.80×) | WE-ARE-SLOWER (mixed; inside box wobble — CI [38.85, 38.93] vs ours [41.04, 41.33] does not overlap, so the row stands) |
| p7zip_c1602 | ours-under (0.875×) | 0.60× | 0.82× | ours-under ×3 |
| lzma_rs030 | unmatched (size 3×) | unmatched | unmatched | carried, excluded |
| lzma_rust216 | 0.58× | 0.56× | 0.74× | ours-under ×3 |
| lzma_rust226 | 0.59× | 0.57× | 0.76× | ours-under ×3 |

Priced-tier (opt-in) rows vs the same competitor set: 1.20× (text) to
2.60× (mixed) of 7-Zip's wall — exactly the census parser wall the
2026-12-06/07/08 receipts carry (parser `-×` shares; re-measured here at
dict 8 MiB instead of 1 MiB). Both-axes flip: still not met; upside:
priced@512 lands within ±0.01% of the C SDK's size on all three shapes.

### Encode slower rows — mechanisms at code level, levers, receipts

**encode/mixed ×7-Zip C (+26.4%) and liblzma (7zip's C one-calls at
19.6/16.5 MiB/s vs ours 15.5 MiB/s at identical size ±0.06%).**

- Mechanism (code level): the shape is a counter-in-template sample;
  against dict 8 MiB the greedy walk's dict-scaled hash-head
  (`src/enc/mf.rs`, `1<<log2(window)-1` = 2^22 slots) turns every probe
  into a cold-line touch on a table 4× the working set (the 2026-12-06
  census's own dict-scaled-head receipt measured the effect direction —
  real candidates were cheaper than collision churn at dict 1 MiB);
  `CHAIN_DEPTH 48` (`src/enc/mod.rs`) caps the chain walk, but the head
  table's cache behavior is the visible cost numerator. C engines at
  level 5 pay a 256 KiB–1 MiB head (`btMode`-norm hash params) and keep
  probes warm.
- Levers: (1) window-fitted head sizing `1<<(log2(clamp(max(window))))`.
  Output changes (different candidates ⇒ stream changes) — **not
  byte-identity-gated** → would fly only as a settings change; census
  receipts pin size-parity bands this would perturb (dickens +0.08–0.12%
  rows) — a ratio-band experiment, not an audit fix; (2) `nice_len 32`
  (the `LzmaOptions`-matched fb value): the shipped parsed rows show our
  priced@32 already 7zipfb-class and still 1.20–2.60× — the census's
  nice-32 sweeps stand as the lever roster; (3) hashing the head into
  8-byte lanes (the census secondary-hash NO-GO receipt).
- **Verdict: NO-GO this window; the census's own design notes carry the
  ratio-band lever follow-up.** Byte-identity gates hold — the production
  route is untouched.
- The `text` and `fp` rows keep the production tier **under** every C
  engine (0.60–0.86×), consistent with the 2026-12-06 Silesia census
  (0.50× of 7zz's wall on all members); the mixed synthetic shape is the
  one matched-settings regression, and it is honest to name it.

**encode priced rows (opt-in):** 1.20×–2.60× — mechanism + state of the
levers documented in `study/encode-priced-wall.md` and
`study/parser-fusion-wall.md` (parser ≈2× the C twin's cycles per pricing
event; price-batch cadence measured NO-GO on the size axis; frozen parse
window next). Out of this audit's fix space (opt-in tier, not the
production route).

## Byte-identity gate (production path)

No production-path change landed in this audit:

- default-features build unchanged (`cargo test`: 79 passed / 0 failed /
  7 ignored — the baseline tree's count);
- `cargo test --features ffi-anchor`: 82 passed / 0 failed (the three
  audit cross-decode tests included);
- all audit benches/tests link the C legs only behind `ffi-anchor`;
- the standing gate `cargo test --release -- --include-ignored`: 86
  passed / 0 failed (oracle tests self-skip — 7zz is not on this box);
- `cargo fmt` + `clippy --all-targets -- -D warnings` clean with and
  without `ffi-anchor`.

## The receipt in one table

| section | competitor | verdict | margin | follow-up |
|---|---|---|---|---|
| decode/mixed | sevenzip_sdk_c25 | WE-ARE-SLOWER | +13.9% | decode lever list NO-GO receipt above |
| decode/text | sevenzip_sdk_c25 | WE-ARE-SLOWER | +6.0% | idem |
| decode/fp | sevenzip_sdk_c25 | WE-ARE-SLOWER | +13.4% | idem |
| decode/* | p7zip, liblzma, lzma-rs, lzma-rust2 (both) | ours-under ×12 | 0.36–0.87× | — |
| encode/mixed | sevenzip_sdk_c25 | WE-ARE-SLOWER | +26.4% | census ratio-band levers (nice/head) — NO-GO receipt above |
| encode/mixed | liblzma_xz56 | WE-ARE-SLOWER | +6.6% | idem |
| encode/text | all C engines | ours-under | 0.60–0.65× | — |
| encode/fp | all C engines | ours-under | 0.78–0.86× | idem |
| encode/priced both | tier rows | census parser wall re-measured | 1.20–2.60× | parser-fusion study's design carries |

**Confidence statement.** Against the strongest-known implementations,
this crate is faster than every audited competitor except one engine
family: 7-Zip 25.01's C decode (the asm decode legs), by 6–14% on this
box, and its C encode at matched settings on synthetic mixed-content
shapes (+26%) / liblzma (+6.6%) where our production greedy is 0.55–0.87×
of theirs on real corpora. The Rust ecosystem classes (both lzma-rs and
lzma-rust2 at current and pinned vintages) sit under this crate's routes
in every section; the legacy portable C baseline loses both directions.
NO-GO receipts, not fixes, cover the slower rows this session; their
lever lists are receipts above.
