#!/bin/bash
# least_busy_cores.sh [seconds] — CPU numbers of the two currently LEAST
# busy cores, from /proc/stat deltas over the given interval.
set -u
interval=${1:-2}
read_stat() {
    awk 'NR>1 && $1 ~ /^cpu[0-9]+$/ {
        c = substr($1, 4); idle = $5 + $6; busy = 0
        for (f = 2; f <= 4; f++) busy += $f
        print c, idle, busy
    }' /proc/stat
}
read_stat > /tmp/.s1.$$
sleep "$interval"
read_stat > /tmp/.s2.$$
paste /tmp/.s1.$$ /tmp/.s2.$$ | awk '
    { idle1 = $2; busy1 = $3; idle2 = $5; busy2 = $6
      tot = (idle2 + busy2) - (idle1 + busy1); bu = busy2 - busy1
      if (tot <= 0) next
      printf "%s %.4f\n", $1, bu / tot }
' | sort -k2,2n | head -2 | cut -d' ' -f1 | paste -sd,
rm -f /tmp/.s1.$$ /tmp/.s2.$$
