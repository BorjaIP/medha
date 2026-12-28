#!/usr/bin/env bash
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
bin="${MEDHA_BIN:-$root/target/release/medha}"
fail=0
pass() { printf 'ok   %s\n' "$1"; }
bad()  { printf 'FAIL %s\n' "$1"; fail=$((fail + 1)); }

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/path" "$tmp/empty"
ln -s "$bin" "$tmp/path/medha"

fresh() {
  rm -rf "$tmp/skills"
  mkdir "$tmp/skills"
  "$bin" init --skills "$tmp/skills" > /dev/null
}

check() {
  out="$(PATH="${PATHDIRS:-$tmp/path}" HOME="$tmp/nohome" "$bin" skills check --dir "$tmp/skills" "$@" 2>&1)"
  rc=$?
}

fresh
check
if [ "$rc" -eq 0 ]; then pass "fresh embedded copies exit 0"; else bad "fresh copies: rc=$rc out=$out"; fi

fresh
printf 'changed\n' >> "$tmp/skills/medha-run/SKILL.md"
check
if [ "$rc" -eq 6 ] && printf '%s\n' "$out" | grep -qF "stale $tmp/skills/medha-run/SKILL.md"; then
  pass "a stale file exits 6 and is named"
else
  bad "stale file: rc=$rc out=$out"
fi

fresh
printf 'bash ~/.config/medha/scripts/medha-status.sh\n' >> "$tmp/skills/medha-status/SKILL.md"
check
if [ "$rc" -eq 6 ] \
  && printf '%s\n' "$out" | grep -qF "legacy-script $tmp/skills/medha-status/SKILL.md" \
  && printf '%s\n' "$out" | grep -qF "stale $tmp/skills/medha-status/SKILL.md"; then
  pass "a file calling medha-status.sh exits 6 as legacy-script"
else
  bad "legacy script: rc=$rc out=$out"
fi

fresh
printf 'run mdn-lint.sh\n' > "$tmp/skills/medha-add/notes.txt"
check
if [ "$rc" -eq 6 ] && printf '%s\n' "$out" | grep -qF "legacy-script $tmp/skills/medha-add/notes.txt"; then
  pass "an mdn-*.sh reference beside SKILL.md is named"
else
  bad "mdn script: rc=$rc out=$out"
fi

fresh
rm -r "$tmp/skills/medha-note"
check
if [ "$rc" -eq 6 ] && printf '%s\n' "$out" | grep -qF "missing $tmp/skills/medha-note/SKILL.md"; then
  pass "a missing skill exits 6 and is named"
else
  bad "missing skill: rc=$rc out=$out"
fi

fresh
PATHDIRS="$tmp/empty" check
if [ "$rc" -eq 6 ] && printf '%s\n' "$out" | grep -qF "no-medha-on-path"; then
  pass "PATH without medha exits 6"
else
  bad "no medha on PATH: rc=$rc out=$out"
fi

if [ "$fail" -eq 0 ]; then echo "all skills-check tests passed"; else echo "$fail test(s) failed"; exit 1; fi
