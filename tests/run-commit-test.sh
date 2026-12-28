#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"

unset GIT_AUTHOR_NAME GIT_AUTHOR_EMAIL GIT_COMMITTER_NAME GIT_COMMITTER_EMAIL
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
git -C "$repo" config user.name 'Config Owner'
git -C "$repo" config user.email owner@example.invalid
echo '*.log' > "$repo/.gitignore"
git -C "$repo" add .gitignore && git -C "$repo" commit -qm 'chore: ignore logs'
git -C "$repo" push -q origin main

cat > "$tmp/edit.sh" <<'EOS'
#!/usr/bin/env bash
case "$1" in
  idle) exit 0 ;;
  fail) echo done > done.txt; exit 3 ;;
  red) echo x > other.txt ;;
  mine) echo done > done.txt; git add done.txt; git commit -qm 'feat: mine' ;;
  *)
    echo done > done.txt
    echo changed > a.txt
    mkdir -p sub
    echo new > sub/new.txt
    echo noise > debug.log ;;
esac
EOS
chmod +x "$tmp/edit.sh"
editor=("$tmp/edit.sh" '{slug}')
added() { git -C "$repo" rev-list --count "main..task/$1"; }
pushed() { git --git-dir="$tmp/origin.git" rev-parse --verify -q "refs/heads/task/$1" > /dev/null; }

task backlog high edit ' budget::5m' | proj 5
out="$(in_repo run --project atlas --commit -- "${editor[@]}")"; rc=$?
[ "$rc" = 0 ] && [ "$(status_of edit)" = status::review ]
check "--commit takes an uncommitted driver to review" "$?"
[ "$(added edit)" = 1 ]
check "--commit adds exactly one commit" "$?"
[ "$(git -C "$repo" log -1 --format='%an <%ae>|%cn <%ce>' task/edit)" = 'Config Owner <owner@example.invalid>|Config Owner <owner@example.invalid>' ]
check "the commit is authored and committed by the configured git user" "$?"
[ "$(git -C "$repo" log -1 --format=%B task/edit)" = 'chore(edit): edit' ]
check "the message is a one-line Conventional Commit subject with no trailers" "$?"
[ "$(git -C "$repo" show --name-only --format= task/edit | sort | tr '\n' ' ')" = 'a.txt done.txt sub/new.txt ' ]
check "the commit carries every change and leaves ignored files out" "$?"
grep -q 'edit: committed a.txt, done.txt, sub/new.txt' <<< "$out"
check "the output lists the committed files" "$?"
pushed edit && grep -q '^pr create' "$GHLOG"
check "the runner commit is published" "$?"

task backlog high mine ' budget::5m' | proj 5
out="$(in_repo run --project atlas --commit -- "${editor[@]}")"
[ "$(status_of mine)" = status::review ] && [ "$(added mine)" = 1 ] &&
  [ "$(git -C "$repo" log -1 --format=%s task/mine)" = 'feat: mine' ]
check "a driver that committed its own work gets no extra commit" "$?"

: > "$GHLOG"
task backlog high idle ' budget::5m' | proj 5
out="$(in_repo run --project atlas --commit -- "${editor[@]}")"
grep -q 'idle: blocked (no-commit)' <<< "$out" && [ "$(added idle)" = 0 ]
check "a driver that changes nothing is still blocked as no-commit" "$?"

task backlog high fail ' budget::5m' | proj 5
out="$(in_repo run --project atlas --commit -- "${editor[@]}")"
[ "$(status_of fail)" = status::blocked ] && block fail | grep -q 'driver exited 3' && [ "$(added fail)" = 0 ]
check "a failing driver leaves no commit" "$?"

task backlog high red ' budget::5m' | proj 5
out="$(in_repo run --project atlas --commit -- "${editor[@]}")"
[ "$(status_of red)" = status::blocked ] && block red | grep -q 'blocked: verify' && [ "$(added red)" = 1 ]
check "a failed verify blocks the committed task" "$?"
! pushed red && ! grep -q '^pr create' "$GHLOG"
check "a failed verify never pushes or opens a PR" "$?"

task backlog high plain ' budget::5m' | proj 5
out="$(in_repo run --project atlas -- "${editor[@]}")"
[ "$(status_of plain)" = status::blocked ] && [ "$(added plain)" = 0 ] &&
  block plain | grep -q 'no-commit: uncommitted changes.*: a\.txt, done\.txt, sub/new\.txt'
check "without --commit the block reason lists the changed files" "$?"
! pushed plain && ! grep -q '^pr create' "$GHLOG"
check "without --commit nothing is published" "$?"

printf '#!/bin/sh\nexit 1\n' > "$repo/.git/hooks/pre-commit"
chmod +x "$repo/.git/hooks/pre-commit"
task backlog high hooked ' budget::5m' | proj 5
out="$(in_repo run --project atlas --commit -- "${editor[@]}")"
[ "$(status_of hooked)" = status::blocked ] && block hooked | grep -q 'blocked: commit: ' &&
  [ "$(added hooked)" = 0 ] && ! pushed hooked
check "a rejecting commit hook blocks the task and publishes nothing" "$?"
rm -f "$repo/.git/hooks/pre-commit"

out="$(in_repo run --project atlas --commit --goal edit -- true)"; rc=$?
[ "$rc" = 2 ] && grep -q "'--commit' cannot be used with '--goal" <<< "$out"
check "--commit conflicts with --goal" "$?"

out="$(in_repo run --project atlas --resume --commit -- true 2>&1)"; rc=$?
[ "$rc" = 2 ] && grep -q 'cannot be used with' <<< "$out" &&
  grep -q -- "'--resume" <<< "$out" && grep -q -- "'--commit" <<< "$out"
check "--commit conflicts with --resume" "$?"

finish "run commit suite passed"
