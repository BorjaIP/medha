#!/usr/bin/env bash
# An acceptance item that names no command cannot fail, so it cannot pass either. The rule is a
# warning: it names the slug and the item number, and it never changes the exit status.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/tests/shims}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

mk() { # mk <name> <acceptance>
  local dir="$tmp/$1"
  mkdir -p "$dir/notes"
  printf -- '---\ntitle: %s\nproject: %s\nstatus: active\n---\n\n## Tasks\n\n- [ ] #task owner::agent status::review priority::high type::feature slug::%s\n  **Title:** x\n  **Acceptance:** %s\n  **Trace:** commit abc1234 (PR #1)\n  **Baseline:** waived · fixture · 2026-12-08 11:20\n' "$1" "$1" "$1" "$2" > "$dir/project.md"
  echo "$dir/project.md"
}

with_cmd="$(mk withcmd '1. `bash tests/run.sh` exits 0. 2. `medha status` prints not a project.')"
without="$(mk without '1. `bash tests/run.sh` exits 0. 2. The board shows the tasks.')"

out="$(bash "$MEDHA_SCRIPTS/medha-lint.sh" "$with_cmd" 2>&1)"; rc=$?
if [ "$rc" -eq 0 ] && ! printf '%s' "$out" | grep -q "names no command"; then
  ok "every item with a command: no warning"
else
  bad "a compliant task warned (rc=$rc): $out"
fi

out="$(bash "$MEDHA_SCRIPTS/medha-lint.sh" "$without" 2>&1)"; rc=$?
if [ "$rc" -eq 0 ] && printf '%s' "$out" | grep -q "without acceptance item 2 names no command"; then
  ok "the item without a command is named, with its number"
else
  bad "the missing command was not reported (rc=$rc): $out"
fi

if printf '%s' "$out" | grep -q "acceptance item 1"; then
  bad "an item that does name a command was reported"
else
  ok "the item that does name a command is not reported"
fi

# Not fatal: the exit status is what a CI gate reads.
[ "$rc" -eq 0 ] && ok "warnings never fail the file" || bad "a warning changed the exit status ($rc)"

if [ "$fails" -gt 0 ]; then echo "$fails check(s) failed"; exit 1; fi
echo "lint-acceptance-test.sh passes"
