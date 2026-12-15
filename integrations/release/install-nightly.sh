#!/usr/bin/env bash
set -eu

vault="${1:?usage: install-nightly.sh <vault> [base-url]}"
base="${2:-https://github.com/BorjaIP/medha/releases/download/nightly}"
dest="$vault/.obsidian/plugins/medha"

[ -d "$vault/.obsidian" ] || { echo "$vault does not look like a vault: no .obsidian" >&2; exit 1; }

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

for f in main.js manifest.json styles.css; do
  curl -fsSL "$base/$f" -o "$tmp/$f"
  [ -s "$tmp/$f" ] || { echo "$f came back empty" >&2; exit 1; }
done

mkdir -p "$dest"
for f in main.js manifest.json styles.css; do
  cp "$tmp/$f" "$dest/$f"
  if command -v sha256sum >/dev/null 2>&1; then h="$(sha256sum "$dest/$f")"; else h="$(shasum -a 256 "$dest/$f")"; fi
  printf '%s  %s\n' "${h%% *}" "$f"
done
