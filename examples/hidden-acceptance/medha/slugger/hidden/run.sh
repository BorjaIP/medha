#!/usr/bin/env bash
set -u
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="${HIDDEN_REPO:-$here/../../../repo}"

if [ "$(id -u)" -ne 0 ] && [ -w "$here/cases.tsv" ]; then
  echo "refused: the hidden suite is writable by this user; mount it read-only" >&2; exit 1
fi

fail=0; n=0
while IFS=$'\t' read -r input want; do
  n=$((n + 1))
  got="$(bash "$repo/slug.sh" "$input")"
  [ "$got" = "$want" ] || { echo "FAIL case $n"; fail=$((fail + 1)); }
done < "$here/cases.tsv"
[ "$fail" -eq 0 ] && echo "hidden suite ok"
exit "$fail"
