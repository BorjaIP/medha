#!/usr/bin/env bash
# medha-nightly.sh - keep a vault on the nightly build, on purpose.
#
# Usage:
#   medha-nightly.sh install <vault> [--repo owner/name]
#   medha-nightly.sh check   <vault> [--repo owner/name]
#
# The board you look at should be the code `main` has, not the last tag: the point of a
# nightly is that a bug is found locally on Tuesday instead of by a stranger in a release.
# This copies the three files of the `nightly` prerelease into <vault>/.obsidian/plugins/medha,
# which is where Obsidian reads them, and leaves a note of the commit it came from.
#
# It does not touch the vault's notes and does not need `gh`: a plain curl against the release
# URL. Requires bash and curl. It prints the sha256 of the three assets it installed.
#
# Exit status: 0 ok, 1 the download or the vault failed, 2 usage.

set -u

usage() {
  cat >&2 <<'EOF'
usage: medha-nightly.sh install <vault> [--repo owner/name]
       medha-nightly.sh check   <vault> [--repo owner/name]

install copies main.js, manifest.json and styles.css from the `nightly` prerelease into
<vault>/.obsidian/plugins/medha/. check prints what the vault has and what the nightly is.
EOF
  exit 2
}

die() { echo "${0##*/}: $*" >&2; exit 1; }

cmd="${1:-}"; shift 2>/dev/null || usage
vault=""; repo="BorjaIP/medha"
while [ "$#" -gt 0 ]; do
  case "$1" in
    --repo) [ "$#" -ge 2 ] || usage; repo="$2"; shift 2 ;;
    *) [ -z "$vault" ] || usage; vault="$1"; shift ;;
  esac
done
[ -n "$vault" ] || usage
[ -d "$vault/.obsidian" ] || die "$vault does not look like a vault (no .obsidian/)"
target="$vault/.obsidian/plugins/medha"
# MEDHA_NIGHTLY_BASE lets the test serve the three assets from a folder (file:// works with curl).
base="${MEDHA_NIGHTLY_BASE:-https://github.com/$repo/releases/download/nightly}"

sha256() { if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }

# The release is tagged `nightly` and moves; the manifest carries the version, the release
# title carries the commit. Reading both is how `check` can say "yours is four commits old".
nightly_sha() {
  curl -fsSL "https://api.github.com/repos/$repo/releases/tags/nightly" 2>/dev/null |
    sed -n 's/.*"name": *"nightly (\([^)"]*\)).*/\1/p' | head -1
}

case "$cmd" in
  check)
    have="$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' "$target/manifest.json" 2>/dev/null | head -1)"
    echo "vault:  ${have:-not installed}"
    echo "nightly: $(nightly_sha | sed 's/.*+//' || true) (${repo})"
    [ -n "$have" ] || exit 1
    ;;
  install)
    mkdir -p "$target" || die "cannot create $target"
    tmp="$(mktemp -d)" || die "no temp directory"
    trap 'rm -rf "$tmp"' EXIT
    for f in main.js manifest.json styles.css; do
      curl -fsSL "$base/$f" -o "$tmp/$f" ||
        die "could not download $f from the nightly release"
      # A release asset that is an HTML error page must not become the plugin.
      case "$f" in
        *.js|*.css) grep -qi '<html' "$tmp/$f" && die "$f looks like an error page" ;;
        *.json) node -e 'JSON.parse(require("fs").readFileSync(process.argv[1],"utf8"))' "$tmp/$f" 2>/dev/null ||
                  die "manifest.json is not valid JSON" ;;
      esac
    done
    cp "$tmp/main.js" "$tmp/manifest.json" "$tmp/styles.css" "$target/" || die "cannot write $target"
    printf 'nightly %s from %s\n' "$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' "$target/manifest.json" | head -1)" "$(nightly_sha)" \
      > "$target/NIGHTLY.txt"
    echo "installed nightly $(cat "$target/NIGHTLY.txt") into $target"
    # The hashes go in the release notes of the check: the same three on two machines is the same build.
    for f in main.js manifest.json styles.css; do printf 'sha256 %s  %s\n' "$(sha256 "$target/$f")" "$f"; done
    echo "reload Obsidian (Ctrl+R) or toggle the plugin off and on"
    ;;
  *) usage ;;
esac
