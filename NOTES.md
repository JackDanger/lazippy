# NOTES — priced-wall refresh-skip experiment (`perf/priced-wall-refresh-skip`)

Goal: find where the priced/optimal-parse encode tier's ~9× encode wall
(vs the lzma-rust2 wrapper route) actually lives, test the carried
hypothesis (per-symbol price refreshes across all 16 pos_states), and —
if a fix that keeps outputs provably identical gets the wall to ≤3× of
the wrapper's at the census shape with ratio parity intact — land it.

Working clone: `/tmp/h2-priced-wall` @ c326abb (lazippy main HEAD),
branch `perf/priced-wall-refresh-skip`. `/home/termag/termag/projects/{7zippy,lazippy,lazippier}`
untouched (read-only reference). Prior experiment trees
`/tmp/h2-{decode-loop,dict-bulk,rc-byte,inline-boundary}` untouched; their
NOTES.md grief (regime wobble, control-stability discipline) carries in.

## Where the per-symbol refresh actually lives (read, verified)

- `src/enc/streaming.rs::drive` loops one **symbol** per iteration and
  calls `parser.next_symbol(pos, ..)` (391) then codes it
  (`Decision::*` → `engine.encode_*`). No engine/parse state is created
  per symbol; suspected "engine recreation" ruled out (only
  `advance_uncompressed` rebuilds the Engine, and only on passthrough
  flips).
- `next_symbol` (priced.rs 250) short-circuits while a decided chain is
  pending (272: pure replay, no pricing). A **fresh window** is priced
  when the chain runs dry; `refresh_prices` (553) runs once per fresh
  window — windows are short (window_len = longest candidate at pos,
  typically 2–96, and every replay step is one drive symbol), so the
  refresh runs near per-symbol frequency in candidate-dense input.
- `refresh_prices` refreshes: the align tree (counter 16), the dist-slot
  + low-dist footer rows (counter 128), then a `for ps in 0..POS_STATES`
  loop (595) that refreshes **every pos_state whose `len_counters[ps]`
  is 0** — with `refresh_len_row` per ps pricing BOTH rows (match +
  rep), each row 272 entries (`price_len_row`), each entry a
  `get_bit_tree_price` walk (3 steps low/mid, 8 steps in the
  256-entry high tree ⇒ ~3.1k `get_bit_price` calls per row, ~6.3k per
  pos_state, ~75k per refresh for the dead rows alone).
- **The pos_state dimension is half-broken by construction:** rows and
  counters are allocated for all 16 pos_states (`POS_STATES = 16`,
  priced.rs 39) regardless of props, but `pos_state == pos &
  ((1<<pb)-1)` — the census props `pb=2` guarantee only rows 0..3 are
  ever indexed (`match_len_prices[pos_state]` consult sites: 386, 408,
  884, 987). Counters of rows 4..15 are initialized 0 and never
  decremented (decrements ride *coded symbols* at that pos_state,
  priced.rs 258-267 — no symbol is ever coded at an unused pos_state),
  so **12 of 16 rows refresh at every single refresh_prices call**.
  Called on it: the wrapper (lzma-rust2 0.16.5 `enc/encoder.rs`) sizes
  its length-price rows `pos_states = 1 << pb` (encoder.rs 797) and
  `counters = vec![0; pos_states]` — it pays nothing for the dead
  dimension. The wrapper is the route the 9× is measured against.
- Second dead dimension in the same refresh: rows are priced for **all
  272 lengths**, but the parser can only ever consult lengths
  < nice_len (96): every priced length rides a guard — the fresh-window
  candidates early-return at `len >= nice_len` (310, 321), rep lengths
  are capped `min(len_limit, avail)` with `len_limit = avail.min(nice_len)`
  (863), the walk breaks before pricing a position whose longest match
  is ≥ nice_len (434-439), and `find_matches` lists stay
  < nice_len at every priced position (return at 313/343, or the walk
  break). So indices ≥ 94 (`nice_len - MATCH_LEN_MIN + 1`) are written
  every refresh and never read — the dominant 256-entry high-tree walk
  (3072/3136 ≈ 98% of a row's `get_bit_price` calls) is dead weight.
  The wrapper prices only `nice_len - 2 + 1` lengths per row
  (encoder.rs 798).
- The remaining refresh terms (dist slots/footers/align) are counter-
  amortized (128/128/16) like the wrapper's and leave untouched.
- The other named suspects, to be *measured*, not assumed:
  - matchfun depth: the tier's chain walks run `mf_depth`, default
    4×nice_len (384) and the route pins 512 (xzippy
    `PRICED_PARSE_DEPTH`), per walk **position**; the wrapper's
    per-position depth at preset 6 differs. Depth sensitivity of the
    wall is measurable with the existing `parse_depth` knob (bench
    rows at 8/32/128/512) — if the wall is depth-INSENSITIVE the
    refresh theory stands as the primary lever; if sensitive, the
    walk itself dominates and the refresh skips are second-order
    (record, don't polish — task's decision ladder has no MF-depth
    lever).
  - literal/rep/candidate pricing inside the window walk: measured
    only via the above residuals; no separate lever this session.

## Deltas (all in `src/enc/priced.rs`, zero behavior-visible change)

1. **D1 — dead pos_state rows go away:** `OptimalParser` learns
   `pos_states` (= `1 << pb`, ≤ 16; pb ∈ 0..=4 from the engine's
   props). `match_len_prices`/`rep_len_prices`/`len_counters` become
   `Vec<_>` sized pos_states; the refresh loop drops `for ps in
   0..POS_STATES` in favor of `for ps in 0..self.pos_states`.
   Indexing sites stay `arr[pos_state]` — pos_state < 1<<pb is a
   property of `Engine::pos_state*`, and a larger `pb` is impossible
   (Engine::new rejects pb > 4). Bit-identical outputs provably: rows
   ≥ pos_states were never read before.
2. **D2 — length rows priced only over consultable lengths:** row
   width becomes `nice_len - MATCH_LEN_MIN + 1` (95 at nice_len 96)
   == the wrapper's width. `price_len_row` prices with the identical
   formula per entry (choice dips + low/mid/high walks)
   over the shorter prefix; the high-tree walk now covers only the
   entries that exist. Every consult site indexed `len -
   MATCH_LEN_MIN` with len < nice_len is unchanged; debug_asserts go
   on the four consult sites so the battery *proves* no out-of-range
   consult exists (debug build only).
3. **D3 — (bench only) census-shape wall rows in
   `benches/encode_native.rs`:** `census_5mib` group with
   `fixtures::mixed(5 << 20)`: priced one-shot @512, priced
   persistent-production-shape (budgets `1<<21 - 273` / `1<<16 - 26`,
   16 KiB pushes — xzippy lzma2.rs constants mirrored), wrapper
   (lzma-rust2 preset 6, dict 8 MiB, no-header writer — the census
   wrapper/A-B reference), native_v1 greedy reference row.
   `benches/encode.rs` (dead placeholder) untouched.

Order: D3 first (baseline), then D1+D2 together (they only pay off
jointly; D1 alone is ~9k/6.3k of the per-refresh waste). Transient
instrumentation (env-gated counters: windows priced, walk positions,
refreshes by kind, get_bit_tree_price calls) goes in for attribution
and comes OUT before the final commit — not part of the landing.

## Anticipated gate matrix

- `cargo test` (lazippy; expect 78 passing incl. priced.rs unit tests +
  census_proxy smoke; count pinned after first baseline run)
- xzippy child suite with `--features native-lzma2-encode` via /tmp
  symlinks (pattern from h2-inline-boundary): `/tmp/lazippy` →
  `/tmp/h2-priced-wall`, `/tmp/lazippier` already a fresh clone at
  1ef6b4e (left untouched) — its Cargo.toml already points at
  `path = "../lazippy"`, resolving through the symlink to this clone.
  Expect the full suite green with the priced-route ratio pins inside
  their bands.
- 7zz oracle: fresh 7zippy clone in /tmp with lazippy dep repointed to
  this clone (textual `../lazippy`), vendor 7zz on PATH,
  `make oracle-check` → 217 passed / 0 failed.
- Bit-exactness expectation: D1+D2 change NO price the parser reads ⇒
  identical parse decisions ⇒ byte-identical streams. Gate claim by
  re-running lazippy's own priced fixtures/one-shot equality tests and
  recording a before/after `encode_lzma_raw_optimal` byte-diff on the
  census shapes in a scratch test (must be empty).

## Log

### d0 — reads complete, bench D3 written, baselines pending

### d1 — attribution (transient counters + depth sweep) — see "d1" plan note

### d2 — implementation + gates + benches

**Gates (all green):**
- `cargo fmt --check` ✓ · `cargo clippy --all-targets -- -D warnings` ✓
- `cargo test`: **72 passed / 0 failed / 6 ignored** (pre-patch tree and
  post-patch tree both)
- xzippy child suite (`/tmp/lazippier` @ 1ef6b4e, `path = "../lazippy"`
  through the repointed `/tmp/lazippy` → `/tmp/h2-priced-wall` symlink,
  `cargo test --release --features native-lzma2-encode`): **62 passed /
  0 failed** — the priced-route ratio pins, the dickens census band and
  the mixed/zeros/random bands all green against the patched tier
- 7zz oracle (`/tmp/h2-priced-7zippy` @ 304ea88 clone, vendor 7zz on
  PATH, full battery): **217 passed / 0 failed** (687.8 s)
- Byte-exactness receipt: FNV-1a of priced streams across shapes
  (text1m/mixed2m/dickens2m/random64k) × depths {0,128,512} × pb {0,2,4}
  — **11 pre/post-comparable rows, all equal** (`text1m @*`
  `28268869ced13e34`, `text1m pb0` `d330f6b2435ca1a4`, `text1m pb4`
  `6e7a489a92a3cc1b`, `mixed2m @*` `25e61051093f278d`, `mixed2m pb0`
  `029acf34036e4455`, `mixed2m pb4` `e7aeb8d6cb836856`, `random64k @*`
  `c75ea9abd3a92f2e`, `random64k pb0` `2bee38866346bc38`,
  `random64k pb4` `fe53ab5964a80e30`) — D1+D2 is output-identical,
  and the pb=0/pb4 rows exercise the D1 row-count logic directly.

**Benches (census_5mib group: fixtures-mixed 5 MiB, criterion sample
size 10; the ONLY pre/post variable is the priced parser; three
back-to-back baseline runs on the pristine tree, three on the patched
tree):**

| row | base1/2/3 (s) | a1/2/3 (s) |
|---|---|---|
| census_5mib/priced_512 | 35.697 / 35.289 / 36.183 | 34.509 / 35.237 / 34.359 |
| census_5mib/priced_persistent | 36.902 / 37.373 / 35.761 | 37.464 / 35.098 / 34.584 |
| census_5mib/wrapper (control) | 1.0288 / 1.0263 / 1.0256 | 1.0214 / 1.0166 / 1.0184 |
| census_5mib/native_v1_greedy | 3.7203 / 3.7034 / 3.8025 | 3.7585 / 3.8760 / 3.7668 |

- priced tier wall (one-shot pinned depth): **−2.9% paired** (mean
  35.72 → 34.70 s; throughput 143.4 → 147.5 KiB/s); persistent
  production shape −2.5%. Wrapper control drifted −0.8% (within run
  noise).
- pre-patch wall ratio priced@512 / wrapper: 34.70× / 34.37× / 35.28×
  (mean **34.8×**); post-patch: 33.78× / 34.66× / 33.74× (mean
  **34.1×**). The persistent production-shape row sits equally at
  ~35-36× pre and post.
- ratio parity at the census shape (stream bytes, printed by the bench
  harness both trees): priced 1 857 935 B vs wrapper 1 846 357 B =
  **1.0063×** — unchanged (byte-identical outputs).

**Decision: DEAD per the ladder** — the wall did not land ≤ 3× (it
stayed ~34× the wrapper's census-shape wall; not in the 3-5× band
either), ratio parity untouched. No polish per protocol. The D1+D2
restructure stays on this branch as the experiment's implementation and
the -2.9% wall / -69% row-pricing receipt rides in the record; the
census production candidate does NOT flip.

### The findings that matter (carry-forward)

1. **The "per-symbol price refresh × 16 pos_states" theory is ruled
   out as the wall's driver.** The 12 dead pos_state rows refresh
   exactly once per encode (their hit counters are never decremented
   after the first refresh), so the pos_state dimension costs a
   one-time init, not a per-symbol multiplier. Was measured directly:
   windows 1.37M, walked positions 2.78M, len-row refreshes 43k (whole
   2 MiB encode). The lever carried in this task's brief ("mostly
   per-symbol price refreshes") does not exist in this shape.
2. **The wall lives in the priced-window walk's chain depth.** Same
   shape, same everything, varying only the tier's `parse_depth`:
   depth 8 → 1.4-1.5× the wrapper's wall on mixed (and 0.39× on
   real-text dickens — priced@8 *beats* the wrapper there because its
   candidate walk is cheaper than the wrapper's BT-style finder);
   depth 32 → 2.2×; depth 128 → 8.3-8.5× (the origin of the "~9×"
   legend, a depth-128-shaped read); depth 512 (the route's pinned
   depth) → **34-36× (mixed 5 MiB: wrapper wall 1.03 s, priced
   34.5-36.9 s)**, and on real text (dickens 5 MiB) ≈ **22×**. The
   wall cost is ≈ depth × walked-positions × per-chain-step, at
   ~4.5-5 ns/step — the match-finder walk inside the priced tier's
   window, not the pricing arithmetic.
3. **What the harness proves the restructure is worth: −69% of the
   length-row refresh entries** (22.1M → 6.84M high-tree entries per
   2 MiB) for **−2.0..−2.9% of the route's wall** at pinned depth 512.
   Byte-identical outputs (digest receipt + 72 lazippy tests + 62
   xzippy tests + 7zz 217/0). Bit-identical standing: D2's row width
   trimmed from 272 to `nice_len - MATCH_LEN_MIN + 1` (every priced
   length is capped at nice_len upstream; debug_asserts guard the
   consult sites so the battery itself proves the bound), D1 sized the
   pos_state rows `1 << pb` like the wrapper does.
4. **The route's wall levers left standing**: (a) per-position chain
   depth of the tier's own walk (pinned 512); (b) the marginal cost of
   concatenating candidate lists per walk position. Any lever there
   changes the parser's candidate lists → different priced output →
   only gated by ratio bands, not bit-exactness — a different
   experiment family than this one's.

