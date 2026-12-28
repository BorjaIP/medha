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

cat > "$tmp/bin/gh" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' "$*" >> "$GHLOG"
case "$*" in
  "auth status --hostname github.com") exit 0 ;;
  "pr create "*"--head task/t-squash"*) echo https://github.com/o/r/pull/7 ;;
  "pr create "*"--head task/t-open"*) echo https://github.com/o/r/pull/8 ;;
  "pr view 7 "*) cat "$GHLOG.7" ;;
  "pr view 8 "*) echo '{"state":"OPEN","mergeCommit":null}' ;;
  *) exit 1 ;;
esac
EOF
{
  task backlog high t-squash ' budget::5m'
  task backlog medium t-open ' budget::5m'
} | proj 5
out="$(in_repo run --project atlas --tasks 2 -- "${driver[@]}")"; rc=$?
[ "$rc" = 0 ] && [ "$(status_of t-squash)" = status::review ] && [ "$(status_of t-open)" = status::review ] &&
  block t-squash | grep -F '**Trace:**' | grep -Fq 'PR https://github.com/o/r/pull/7' &&
  block t-open | grep -F '**Trace:**' | grep -Fq 'PR https://github.com/o/r/pull/8'
check "run records both native pull request URLs in review" "$?"
cp "$note" "$tmp/review.md"
head_sha="$(git -C "$repo" rev-parse origin/task/t-squash)"
merged_pr() {
  printf '{"state":"MERGED","headRefOid":"%s","mergeCommit":{"oid":"%s"}}\n' "$head_sha" "$1" > "$GHLOG.7"
}

merged_pr "$head_sha"
out="$(in_repo queue atlas --accept-merged --dry-run)"; rc=$?
[ "$rc" = 1 ] && grep -q 'nothing open' <<< "$out" && cmp -s "$note" "$tmp/review.md"
check "a locally present merge object off main does not prove a merge" "$?"

missing=0123456789abcdef0123456789abcdef01234567
merged_pr "$missing"
out="$(in_repo queue atlas --accept-merged --dry-run)"; rc=$?
! git -C "$repo" cat-file -e "$missing" 2>/dev/null && [ "$rc" = 0 ] &&
  grep -Fq 't-squash · PR #7' <<< "$out" && cmp -s "$note" "$tmp/review.md"
check "when the merge object is absent the preview trusts the forge's MERGED state" "$?"

git -C "$repo" merge -q --squash origin/task/t-squash &&
  git -C "$repo" commit -qm "feat: integrate task" && git -C "$repo" push -q origin main &&
  git -C "$repo" diff --quiet "$head_sha" origin/main
check "the squash lands the task tree on the fixture origin" "$?"
git -C "$repo" merge-base --is-ancestor "$head_sha" origin/main; rc=$?
[ "$rc" = 1 ]
check "the original task head is not an ancestor of origin/main" "$?"
merged_pr "$(git -C "$repo" rev-parse origin/main)"
out="$(in_repo queue atlas --accept-merged --dry-run)"; rc=$?
[ "$rc" = 0 ] && grep -Fq 't-squash · PR #7' <<< "$out" && ! grep -q t-open <<< "$out" &&
  grep -q '^pr view 8 ' "$GHLOG" && cmp -s "$note" "$tmp/review.md"
check "preview resolves the untouched URL to the squash but excludes the open PR" "$?"

lesson='Verify squash ancestry using the merge commit.'
confirm=(queue atlas --accept-merged --yes --lesson "$lesson")
out="$(in_repo "${confirm[@]}")"; rc=$?
[ "$rc" = 0 ] && grep -Fxq 't-squash: done' <<< "$out" &&
  block t-squash | grep -q '^- \[x\].*status::done' && block t-squash | grep -Fq 'notes/lessons#t-squash' &&
  [ "$(status_of t-open)" = status::review ]
check "confirmation checks off only the squashed task and links its lesson" "$?"
cp "$note" "$tmp/closed.md"
out="$(in_repo "${confirm[@]}")"; rc=$?
[ "$rc" = 1 ] && grep -q 'nothing open' <<< "$out" && cmp -s "$note" "$tmp/closed.md" &&
  [ "$(grep -Fc "\`t-squash\` · $lesson" "${note%/*}/notes/lessons.md")" = 1 ] &&
  [ "$(grep -h ' · done · t-squash$' "${note%/*}"/logs/*.md | wc -l | tr -d ' ')" = 1 ]
check "two confirmations leave exactly one lesson and one done event" "$?"

finish "all run ship checks passed"
