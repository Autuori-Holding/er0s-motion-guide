---
modello: auto
tipo: file
file:
  - tools/qa_ref.py
---
GOAL: add a standalone SSIM report tool that compares two videos frame by frame.

1. Create `tools/qa_ref.py` with exactly this code:

```python
#!/usr/bin/env python3
"""Compare two videos frame by frame with ffmpeg SSIM and write a report."""

import argparse
import json
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

STAT = re.compile(r"n:(\d+).*?All:([0-9.]+)")


def ssim_stats(ref: str, ours: str) -> list[tuple[int, float]]:
    with tempfile.TemporaryDirectory() as tmp:
        stats = Path(tmp) / "ssim.log"
        cmd = [
            "ffmpeg", "-hide_banner", "-nostats", "-loglevel", "error",
            "-i", ref, "-i", ours,
            "-lavfi", f"[0:v][1:v]ssim=stats_file={stats}",
            "-f", "null", "-",
        ]
        run = subprocess.run(cmd, capture_output=True, text=True)
        if run.returncode != 0:
            raise SystemExit(f"ffmpeg ssim failed: {run.stderr.strip()}")
        rows: list[tuple[int, float]] = []
        for line in stats.read_text().splitlines():
            match = STAT.search(line)
            if match:
                rows.append((int(match.group(1)), float(match.group(2))))
        return rows


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("ref")
    parser.add_argument("ours")
    parser.add_argument("--fps", type=float, default=30.0)
    parser.add_argument("--json")
    parser.add_argument("--md")
    args = parser.parse_args()
    for name in (args.ref, args.ours):
        if not Path(name).is_file():
            raise SystemExit(f"missing file: {name}")
    if shutil.which("ffmpeg") is None:
        raise SystemExit("ffmpeg not found")
    rows = ssim_stats(args.ref, args.ours)
    if not rows:
        raise SystemExit("no frames compared")
    values = [value for _, value in rows]
    mean = sum(values) / len(values)
    worst = sorted(rows, key=lambda row: row[1])[:10]
    report = {
        "ref": args.ref,
        "ours": args.ours,
        "frames": len(rows),
        "mean": round(mean, 5),
        "min": round(min(values), 5),
        "max": round(max(values), 5),
        "worst": [
            {"frame": frame, "second": round(frame / args.fps, 2), "ssim": value}
            for frame, value in worst
        ],
    }
    lines = [
        f"# SSIM: {Path(args.ours).name} vs {Path(args.ref).name}",
        "",
        f"- frames: {report['frames']}",
        f"- mean: {report['mean']:.4f}",
        f"- min: {report['min']:.4f}",
        f"- max: {report['max']:.4f}",
        "",
        "| second | ssim |",
        "| --- | --- |",
    ]
    lines += [f"| {row['second']:.2f} | {row['ssim']:.4f} |" for row in report["worst"]]
    lines.append("")
    text = "\n".join(lines)
    if args.json:
        Path(args.json).write_text(json.dumps(report, indent=2) + "\n")
    if args.md:
        Path(args.md).write_text(text)
    sys.stdout.write(text)


if __name__ == "__main__":
    main()
```

2. Do nothing else.

CHECK:
- `tools/qa_ref.py` exists and is the only file touched
- the code matches this order
