#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"

{
  task backlog high dollars ' budget::5usd'
  task backlog high attempts ' budget::1a'
  task backlog high calls ' budget::5c'
  task backlog high turns ' turns::3'
  task backlog high fallback ''
} | proj 5
out="$(in_repo run --project atlas --dry-run --budget 4usd -- true)"
[ "$(grep -c 'skipped: no budget' <<< "$out")" = 5 ]
check "only wall or token caps qualify a run" "$?"
out="$(in_repo run --project atlas --dry-run --budget 5m -- true)"
[ "$(grep -c 'skipped: no budget' <<< "$out")" = 3 ] && grep -q 'dollars .*skipped: no budget' <<< "$out"
check "a declared task budget replaces the fallback just as in exec" "$?"

{ task backlog high t-ok ' budget::5m'; } | proj 5
cp "$note" "$tmp/before.md"
out="$(in_repo run --project atlas --dry-run -- "${driver[@]}")"; rc=$?
[ "$rc" = 0 ] && printf '%s\n' "$out" | grep -q "t-ok -> $repo/.medha/wt/t-ok" && printf '%s\n' "$out" | grep -q 'review slots free 5 of 5'
check "--dry-run prints the schedule and exits 0" "$?"
cmp -s "$note" "$tmp/before.md" && [ ! -e "$repo/.medha" ] && [ ! -e "$MEDHA_VAULT/medha/atlas/logs" ]
check "--dry-run changes neither the ledger, the logs nor the repository" "$?"

out="$(in_repo run --project atlas)"; rc=$?
[ "$rc" = 2 ] && printf '%s\n' "$out" | grep -q 'usage: medha run'
check "a missing -- command is a usage error" "$?"
out="$(in_repo run --project atlas --tasks 0 -- true)"; rc=$?
[ "$rc" = 2 ]; check "--tasks 0 is a usage error" "$?"

{
  task backlog high t-ok ' budget::5m touch::done.txt'
  echo '    Keep  spacing and line breaks.'
  echo '  **Acceptance:** Check done.txt'
  echo '  **Check:** id: done · kind: file-contains · path: done.txt · text: ok'
  echo '  **Scope:** Only the result file'
  task backlog medium t-fail ' budget::5m'
  task backlog medium t-red ' budget::5m'
  task backlog low t-nocap ''
} | proj 5
done_before="$(done_rows)"
out="$(in_repo run --project atlas --tasks 3 -- "${driver[@]}")"; rc=$?
[ "$rc" = 0 ] && printf '%s\n' "$out" | grep -q 'stop: tasks (3 attempted)'
check "--tasks 3 attempts three tasks and stops with exit 0" "$?"
brief="$repo/.medha/briefs/t-ok.md"
grep -qx '## Goal' "$brief" && grep -qx 't-ok' "$brief" &&
  grep -qx '## Intent' "$brief" && grep -qx 'Complete the task.' "$brief" &&
  grep -qx '    Keep  spacing and line breaks.' "$brief" &&
  grep -qx '## Constraints' "$brief" && grep -Fq 'touch::done.txt' "$brief" &&
  grep -Fq '**Scope:** Only the result file' "$brief" &&
  grep -qx '## Acceptance' "$brief" && grep -qx 'Check done.txt' "$brief" &&
  grep -qx '## Checks' "$brief" &&
  grep -qxF -- '- id: done · kind: file-contains · path: done.txt · text: ok' "$brief"
check "run separates goal, verbatim intent, constraints, acceptance and its checks" "$?"
! grep -qx '## Constraints' "$repo/.medha/briefs/t-fail.md"
check "run omits empty constraints" "$?"
[ "$(status_of t-ok)" = status::review ] && block t-ok | grep -q 'outcome passed' && block t-ok | grep -q '\*\*Baseline:\*\* red'
check "a ready task ends in review with outcome passed and a baseline" "$?"
block t-ok | grep -q "checkout:$repo/.medha/wt/t-ok" && block t-ok | grep -q "\*\*Worktree:\*\* $repo/.medha/wt/t-ok"
check "its Run line records the worktree as the checkout" "$?"
block t-ok | grep -q '\*\*Trace:\*\*.*PR https://github.com/o/r/pull/7'
check "its trace names the pull request" "$?"
grep -q "^t-ok|$repo/.medha/wt/t-ok|run-[0-9]*-[0-9]*|t-ok|atlas$" "$LOG"
check "the driver ran in the worktree with MEDHA_RUN, MEDHA_TASK and MEDHA_PROJECT" "$?"
[ "$(status_of t-fail)" = status::blocked ] && block t-fail | grep -q 'driver exited 3'
check "a failing driver ends blocked with the reason" "$?"
[ "$(status_of t-red)" = status::blocked ] && block t-red | grep -q 'blocked: verify'
check "a failing verify ends blocked with the reason" "$?"
! grep -q 'status::in-progress' "$note"; check "no task is left in progress" "$?"
[ "$(done_rows)" = "$done_before" ]; check "the done rows are identical before and after" "$?"
! grep -qE '^merge|pr merge' "$GHLOG" && grep -q '^pr create' "$GHLOG"
check "gh opened a pull request and never saw pr merge" "$?"
git --git-dir="$tmp/origin.git" rev-parse --verify -q refs/heads/task/t-ok > /dev/null
check "the reviewed branch was pushed to origin" "$?"
[ "$(status_of t-nocap)" = status::backlog ]; check "the task with no cap was not launched" "$?"
[ "$(grep -c '^t-nocap|' "$LOG")" = 0 ]; check "the uncapped task never reached the driver" "$?"
grep -q ' · run-started · - · run run-' "$MEDHA_VAULT"/medha/atlas/logs/*.md && grep -q ' · review · t-ok · run run-' "$MEDHA_VAULT"/medha/atlas/logs/*.md && grep -q ' · blocked · t-fail · run run-' "$MEDHA_VAULT"/medha/atlas/logs/*.md
check "the run id and one event per outcome are logged" "$?"
[ "$(cd "$repo" && git status --porcelain | wc -l | tr -d ' ')" = 0 ]; check "the repository stays clean: .medha is ignored by its own .gitignore" "$?"

out="$(in_repo run --project atlas --tasks 5 -- "${driver[@]}")"; rc=$?
[ "$rc" = 0 ] && printf '%s\n' "$out" | grep -q 't-nocap: skipped: no budget' && printf '%s\n' "$out" | grep -q 'stop: drained'
check "an uncapped task is reported skipped: no budget and the queue drains" "$?"
out="$(in_repo run --project atlas --tasks 1 --budget 5m -- "${driver[@]}")"; rc=$?
[ "$rc" = 0 ] && [ "$(status_of t-nocap)" = status::review ]
check "--budget lets a task that declares none reach review" "$?"
{ task backlog high t-slow ''; } | proj 5
start_ts="$(date +%s)"
out="$(in_repo run --project atlas --tasks 1 --budget 1s -- "${driver[@]}")"; rc=$?
elapsed=$(( $(date +%s) - start_ts ))
[ "$(status_of t-slow)" = status::blocked ] && [ "$elapsed" -lt 7 ]
check "--budget caps a task that declares none: the 1s wall cap stops the driver" "$?"

{
  task review 'high' t-held ''
  task backlog high t-more ' budget::5m'
} | proj 1
out="$(in_repo run --project atlas --tasks 2 -- "${driver[@]}")"; rc=$?
[ "$rc" = 22 ] && printf '%s\n' "$out" | grep -q 'stop: review-cap' && [ "$(status_of t-more)" = status::backlog ]
check "a full review queue stops the run with review-cap, exit 22" "$?"
! grep -rq 'override-wip' "$note" "$MEDHA_VAULT"/medha/atlas/logs/ 2>/dev/null; check "--override-wip never appears" "$?"

{ task backlog high t-nopr ' budget::5m'; } | proj 5
: > "$GHLOG"
out="$(in_repo run --project atlas --no-pr -- "${driver[@]}")"; rc=$?
[ "$rc" = 0 ] && [ "$(status_of t-nopr)" = status::review ] && block t-nopr | grep -qE '\*\*Trace:\*\* commit [0-9a-f]{7}'
check "--no-pr reviews with the commit as the trace" "$?"
[ ! -s "$GHLOG" ] && ! git --git-dir="$tmp/origin.git" rev-parse --verify -q refs/heads/task/t-nopr > /dev/null
check "--no-pr neither pushes nor calls gh" "$?"

{ task backlog high t-push ' budget::5m'; } | proj 5
printf '#!/bin/sh\nexit 1\n' > "$tmp/origin.git/hooks/pre-receive"
chmod +x "$tmp/origin.git/hooks/pre-receive"
refs_before="$(git --git-dir="$tmp/origin.git" for-each-ref)"
out="$(in_repo run --project atlas -- "${driver[@]}")"; rc=$?
refs_after="$(git --git-dir="$tmp/origin.git" for-each-ref)"
rm -f "$tmp/origin.git/hooks/pre-receive"
[ "$(status_of t-push)" = status::blocked ] && block t-push | grep -q 'blocked: push'
check "a failed push blocks the task with the reason" "$?"
[ -n "$refs_before" ] && [ "$refs_before" = "$refs_after" ]
check "a failed push deletes nothing on the remote and leaves its refs unchanged" "$?"

git -C "$repo" update-ref refs/remotes/origin/trunk HEAD
git -C "$repo" symbolic-ref refs/remotes/origin/HEAD refs/remotes/origin/trunk
task backlog high t-base ' budget::5m' | proj 5
: > "$GHLOG"
out="$(in_repo run --project atlas -- "${driver[@]}")"; rc=$?
[ "$rc" = 0 ] && grep -q '^pr create .*--base trunk' "$GHLOG"
check "the pull request targets the default branch of origin" "$?"

task backlog high ../escape ' budget::5m' | proj 5
out="$(in_repo run --project atlas --dry-run -- "${driver[@]}")"; rc=$?
[ "$rc" = 0 ] && [[ "$out" != *'/wt/../escape'* ]] && [[ "$out" == *'not a task slug'* ]]
check "the schedule rejects unsafe slugs before constructing paths" "$?"
: > "$LOG"
out="$(in_repo run --project atlas -- "${driver[@]}")"; rc=$?
[ "$rc" = 0 ] && [ ! -e "$repo/.medha/escape.md" ] && [ ! -s "$LOG" ]
check "an unsafe slug cannot write a brief outside briefs or launch a driver" "$?"
[ "$(status_of ../escape)" = status::blocked ] && block ../escape | grep -q 'blocked: .*not a task slug'
check "an unsafe slug is blocked with the reason" "$?"

{
  task backlog high t-race ' budget::5m'
  task backlog low t-next ' budget::5m'
} | proj 5
cat > "$repo/.git/hooks/post-checkout" <<'EOF'
#!/usr/bin/env bash
sed -i.bak '/slug::t-race /s/status::backlog/status::in-progress/' "$MEDHA_VAULT/medha/atlas/project.md"
EOF
chmod +x "$repo/.git/hooks/post-checkout"
out="$(in_repo run --project atlas --tasks 1 --no-pr -- "${driver[@]}")"; rc=$?
[ "$rc" = 0 ] && [ "$(status_of t-race)" = status::in-progress ] && [[ "$out" == *'t-race: skipped'* ]] && ! grep -q '^t-race|' "$LOG"
check "a competing start is skipped without blocking the other writer" "$?"
[ "$(status_of t-next)" = status::review ]
check "a skipped start leaves the attempt available for the next task" "$?"

mkdir -p "$MEDHA_VAULT/medha/atlas/.medha"
: > "$MEDHA_VAULT/medha/atlas/.medha/stop"
{ task backlog high t-halt ' budget::5m'; } | proj 5
out="$(in_repo run --project atlas -- "${driver[@]}")"; rc=$?
[ "$rc" = 0 ] && printf '%s\n' "$out" | grep -q 'stop: stop-file' && [ "$(status_of t-halt)" = status::backlog ]
check "a stop file ends the run before the next task" "$?"

out="$("$bin" --help)"
printf '%s\n' "$out" | grep -qE '^  run '; check "medha --help lists run" "$?"

finish "all run verb checks passed"
