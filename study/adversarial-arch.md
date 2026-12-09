# Study(adversarial): the cross-arch standing round — the family bands on the runners

**Round:** adversarial round against the family's cross-arch standing claim —
harness in this repo (lazippy), claim recorded on the umbrella (7zippy
`STATUS.md` standing-battery bullet, 2026-12-09). **Question the claim is
asked:** is "decode at-or-under oracle parity, encode residuals" true
*per architecture*, everywhere the family runs — or only on the one
aarch64 box every confidence audit has ever run on?

**Verdict (spoken):** NO plus-library counterexample found on x86_64. The
fresh x86_64 runner receipts (two windows, current tree `893beef` + the
standing sibling pins) put every decode lane at-or-under oracle parity
(worst member row +6.7%, both windows) and keep the encode residuals
inside their receipted bands. The M1-class runner is too noisy for
verdict-class readings this round (per-lane window-to-window bands up to
28%); its one window-1 anomaly (`engine.wasm` translate-class decode rows
2.0–2.2×) does not repeat in the second window and is recorded
informational, escalated. The claim survives this round; the upsides are
(a) the x86_64 rows are no longer v5–v8-era-stale, (b) the M1 runner's
noise band is now receipted at the census-harness level directly, and
(c) a standing informational bench-notes harness (this PR's
`bench-notes.yml`) can answer any repeat round in one dispatch.

## 1. The claim under attack (verbatim)

7zippy `STATUS.md`, v28 standing-battery bullet:

> The standing rule reads: no audited competitor is faster on any decode
> leg; the remaining lever space is the encode parser family (receipted,
> not-faster-at-matched-single-thread) and the cross-arch runner leg
> (x86_64 receipts v5–v8 era, runner-side follow-up).

`LANE_AGREEMENT.md` carries the runner leg as an open reconciliation
lane; the count receipts behind it are the v5/v8/v9 census JSONLs
(2026-11-30 … 2026-12-01).

Adversarial premise: every confidence-audit verdict is codegen-dependent.
The 7-Zip 25.01 asm decode leg exists only on aarch64
(`Asm/arm64/LzmaDecOpt.S`); lazippy's own `decode/rc.rs::direct_step` asm
is `#[cfg(target_arch = "aarch64")]`; gzippy's `asm_kernel` is
x86_64+Linux-only (`build.rs`: `asm_kernel = feature && is_x86_64 && os
== "linux"`; macOS arm takes the pure-Rust fast loop). Eight audits × one
box means the per-architecture half of the family bands was never
measured with the current tree.

## 2. Instruments and commands

| # | instrument | harness | command |
|---|---|---|---|
| A | per-lane ours-vs-7zz census, CLI level, both runner arches, two windows | 7zippy `census.yml` (12 codec lanes + chain fan-out cell, small-member sweep: `CENSUS_THREADS=2 CENSUS_MAX_MB=3 CENSUS_CHAIN_MULTI=1`) | `gh workflow run census.yml --repo JackDanger/7zippy --ref main` — window 1 run `48290134898`, window 2 run `48291932210` |
| B | lazippy runner GRID — decode rows, 5-rep windows, the 3 audit shapes, two windows | the informational `.github/workflows/bench-notes.yml` (merged via #27; platform fixes #28/#29/#30/#31) | `gh workflow run bench-notes.yml --repo JackDanger/lazippy --ref main` (window B1 run `48299551005`, window B2 run `48300631557`) |
| C | aarch64 box anchor of the same GRID | frozen box | `LAZIPPY_AUDIT_REPS=5 LAZIPPY_AUDIT_CORPORA=/tmp/7zippy-corpora/silesia cargo bench --bench competitors --features ffi-anchor -- '^decode/'` — see §6: the window ran under a co-tenant load spike and is void; not taken as a receipt |

Artifact download (the broker proxies the API; plain `gh run download`
falls through to `api.github.com` and 401s):

```sh
gh api /repos/JackDanger/7zippy/actions/runs/<run-id>/artifacts \
  -q '.artifacts[] | .id, .name'
TOKEN=$(gh auth token -h github-broker.termag.ldinfra.net)
curl -sS -L -H "Authorization: Bearer $TOKEN" \
  "https://github-broker.termag.ldinfra.net/api/v3/repos/JackDanger/7zippy/actions/artifacts/<id>/zip" -o art.zip
unzip -o art.zip
```

**Environment pins (both windows):** 7zippy commit `893beef` (the
v28-consolidation main), dirty 0, `checkout_siblings.sh` pulls siblings
at their default branches = the standing receipt's pinned trees (lazippy
`4b01e92`, lazippier `1dbad92` class; per-sibling src-tree hashes in each
`env.json`), 7zz 26.00 (ubuntu) / 26.06 (macos), 336 rows (x86_64) /
312 rows (arm64) per window, zero FAIL rows, all cross-reads pass both
ways on every lane.

**Runner-noise-band labels (the goal's rule).** Each lane's band below is
this receipt's own measured quantity: |gm(w1)−gm(w2)| over the same
commits on the same host pool. Rows marked **[x86 band ±n%]** or
**[arm64 band ±n%]** read as "cell wobble across windows". A cell further
from parity than the band AND past the ±20% bar in BOTH windows is
verdict-class; anything else is informational.

## 3. The stale receipts the claim leans on (v5–v9 era, re-read from the JSONL)

Bare lzma2 archive lane (the shape the old era recorded), decode thread 1,
per member ours/7zz:

| receipt | date | host | decode ours/7zz (armexe.elf / engine.wasm / symbols.dwarf) | decode gm | encode gm |
|---|---|---|---|---:|---:|
| v5 x86_64 | 2026-11-30 | Xeon 8573C (ubuntu runner) | 1.210 / 1.056 / 0.959 [x86 band ±?] | 1.070 | 1.044 |
| v8 x86_64 | 2026-12-01 | EPYC 9V74 (ubuntu runner) | 1.200 / 1.146 / 1.144 [±11% band] | 1.163 | 1.033 |
| v9 x86_64 | 2026-12-01 | EPYC 9V74 | 1.217 / 1.178 / 1.158 | 1.184 | 0.914 |
| v9 macos | 2026-12-01 | Apple M1 (Virtual) | 1.255 / 1.288 / 1.214 [arm64 band ±?] | 1.252 | 1.119 |
| v28 box | 2026-12-09 | Neoverse-V1 (frozen) | decode geomeans raw-lzma 1.043, lzma2 0.989, chains 1.001–1.011, aes 1.046, ppmd 0.919 | — | residuals standing (raw wrapper 0.569; bundles 1.33–1.38 t-matched) |

Adversarial observation that made this round live: the "x86_64 receipts"
never certified decode at-or-under parity — they measured 1.07–1.18 gm
behind (pre-v28 code, of course) and 1.25 gm on the M1 runner. What they
certify is correctness/interop (all cross-reads) and an
era-relative floor. The per-architecture band reading was riding the
single-box rows; nothing re-read the same lanes post-fix-round.

## 4. The fresh receipts (window 1 × window 2, current tree)

### 4a. ubuntu-latest / EPYC 9V74 — x86_64 +12.9PP too long, see note

Decode geomean ours/7zz per codec lane (12 members, thread 1; band =
|gm w1 − gm w2|):

| decode lane | w1 gm | w2 gm | band | worst member (w1 or w2) |
|---|---:|---:|---:|---|
| lzma2 (bare) | 0.915 | 0.915 | ±0.0% | 0.950 [x86 ±0.0%] |
| lzma (raw) | 0.879 | 0.811 | ±8.3% | 0.936 [x86 ±8%] — 12-09 step-set migration included; the audit's 6-14% asm-class row holds ours-under-or-tie on x86 too (no aarch64 asm on this arch) |
| bcj_x86 | 0.910 | 0.920 | ±1.1% | 0.952 [x86 ±1%] |
| chain_arm | 0.925 | 0.935 | ±1.1% | 0.976 [x86 ±1%] |
| chain_bcj | 0.924 | 0.916 | ±0.8% | 0.955 [x86 ±1%] |
| chain_delta | 1.040 | 1.035 | ±0.4% | 1.067 [x86 ±0%] |
| aes_lzma2 | 1.043 | 1.026 | ±1.7% | 1.054 [x86 ±2%] |
| bzip2 | 0.840 | 0.846 | ±0.7% | 0.862 [x86 ±1%] |
| ppmd | 0.956 | 0.921 | ±3.8% | 0.964 [x86 ±4%] |
| deflate | 0.682 | 0.681 | ±0.2% | 0.706 [x86 ±0%] |
| deflate64 | 0.680 | 0.755 | ±11.2% | 0.952 [x86 ±11%] |
| delta | 1.033 | 1.036 | ±0.2% | 1.067 [x86 ±0%] |

Runner-noise-band (x86_64): per-lane median 1.1%, max 11.2% — well under
the ±20% bar. Encode (all ours/7zz, gm; bands w1↔w2): aes 1.374→1.379
(±0.4%); chain_arm 1.276→1.190, chain_bcj 1.296→1.319, chain_delta
1.290→1.500 (±1.8–16.3%); threadscal cells 1.33/1.53→1.30/1.37 (±2.3–18.8%);
ppmd 1.00 (±0.8%); deflate 0.27, deflate64 0.31, bzip2 0.74, raw-lzma
0.44/0.42 — every row inside or under its receipted residual class
(F61 band 1.08–1.77 thread-matched). **No decode member row reaches the
±20% bar in either window (worst: +6.7% chain_delta/armexe w1, +4.9%
aes w1, +2.5% bzip2-class w1); the counterexample hunt on x86_64 comes
back empty.**

### 4b. macos-latest / M1 (Virtual) — arm64

Same columns; **the runner's own band is the headline first-class
finding:**

| decode lane | w1 gm | w2 gm | band | worst member (w1 or w2) |
|---|---:|---:|---:|---|
| lzma2 (bare) | 0.861 | 1.012 | ±17.6% | 1.201 engine.wasm w2 [arm64 ±18%] |
| lzma (raw) | 0.946 | 0.956 | ±1.1% | **1.400** symbols.dwarf w2 [arm64 ±1% w1] |
| bcj_x86 | 0.849 | 1.056 | ±24.4% | 1.317 engine.wasm w2 [arm64 ±24%] |
| chain_arm | 0.933 | 1.146 | ±22.8% | 1.160 symbols.dwarf w2 [arm64 ±23%] |
| chain_bcj | 0.947 | 0.955 | ±0.9% | 1.140 engine.wasm w1 [arm64 ±1%] |
| chain_delta | 1.020 | 1.025 | ±0.5% | 1.164 engine.wasm w2 [arm64 ±1%] |
| aes_lzma2 | 1.291 | 1.015 | ±27.2% | **2.207** engine.wasm w1 [arm64 ±27%] |
| bzip2 | 0.967 | 0.852 | ±13.6% | 1.119 engine.wasm w1 [arm64 ±14%] |
| ppmd | 1.192 | 1.002 | ±19.0% | **2.035** engine.wasm w1 [arm64 ±19%] |
| deflate | 0.680 | 0.868 | ±27.7% | 0.931 armexe w2 [arm64 ±28%] |
| deflate64 | 0.758 | 0.740 | ±2.5% | 0.991 engine.wasm w2 [arm64 ±3%] |
| delta | 0.755 | 0.928 | ±22.9% | 1.026 engine.wasm w2 [arm64 ±23%] |

Runner-noise-band (arm64): per-lane median 19.0%, max 27.7%. The M1
"Virtual" runner wobbles whole-lane between windows by more than the
claim's bands themselves — every geomean on this host is
non-verdict-class by construction of the goal's own rule (verdict needs
≥2 windows agreeing per row).

#### The window-1 anomaly, escalated raw

Window 1 carried four member-rows ≥20% on the M1 side
(`engine.wasm`: aes_lzma2 2.207×, ppmd 2.035×; `chain_delta/bcj` 1.3–1.6×;
encode `armexe.elf` 1.68× — all informational, arm64 band ±19–33%).
Window 2 re-measured (repeat = same commits, same harness):

| row (engine.wasm ours/7zz) | w1 | w2 | repeat? |
|---|---:|---:|---|
| decode aes_lzma2 | 2.207 | 1.277 | no |
| decode ppmd | 2.035 | 0.970 | no |
| decode lzma2 bare | 0.600 | 1.201 | no (sign flips) |
| encode chain_delta | 2.064 | 1.022 | no |
| encode lzma | 0.311 → 0.403 gm | — | band ±30% |

Raw appendix (w1, engine.wasm, ns): ours/7zz decode aes 93,372,000 /
42,300,000; ppmd 213,891,000 / 105,093,000; bare lzma2 19,784,000 /
32,991,000. So the same member that ran 0.60× on the bare lane ran 2.2×
on the aes lane in the same window — per-row host interference, not an
engine property. **Escalation status: NOT a counterexample; the macos
runner class needs a quieter receipt (dedicated self-hosted arm64, or
pin+retry quorum inside one run) before any M1 row is verdict-class.**
The named follow-up below adds a quorum option to the informational job
instead of trusting a single dispatch.

## 4c. Instrument B receipts — the lazippy GRID on the two runners (windows B1+B2)

The informational grid's first two real windows after the platform fixes
(§7's round list). Decode rows, 10-sample medians at 5-rep windows, three
audit shapes; margins = (competitor − ours)/ours on the median.

**x86_64 (EPYC 9V45, ubuntu-latest) — runner-noise-band [B ±15–16%]
(ours' window-to-window median deltas: mixed 255.6→215.9, text
142.2→119.3, fp 63.6→54.3 MiB/s):**

| shape | ours median MiB/s | best competitor | competitor-vs-ours margin (B1 → B2) |
|---|---:|---|---|
| mixed | 255.6 → 215.9 | liblzma_xz56 | −0.9% → −1.0% (ours first, both windows) |
| text | 142.2 → 119.3 | liblzma_xz56 | −2.5% → +1.9% (sign flips inside the band) |
| fp | 63.6 → 54.3 | liblzma_xz56 | +1.5% → +5.6% (tie-within-band) |

Every C and Rust competitor sits −25%…−71% under ours in both windows;
no row reaches the ±20% bar in either direction. **x86_64 counterexample
hunt: empty (twice).**

**macos M1 (Virtual, macos-latest) — runner-noise-band [B ±31%]:
same-tree ours' medians 116.6→152.6 / 72.6→83.8 / 36.5→40.7 MiB/s
(±30.9/15.4/11.5% window-to-window). 7-Zip 25.01's C leg (its aarch64
decode-asm leg assembles on Darwin arm too) wobbles around parity:
mixed +6.9% (B1) → −11.8% (B2); text +6.9% → +6.4%; fp +10.8% → +2.7% —
direction not stable across windows, inside the audit's own declared
wobble class (pre-fix arm receipts: +6–14%). Nothing verdict-class.**

**B3 (corroboration window, the units-fixed standing job, run
`48302195450`, same dispatch settings):** x86_64 — ours first vs every
competitor except liblzma (its lead: mixed −13.8%, text −5.4%,
fp −11.0% — the largest x86 GRID lead of the round, still under the ±20%
bar; every other competitor's time-margin runs +21%…+197% vs ours). macos — ours first
on all three shapes (7-Zip C leg −0.3%…−3.2% = tie-within-band; the rest
+24.8%…+236.8% vs ours). The x86 runner wobble deepened in this window
(ours mixed 146.6 MiB/s = −32% of window B1 on the same tree), so the
honest x86 GRID band spans the whole observed spread (±16% across
B1↔B2, −43% worst across three same-tree runs); none of it pushes any
row past the ±20% bar. Density notes: the standing job's tables now
print correct MiB/s (units fix).

## 5. What the round actually tells the standing claim

1. **x86_64: the bands HOLD — fresh, on the current tree, twice.** Decode
   at-or-under oracle parity on all 12 lanes (worst member row
   +6.7%, band ±11%); encode residuals = the receipted classes
   (aes 1.37–1.38, chains 1.19–1.53 with thread-matched cells, deflate/
   deflate64/bzip2/raw-lzma ours-under 0.26–0.75). The stale-v5/v8
   objection to the standing rule is discharged; the open
   "runner-side follow-up" row can be re-anchored to run 48290134898 +
   48291932210 artifacts on this date.
2. **The v8-era 1.15–1.21× decode rows are a WE-ARE-SLOWER-flipped
   history, not a live per-arch gap:** same three members, same lane:
   1.200/1.146/1.144 (v8, Dec 1) → 0.941/0.908/0.896 (fresh, both
   windows ±1%): the 12-08/12-09 decode landings (jumpzippy#2 native
   transforms, xzippy#19 walks, lazippy#25 step-set, pippyzippy#3
   slice-guard) moved the x86 rails by −20–25% vs the 12-01 receipts.
   Receipt hygiene: the standing rule's own statement
   ("x86_64 receipts v5–v8 era") was honest — and now reads as truly
   stale, not just old.
3. **The codec-level GRID agrees with the census (§4c):** on x86_64 ours
   leads or ties every audited competitor in both GRID windows (best
   competitor: liblzma, within −1.0%…+5.6%); on M1 the 7-Zip C leg
   wobbles around parity within its declared band, direction-unstable.
   Two instruments (CLI census + GRID), two windows each, same tree —
   the x86_64 no-find is now four-way corroborated.
4. **macos M1 is measurably unusable for verdict-class claims in this
   harness:** 19–28% per-lane window-to-window bands in the census and
   ±31% in the GRID on identical commits. Nothing on that runner states
   a claim on the standing rule — and pre-v28 M1 rows (v9-era
   1.25 gm) probably inherited the same class of noise. If the family
   wants a real M1 receipt, the informational harness in this PR is the
   tool (quorum or self-hosted host).
5. **Nothing per this round contradicts the standing rule's own
   exception set** (the aes/chain-delta ties at 1.02–1.04 gm exactly
   tile the v28 receipt's box-side 1.046/1.043 rows; x86_64 noise band
   1.1–11% keeps them inside the wobble envelope they were receipted
   in).

## 6. Voided instrument (honesty row)

Instr C — the box anchor of the same GRID — ran under a co-tenant load
spike (box load 30–34, other slices' rustc/build processes resident),
racing the fleet's timed-run discipline (the `/tmp/jz-fleet/bench.lock`
marker held around every timed run per
`study/decode-stepset-adoption.md`): medians landed ~6× off the audit's
official windows on every engine on the same tree. Recorded as lost; the
aarch64 anchor for this receipt is the standing box audit window
(2026-12-08 22:16:34Z, receipted in `study/confidence-audit-lazippy.md`
+ the stepset study's two post-adoption windows). Re-run for a future
quiet-box window, under the fleet lock discipline:

```sh
# wait for an idle box; hold the fleet's bench.lock discipline as the
# stepset receipt uses it, then:
LAZIPPY_AUDIT_REPS=5 LAZIPPY_AUDIT_CORPORA=/tmp/7zippy-corpora/silesia \
  cargo bench --bench competitors --features ffi-anchor -- '^decode/'
```

## 7. Not exercised (named follow-ups, pasted for the next round)

1. **gzippy T4-on-macos (the zero-parallel-gain anomaly):** gzippy's
   `dec-gzip` T4==T1 ±1% NO-GO was measured on the aarch64 box; the
   audit's own named next action is a re-measure. On a macos runner the
   `asm_kernel` cfg is off by construction (x86_64+Linux-only gate in
   gzippy `build.rs`), so the measured binary is the pure-Rust product.
   Instrument shape (new informational job in the gzippy repo; not part
   of this PR):

   ```sh
   cargo build --release --bin dec-gzip   # macOS arm => 'parallel-sm+pure' flavor
   INPUT=$(a fixture ≥6 MB, e.g. the engine.wasm member)
   for t in 1 4; do for w in 1 2 3; do
     /usr/bin/time -p ./target/release/dec-gzip -p -t $t "$INPUT" --stdout >/dev/null
   done; done   # print walls; T4/T1 with medians-of-3
   ```
2. **lazippy direct-bits x86-vs-portable:** `src/decode/rc.rs::direct_step`
   carries the decision asm only on aarch64; x86_64 takes the portable
   spelling. Isolating codegen-only: run the bench-notes grid once with
   the asm leg edited for x86 as a local follow-up (not landed here —
   byte-identity gates must run first), or via
   `cargo bench --bench decode` with `--no-default-features`
   (`optimization` off = the portable walk) vs default on the x86 runner.
3. **xzippy/jzippy grids on runners:** the same `bench-notes.yml` shape
   clones into xzippy (its `benches/` + confidence audit live behind the
   same `ffi-anchor` feature; the sibling audit table is
   `xzippy-audit/study/confidence-audit-xzippy.md`).

## 8. Receipt hygiene

- Residual-band labeling: rows above carry the goal's
  `runner-noise-band` labels (the per-lane w1↔w2 delta), not generic
  wobble.
- Every census row: zero FAIL, byte-exact cross-reads both engines
  (receipt.md per artifact, sizes and digests in JSONL). GRID rows: the
  criterion `estimates.json` medians from the job artifacts, margins
  recomputed against ours in this file (the job summary's first two
  windows printed a skewed MiB/s constant — margins correct, units fixed
  in #32 so the standing job prints correct densities).
- The platform fixes #28/#29/#30/#31 the informational grid inherited
  (compiler-promoted pointer warnings, the workflow's empty-shapes env,
  the summary script's glob/pipefail, Mach-O objcopy + extern
  underscores): bench-build only; the Linux rename path keeps the
  byte-identical objcopy map, and the box receipts replay unchanged.
- No production-path change landed anywhere for this round: the umbrella
  commit is `893beef` (read-only receipts), the harness change in this
  repo is `benches/competitors.rs`' env knob (bench-only), the
  informational workflow (dispatch-only), and this study. 7zippy-side:
  nothing pushed, nothing edited.
- Tests from this tree: `cargo test --release` 80 passed / 7 ignored;
  `--include-ignored` 87 passed / 0; fmt + clippy `-D warnings` clean.
