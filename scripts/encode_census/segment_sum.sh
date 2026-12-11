#!/bin/bash
# segment_sum.sh OUTDIR SIDE MEMBER — one receipt-row aggregator: per event,
# print the med-of-5 value and all samples, from perf stat -x, rows (field3
# = event name, field1 = value) in OUTDIR/SIDE.MEMBER.log.
#   segment_sum.sh /tmp/enccamp/run ours mixed.bin
set -u
out=$1; side=$2; member=$3
f="$out/$side.$member.log"
[ -f "$f" ] || { echo "missing $f" >&2; exit 1; }
for e in task-clock cycles instructions branches branch-misses context-switches page-faults; do
    vals=$(awk -F, -v ev="$e" '$3 == ev { g = $1; gsub(/[^0-9.]/, "", g); if (g != "") print g }' "$f" \
        | sort -g | paste -sd' ' -)
    med=$(echo "$vals" | awk '{print $3}')
    printf '%-16s med5=%-12s samples: %s\n' "$e" "$med" "$vals"
done
