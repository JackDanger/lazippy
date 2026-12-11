#!/bin/bash
# provisional_window.sh MEMBER [REPS]
# The steer's busy-box provisional row: one member at census settings,
# pinned to the least-busy cores, run TWICE back-to-back; the window is
# garbage unless the per-segment share distributions of the two runs
# agree within ±3% (|a-b|/b <= 0.03). Rows it stamps into the receipt log
# carry "busy-box provisional" and the quiet-window re-run supersedes any
# disagreement (the quiet number wins, stated in the receipt).
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
member=$(realpath "$(realpath "${1:?member}")")
out=${OUTDIR:-/tmp/enccamp/provisional}
mkdir -p "$out"
cores=$("$HERE/least_busy_cores.sh" 2)
echo "== $(date -Is) member=$member cores=$cores =="
share_check() { # share_check NAME line1 line2 — |a-b|/b <= 3%
    awk -v name="$1" '
        BEGIN { split(ARGV[2], s, " "); split(ARGV[3], t, " ");
                n = (length(s) < length(t)) ? length(s) : length(t)
                bad = 0; print "== share check " name
                for (i = 1; i <= n; i++) { }
        }' "$1" "$2" "$3"
}
# simpler: compare the two segment-share strings segment by segment
ratios() { # name segfile1 segfile2 basis: share lines "CLASS pct"
    awk -v n="$1" '
        FNR == NR { if ($4 + 0 > 0.1) a[$3] = $4; next }
        { if ($4 + 0 > 0.1) b[$3] = $4 }
        END {
            m = 0; worst = ""
            for (k in a) if (k in b) {
                dd = a[k] - b[k]; if (dd < 0) dd = -dd
                r = dd / b[k]
                if (r > m) { m = r; worst = k }
            }
            printf "%s ratio: worst %.1f%% (%s) -> %s\n", n, m * 100, worst,
                (m <= 0.03 ? "AGREE" : "GARBAGE")
        }
    ' "$2" "$3"
}
for side in ours twin26; do
    for rep in 1 2; do
        if [ $side = ours ]; then
            ( perf stat -x, -e task-clock,cycles,instructions,branches,branch-misses,context-switches,page-faults \
                -- taskset -c "$cores" "$ROOT/target/release/examples/encode_census" --priced 512 --reps 1 "$member" ) \
                2>&1 | tee "$out/$side.$rep.stat"
        else
            ( perf stat -x, -e task-clock,cycles,instructions,branches,branch-misses,context-switches,page-faults \
                -- taskset -c "$cores" /tmp/7zdrv26/lzenc26 "$member" ) \
                2>&1 | tee "$out/$side.$rep.out"
        fi
    done
    # the two class windows (duplicate, back-to-back; 8 reps of the member
    # inside each so the instruction samples run dense enough for the ±3%
    # gate on the small classes)
    if [ "$side" = ours ]; then
        ( cd "$ROOT" && ./scripts/encode_census/seg_class26.sh "prov-1$(date +%s)" "$member" ours -- \
            "$ROOT/target/release/examples/encode_census" --priced 512 --reps 16 "$member" ) > "$out/cls.$side.1"
        ( cd "$ROOT" && ./scripts/encode_census/seg_class26.sh "prov-$(date +%s)" "$member" ours -- \
            "$ROOT/target/release/examples/encode_census" --priced 512 --reps 16 "$member" ) > "$out/cls.$side.2"
    else
        ( cd "$ROOT" && ./scripts/encode_census/seg_class26.sh "prov-1" "$member" twin26 -- \
            /tmp/7zdrv26/lzenc26_attr "$member" "$member" "$member" "$member" "$member" "$member" "$member" "$member" "$member" "$member" "$member" "$member" "$member" "$member" "$member" "$member" ) > "$out/cls.$side.1"
        ( cd "$ROOT" && ./scripts/encode_census/seg_class26.sh "prov-2" "$member" twin26 -- \
            /tmp/7zdrv26/lzenc26_attr "$member" "$member" "$member" "$member" "$member" "$member" "$member" "$member" "$member" "$member" "$member" "$member" "$member" "$member" "$member" "$member" ) > "$out/cls.$side.2"
    fi
    echo "== $side class duplicates with shares =="
    paste <(sort "$out/cls.$side.1") <(sort "$out/cls.$side.2")
    ratios "$side" "$out/cls.$side.1" "$out/cls.$side.2"
done
echo "(busy-box provisional; the quiet-window med-of-5 protocol supersedes)"
