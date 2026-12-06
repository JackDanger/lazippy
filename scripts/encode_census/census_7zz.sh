#!/bin/bash
# 7zz side of the encode census: per member, median-of-2 wall and archive
# size at the lzma lane's matched settings. SEVENZZ overrides the binary
# (default: 7zz on PATH; the census used 7-Zip 25.01 arm64).
#   census_7zz.sh FILE...   ->  member unpacked archive wall_ms
Z=${SEVENZZ:-$(command -v 7zz)}
out=$(mktemp -d)
echo -e "member\tunpacked\tarchive\twall_ms"
for f in "$@"; do
    ws=()
    for _ in 1 2; do
        rm -f "$out/c.7z"
        s=$(date +%s%N)
        "$Z" a -t7z -m0=lzma -md=1m -mmt=1 -mx=5 "$out/c.7z" "$f" >/dev/null
        e=$(date +%s%N)
        ws+=($(( (e - s) / 1000000 )))
    done
    echo -e "$(basename "$f")\t$(stat -c%s "$f")\t$(stat -c%s "$out/c.7z")\t$(( (ws[0] + ws[1]) / 2 ))"
done
rm -rf "$out"
