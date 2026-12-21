#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"

{ task backlog high t-orphan ' budget::5m'; } | proj 5
: > "$GHLOG"
out="$(GH_AFTER_CREATE=t-orphan in_repo run --project atlas -- "${driver[@]}")"; rc=$?
grep -q '^pr create' "$GHLOG" && [ "$(status_of t-orphan)" = status::blocked ] && block t-orphan | grep -q 'https://github.com/o/r/pull/7'
check "a failure after the pull request opened names the pull request in the block reason" "$?"

{ task backlog high t-interrupt ' budget::5m'; } | proj 5
out="$(cd "$repo" && bash -c 'export GH_INTERRUPT=$$; exec "$@"' _ "$bin" run --project atlas -- "${driver[@]}" 2>&1)"; rc=$?
[ "$rc" = 130 ] && printf '%s\n' "$out" | grep -q 't-interrupt: interrupted'
check "an interrupt after opening the pull request stops the run with exit 130" "$?"
orphan='left behind: PR https://github.com/o/r/pull/7 on branch task/t-interrupt'
printf '%s\n' "$out" | grep -Fq "$orphan"
check "the interrupt report names the pull request and branch left behind" "$?"
case "$(status_of t-interrupt)" in
  status::blocked) block t-interrupt | grep -Fq "blocked: interrupted · $orphan" ;;
  status::in-progress) printf '%s\n' "$out" | grep -q 'still in-progress' ;;
  *) false ;;
esac
check "the block reason names the orphan unless the interrupt prevented blocking" "$?"

{ task backlog high t-dirty ' budget::5m'; } | proj 5
: > "$GHLOG"
out="$(in_repo run --project atlas -- "${driver[@]}")"; rc=$?
[ "$(status_of t-dirty)" = status::blocked ] && block t-dirty | grep -q 'uncommitted changes the PR would not carry' && block t-dirty | grep -q 'leftover.txt'
check "a worktree with uncommitted files is blocked and the files are named" "$?"
! grep -q '^pr create' "$GHLOG" && ! git --git-dir="$tmp/origin.git" rev-parse --verify -q refs/heads/task/t-dirty > /dev/null
check "a dirty worktree is neither pushed nor opened as a pull request" "$?"

{ task backlog high t-fail ' budget::5m'; } | proj 5
out="$(in_repo run --project atlas -- "${driver[@]}")"; rc=$?
[ "$rc" = 6 ] && printf '%s\n' "$out" | grep -q 't-fail: blocked'
check "a run whose every attempted task ended blocked exits 6" "$?"

{ task backlog high t-single ' budget::5m'; } | proj 5
out="$(in_repo run --project atlas -- "${driver[@]}")"; rc=$?
[ "$(block t-single | grep -o 'checkout:' | wc -l | tr -d ' ')" = 1 ]
check "the Run line carries a single checkout token" "$?"

git -C "$repo" checkout -q -b develop
echo dev > "$repo/dev.txt"; git -C "$repo" add -A; git -C "$repo" commit -qm "chore: develop"
git -C "$repo" push -q origin develop
dev_sha="$(git -C "$repo" rev-parse --short HEAD)"
git -C "$repo" checkout -q -b feature/wip main
echo wip > "$repo/wip.txt"; git -C "$repo" add -A; git -C "$repo" commit -qm "feat: unmerged work"
wip_sha="$(git -C "$repo" rev-parse --short HEAD)"

{ task backlog high t-main ' budget::5m'; } | proj 5
: > "$GHLOG"
out="$(in_repo run --project atlas -- "${driver[@]}")"; rc=$?
[ "$(status_of t-main)" = status::review ] && ! git -C "$repo" ls-tree -r --name-only task/t-main | grep -q '^wip.txt$' && grep -q '^pr create.*--base main' "$GHLOG"
check "run from a feature branch cuts the task from origin/main, not from HEAD" "$?"

{ task backlog high t-dev ' budget::5m'; } | proj 5
: > "$GHLOG"
out="$(in_repo run --project atlas --base develop -- "${driver[@]}")"; rc=$?
[ "$(status_of t-dev)" = status::review ] && git -C "$repo" ls-tree -r --name-only task/t-dev | grep -q '^dev.txt$' && ! git -C "$repo" ls-tree -r --name-only task/t-dev | grep -q '^wip.txt$' && grep -q '^pr create.*--base develop' "$GHLOG"
check "--base develop cuts from origin/develop and opens the pull request against it" "$?"
block t-dev | grep -q "Baseline:.* · $dev_sha · " && ! block t-dev | grep -q "$wip_sha"
check "the baseline is measured on the commit the worktree was cut from" "$?"

{ task backlog high t-nobase ' budget::5m'; } | proj 5
out="$(in_repo run --project atlas --base nowhere -- "${driver[@]}")"; rc=$?
[ "$rc" = 6 ] && [ "$(status_of t-nobase)" = status::backlog ] && [ ! -e "$repo/.medha/wt/t-nobase" ]
check "a base that exists nowhere refuses the run with exit 6" "$?"
git -C "$repo" checkout -q main

finish "all run ship checks passed"
