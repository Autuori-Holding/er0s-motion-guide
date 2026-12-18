---
modello: auto
tipo: file
file:
  - tools/bench_pass.sh
---
GOAL: add a shell script that times the shaded, ref and clean render passes.

1. Create `tools/bench_pass.sh` with exactly this code:

```bash
#!/usr/bin/env bash
set -euo pipefail

bin="target/debug/er0s-motion-guide"
film=""
size="360x640"
frames="30"
start="420"
out_dir="${TMPDIR:-/tmp}/bench-pass"

while [ $# -gt 0 ]; do
  case "$1" in
    --bin) bin="$2"; shift 2 ;;
    --size) size="$2"; shift 2 ;;
    --frames) frames="$2"; shift 2 ;;
    --start) start="$2"; shift 2 ;;
    --out) out_dir="$2"; shift 2 ;;
    -*) echo "unknown flag: $1" >&2; exit 2 ;;
    *) film="$1"; shift ;;
  esac
done

if [ -z "$film" ]; then
  echo "usage: $0 FILM [--bin PATH] [--size WxH] [--frames N] [--start F] [--out DIR]" >&2
  exit 2
fi
if [ ! -x "$bin" ]; then
  echo "missing binary: $bin" >&2
  exit 2
fi

mkdir -p "$out_dir"
printf '| pass | seconds | fps |\n| --- | --- | --- |\n'
for pass in shaded ref clean; do
  t0=$(date +%s%N)
  "$bin" "$film" --size "$size" --start "$start" --frames "$frames" --pass "$pass" --out "$out_dir/$pass.mp4" >/dev/null 2>&1
  t1=$(date +%s%N)
  secs=$(awk -v a="$t0" -v b="$t1" 'BEGIN { printf "%.2f", (b - a) / 1e9 }')
  fps=$(awk -v n="$frames" -v s="$secs" 'BEGIN { if (s > 0) printf "%.2f", n / s; else print "0" }')
  printf '| %s | %s | %s |\n' "$pass" "$secs" "$fps"
done
```

2. Do nothing else.

CHECK:
- `tools/bench_pass.sh` exists and is the only file touched
- the code matches this order
