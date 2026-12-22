#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"

cat > "$tmp/bin/gh" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' "$*" >> "$GHLOG"
case "$1 $2" in
  "auth status") exit 0 ;;
  "repo view") echo '{"defaultBranchRef":{"name":"main"}}' ;;
  "pr create") echo "https://github.com/o/r/pull/$(($(grep -c '^pr create' "$GHLOG") + 6))" ;;
  "pr view")
    base=main
    [ "$3" = 8 ] && base=parent
    printf '{"state":"%s","mergeCommit":{"oid":"%s"},"title":"Land change %s","baseRefName":"%s","mergeStateStatus":"CLEAN"}\n' "$STATE" "$OID" "$3" "$base" ;;
  "pr merge") exit 0 ;;
  *) exit 1 ;;
esac
EOF
{
  task backlog high parent ' budget::5m'
  task backlog high child ' budget::5m blocked_by::parent'
} | proj 5
round() { in_repo run --project atlas --tasks 2 -- bash -c 'echo "$MEDHA_TASK" > done.txt && git add done.txt && git commit -qm "feat: $MEDHA_TASK"'; }
export STATE=OPEN OID=''
out="$(round)"
grep -qx 'pr merge 7 --auto --squash --delete-branch' "$GHLOG" && block parent | grep -q 'outcome passed'
check "run arms squash auto-merge for the default branch" "$?"
[ "$(status_of child)" = status::backlog ] && [ "$(grep -c '^pr create' "$GHLOG")" = 1 ]
check "a passing review alone cannot open a dependent PR" "$?"

printf '%s\n' --- 'close: merged' --- > "${note%/*}/loop.md"
STATE=MERGED
OID="$(git -C "$repo" rev-parse origin/task/parent)"
out="$(round)"
[ "$(status_of parent)" = status::review ] && [ "$(status_of child)" = status::backlog ]
check "MERGED without ancestry on origin/main is insufficient" "$?"
git --git-dir="$tmp/origin.git" update-ref refs/heads/main "$OID"
out="$(round)"
[ "$(status_of parent)" = status::done ] && grep -q 'Land change 7' "${note%/*}/notes/lessons.md"
check "the next run closes a landed review with its PR title" "$?"
[ "$(status_of child)" = status::review ] && [ "$(grep -c '^pr create' "$GHLOG")" = 2 ] &&
  ! grep -q '^pr merge 8' "$GHLOG" && block child | grep -q 'not armed'
check "the child opens only after landing and a CLEAN parent base is never armed" "$?"

printf '%s\n' --- --- 'close: merged' > "${note%/*}/loop.md"
{ task review high reported ''; echo '  **Trace:** PR #7'; } | proj 5
out="$(round)"
[ "$(status_of reported)" = status::review ] && [[ "$out" == *reported* ]]
check "close outside frontmatter only reports a merged PR" "$?"
printf '%s\n' --- 'close: merged' --- > "${note%/*}/loop.md"
{
  task review high reported ''; echo '  **Trace:** PR #7'
  task review high another ''; echo '  **Trace:** PR https://github.com/o/r/pull/9'
  task review high unrelated ''; echo "  **Trace:** commit $OID"
} | proj 5
out="$(round)"
[ "$(status_of reported)" = status::done ] && [ "$(status_of another)" = status::done ] &&
  [ "$(status_of unrelated)" = status::review ] && grep -q 'Land change 9' "${note%/*}/notes/lessons.md"
check "one round closes every traced merge without requiring receipts or accepting a SHA alone" "$?"
finish "run merge lifecycle passed"
