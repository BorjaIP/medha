#!/usr/bin/env bash
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
inst="$root/install.sh"
fail=0
pass() { printf 'ok   %s\n' "$1"; }
bad()  { printf 'FAIL %s\n' "$1"; fail=$((fail + 1)); }

case "$(uname -s):$(uname -m)" in
  Linux:x86_64) asset=medha-x86_64-unknown-linux-gnu.tar.gz ;;
  Darwin:*)     asset=medha-universal-apple-darwin.tar.gz ;;
  *) echo "skip: no release asset for $(uname -s) $(uname -m)"; exit 0 ;;
esac

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
release="$work/release"; stage="$work/stage"
mkdir -p "$release" "$stage"
printf '#!/bin/sh\necho "medha fake"\n' > "$stage/medha"; chmod +x "$stage/medha"
tar -czf "$release/$asset" -C "$stage" medha
if command -v sha256sum >/dev/null 2>&1; then check=sha256sum; else check="shasum -a 256"; fi
(cd "$release" && $check "$asset" > SHA256SUMS)

run() { MEDHA_RELEASE_BASE="file://$1" MEDHA_INSTALL_DIR="$2" sh "$inst" "${@:3}" 2>&1; }

dest="$work/dry/bin"
out="$(run "$release" "$dest" --dry-run)"; rc=$?
if [ "$rc" -eq 0 ] && printf '%s' "$out" | grep -q "$asset" && [ ! -e "$dest" ]; then
  pass "--dry-run names $asset and writes nothing"
else bad "--dry-run: rc=$rc out=$out"; fi

dest="$work/real/bin"
out="$(run "$release" "$dest")"; rc=$?
if [ "$rc" -eq 0 ] && [ "$("$dest/medha")" = "medha fake" ]; then
  pass "the checksum passes and medha is installed"
else bad "install: rc=$rc out=$out"; fi

tampered="$work/tampered"; mkdir -p "$tampered"
cp "$release/SHA256SUMS" "$tampered/"
printf '#!/bin/sh\necho evil\n' > "$stage/medha"
tar -czf "$tampered/$asset" -C "$stage" medha
dest="$work/bad/bin"
out="$(run "$tampered" "$dest")"; rc=$?
if [ "$rc" -ne 0 ] && [ ! -e "$dest/medha" ]; then
  pass "a checksum mismatch stops the install"
else bad "tampered: rc=$rc out=$out"; fi

nosums="$work/v9.9.9"; mkdir -p "$nosums"
cp "$release/$asset" "$nosums/"
dest="$work/nosums/bin"
out="$(run "$nosums" "$dest")"; rc=$?
msg="release v9.9.9 could not fetch SHA256SUMS, so medha was not installed; see https://github.com/BorjaIP/medha/releases"
if [ "$rc" -ne 0 ] && [ ! -e "$dest/medha" ] && printf '%s\n' "$out" | grep -qxF -- "$msg"; then
  pass "a release without SHA256SUMS stops the install and names the tag"
else bad "no SHA256SUMS: rc=$rc out=$out"; fi
if printf '%s\n' "$out" | grep -q '^curl: ('; then
  pass "curl's own diagnostic reaches the user"
else bad "no curl diagnostic: out=$out"; fi

if [ "$fail" -eq 0 ]; then echo "all tests passed"; else echo "$fail test(s) failed"; exit 1; fi
