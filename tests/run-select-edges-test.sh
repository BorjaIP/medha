#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"

proj 5 <<'TASK'
- [ ] #task owner::agent status::backlog priority::high type::chore slug::empty budget::5m
  **Title:** Empty
  **Description:**
  **Acceptance:**
TASK
out="$(in_repo run --project atlas --no-pr -- "${driver[@]}")"
grep -q 'empty: skipped: no-brief' <<< "$out" && [ "$(status_of empty)" = status::backlog ] &&
  [ ! -s "$LOG" ] && [ ! -e "$repo/.medha/wt/empty" ]
check "an empty brief stays in the backlog without a launch" "$?"

pin="$(git -C "$repo" rev-parse HEAD)"
git -C "$repo" commit --allow-empty -qm 'chore: advance main'
git -C "$repo" push -q origin main
{
  task backlog high invalid ' budget::5m'
  echo '  **Acceptance:** base::deadbeefdeadbeefdeadbeefdeadbeefdeadbeef'
  task backlog high pinned ' budget::5m'
  echo "  **Acceptance:** base::missing, use base::$pin;"
  task backlog high header " budget::5m base::$pin"
} | proj 5
out="$(in_repo run --project atlas --tasks 2 --no-pr -- "${driver[@]}")"
grep -q 'invalid: skipped: bad-base' <<< "$out" && block invalid | grep -q 'Note:.*bad-base' &&
  ! grep -q '^invalid|' "$LOG" && [ ! -e "$repo/.medha/wt/invalid" ]
check "a bad base is noted without launching or falling back" "$?"
[ "$(git -C "$repo" rev-parse task/pinned^)" = "$pin" ] &&
  [ "$(git -C "$repo" rev-parse task/header^)" = "$pin" ] && grep -q '2 attempted' <<< "$out"
check "a brief or header pin sets the exact parent and skips cost no attempts" "$?"

task backlog high idle ' budget::5m' | proj 5
out="$(in_repo run --project atlas -- true)"
grep -q 'idle: blocked (no-commit)' <<< "$out" && [ "$(status_of idle)" = status::blocked ] &&
  block idle | grep -q 'Note:.*no-commit' && ! grep -q '^pr create' "$GHLOG" &&
  ! git --git-dir="$tmp/origin.git" rev-parse --verify -q refs/heads/task/idle >/dev/null
check "a successful driver without a commit is blocked before verification or publication" "$?"
finish "run selection edges passed"
