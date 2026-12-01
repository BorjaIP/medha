#!/usr/bin/env bash
# Tests for scripts/medha-start.sh: a task says in-progress while it is worked on.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
script="$root/scripts/medha-start.sh"
lint="$root/scripts/medha-lint.sh"
fixture="$root/tests/fixtures/plugin/project.md"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }
check() { [ "$2" = 0 ] && ok "$1" || bad "$1"; }

cp "$fixture" "$tmp/project.md"

# A backlog task moves to in-progress and gets a Run line.
out="$(bash "$script" "$tmp/project.md" reminders "started 2026-12-01 09:00 · repo owner/name" 2>&1)"; rc=$?
[ "$rc" = 0 ]; check "start exits 0 on a backlog task" "$?"
grep -q '^\- \[ \] #task .*status::in-progress .*slug::reminders$' "$tmp/project.md"
check "the task is now in-progress" "$?"
grep -q '^  \*\*Run:\*\* started 2026-12-01 09:00 · repo owner/name$' "$tmp/project.md"
check "the Run line carries the stamp and the repo" "$?"

# Nothing is duplicated, and nothing else moves.
[ "$(grep -c 'slug::reminders' "$tmp/project.md")" = 1 ]; check "the block is not duplicated" "$?"
[ "$(grep -c 'status::in-progress' "$tmp/project.md")" = 5 ]; check "only one task changed state" "$?"

# Running it again changes nothing.
cp "$tmp/project.md" "$tmp/before.md"
bash "$script" "$tmp/project.md" reminders >/dev/null 2>&1
cmp -s "$tmp/project.md" "$tmp/before.md"; check "start is idempotent" "$?"

# A done task is refused, and the file is untouched.
cp "$tmp/project.md" "$tmp/before.md"
bash "$script" "$tmp/project.md" login-timeout >/dev/null 2>&1; rc=$?
[ "$rc" = 3 ]; check "a done task is refused with exit 3" "$?"
cmp -s "$tmp/project.md" "$tmp/before.md"; check "the refused call changes nothing" "$?"

# An unknown slug, a bad one and a missing argument are usage errors.
bash "$script" "$tmp/project.md" no-such-task >/dev/null 2>&1; rc=$?
[ "$rc" = 1 ]; check "an unknown slug exits 1" "$?"
bash "$script" "$tmp/project.md" Not_A_Slug >/dev/null 2>&1; rc=$?
[ "$rc" = 2 ]; check "a non-kebab slug exits 2" "$?"
bash "$script" >/dev/null 2>&1; rc=$?
[ "$rc" = 2 ]; check "no arguments exits 2" "$?"

# The result is still a valid board.
bash "$lint" "$tmp/project.md" >/dev/null 2>&1; rc=$?
[ "$rc" = 0 ]; check "the board still lints clean" "$?"

echo
if [ "$fails" -ne 0 ]; then
  echo "$fails check(s) failed"
  exit 1
fi
echo "start-test.sh passed"
