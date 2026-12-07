#!/bin/bash
# ir_class.sh LABEL FILE -- CMD...: total user-mode instructions (perf stat)
# and the per-class split (perf record -e instructions:u, symbols bucketed
# into matchfinder / parse+price / emit+drive). Pinned to core 3; needs
# kernel.perf_event_paranoid <= 1. Same buckets for both encoders: the C
# twin's Bt4/GetMatchesSpec/Skip vs our MatchFinder::*, GetOptimum/price
# fills vs OptimalParser::*, LitEnc/LenEnc/RangeEnc vs Engine/RangeEncoder.
label=$1; f=$2; shift 2; shift
tot=$(taskset -c 3 perf stat -x, -e instructions:u "$@" 2>&1 >/dev/null | grep instructions | cut -d, -f1)
taskset -c 3 perf record -q -e instructions:u -o /tmp/ir.data "$@" >/dev/null 2>&1
perf report -i /tmp/ir.data --no-children --stdio --sort sym 2>/dev/null | grep -E "^ +[0-9]" | awk -v tot=$tot -v label="$label" -v n=$(stat -c%s $f) '
{ p=$1; sub("%","",p); s=$0;
  c="other";
  if (s ~ /MatchFinder|Bt4_|Hc4_|GetMatchesSpec|SkipMatchesSpec|MatchFinder_|ReadMatchDistances|LzFind/) c="matchfinder";
  else if (s ~ /OptimalParser|GetOptimum|Price|FillDistances|FillAlign|LenPriceEnc|UpdateTables|greedy_decision|best_rep_at/) c="parse+price";
  else if (s ~ /encode_|Engine|RangeEnc|LitEnc_Encode|LenEnc_Encode|RcTree|RangeEncoder|ShiftLow|CodeOneBlock|drive|LengthEncoder/) c="emit+drive";
  else if (s ~ /memcpy|memmove|memset/) c="mem";
  a[c]+=p }
END { for (c in a) printf "%s\t%s\t%.1f%%\t%.0f Ir/B\n", label, c, a[c], a[c]/100*tot/n; printf "%s\tTOTAL\t100%%\t%.0f Ir/B\n", label, tot/n }' | sort
