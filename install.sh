#!/usr/bin/env bash
# Installa er0s-motion-guide da una release GitHub senza Rust.
# Uso: curl -fsSL https://raw.githubusercontent.com/Autuori-Holding/er0s-motion-guide/main/install.sh | bash
# Oppure: ./install.sh [tag, es. v0.5.0]   (default: ultima release)
set -euo pipefail

repo="${ER0S_MOTION_GUIDE_REPO:-Autuori-Holding/er0s-motion-guide}"
version="${1:-latest}"
dest="${ER0S_MOTION_GUIDE_DIR:-$HOME/.local/er0s-motion-guide}"

os=$(uname -s)
arch=$(uname -m)
case "$os" in
  Linux)
    platform=linux
    if [ "$arch" != "x86_64" ]; then
      echo "Architettura Linux non supportata dai pacchetti: $arch (servono x86_64)." >&2
      exit 1
    fi
    ;;
  Darwin)
    platform=macos
    case "$arch" in
      arm64|x86_64) ;;
      *) echo "Architettura macOS non supportata: $arch." >&2; exit 1 ;;
    esac
    ;;
  *)
    echo "Sistema non supportato da questo script: $os." >&2
    echo "Su Windows scarica lo zip dalla pagina Releases di $repo e scompattalo." >&2
    exit 1
    ;;
esac

asset="er0s-motion-guide-${platform}-${arch}.tar.gz"
if [ -n "${ER0S_MOTION_GUIDE_BASE_URL:-}" ]; then
  base="${ER0S_MOTION_GUIDE_BASE_URL%/}"
elif [ "$version" = "latest" ]; then
  base="https://github.com/$repo/releases/latest/download"
else
  base="https://github.com/$repo/releases/download/$version"
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

echo "Scarico $asset da $base"
if ! curl -fsSL "$base/$asset" -o "$tmp/$asset"; then
  echo "Pacchetto non trovato: $asset. Controlla il tag o la pagina Releases di $repo." >&2
  exit 1
fi
if ! curl -fsSL "$base/SHA256SUMS.txt" -o "$tmp/SHA256SUMS.txt"; then
  echo "Checksum SHA256SUMS.txt non trovato: installazione fermata." >&2
  exit 1
fi

expected=$(awk -v name="$asset" '$2 == name { print $1 }' "$tmp/SHA256SUMS.txt")
if [ -z "$expected" ]; then
  echo "Nessun checksum per $asset in SHA256SUMS.txt: installazione fermata." >&2
  exit 1
fi
if command -v sha256sum >/dev/null 2>&1; then
  actual=$(sha256sum "$tmp/$asset" | awk '{ print $1 }')
else
  actual=$(shasum -a 256 "$tmp/$asset" | awk '{ print $1 }')
fi
if [ "$expected" != "$actual" ]; then
  echo "Checksum diverso per $asset: installazione fermata." >&2
  exit 1
fi

tar -xzf "$tmp/$asset" -C "$tmp"
mkdir -p "$dest"
cp -R "$tmp/er0s-motion-guide/." "$dest/"
chmod +x "$dest/er0s-motion-guide" 2>/dev/null || true
[ -f "$dest/sculta" ] && chmod +x "$dest/sculta" 2>/dev/null || true
[ -f "$dest/sculta-mcp" ] && chmod +x "$dest/sculta-mcp" 2>/dev/null || true

echo
echo "Installato in $dest"
echo "Il pacchetto include assets/ e Sculta: lanci i comandi da quella cartella."
echo "  cd \"$dest\""
echo "  ./er0s-motion-guide --check"
echo "  ./er0s-motion-guide starter --out renders/primo.mp4"
