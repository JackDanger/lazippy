#!/usr/bin/env bash
# The encode campaign's load-gated window runner. Every protocol row here
# is a "window": the runner refuses to start one while the box's 5-minute
# load average is >= CAMPAIGN_LOAD_GATE (bound: 3), re-checks load
# immediately before and after each window, and marks a row that ends with
# load >= the gate as DISCARD. Nothing outside a window is timed; the
# fleet lock /tmp/jz-fleet/bench.lock serializes campaign windows.
#
# Windows per round (interleaved ours<->twin26 so box drift hits both):
#   rN-ours  — perf stat + the in-engine P1–P5 ns counters (one rep,
#              priced@512: the census tier at the matched setting)
#   rN-twin  — the same perf window over /tmp/7zdrv26/lzenc26
#   rN-*-class — perf record instructions:u through seg_class26.sh (the
#              per-symbol segment buckets, both engines)
#
# Usage:
#   segment_run.sh check
#   segment_run.sh run MEMBER          # MEMBER = the input file (2 MiB
#                                      # slices pre-cut by the caller)
# Raw logs: $OUTDIR (default /tmp/enccamp/run).
set -u
GATE=${CAMPAIGN_LOAD_GATE:-3}
LOCK=/tmp/jz-fleet/bench.lock
PINS=${CAMPAIGN_PINS:-0,1}
ROUNDS=${3:-5}
OUT=${OUTDIR:-/tmp/enccamp/run}
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
MEMBER=$(realpath "${2:-}" 2>/dev/null || true)
perf_events() { echo "task-clock,cycles,instructions,branches,branch-misses,context-switches,page-faults"; }
load5() { awk '{print int($3)}' /proc/loadavg; }
gate() {
    if [ "$(load5)" -ge "$GATE" ]; then
        printf 'SKIP %s: 5min load %s >= %s (%s)\n' "$1" "$(load5)" "$GATE" "$(date -Is)"
        return 1
    fi
    return 0
}
post_check() {
    if [ "$(load5)" -ge "$GATE" ]; then
        printf 'DISCARD %s: 5min load %s >= %s after window (%s)\n' "$1" "$(load5)" "$GATE" "$(date -Is)"
        return 1
    fi
    printf 'OK %s: post load %s < %s (%s)\n' "$1" "$(load5)" "$GATE" "$(date -Is)"
    return 0
}
lock_or_bail() {
    flock -w 600 "$LOCK" true 2>/dev/null || { echo "$(date -Is) fleet lock busy"; exit 2; }
}

our_window() {
    local tag=$1
    flock "$LOCK" true 2>/dev/null || { echo "$(date -Is) fleet lock busy"; return 2; }
    gate "$tag" || return 1
    {
        echo "# cmd: perf stat -x, -e $(perf_events) -- taskset -c $PINS" \
            "encode_census ${CAMPAIGN_TIER_ARGS---priced ${CAMPAIGN_PRICED_DEPTH:-512}} --dict 8m --reps 1 $MEMBER"
        perf stat -x, -e "$(perf_events)" -- taskset -c "$PINS" \
            "$ROOT/target/release/examples/encode_census" ${CAMPAIGN_TIER_ARGS---priced ${CAMPAIGN_PRICED_DEPTH:-512}} --dict 8m --reps 1 "$MEMBER" 2>&1
        echo "# window end: $(post_check "$tag")"
    } >> "$OUT/ours.$(basename "$MEMBER").log"
}

twin_window() {
    local tag=$1
    flock "$LOCK" true 2>/dev/null || { echo "$(date -Is) fleet lock busy"; return 2; }
    gate "$tag" || return 1
    {
        echo "# cmd: perf stat -x, -e $(perf_events) -- taskset -c $PINS lzenc26 $MEMBER"
        perf stat -x, -e "$(perf_events)" -- taskset -c "$PINS" \
            /tmp/7zdrv26/lzenc26 "$MEMBER" 2>&1
        echo "# window end: $(post_check "$tag")"
    } >> "$OUT/twin.$(basename "$MEMBER").log"
}

class_window() {
    local tag=$1 engine=$2
    shift 2
    ( cd "$ROOT" && ./scripts/encode_census/seg_class26.sh "$tag" "$MEMBER" "$engine" -- "$@" ) \
        >> "$OUT/class.$(basename "$MEMBER").log"
}

run_rounds() {
    lock_or_bail
    mkdir -p "$OUT"
    for r in $(seq 1 "$ROUNDS"); do
        printf '=== round %s (%s), member %s ===\n' "$r" "$(date -Is)" "$MEMBER"
        our_window "r${r}-ours"
        twin_window "r${r}-twin"
        class_window "r${r}-ours-class" ours \
            target/release/examples/encode_census ${CAMPAIGN_TIER_ARGS---priced ${CAMPAIGN_PRICED_DEPTH:-512}} --dict 8m --reps 1 "$MEMBER"
        class_window "r${r}-twin-class" twin26 \
            /tmp/7zdrv26/lzenc26_attr "$MEMBER"
        printf '=== round %s done ===\n' "$r"
    done
    echo "protocol complete; raw logs in $OUT"
}

case "${1:-}" in
    check) printf 'gate: 5min load %s vs <%s; pins -c %s; rounds %s\n' \
        "$(load5)" "$GATE" "$PINS" "$ROUNDS" ;;
    run) [ -n "$MEMBER" ] || { echo "member file required" >&2; exit 1; }
        run_rounds ;;
    *) echo "usage: segment_run.sh check | run MEMBER [rounds]" >&2; exit 1 ;;
esac
