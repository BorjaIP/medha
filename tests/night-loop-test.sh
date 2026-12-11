#!/usr/bin/env bash
# Proves the board loop iterates until the board is empty, keeps a receipt per task, never merges,
# and only opens a pull request when both suites are green.
# Usage: bash tests/night-loop-test.sh
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
loop="$root/integrations/night/run.sh"
fail=0
pass() { printf 'ok   %s\n' "$1"; }
bad()  { printf 'FAIL %s\n' "$1"; fail=$((fail + 1)); }

tmp="$(mktemp -d)"
trap '[ "${KEEP:-0}" = 1 ] || rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin" "$tmp/repo" "$tmp/vault/medha/atlas"

# ── stubs ────────────────────────────────────────────────────────────────────
cat > "$tmp/bin/medha" <<'STUB'
#!/usr/bin/env bash
d="${STUB_DIR:?}"; verb=${1:-}; shift || true
case "$verb" in
  ready)
    printf '%s' "$(cat "$d/queue.txt" 2>/dev/null || echo '')" | python3 -c '
import json,sys
rows=[r for r in sys.stdin.read().split() if r]
print(json.dumps([{"slug": rows[0]}] if rows else []))'
    ;;
  start) [ "${STUB_KEEP:-0}" = 1 ] || sed -i '1d' "$d/queue.txt" ;;
  queue) [ -f "$d/merged-closed" ] || echo used >> "$d/accept-merged"; : ;;
  loop) exit 0 ;;
esac
STUB

# One task per call, in the order the stub board lists them.
cat > "$tmp/bin/claude" <<'STUB'
#!/usr/bin/env bash
[ "${1:-}" = "--help" ] && { echo "  --permission-mode <MODE>"; exit 0; }
[ "${CLAUDE_MODE:-}" = nocommit ] && exit 0
[ -f .git ] || [ -d .git ] || exit 1
echo "work for ${PWD##*/}" > "work-${PWD##*/}.txt"
git add -A && git -c user.name=t -c user.email=t@t commit -qm "do the task"
exit 0
STUB

cat > "$tmp/bin/cargo" <<'STUB'
#!/usr/bin/env bash
echo "test result: ok. 1 passed"; exit 0
STUB

cat > "$tmp/bin/gh" <<'STUB'
#!/usr/bin/env bash
printf '%s\n' "$*" >> "${STUB_DIR:?}/gh-called"
case "$1 $2" in
  "auth status") exit 0 ;;
  "pr create") echo "https://example.invalid/pr/7" ;;
  "pr merge") echo "MERGE WAS CALLED" >&2; exit 1 ;;
esac
exit 0
STUB

chmod +x "$tmp/bin/medha" "$tmp/bin/claude" "$tmp/bin/cargo" "$tmp/bin/gh"

# ── fixture repo and board ───────────────────────────────────────────────────
git -C "$tmp/repo" init -q -b main
mkdir -p "$tmp/repo/tests"
printf '#!/usr/bin/env bash\necho "all tests passed"\n' > "$tmp/repo/tests/run.sh"
printf 'x\n' > "$tmp/repo/README.md"
git -C "$tmp/repo" add -A
git -C "$tmp/repo" -c user.name=t -c user.email=t@t commit -qm "base"
git init -q --bare "$tmp/origin.git"
git -C "$tmp/repo" remote add origin "$tmp/origin.git"
git -C "$tmp/repo" push -q origin main

printf '# atlas\n' > "$tmp/vault/medha/atlas/project.md"
printf 'first-task\nsecond-task\n' > "$tmp/queue.txt"
: > "$tmp/gh-called"

# ── the loop ─────────────────────────────────────────────────────────────────
STUB_DIR="$tmp" PATH="$tmp/bin:$PATH" \
  MEDHA="$tmp/bin/medha" VAULT="$tmp/vault" PROJECT="atlas" REPO="$tmp/repo" \
  OUT="$tmp/out" MAX_TASKS=5 bash "$loop" > "$tmp/loop.out" 2>&1
rc=$?

[ "$rc" -eq 0 ] && pass "the loop exits clean when the board empties" \
                || bad "the loop exited $rc: $(tail -3 "$tmp/loop.out")"
grep -q "the board is empty" "$tmp/out/logs/run.log" \
  && pass "it stops because the board is empty, not because of a cap" \
  || bad "no 'board is empty' line in the run log"
[ "$(ls "$tmp/out/logs"/*.status 2>/dev/null | wc -l)" -eq 2 ] \
  && pass "one receipt per task" \
  || bad "expected two receipts, found $(ls "$tmp/out/logs"/*.status 2>/dev/null | wc -l)"
grep -q "^cargo_rc: 0" "$tmp/out/logs/first-task.status" && grep -q "^suite_rc: 0" "$tmp/out/logs/first-task.status" \
  && pass "the receipt carries both exit codes" \
  || bad "receipt without the two exit codes: $(cat "$tmp/out/logs/first-task.status" 2>/dev/null)"
grep -q 'pr create' "$tmp/gh-called" \
  && pass "a green task gets a pull request" \
  || bad "no pull request was opened for a green task"
! grep -q 'pr merge' "$tmp/gh-called" \
  && pass "the loop never asked gh to merge" \
  || bad "the loop called pr merge"

# A red suite must stop the pull request and keep the branch.
printf '#!/usr/bin/env bash\necho "not ok 1 boom"; exit 1\n' > "$tmp/repo/tests/run.sh"
git -C "$tmp/repo" -c user.name=t -c user.email=t@t commit -qam "break the suite"
git -C "$tmp/repo" push -q origin main
printf 'third-task\n' > "$tmp/queue.txt"
: > "$tmp/gh-called"
STUB_DIR="$tmp" PATH="$tmp/bin:$PATH" \
  MEDHA="$tmp/bin/medha" VAULT="$tmp/vault" PROJECT="atlas" REPO="$tmp/repo" \
  OUT="$tmp/out2" MAX_TASKS=1 bash "$loop" > "$tmp/loop2.out" 2>&1
grep -q 'pr create' "$tmp/gh-called" \
  && bad "a red task still got a pull request" \
  || pass "a red task gets no pull request"
grep -q "^suite_rc: 1" "$tmp/out2/logs/third-task.status" 2>/dev/null \
  && pass "the red is written down in its receipt" \
  || bad "the red task's receipt does not record suite_rc: 1"



# A clean exit with no commit is a verdict, not a failure: no second harness, no repeat.
printf 'fourth-task\n' > "$tmp/queue.txt"
: > "$tmp/codex-called"
STUB_DIR="$tmp" PATH="$tmp/bin:$PATH" STUB_KEEP=1 CLAUDE_MODE=nocommit \
  MEDHA="$tmp/bin/medha" VAULT="$tmp/vault" PROJECT="atlas" REPO="$tmp/repo" \
  OUT="$tmp/out3" MAX_TASKS=3 bash "$loop" > "$tmp/loop3.out" 2>&1
[ -s "$tmp/codex-called" ] \
  && bad "a no-commit exit chained a second harness onto finished work" \
  || pass "a no-commit exit does not call the next driver"
grep -q "^verdict: no-commit" "$tmp/out3/logs/fourth-task.status" 2>/dev/null \
  && pass "the receipt names the no-commit verdict" \
  || bad "the no-commit receipt is missing: $(cat "$tmp/out3/logs/fourth-task.status" 2>/dev/null)"
grep -q "loop ended: 1 task" "$tmp/out3/logs/run.log" \
  && pass "a delivered task is not picked twice in the same run" \
  || bad "the loop span on a no-commit task: $(tail -3 "$tmp/out3/logs/run.log" 2>/dev/null)"

if [ "$fail" -gt 0 ]; then
  printf '%s failure(s)\n' "$fail" >&2
  exit 1
fi
echo "night loop: all checks passed"
