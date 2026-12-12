# CLAUDE.md — lazippy dev rules

(First landed 2026-12-12: the campaign receipts of this repo — `#39`'s
`study/encode-campaign/segment-attribution.md`, `#41`/`#43` — cite this
file's "Encode-Campaign Discipline" section; the file had not existed in
the tree, so the section lands here with its standing rules and the new
bench-lock holder-stamp protocol.)

## Encode-Campaign Discipline

1. **Load-gated windows.** Every wall window takes `/tmp/jz-fleet/bench.lock`
   (the holder stamp below applies) with `load < 3` verified before and
   after; a window that violates the gate stamps its row with the honest
   null (DISCARD / UNTAKEN) rather than averaging over contention. Two
   lanes burned their 900 s sits on this lock on 2026-12-12 — see bullet 5.
2. **Every claim binds to its measuring command and its committed raw
   outputs;** wall rows run med-of-N × 2 with interleaved legs (`#39`/`#43`
   protocol). A receipt whose table does not recompute from its own raws
   is a stale table (2026-12-11, round-6 correction precedent).
3. **Byte-identity gates first.** Every landing pins its byte rows and the
   battery before the wall rows read; a byte failure shifts the landing to
   the byte gate, never to a rounded wall.
4. **Load-independent counters** for instruction/fault rows
   (`perf stat -e instructions:u,page-faults` — the mode spells in the
   receipt: plain `instructions` carries ~6.1 k Ir of kernel-side fault
   accounting per fault, which is most of a short run's accounting noise —
   2026-12-12 overseer round 2).
5. **Fleet bench-lock holder stamp.** `/tmp/jz-fleet/bench.lock` is a
   flock-held FILE, not a probe dir: a window opens the fd, takes the
   flock (`flock -w <timeout>`), and writes the line
   `HOLDER=<session> PID=<pid> START=<epoch>` as the **first write of its
   held window** — before any timed run. A holder never unlinks another
   holder's stamp file, leaves its stamp through the window, and a
   waiter whose `flock -w` expires re-reads the stamp and REPORTS the
   holder line in its receipt: a stamp whose PID has no live process is a
   dead holder (the kernel releases flock on process death, so a leftover
   sticker lies); a long-but-live holder is a legitimate window — wait
   again later, do not spin-poll. The next acquirer rewrites the stamp, so
   a dead stamp self-heals at the next hold. The wall gate stays load < 3
   with pre/post stamps quoted per window.
