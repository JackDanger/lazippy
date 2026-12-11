#!/bin/bash
# Build the encode campaign's C leg from the VENDORED 26.06 SDK tree
# (external/7zip-2606, already checked out via `git submodule update --init
# external/7zip-2606` — nothing is downloaded and nothing is vended). Two
# binaries, the same doubling build_twin.sh uses:
#   /tmp/7zdrv26/lzenc26       -O2                       (wall + size rows)
#   /tmp/7zdrv26/lzenc26_attr  -O2 -fno-inline-functions-called-once
#                             (per-symbol attribution: GetOptimum, the
#                             price fills and the LzFind walk stay separate
#                             symbols for perf record's classes)
# Driver: twin_drv26.c (matched setting: level 5, dict 8 MiB, 3/0/2, no EOPM).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
S="$here/../../external/7zip-2606/C"
[ -f "$S/LzmaEnc.c" ] || { echo "init the vendored leg first: git submodule update --init external/7zip-2606"; exit 1; }
mkdir -p /tmp/7zdrv26
SRCS="$here/twin_drv26.c $S/LzmaEnc.c $S/LzFind.c $S/LzFindOpt.c $S/CpuArch.c $S/Alloc.c"
gcc -O2 -g -fno-omit-frame-pointer -I"$S" -DZ7_ST $SRCS -o /tmp/7zdrv26/lzenc26
gcc -O2 -g -fno-inline-functions-called-once -fno-omit-frame-pointer -I"$S" -DZ7_ST $SRCS -o /tmp/7zdrv26/lzenc26_attr
echo "built /tmp/7zdrv26/lzenc26 /tmp/7zdrv26/lzenc26_attr"
