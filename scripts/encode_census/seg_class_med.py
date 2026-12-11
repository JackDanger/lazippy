#!/usr/bin/env python3
"""seg_class_med.py LOGDIR MEMBER — med-of-N class shares per engine side
from the segment_run.sh class logs (rows: label\\tengine\\tclass\\tpct%\\tIrx)."""
import glob
import os
import statistics
import sys

logdir, member = sys.argv[1], sys.argv[2]
for side in ("ours", "twin26"):
    path = os.path.join(logdir, f"class.{member}.log")
    if not os.path.exists(path):
        print(f"missing {path}")
        continue
    per_class: dict[str, list[float]] = {}
    for line in open(path):
        parts = line.rstrip("\n").split("\t")
        if len(parts) < 4 or parts[1].strip() != side:
            continue
        cls = parts[2].strip()
        try:
            share = float(parts[3].strip().replace("%", ""))
        except ValueError:
            continue
        per_class.setdefault(cls, []).append(share)
    print(f"== {side} {member} ==")
    for cls, vals in sorted(per_class.items()):
        print(f"  {cls:26s} med {statistics.median(vals):6.2f}%  n={len(vals)}")
