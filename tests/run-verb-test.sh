#!/usr/bin/env bash
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
bin="${MEDHA_BIN:-$root/target/release/medha}"
tmp="$(cd "$(mktemp -d)" && pwd -P)"
trap 'rm -rf "$tmp"' EXIT
export XDG_CONFIG_HOME="$tmp/config" XDG_STATE_HOME="$tmp/state" MEDHA_VAULT="$tmp/vault" NO_COLOR=1
export MEDHA_LOCK_DIR="$tmp/locks" MEDHA_HARNESS=codex PATH="$tmp/bin:$PATH" LOG="$tmp/driver.log" GHLOG="$tmp/gh.log"
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.invalid GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.invalid
unset MEDHA_RUN MEDHA_TASK MEDHA_PROJECT
mkdir -p "$XDG_CONFIG_HOME/medha" "$MEDHA_VAULT/medha/atlas/notes" "$tmp/bin"
printf 'vault: %s\n' "$MEDHA_VAULT" > "$XDG_CONFIG_HOME/medha/config.md"
note="$MEDHA_VAULT/medha/atlas/project.md"
printf 'written-by: me\ncommand: test -f done.txt\n' > "$MEDHA_VAULT/medha/atlas/verify.md"
git init -q --bare -b main "$tmp/origin.git"
git init -q -b main "$tmp/repo"
repo="$(cd "$tmp/repo" && pwd -P)"
echo base > "$repo/a.txt"
git -C "$repo" add -A && git -C "$repo" commit -qm "chore: base"
git -C "$repo" remote add origin "$tmp/origin.git"
git -C "$repo" push -q -u origin main
cat > "$tmp/driver.sh" <<'EOF'
#!/usr/bin/env bash
slug="$1"
printf '%s|%s|%s|%s|%s\n' "$slug" "$(pwd -P)" "${MEDHA_RUN:-}" "${MEDHA_TASK:-}" "${MEDHA_PROJECT:-}" >> "$LOG"
case "$slug" in
  t-fail) exit 3 ;;
  t-red) echo x > other.txt ;;
  *) echo done > done.txt ;;
esac
git add -A && git commit -qm "feat: $slug"
EOF
cat > "$tmp/bin/gh" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' "$*" >> "$GHLOG"
case "$1 $2" in
  "pr create") echo "https://github.com/o/r/pull/7" ;;
esac
EOF
chmod +x "$tmp/driver.sh" "$tmp/bin/gh"
: > "$LOG"; : > "$GHLOG"

fails=0
ok()  { printf 'ok   %s\n' "$1"; }
bad() { printf 'FAIL %s\n' "$1"; fails=$((fails + 1)); }
check() { [ "$2" = 0 ] && ok "$1" || bad "$1"; }
task() { printf -- '- [ ] #task owner::agent status::%s priority::%s type::chore slug::%s%s\n  **Title:** %s\n' "$1" "$2" "$3" "$4" "$3"; }
proj() {
  {
    printf -- '---\ntitle: Atlas\nproject: atlas\nstatus: active\nrepo: %s\nreview_wip_cap: %s\n---\n\n' "$repo" "$1"
    printf -- '- [x] #task owner::agent status::done priority::low type::chore slug::old-done\n  **Title:** old\n  **Run:** started 2026-11-30 09:00 · ended 2026-11-30 10:00 · repo owner/atlas · branch main\n  **Trace:** commits abc1234\n'
    cat
  } > "$note"
}
block() { awk -v s="slug::$1" '/^- \[/ { on = ($0 ~ (s "( |$)")) } on' "$note"; }
status_of() { block "$1" | head -1 | grep -o 'status::[a-z-]*'; }
done_rows() { grep -E 'status::done' "$note"; }
in_repo() { (cd "$repo" && "$bin" "$@" 2>&1); }
driver=("$tmp/driver.sh" '{slug}' '{worktree}')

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
  task backlog high t-ok ' budget::5m'
  task backlog medium t-fail ' budget::5m'
  task backlog medium t-red ' budget::5m'
  task backlog low t-nocap ''
} | proj 5
done_before="$(done_rows)"
out="$(in_repo run --project atlas --tasks 3 -- "${driver[@]}")"; rc=$?
[ "$rc" = 0 ] && printf '%s\n' "$out" | grep -q 'stop: tasks (3 attempted)'
check "--tasks 3 attempts three tasks and stops with exit 0" "$?"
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
check "--budget caps a task that declares none" "$?"

{
  task review 'high' t-held ''
  task backlog high t-more ' budget::5m'
} | proj 1
out="$(in_repo run --project atlas --tasks 2 -- "${driver[@]}")"; rc=$?
[ "$rc" = 21 ] && printf '%s\n' "$out" | grep -q 'stop: review-cap' && [ "$(status_of t-more)" = status::backlog ]
check "a full review queue stops the run with review-cap, exit 21" "$?"
! grep -rq 'override-wip' "$note" "$MEDHA_VAULT"/medha/atlas/logs/ 2>/dev/null; check "--override-wip never appears" "$?"

{ task backlog high t-nopr ' budget::5m'; } | proj 5
: > "$GHLOG"
out="$(in_repo run --project atlas --no-pr -- "${driver[@]}")"; rc=$?
[ "$rc" = 0 ] && [ "$(status_of t-nopr)" = status::review ] && block t-nopr | grep -qE '\*\*Trace:\*\* commit [0-9a-f]{7}'
check "--no-pr reviews with the commit as the trace" "$?"
[ ! -s "$GHLOG" ] && ! git --git-dir="$tmp/origin.git" rev-parse --verify -q refs/heads/task/t-nopr > /dev/null
check "--no-pr neither pushes nor calls gh" "$?"

{ task backlog high t-push ' budget::5m'; } | proj 5
git -C "$repo" remote set-url origin "$tmp/missing.git"
out="$(in_repo run --project atlas -- "${driver[@]}")"; rc=$?
git -C "$repo" remote set-url origin "$tmp/origin.git"
[ "$rc" = 0 ] && [ "$(status_of t-push)" = status::blocked ] && block t-push | grep -q 'blocked: push'
check "a failed push blocks the task with the reason" "$?"
git --git-dir="$tmp/origin.git" rev-parse --verify -q refs/heads/task/t-ok > /dev/null
check "a failed push deletes nothing on the remote" "$?"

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

if [ "$fails" -eq 0 ]; then echo "all run verb checks passed"; else echo "$fails check(s) failed"; exit 1; fi
