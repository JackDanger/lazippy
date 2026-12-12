# Study(encode-campaign): the P2a cadence + init amortization slice (step 3)

**Status: in progress.** The binding base = `lazippy#39 f1da0d0` + `#40
54775bc5` (the corrected walker row); the campaign discipline and the
boundary-corrected instruments bind. Every judgment call carries its
measuring command; fs is at 98% (7.9 GB free — `df -h /` before heavy
runs; artifacts lean).

## Setup rows (this slice's own ledger)

| # | step | command |
|---|---|---|
| ST-1 | no stale crons | `CronList` → empty |
| ST-2 | base reset | `git fetch origin && git checkout main && git reset --hard origin/main` → HEAD `54775bc` (#40's merge) |
| ST-3 | fs gate | `df -h /` → 290G/282G/7.9G (98%) before every heavy run |

## S2 — the H4/H5 probe rows (measured live 2026-12-12, quiet box 1.06)

### H4 — ours' maintenance cadence (the feature build's attr rows, per member, priced@512/dict 8m)

| member | LEN_REFRESH_CALLS/B (calls) | P2A ns/B | ns/refresh | SHIFT_LOW(symbol count) | refreshes/symbol |
|---|---:|---:|---:|---:|---:|
| mixed | 0.003 (1,846) | 5.374 | ~1,953 | 133,109 | 0.014 |
| text | 0.002 (4,546) | 6.053 | ~2,791 | 614,402 | 0.0074 |
| fp | 0.016 (34,533) | 37.753 | ~1,093 | 1,279,204 | 0.027 |

(fp = the member the P2a share dominates: 34.5k refreshes, 1,093 ns each,
= 37.75 ns/B of maintenance = ~4.9% of ours' own fp wall
(777.9 ns/B); the maintenance's FP instruction share 20.3% vs the C leg's
2.0% (the boundary-corrected class rows).)

**the maintenance's wall weight is small relative to its instruction
share** — ours' fp deficit versus the C's wall is 758 ms and the
maintenance's own wall is ~61 ms of it (~8%); the instruction row needs
its own per-refresh cost attribution before a cadence candidate lands.

### The C row (the vendored code read, not a probe-guess)

26.06's `GetOptimum` tail (external/7zip-2606/C/LzmaEnc.c, lines
~2650–2665): per emitted symbol `matchPriceCount++`; the fill train runs
**per `matchPriceCount >= 64`**: `FillAlignPrices` + `FillDistancesPrices`
+ `LenPriceEnc_UpdateTables(1<<pb rows)` together; the rep-row refill
rides its own `REP_LEN_COUNT` cadence. Ours: align per **16** events,
dist per **128**, len rows per **32 events per pos_state** (4 pos_states ×
2 rows) — a split-cadence shape with per-pos-state counters.

### H5 — the init rows

| member | ours P5 ns/B | one-time cost amortized over |
|---|---:|---:|
| mixed (671 KB) | 24.3 | ~16.3 ms of init on the fp-class member's own per-byte reads |
| text (2 MiB) | 7.6 | 16.0 ms |
| fp (2 MiB) | 7.9 | 16.6 ms |

(The init's absolute cost ≈ 16 ms/member across all three members — a
short member spreads it over 0.29× the bytes and pays 3× per byte.)

## S3 — candidate fixes (each byte-gated; landed only after its own med-of-5 × 2 read)

(pending the H4's twin-side counters — the fill cadence/cost comparison —
and the init candidates' own shapes)

## S4 — the BEFORE/AFTER protocol rows

## D-ledger (the disproof pass for this slice)
