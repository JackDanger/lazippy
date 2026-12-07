#!/bin/bash
# Build the encode census' C twin of 7zz's LZMA encoder from 7-Zip 25.01's
# own C sources (downloaded to /tmp, never vendored). Two binaries:
#   /tmp/7zdrv/lzenc       -O2           (wall + size rows)
#   /tmp/7zdrv/lzenc_attr  -O2 -fno-inline-functions-called-once
#                          (per-function Ir attribution: keeps GetOptimum,
#                          price fills and the BT4 walk as separate symbols)
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
mkdir -p /tmp/7zsrc /tmp/7zdrv
if [ ! -f /tmp/7zsrc/C/LzmaEnc.c ]; then
    curl -fsSL https://www.7-zip.org/a/7z2501-src.tar.xz -o /tmp/7zsrc/src.tar.xz
    tar -xJf /tmp/7zsrc/src.tar.xz -C /tmp/7zsrc C/
fi
S=/tmp/7zsrc/C
SRCS="$here/twin_drv.c $S/LzmaEnc.c $S/LzFind.c $S/LzFindOpt.c $S/CpuArch.c $S/Alloc.c"
gcc -O2 -g -fno-omit-frame-pointer -I"$S" -DZ7_ST $SRCS -o /tmp/7zdrv/lzenc
gcc -O2 -g -fno-inline-functions-called-once -fno-omit-frame-pointer -I"$S" -DZ7_ST $SRCS -o /tmp/7zdrv/lzenc_attr
echo "built /tmp/7zdrv/lzenc /tmp/7zdrv/lzenc_attr"
