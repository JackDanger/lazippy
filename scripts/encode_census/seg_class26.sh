#!/bin/bash
# seg_class26.sh LABEL FILE ENGINE -- CMD...
# The campaign's per-segment Instruction-bucket classifier, the
# ir_class.sh shape narrowed to the P1–P5 segments so both engines read the
# SAME segment vocabulary (perf record -e instructions:u, symbol buckets).
# ENGINE=twin26: /tmp/7zdrv26/lzenc26_attr      (vendored 26.06 twin)
# ENGINE=ours:   encode_census + --priced 512   (featur for attr; the
#                clock-ns phase counters are the primary read; the perf
#                run is the cross-check on the same segments)
# Needs kernel.perf_event_paranoid <= 1. The caller pins cores.
label=$1; f=$2; engine=$3; shift 3
[ "$1" = "--" ] && shift
member_bytes=$(stat -c%s "$f")
tot=$(perf stat -x, -e instructions:u "$@" 2>&1 >/dev/null | grep instructions | cut -d, -f1)
perf record -q -F 32000 -e instructions:u -o /tmp/seg.data "$@" >/dev/null 2>&1
perf report -i /tmp/seg.data --no-children --stdio --sort sym 2>/dev/null | grep -E "^ +[0-9]" | awk -v tot=$tot -v label="$label" \
  -v engine="$engine" -v n=$member_bytes '
{ p=$1; sub("%","",p); s=$0;
  c="other";
  if (s ~ /__aarch64_ldadd8|clock_gettime|gettime|0x[0-9a-f]+$/) c="instrument";
  else if (engine == "twin26") {
    if (s ~ /MatchFinder_Skip|MatchFinder_MovePos|MatchFinder_GetNextAvail|MatchFinder_ReadIfNecessary/) c="P04_dict_copy";
    else if (s ~ /MatchFinder|Bt[2-5]_|Hc[2-5]_|GetMatchesSpec|SkipMatchesSpec|ReadMatchDistances|LzFind/) c="P01_walk";
    else if (s ~ /FillDistancesPrices|FillAlignPrices/) c="P02a_price_maint";
    else if (s ~ /GetOptimum|LitEnc_GetPrice|LitEnc_Matched_GetPrice|GetPrice_|PriceTable|LenPriceEnc/) c="P02b_optimum_price_walk";
    else if (s ~ /LitEnc_Encode|LenEnc_Encode|RcTree|RangeEnc|ShiftLow|RangeCoder|CodeOneBlock/) c="P03_emit_rc";
    else if (s ~ /MoveWindow|memmov|memcpy/) c="P04_dict_copy";
    else if (s ~ /LzmaEnc_WriteProperties|LzmaEncProps|PropsTo|LzmaEnc_Prepare|malloc|Alloc/) c="P05_props_init";
    else if (s ~ /Backward/) c="P03_emit_rc";
    else if (s ~ /LzmaEnc_Compress|LzmaEnc_Encode2|LzmaEncode|main/) c="drive";
  } else if (engine == "ours") {
    if (s ~ /find_matches|tree_find_matches|tree_walk|TreeWalk|Bt/) c="P01_walk";
    else if (s ~ /price_len_row|price_len_row_scratch|commit_scratch_row|refresh_prices|refresh_len_row/) c="P02a_price_maint";
    else if (s ~ /next_symbol|dist_price|full_dist|literal_tree|long_rep|Optimum|rep_len_capped|best_rep_at|greedy/) c="P02b_optimum_price_walk";
    else if (s ~ /range_coder|put_bit|put_direct|put_revers|encode_literal|encode_rep_match|encode_match|RangeEncoder|ShiftLow|RcTree|Engine/) c="P03_emit_rc";
    else if (s ~ /insert_up_to|trim|splice|memcpy|memmov/) c="P04_dict_copy";
    else if (s ~ /Encoder::new|MatchFinder::new|RangeEncoder::new|props/) c="P05_props_init";
    else if (s ~ /Streaming|push\(|_drive|flush|encode_census|main/) c="drive";
  }
  a[c]+=p }
END { for (c in a) printf "%s\t%s\t%s\t%.1f%%\t%.0f Ir/B\n", label, engine, c, a[c], a[c]/100*tot/n;
      printf "%s\t%s\tTOTAL\t100%%\t%.0f Ir/B\n", label, engine, tot/n }' | sort
