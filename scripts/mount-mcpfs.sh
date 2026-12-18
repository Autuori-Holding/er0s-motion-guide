#!/usr/bin/env bash
set -Eeuo pipefail

usage() {
  cat <<'USAGE'
Usage:
  bash scripts/mount-mcpfs.sh MOUNTPOINT [additional mcpfs server arguments...]

Required:
  mcpfs-fusefs available in PATH, or MCPFS_BIN=/absolute/path/to/mcpfs-fusefs
  EROS binary at target/release/er0s-motion-guide, dist/er0s-motion-guide/er0s-motion-guide,
  or EROS_BIN=/absolute/path/to/er0s-motion-guide
  Linux with FUSE 3 and access to /dev/fuse

Optional:
  SCULTA_MCP_BIN=/absolute/path/to/sculta-mcp
  Extra MCPFS arguments can add servers, for example:
    --server unreal http://127.0.0.1:8000/mcp
USAGE
}

if [[ $# -lt 1 || "${1:-}" == "-h" || "${1:-}" == "--help" ]]; then
  usage
  [[ $# -ge 1 ]] && exit 0 || exit 2
fi

mountpoint=$1
shift

if [[ "$(uname -s)" != "Linux" ]]; then
  echo "error: the FUSE launcher currently supports Linux only" >&2
  exit 1
fi

if [[ ! -c /dev/fuse ]]; then
  echo "error: /dev/fuse is unavailable; enable FUSE 3 access first" >&2
  exit 1
fi

if ! command -v fusermount3 >/dev/null 2>&1; then
  echo "error: fusermount3 is required (FUSE 3)" >&2
  exit 1
fi

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)

mcpfs_bin=${MCPFS_BIN:-mcpfs-fusefs}
if [[ "$mcpfs_bin" == */* ]]; then
  [[ -x "$mcpfs_bin" ]] || {
    echo "error: MCPFS_BIN is not executable: $mcpfs_bin" >&2
    exit 1
  }
else
  command -v "$mcpfs_bin" >/dev/null 2>&1 || {
    echo "error: mcpfs-fusefs not found; build OpenAI MCPFS and set MCPFS_BIN" >&2
    exit 1
  }
fi

eros_bin=${EROS_BIN:-}
if [[ -z "$eros_bin" ]]; then
  for candidate in \
    "$repo_root/target/release/er0s-motion-guide" \
    "$repo_root/dist/er0s-motion-guide/er0s-motion-guide"
  do
    if [[ -x "$candidate" ]]; then
      eros_bin=$candidate
      break
    fi
  done
fi

if [[ -z "$eros_bin" || ! -x "$eros_bin" ]]; then
  echo "error: EROS binary not found; build it or set EROS_BIN" >&2
  exit 1
fi

sculta_mcp_bin=${SCULTA_MCP_BIN:-}
if [[ -z "$sculta_mcp_bin" ]]; then
  sibling="$(dirname -- "$eros_bin")/sculta-mcp"
  if [[ -x "$sibling" ]]; then
    sculta_mcp_bin=$sibling
  elif command -v sculta-mcp >/dev/null 2>&1; then
    sculta_mcp_bin=$(command -v sculta-mcp)
  fi
fi

mkdir -p -- "$mountpoint"

args=(mount "$mountpoint"
  --server motion stdio://
  --command "$eros_bin" --mcp
)

if [[ -n "$sculta_mcp_bin" ]]; then
  [[ -x "$sculta_mcp_bin" ]] || {
    echo "error: SCULTA_MCP_BIN is not executable: $sculta_mcp_bin" >&2
    exit 1
  }
  args+=(
    --server sculta stdio://
    --command "$sculta_mcp_bin"
  )
else
  echo "note: sculta-mcp not found; mounting EROS Motion only" >&2
fi

# Additional --server arguments are passed as argv, never evaluated by a shell.
args+=("$@")

echo "Mounting MCP servers at: $mountpoint" >&2
echo "  motion: $eros_bin --mcp" >&2
if [[ -n "$sculta_mcp_bin" ]]; then
  echo "  sculta: $sculta_mcp_bin" >&2
fi

exec "$mcpfs_bin" "${args[@]}"
