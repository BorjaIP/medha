#!/usr/bin/env bash
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
loop="$root/integrations/night/run.sh"
fail=0
pass() { printf 'ok   %s\n' "$1"; }
bad()  { printf 'FAIL %s\n' "$1"; fail=$((fail + 1)); }

tmp="$(mktemp -d)"
trap '[ "${KEEP:-0}" = 1 ] || rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin" "$tmp/repo" "$tmp/vault/medha/atlas"

. "$root/tests/night-loop-stubs.sh"

git -C "$tmp/repo" init -q -b main
git -C "$tmp/repo" config user.name t
git -C "$tmp/repo" config user.email t@t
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
git -C "$tmp/repo" -c user.name=t -c user.email=t@t commit -q --allow-empty -m "ahead of origin"
side=$(git -C "$tmp/repo" rev-parse HEAD)
git -C "$tmp/repo" reset -q --hard origin/main

STUB_DIR="$tmp" PATH="$tmp/bin:$PATH" QUEUE_OUT="closed first-task" \
  MEDHA="$tmp/bin/medha" VAULT="$tmp/vault" PROJECT="atlas" REPO="$tmp/repo" \
  OUT="$tmp/out" MAX_TASKS=5 bash "$loop" > "$tmp/loop.out" 2>&1
rc=$?

[ "$rc" -eq 0 ] && pass "the loop exits clean when the board empties" \
                || bad "the loop exited $rc: $(tail -3 "$tmp/loop.out")"
grep -q "the board is empty" "$tmp/out/logs/run.log" \
  && pass "it stops because the board is empty, not because of a cap" \
  || bad "no 'board is empty' line in the run log"
[ "$(ls "$tmp/out/logs"/*.receipt 2>/dev/null | wc -l)" -eq 2 ] \
  && pass "one receipt per task" \
  || bad "expected two receipts, found $(ls "$tmp/out/logs"/*.receipt 2>/dev/null | wc -l)"
grep -q "^cargo_rc: 0" "$tmp/out/logs/first-task.receipt" && grep -q "^suite_rc: 0" "$tmp/out/logs/first-task.receipt" \
  && pass "the receipt carries both exit codes" \
  || bad "receipt without the two exit codes: $(cat "$tmp/out/logs/first-task.receipt" 2>/dev/null)"
[ -s "$tmp/pr-rendered" ] && ! grep -q 'pr create' "$tmp/gh-called" \
  && pass "a green task gets a pull request, rendered by medha pr" \
  || bad "the pull request was not opened through medha pr"
[ -s "$tmp/pr-rendered" ] && [ ! -s "$tmp/pr-no-evidence" ] \
  && pass "the verified file carries the suite's own evidence" \
  || bad "medha pr was handed a verified file with no evidence line"
! grep -q 'pr merge' "$tmp/gh-called" \
  && pass "the loop never asked gh to merge" \
  || bad "the loop called pr merge"
grep -q "what the agent verified" "$tmp/out/logs/first-task.status" 2>/dev/null \
  && pass "the receipt leaves the agent's status alone" \
  || bad "the agent's status was overwritten: $(cat "$tmp/out/logs/first-task.status" 2>/dev/null)"
git -C "$tmp/origin.git" ls-tree -r --name-only task/first-task > "$tmp/tree"
grep -q '^work-first-task.txt$' "$tmp/tree" && ! grep -qi brief "$tmp/tree" \
  && pass "an agent that stages everything does not commit the brief" \
  || bad "the pushed branch holds: $(cat "$tmp/tree")"

printf '#!/usr/bin/env bash\necho "not ok 1 boom"; exit 1\n' > "$tmp/repo/tests/run.sh"
git -C "$tmp/repo" -c user.name=t -c user.email=t@t commit -qam "break the suite"
git -C "$tmp/repo" push -q origin main
printf 'third-task\n' > "$tmp/queue.txt"
: > "$tmp/gh-called"
: > "$tmp/pr-rendered"
STUB_DIR="$tmp" PATH="$tmp/bin:$PATH" \
  MEDHA="$tmp/bin/medha" VAULT="$tmp/vault" PROJECT="atlas" REPO="$tmp/repo" \
  OUT="$tmp/out2" MAX_TASKS=1 bash "$loop" > "$tmp/loop2.out" 2>&1
[ -s "$tmp/pr-rendered" ] \
  && bad "a red task still got a pull request" \
  || pass "a red task gets no pull request"
grep -q "^suite_rc: 1" "$tmp/out2/logs/third-task.receipt" 2>/dev/null \
  && pass "the red is written down in its receipt" \
  || bad "the red task's receipt does not record suite_rc: 1"

printf 'fourth-task\n' > "$tmp/queue.txt"
rm -f "$tmp/codex-called"
STUB_DIR="$tmp" PATH="$tmp/bin:$PATH" STUB_KEEP=1 CLAUDE_MODE=nocommit \
  MEDHA="$tmp/bin/medha" VAULT="$tmp/vault" PROJECT="atlas" REPO="$tmp/repo" \
  OUT="$tmp/out3" MAX_TASKS=3 bash "$loop" > "$tmp/loop3.out" 2>&1
[ -s "$tmp/codex-called" ] \
  && bad "a no-commit exit chained a second harness onto finished work" \
  || pass "a no-commit exit does not call the next driver"
grep -q "^verdict: no-commit" "$tmp/out3/logs/fourth-task.receipt" 2>/dev/null \
  && pass "the receipt names the no-commit verdict" \
  || bad "the no-commit receipt is missing: $(cat "$tmp/out3/logs/fourth-task.receipt" 2>/dev/null)"
grep -q "loop ended: 1 task" "$tmp/out3/logs/run.log" \
  && pass "a delivered task is not picked twice in the same run" \
  || bad "the loop span on a no-commit task: $(tail -3 "$tmp/out3/logs/run.log" 2>/dev/null)"

night() {
  rm -f "$tmp/started" "$tmp/claude-called"
  STUB_DIR="$tmp" PATH="$tmp/bin:$PATH" ORDER=claude \
    MEDHA="$tmp/bin/medha" VAULT="$tmp/vault" PROJECT="atlas" REPO="$tmp/repo" \
    OUT="$1" MAX_TASKS=2 bash "$loop" > "$tmp/night.out" 2>&1
}
mkdir -p "$tmp/etc"; : > "$tmp/etc/canary"
for slug in ../../etc a/b Upper 'a b' ''; do
  READY_JSON="[{\"slug\": \"$slug\", \"description\": \"x\"}]" night "$tmp/deep/out4"; rc=$?
  [ "$rc" -eq 2 ] && [ -f "$tmp/etc/canary" ] && [ ! -e "$tmp/started" ] && grep -q "refusing slug" "$tmp/night.out" \
    && pass "slug '$slug' is refused and nothing is removed" \
    || bad "slug '$slug': exit $rc, canary $(ls "$tmp/etc"), $(tail -2 "$tmp/night.out")"
done

READY_RC=4 night "$tmp/out5"; rc=$?
[ "$rc" -eq 1 ] && grep -q "medha ready failed" "$tmp/night.out" && ! grep -q "board is empty" "$tmp/night.out" \
  && pass "a failed medha ready stops the night" \
  || bad "a failed medha ready: exit $rc, $(tail -2 "$tmp/night.out")"
READY_JSON='not json' night "$tmp/out6"; rc=$?
[ "$rc" -eq 1 ] && ! grep -q "board is empty" "$tmp/night.out" \
  && pass "an unreadable medha ready stops the night" \
  || bad "an unreadable medha ready: exit $rc, $(tail -2 "$tmp/night.out")"

READY_JSON='[{"slug": "hollow-task", "title": "only a title"}]' night "$tmp/out7"; rc=$?
[ "$rc" -eq 0 ] && [ ! -e "$tmp/claude-called" ] && [ ! -e "$tmp/started" ] \
  && grep -q "^verdict: no-brief" "$tmp/out7/logs/hollow-task.receipt" && grep -q "board is empty" "$tmp/night.out" \
  && pass "a task with an empty brief is reported and skipped" \
  || bad "an empty brief: exit $rc, $(tail -2 "$tmp/night.out")"

READY_JSON='[{"slug": "logs", "description": "x"}]' night "$tmp/out8"
[ -s "$tmp/out8/logs/logs.brief.md" ] && [ -s "$tmp/out8/logs/logs.receipt" ] \
  && pass "a task called logs does not delete the logs" \
  || bad "a task called logs: $(ls "$tmp/out8/logs")"

night_order() {
  local order=$1 out=$2
  rm -f "$tmp/started" "$tmp/claude-called" "$tmp/codex-called"
  STUB_DIR="$tmp" PATH="$tmp/bin:$PATH" ORDER="$order" \
    MEDHA="$tmp/bin/medha" VAULT="$tmp/vault" PROJECT="atlas" REPO="$tmp/repo" \
    OUT="$out" MAX_TASKS=1 bash "$loop" > "$tmp/night.out" 2>&1
}

READY_JSON="[{\"slug\": \"pinned-task\", \"description\": \"pin it\", \"acceptance\": \"base::$side\"}]" \
  night_order codex "$tmp/out9"
want=$(git -C "$tmp/repo" rev-parse --short "$side")
got=$(git -C "$tmp/out9/wt/pinned-task" rev-parse --short HEAD 2>/dev/null)
[ "$got" = "$want" ] \
  && pass "a task carrying base:: gets a worktree whose HEAD is that commit" \
  || bad "pinned-task HEAD is '$got', expected '$want'"
grep -q "^commits: 0" "$tmp/out9/logs/pinned-task.receipt" 2>/dev/null \
  && pass "the commit count is measured from the pinned base" \
  || bad "the pinned receipt: $(cat "$tmp/out9/logs/pinned-task.receipt" 2>/dev/null)"
grep -q -- '--harness codex' "$tmp/started" \
  && pass "ORDER=codex hands medha start --harness codex" \
  || bad "start was called with: $(cat "$tmp/started" 2>/dev/null)"

READY_JSON='[{"slug": "free-task", "description": "no pin"}]' night_order codex "$tmp/out10"
want=$(git -C "$tmp/repo" rev-parse --short origin/main)
got=$(git -C "$tmp/out10/wt/free-task" rev-parse --short HEAD 2>/dev/null)
[ "$got" = "$want" ] \
  && pass "a task without the token still cuts from origin/main" \
  || bad "free-task HEAD is '$got', expected origin/main '$want'"

READY_JSON='[{"slug": "lost-base", "description": "pin", "acceptance": "base::1111111111111111"}]' night_order codex "$tmp/out13"
grep -q '^verdict: bad-base' "$tmp/out13/logs/lost-base.receipt" 2>/dev/null \
  && grep -q 'lost-base: its base:: is not a commit' "$tmp/out13/logs/run.log" \
  && [ ! -e "$tmp/out13/wt/lost-base" ] \
  && pass "a base:: that names no commit is skipped, never run on origin/main" \
  || bad "a base:: that names no commit: $(cat "$tmp/out13/logs/lost-base.receipt" 2>/dev/null)"

git -C "$tmp/repo" branch -q -f pinned-alias "$side"
READY_JSON='[{"slug": "named-base", "description": "pin", "acceptance": "base::pinned-alias"}]' night_order codex "$tmp/out14"
want=$(git -C "$tmp/repo" rev-parse --short pinned-alias)
got=$(git -C "$tmp/out14/wt/named-base" rev-parse --short HEAD 2>/dev/null)
[ "$got" = "$want" ] \
  && pass "a base:: that names a branch is resolved, not silently dropped" \
  || bad "named-base HEAD is '$got', expected '$want'"

READY_JSON='[{"slug": "broken-row", "description": {"x": 1}}]' night_order codex "$tmp/out15"
grep -q '^verdict: no-brief' "$tmp/out15/logs/broken-row.receipt" 2>/dev/null \
  && [ ! -e "$tmp/out15/wt/broken-row" ] \
  && pass "a row whose fields are not text is skipped, never run on origin/main" \
  || bad "a row whose fields are not text: $(cat "$tmp/out15/logs/broken-row.receipt" 2>/dev/null), $(tail -2 "$tmp/out15/logs/run.log" 2>/dev/null)"

READY_JSON='[{"slug": "labelled-task", "description": "no pin"}]' night_order claude "$tmp/out11"
grep -q -- '--harness claude-code' "$tmp/started" \
  && pass "ORDER=claude hands medha start --harness claude-code" \
  || bad "start was called with: $(cat "$tmp/started" 2>/dev/null)"

grep -q -- '--run repo .* · branch task/labelled-task · base ' "$tmp/started" \
  && pass "the run body names the repo and the branch start checks for" \
  || bad "start was called with: $(cat "$tmp/started" 2>/dev/null)"

grep -qx "$tmp/out11/wt/labelled-task" "$tmp/started-in" 2>/dev/null \
  && pass "medha start runs from inside the worktree, so the run records it as its checkout" \
  || bad "start ran in: $(cat "$tmp/started-in" 2>/dev/null)"

grep -q -- '--run ' "$tmp/started" && ! grep -qE -- '--no-baseline --worktree|--no-baseline --vault' "$tmp/started" \
  && pass "medha start hears its reason through --run and a value for --no-baseline" \
  || bad "start was called with: $(cat "$tmp/started" 2>/dev/null)"

grep -qE -- '--run repo .+ · branch task/[a-z0-9-]+ · base ' "$tmp/started" \
  && pass "the run body names the repo and the branch start checks for" \
  || bad "start was called with: $(cat "$tmp/started" 2>/dev/null)"

grep -q '^round-start' "$tmp/loop-called" \
  && pass "the night opens a round before it takes a task" \
  || bad "loop was called with: $(cat "$tmp/loop-called" 2>/dev/null)"

READY_JSON='[{"slug": "fallback-task", "description": "codex first"}]' night_order codex,claude "$tmp/out12"
grep -q "fallback-task: codex exited 1" "$tmp/out12/logs/run.log" \
  && grep -q "^driver: claude$" "$tmp/out12/logs/fallback-task.receipt" \
  && pass "the driver that failed and the driver that ran are both recorded" \
  || bad "the fallback: $(cat "$tmp/out12/logs/fallback-task.receipt" 2>/dev/null)"

READY_JSON='[{"slug": "refused-task", "description": "cap reached"}]' START_RC=7 night "$tmp/out16"; rc=$?
grep -q '^verdict: refused-7$' "$tmp/out16/logs/refused-task.receipt" 2>/dev/null \
  && [ ! -e "$tmp/claude-called" ] && [ ! -e "$tmp/out16/wt/refused-task" ] \
  && pass "a medha start refusal (exit 7) skips the task and invokes no driver" \
  || bad "a refused start: exit $rc, $(cat "$tmp/out16/logs/refused-task.receipt" 2>/dev/null)"

want="The worktree you own is \`$tmp/out/wt/first-task\`"
grep -qF "$want" "$tmp/out/logs/first-task.brief.md" && ! grep -qF "$tmp/repo" "$tmp/out/logs/first-task.brief.md" \
  && pass "the brief names the worktree, not the project checkout" \
  || bad "the brief says: $(grep 'worktree you own' "$tmp/out/logs/first-task.brief.md")"

READY_JSON='[{"slug": "dying-task", "description": "killed"}]' CLAUDE_MODE=die night "$tmp/out17"
git -C "$tmp/origin.git" ls-tree -r --name-only task/dying-task > "$tmp/tree-dying" 2>/dev/null
grep -q '^partial-dying-task.txt$' "$tmp/tree-dying" \
  && git -C "$tmp/origin.git" log -1 --pretty=%s task/dying-task | grep -qx 'wip(dying-task): driver exited 124' \
  && pass "a driver killed at 124 leaves its work committed on the remote branch" \
  || bad "the dying driver's branch: $(cat "$tmp/tree-dying" 2>/dev/null)"
[ -e "$tmp/out17/wt/dying-task/.git" ] \
  && pass "the worktree of a killed driver is kept" \
  || bad "the worktree of a killed driver was removed"

git -C "$tmp/out17/wt/dying-task" -c user.name=t -c user.email=t@t commit -q --allow-empty -m "unpushed"
READY_JSON='[{"slug": "dying-task", "description": "again"}]' night "$tmp/out17"
grep -q '^verdict: tree-kept$' "$tmp/out17/logs/dying-task.receipt" 2>/dev/null && [ ! -e "$tmp/claude-called" ] \
  && pass "a worktree with unpushed commits is not wiped by the next night" \
  || bad "an old tree with unpushed work: $(cat "$tmp/out17/logs/dying-task.receipt" 2>/dev/null)"

sleep 30 & held=$!
mkdir -p "$tmp/out18"
printf 'pid=%s\nhost=%s\nstarted=1\nexpires=%s\n' "$held" "$(uname -n)" "$(( $(date +%s) + 600 ))" > "$tmp/out18/night.lease"
READY_JSON='[{"slug": "leased-task", "description": "x"}]' night "$tmp/out18"; rc=$?
[ "$rc" -eq 0 ] && grep -q "lease held by $held" "$tmp/night.out" && [ ! -e "$tmp/claude-called" ] && [ ! -e "$tmp/started" ] \
  && grep -q "^pid=$held$" "$tmp/out18/night.lease" \
  && pass "a second run against a held lease exits 0 and dispatches nothing" \
  || bad "a held lease: exit $rc, $(tail -2 "$tmp/night.out")"
kill "$held" 2>/dev/null; wait "$held" 2>/dev/null

printf 'pid=%s\nhost=%s\nstarted=1\nexpires=%s\n' "$held" "$(uname -n)" "$(( $(date +%s) + 600 ))" > "$tmp/out18/night.lease"
READY_JSON='[{"slug": "reclaimed-task", "description": "x"}]' night "$tmp/out18"
[ -e "$tmp/claude-called" ] && [ ! -e "$tmp/out18/night.lease" ] \
  && pass "a lease whose pid is gone is reclaimed, and released when the night ends" \
  || bad "a dead holder: $(tail -2 "$tmp/night.out")"

printf 'pid=1\nhost=%s\nstarted=1\nexpires=%s\n' "$(uname -n)" "$(( $(date +%s) - 5 ))" > "$tmp/out18/night.lease"
READY_JSON='[{"slug": "expired-task", "description": "x"}]' night "$tmp/out18"
[ -e "$tmp/claude-called" ] \
  && pass "an expired lease is reclaimed even if its pid is alive" \
  || bad "an expired lease: $(tail -2 "$tmp/night.out")"

digest=$(ls "$tmp/out"/digest-*.md 2>/dev/null | head -1)
grep -q "^- attempts: 2$" "$digest" && grep -q '^| first-task | pull-request | #7 | merged |' "$digest" \
  && grep -q "^closed first-task$" "$digest" && grep -q "^nothing waits on you$" "$digest" \
  && pass "a green night leaves a digest that says nothing waits on you" \
  || bad "the green digest: $(cat "$digest" 2>/dev/null)"

printf '#!/usr/bin/env bash\necho "all tests passed"\n' > "$tmp/repo/tests/run.sh"
git -C "$tmp/repo" -c user.name=t -c user.email=t@t commit -qam "fix the suite"
git -C "$tmp/repo" push -q origin main
sleep 30 & other=$!
READY_JSON='[{"slug": "lease-task", "description": "x"}]' LOSE_LEASE=$other night "$tmp/out19"
digest=$(ls "$tmp/out19"/digest-*.md 2>/dev/null | head -1)
grep -q "the night lease was lost" "$digest" && grep -q "^- attempts: 1$" "$digest" \
  && pass "a night that ends at the lease still leaves a digest" \
  || bad "the lease digest: $(cat "$digest" 2>/dev/null)"
kill "$other" 2>/dev/null; wait "$other" 2>/dev/null

READY_JSON='[{"slug": "red-task", "description": "x"}]' PR_JSON='{"state":"OPEN","statusCheckRollup":[{"name":"owner_merge","status":"WAITING"},{"name":"suite","status":"COMPLETED","conclusion":"FAILURE"}]}' night "$tmp/out20"
digest=$(ls "$tmp/out20"/digest-*.md 2>/dev/null | head -1)
grep -q '`owner_merge` is waiting for you' "$digest" && grep -q 'check `suite` is red' "$digest" \
  && ! grep -q "nothing waits on you" "$digest" \
  && pass "a pending owner_merge and a red check are listed under what waits on you" \
  || bad "the open-PR digest: $(cat "$digest" 2>/dev/null)"

printf '#!/usr/bin/env bash\necho "not ok 1 boom"; exit 1\n' > "$tmp/repo/tests/run.sh"
git -C "$tmp/repo" -c user.name=t -c user.email=t@t commit -qam "break the suite once more"
git -C "$tmp/repo" push -q origin main
READY_JSON='[{"slug": "bad-task", "description": "x"}]' night "$tmp/out21"
digest=$(ls "$tmp/out21"/digest-*.md 2>/dev/null | head -1)
grep -q '^| bad-task | red | - | - |' "$digest" && grep -q '`bad-task` ended red with no pull request' "$digest" \
  && pass "a red verdict with no pull request waits on a person" \
  || bad "the red digest: $(cat "$digest" 2>/dev/null)"

if [ "$fail" -gt 0 ]; then
  printf '%s failure(s)\n' "$fail" >&2
  exit 1
fi
echo "night loop: all checks passed"
