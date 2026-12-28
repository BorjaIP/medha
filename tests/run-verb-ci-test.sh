#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"

loop="${note%/*}/loop.md"
mode() { printf -- '---\nverify: %s\nclose: merged\n---\n' "$1" > "$loop"; }
live() { in_repo run --project atlas -- "${driver[@]}"; }
mv "${note%/*}/verify.md" "$tmp/verify.md"
cat > "$tmp/bin/gh" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' "$*" >> "$GHLOG"
case "$1 $2" in
  "auth status") exit 0 ;;
  "repo view") echo '{"nameWithOwner":"o/r","defaultBranchRef":{"name":"main"}}' ;;
  "api repos/o/r/branches/main/protection/required_status_checks")
    case "$PROTECTION" in
      absent) echo '{"contexts":[],"checks":[]}' ;;
      unknown) exit 1 ;;
      *) echo '{"contexts":["suite"],"checks":[{"context":"suite"}]}' ;;
    esac ;;
  "pr create") echo https://github.com/o/r/pull/7 ;;
  "pr view")
    [ "$3" = 7 ] || exit 1
    printf '{"state":"%s","mergeCommit":{"oid":"%s"},"headRefOid":"%s","title":"Ship CI","baseRefName":"main","url":"https://github.com/o/r/pull/7"}\n' "$STATE" "$OID" "$OID" ;;
  "pr merge") [ "$ARM" = yes ] ;;
  "pr checks")
    [[ "$*" == *--required* ]] || exit 1
    printf '[{"name":"suite","bucket":"%s"}]\n' "$BUCKET"
    case "$BUCKET" in fail) exit 1 ;; pending) exit 8 ;; esac ;;
  *) exit 1 ;;
esac
EOF
export STATE=OPEN OID='' BUCKET=pending ARM=yes PROTECTION=present
task backlog high t-ci ' budget::5m' | proj 5
mode local
out="$(live)"; rc=$?
[ "$rc" = 6 ] && [[ "$out" == *"no verify.md"* ]] && [ ! -s "$GHLOG" ]
check "explicit local still requires verify.md without consulting GitHub" "$?"
mode other
out="$(live)"; rc=$?
[ "$rc" = 4 ] && [ ! -s "$LOG" ]
check "an unknown verification mode is a contract error" "$?"
mode ci
for protection in absent unknown; do
  out="$(PROTECTION="$protection" live)"; rc=$?
  [ "$rc" = 4 ] && [[ "$out" == *"required status checks"* ]] && [ ! -s "$LOG" ]
  check "required checks $protection: refuse before dispatch" "$?"
done
out="$(in_repo run --project atlas --no-pr -- "${driver[@]}")"; rc=$?
[ "$rc" = 4 ] && [ ! -s "$LOG" ]
check "CI cannot run without publication" "$?"
export MEDHA_BASELINE=false
out="$(live)"; rc=$?
[ "$rc" = 0 ] && [ "$(status_of t-ci)" = status::review ] &&
  block t-ci | grep -F '**Run:**' | grep -q 'outcome ci.*PR #7 https://github.com/o/r/pull/7' &&
  block t-ci | grep -F '**Trace:**' | grep -Fq 'PR #7 https://github.com/o/r/pull/7'
check "CI publishes and records a numbered PR without verify.md" "$?"
[ "$rc" = 0 ] || printf '%s\n' "$out"
grep -qx 'pr merge 7 --auto --squash --delete-branch' "$GHLOG" &&
  ! grep -q 'acceptance command passed' "$repo/.medha/pr/t-ci/verified.md"
check "auto-merge is armed without claiming a local pass" "$?"
cp "$note" "$tmp/review"
out="$(live)"
[ "$(status_of t-ci)" = status::review ] && grep -q '^pr checks 7 .*--required' "$GHLOG"
check "pending required checks leave the task in review" "$?"
out="$(BUCKET=fail live)"
[ "$(status_of t-ci)" = status::blocked ] && block t-ci | grep -q 'required check failed.*suite'
check "a failed required check blocks and names the check" "$?"
cp "$tmp/review" "$note"
out="$(STATE=CLOSED live)"
[ "$(status_of t-ci)" = status::blocked ] && block t-ci | grep -qi 'closed unmerged'
check "a closed unmerged PR blocks with the reason" "$?"
cp "$tmp/review" "$note"
sed -i 's/status::review/status::in-progress/' "$note"
out="$(in_repo review --project atlas t-ci --trace 'PR #7 https://github.com/other/r/pull/7')"; rc=$?
[ "$rc" = 6 ] && [ "$(status_of t-ci)" = status::in-progress ]
check "a foreign PR cannot authorize review" "$?"
mode local
out="$(in_repo review --project atlas t-ci --trace 'PR #7 https://github.com/o/r/pull/7')"; rc=$?
[ "$rc" = 6 ] && [ "$(status_of t-ci)" = status::in-progress ]
check "a CI receipt cannot authorize local review" "$?"
mode ci
cp "$tmp/review" "$note"
STATE=MERGED
OID="$(git -C "$repo" rev-parse origin/task/t-ci)"
out="$(live)"
[ "$(status_of t-ci)" = status::review ]
check "MERGED without ancestry cannot close the task" "$?"
git --git-dir="$tmp/origin.git" update-ref refs/heads/main "$OID"
out="$(in_repo queue atlas --accept-merged --dry-run)"; rc=$?
[ "$rc" = 0 ] && [[ "$out" == *t-ci* ]] && [ "$(status_of t-ci)" = status::review ]
check "the existing queue recognizes the landed CI receipt without writing" "$?"
out="$(live)"
[ "$(status_of t-ci)" = status::done ] && grep -q 'Ship CI' "${note%/*}/notes/lessons.md"
check "close: merged closes on fetched merge proof with the PR lesson" "$?"
STATE=OPEN
driver=(bash -c 'echo "$MEDHA_TASK" > done.txt && git add done.txt && git commit -qm "feat: $MEDHA_TASK"')
printf 'written-by: agent\ncommand: touch %s/local\n' "$tmp" > "${note%/*}/verify.md"
printf '#!/bin/sh\ntest -f done.txt && touch "$LOG.script"\n' > "$tmp/extra"
chmod +x "$tmp/extra"
task backlog high t-extra " budget::5m verify::$tmp/extra" | proj 5
out="$(live)"
[ "$(status_of t-extra)" = status::review ] && [ -f "$LOG.script" ] && [ ! -e "$tmp/local" ]
check "only the explicit task script runs in the checkout" "$?"
task backlog high t-stop ' budget::5m verify::false' | proj 5
: > "$GHLOG"
out="$(live)"
[ "$(status_of t-stop)" = status::blocked ] && ! grep -q '^pr create' "$GHLOG"
check "a failed task command prevents publication" "$?"
task backlog high t-unarmed ' budget::5m' | proj 5
out="$(ARM=no live)"
[ "$(status_of t-unarmed)" = status::blocked ] && block t-unarmed | grep -q 'not armed'
check "a failed auto-merge request cannot enter review" "$?"
finish "CI verification passed"
