#!/bin/sh
# Installs the medha binary from a GitHub release, no Rust needed.
#   sh install.sh [--dry-run]
# MEDHA_RELEASE_BASE overrides the release URL (a directory holding SHA256SUMS and the
# archive; file:// works). MEDHA_INSTALL_DIR overrides the destination (default ~/.local/bin).
set -eu

base="${MEDHA_RELEASE_BASE:-https://github.com/BorjaIP/medha/releases/latest/download}"
dest="${MEDHA_INSTALL_DIR:-$HOME/.local/bin}"
dry=0
case "${1:-}" in
  "") ;;
  --dry-run) dry=1 ;;
  *) echo "usage: install.sh [--dry-run]" >&2; exit 2 ;;
esac

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) asset=medha-x86_64-unknown-linux-gnu.tar.gz ;;
  Darwin-*) asset=medha-universal-apple-darwin.tar.gz ;;
  *) echo "no release binary for $(uname -s) $(uname -m); on Windows run install.ps1" >&2; exit 1 ;;
esac

if [ "$dry" -eq 1 ]; then
  echo "dry run: would download $base/$asset"
  echo "dry run: would verify it against $base/SHA256SUMS"
  echo "dry run: would install medha to $dest/medha"
  exit 0
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
curl -fsSL "$base/SHA256SUMS" -o "$tmp/SHA256SUMS"
curl -fsSL "$base/$asset" -o "$tmp/$asset"

want="$(awk -v a="$asset" '$2 == a || $2 == "*" a { print $1 }' "$tmp/SHA256SUMS")"
[ -n "$want" ] || { echo "SHA256SUMS has no entry for $asset" >&2; exit 1; }
if command -v sha256sum >/dev/null 2>&1; then
  got="$(sha256sum "$tmp/$asset" | awk '{ print $1 }')"
else
  got="$(shasum -a 256 "$tmp/$asset" | awk '{ print $1 }')"
fi
[ "$got" = "$want" ] || { echo "checksum mismatch for $asset: expected $want, got $got" >&2; exit 1; }

tar -xzf "$tmp/$asset" -C "$tmp" medha
mkdir -p "$dest"
install -m 755 "$tmp/medha" "$dest/medha"
echo "installed $dest/medha"
case ":$PATH:" in *":$dest:"*) ;; *) echo "add $dest to your PATH" ;; esac
