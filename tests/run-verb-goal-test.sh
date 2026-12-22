#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"

dir="$(dirname "$note")"
printf 'written-by: me\ncommand: true\n' > "$dir/verify.md"
cat > "$tmp/goal.sh" <<'DRIVER'
#!/usr/bin/env bash
set -eu
n="$(sed -n 's/^Iteration: \([0-9]*\).*/\1/p' "$1")"
echo "$n" >> "$LOG"
echo '{"type":"result","usage":{"input_tokens":10},"total_cost_usd":2}'
[ "$MEDHA_TASK" != t-fail ] || exit 3
if [ "$n" = 2 ]; then
  case "$MEDHA_TASK" in
    t-quota) hits=2 ;;
    t-paused) hits=1 ;;
    *) hits=0 ;;
  esac
  if [ "$(grep -cx 2 "$LOG")" -le "$hits" ]; then
    echo 'rate limit' >&2
    exit 7
  fi
fi
if [ "$MEDHA_TASK" = t-interrupt ]; then
  touch "$HUNG"
  sleep 10
fi
if [ "$MEDHA_TASK" = t-discover ]; then
  "$MEDHA_SHIM_BIN" add "Finding $n" --project "$MEDHA_PROJECT" --slug "finding-$n" --discovered-by "$MEDHA_TASK" || [ "$?" = 6 ]
fi
state="$(dirname "$NOTE")/notes/goal-$MEDHA_TASK.md"
grep -Fq "$state" "$1"
grep -Fq 'Check the result' "$1"
grep -Fq 'Remaining round budget:' "$1"
grep -Fq -- "--discovered-by $MEDHA_TASK" "$1"
[ -s "$state" ]
printf '\nDid: %s\nLearned: x\nNext: y\n' "$n" >> "$state"
echo "$n" > done.txt
git add done.txt && git commit -qm "feat: iteration $n"
DRIVER

launch=(-- bash "$tmp/goal.sh" '{brief}')
setup_goal() {
  : > "$LOG"
  : > "$GHLOG"
  slug="$1"
  export MEDHA_RUN="run-$slug"
  state="$dir/notes/goal-$slug.md"
  digest="$dir/notes/run-$MEDHA_RUN.md"
  {
    task backlog high "$slug" "${3- budget::5m mode::goal}"
    echo '  **Acceptance:** Check the result'
  } | proj 5
  before="$(done_rows)"
  cat > "$dir/loop.md" <<CONTRACT
---
project: atlas
milestone: m2
round: 0
kpi: "echo 1 --direction up"
gates: [plan, review]
stop: $2
discovered: 1/1
budget:
  tokens: 400k
  wall: 3h
  calls: 400
  attempts: 99
stages:
  apply: {model: sonnet, tokens: 300k}
---
- blind:: A fixed reading cannot measure the quality of the changes
CONTRACT
}
goal() {
  out="$(in_repo run --project atlas --goal "$slug" "$@" "${launch[@]}")"; rc=$?
}
numbers() { paste -sd, "$LOG"; }

task backlog high t-lint ' mode::goal' | proj 5
in_repo lint "$note" > /dev/null
check "lint accepts the optional goal mode" "$?"
task backlog high t-lint ' mode::bogus' | proj 5
out="$(in_repo lint "$note")"; rc=$?
[ "$rc" != 0 ] && [[ "$out" == *mode::* ]]
check "lint rejects an unknown task mode" "$?"

setup_goal t-three 'grep -qx 3 done.txt' ' budget::5m mode::goal touch::done.txt'
sed -i '/^  \*\*Acceptance:/a\  **Scope:** Only the result file' "$note"
sed -i '/^stop:/a\boundary: only done.txt changes enforcement: touch\nboundary: no dependencies enforcement: wish' "$dir/loop.md"
goal
brief="$repo/.medha/briefs/t-three.md"
grep -qx '## Goal' "$brief" && grep -qx 't-three' "$brief" &&
  grep -qx '## Intent' "$brief" && grep -qx 'Complete the task.' "$brief" &&
  grep -qx '## Constraints' "$brief" && grep -Fq 'touch::done.txt' "$brief" &&
  grep -Fq '**Scope:** Only the result file' "$brief" &&
  grep -Fq 'boundary: only done.txt changes enforcement: touch' "$brief" &&
  grep -Fq 'boundary: no dependencies enforcement: wish' "$brief" &&
  grep -qx '## Acceptance' "$brief" && grep -qx 'Check the result' "$brief"
check "goal iterations include all task and loop constraints" "$?"
[ "$rc" = 19 ] && [ "$(numbers)" = 1,2,3 ] && [ "$(status_of "$slug")" = status::review ] &&
  [ "$before" = "$(done_rows)" ] && [ "$(grep -c '^pr create' "$GHLOG")" = 1 ] &&
  ! grep -Eq '^pr merge|--draft' "$GHLOG"
check "goal holds on launch three; one non-draft review, no merge or closure" "$?"
[ "$(grep -c '^## Iteration ' "$state")" = 3 ] && [ "$(grep -c '^Did: ' "$state")" = 3 ] &&
  [ "$(grep -c '^## Iteration .*kpi 1 .*10 tokens.*\$2.00' "$state")" = 3 ] &&
  grep -q 'Check the result' "$state" && grep -q 'grep -qx 3 done.txt' "$state" &&
  [ "$(grep -c '^\*\*Iter:\*\*' "$dir/.medha/loop-log.md")" = 3 ] &&
  [ "$(git --git-dir="$tmp/origin.git" rev-list --count main..task/t-three)" = 3 ]
check "one branch contains all commits; each launch adds a note section and a KPI reading" "$?"
grep -qx '## Goal' "$digest" && grep -Eq '^\| 3 \| 1 \|' "$digest" &&
  grep -qx 'Reached: yes' "$digest" && grep -qx 'Stop: goal' "$digest"
check "the digest includes the goal and third KPI" "$?"

setup_goal t-flat false
sed -i '/^stop:/a plateau: 3' "$dir/loop.md"
goal
[ "$rc" = 21 ] && [[ "$out" == *plateau* ]] && [ "$(numbers)" = 1,2,3 ] &&
  grep -q '^pr create.*--draft' "$GHLOG" && ! grep -q '^pr merge' "$GHLOG" &&
  grep -qx 'Reached: no' "$digest" && grep -qx 'Stop: plateau' "$digest"
check "three flat KPI readings end at plateau with an unarmed draft" "$?"

setup_goal t-short false
goal --iterations 2
[ "$rc" = 25 ] && [ "$(numbers)" = 1,2 ] && [ "$(status_of "$slug")" = status::review ] &&
  block "$slug" | grep -F '**Trace:**' | grep -F 'https://github.com/o/r/pull/7' | grep -q iterations
check "the iteration cap exits 25 with the PR and reason in the trace" "$?"

setup_goal t-red false
printf 'written-by: me\ncommand: test ! -f done.txt\n' > "$dir/verify.md"
goal --iterations 1
[ "$(numbers)" = 1 ] && [ "$(status_of "$slug")" = status::blocked ] && [ ! -s "$GHLOG" ]
check "red verification blocks a stopped goal without a PR" "$?"
setup_goal t-red-stop 'grep -qx 1 done.txt'
goal
[ "$rc" = 6 ] && [ "$(numbers)" = 1 ] && [ "$(status_of "$slug")" = status::blocked ] &&
  [ ! -s "$GHLOG" ] && [[ "$out" == *'stop: blocked'* ]] &&
  grep -qx 'Reached: no' "$digest" && grep -qx 'Stop: blocked' "$digest"
check "a passing stop with red verification refuses the goal (exit $rc)" "$?"
printf 'written-by: me\ncommand: true\n' > "$dir/verify.md"

setup_goal t-usd false
sed -i '/^budget:/a\  usd: 5usd' "$dir/loop.md"
goal
[ "$rc" = 23 ] && [[ "$out" == *budget-usd* ]] && [ "$(numbers)" = 1,2,3 ]
check "a five-dollar round stops after three two-dollar launches" "$?"

setup_goal t-normal false ' budget::5m'
goal
[ "$rc" != 0 ] && [[ "$out" == *mode::goal* ]] && [ ! -s "$LOG" ] && [ "$(status_of "$slug")" = status::backlog ]
check "an ordinary task cannot accidentally run as a goal" "$?"
setup_goal t-no-budget false ' mode::goal'
goal
[ "$rc" != 0 ] && [ ! -s "$LOG" ] && [ "$(status_of "$slug")" = status::backlog ]
check "a goal needs a task or fallback budget" "$?"
setup_goal t-harness 'grep -qx 1 done.txt' ' mode::goal'
printf 'drivers:\n  hermes:\n    command: bash "%s/goal.sh" {brief}\n' "$tmp" >> "$XDG_CONFIG_HOME/medha/config.md"
out="$(in_repo run --project atlas --goal "$slug" --harness hermes --budget 5m)"; rc=$?
[ "$rc" = 19 ] && [ "$(numbers)" = 1 ] && [ "$(status_of "$slug")" = status::review ]
check "a named harness can use a fallback budget" "$?"

setup_goal t-flags false
for pair in '--parallel 2' '--preset night' '--tasks 1' '--iterations 0' '--iterations 101'; do
  goal $pair
  [ "$rc" = 2 ] && [ ! -s "$LOG" ]
  check "goal rejects $pair as a usage error" "$?"
done

setup_goal t-fail false
goal
[ "$rc" != 0 ] && [ "$(numbers)" = 1,2 ] && [ "$(status_of "$slug")" = status::blocked ] && [ ! -s "$GHLOG" ]
check "two consecutive driver failures block instead of publishing" "$?"

export MEDHA_QUOTA_SCALE=0.001
quota=(--quota 'rate limit' --quota-wait 1m --quota-max-wait 2m)
setup_goal t-quota 'grep -qx 2 done.txt'
goal --iterations 2 "${quota[@]}" --quota-total 4m
[ "$rc" = 19 ] && [ "$(numbers)" = 1,2,2,2 ] && [ "$(status_of "$slug")" = status::review ] &&
  [ "$(grep -c '^## Iteration ' "$state")" = 2 ] && [ "$(grep -c ' · paused ' "$dir/.medha/runs/$MEDHA_RUN.md")" = 2 ]
check "two quota hits retry the same goal iteration without blocking or spending the cap" "$?"
[ "$(grep -cx '## Quota' "$digest")" = 1 ] && [ "$(grep -cx '## Goal' "$digest")" = 1 ] &&
  grep -q '^hits: 2 .*ended on quota: no' "$digest" && grep -q '^| 2 | 1 | ok |' "$digest"
check "one digest records both quota hits and completed goal iterations" "$?"

setup_goal t-paused 'grep -qx 2 done.txt'
goal --iterations 2 "${quota[@]}" --quota-total 1s
[ "$rc" = 24 ] && [[ "$out" == *'stop: quota'* ]] && [ "$(status_of "$slug")" = status::in-progress ] &&
  [ -f "$repo/.medha/wt/$slug/done.txt" ] && ! grep -q '^\*\*Stop:' "$dir/.medha/runs/$MEDHA_RUN.md" &&
  grep -qx 'Stop: quota' "$digest" && grep -q 'ended on quota: yes' "$digest"
check "a mid-goal quota stop preserves the worktree and unfinished journal" "$?"
unset MEDHA_RUN
out="$(in_repo run --project atlas --resume "${quota[@]}" "${launch[@]}")"; rc=$?
[ "$rc" = 19 ] && [ "$(numbers)" = 1,2,2 ] && [ "$(status_of "$slug")" = status::review ] &&
  [ "$(grep -c '^## Iteration ' "$state")" = 2 ] && [ "$(grep -cx '## Goal' "$digest")" = 1 ] &&
  [ "$(grep -cx '## Quota' "$digest")" = 1 ] && grep -qx 'Stop: goal' "$digest"
check "resume completes only the paused iteration and updates the same digest" "$?"

setup_goal t-discover 'grep -qx 2 done.txt'
goal
[ "$rc" = 19 ] && grep -q 'finding-1: Finding 1 (source: t-discover)' "$digest" &&
  grep -q 'discovered-capped: 1' "$digest" && ! grep -q 'slug::finding-2' "$note"
check "the digest shows discovered work and the refused second finding" "$?"

setup_goal t-held true
goal
[ "$rc" = 6 ] && [ ! -s "$LOG" ] && [ "$(status_of "$slug")" = status::blocked ] &&
  grep -qx 'Reached: no' "$digest" && grep -qx 'Stop: blocked' "$digest"
check "an initially met goal skips the driver but still requires review (exit $rc)" "$?"

cat > "$tmp/stop.sh" <<'STOP'
if grep -qx 2 done.txt && [ ! -e "$HUNG" ]; then
  touch "$HUNG"
  sleep 2
fi
grep -qx 3 done.txt
STOP
signal_run() {
  (cd "$repo" && exec "$bin" run --project atlas --goal "$slug" "${launch[@]}") > "$tmp/run" 2>&1 &
  local runner=$!
  for _ in $(seq 400); do
    [ -e "$HUNG" ] && break
    kill -0 "$runner" 2>/dev/null || break
    sleep 0.05
  done
  kill "-$1" "$runner" 2>/dev/null
  wait "$runner" 2>/dev/null
  rc=$?
}
setup_goal t-interrupt false
signal_run TERM
[ "$rc" = 130 ] && [ -e "$HUNG" ] && [ ! -s "$GHLOG" ] && grep -q 'stop: interrupted' "$digest"
check "SIGTERM during a launch exits 130 without publishing" "$?"
case "$(status_of "$slug")" in
  status::blocked) grep -q 't-interrupt: .*blocked' "$tmp/run" && block "$slug" | grep -q 'interrupted' ;;
  status::in-progress) grep -q 't-interrupt: .*still in-progress' "$tmp/run" ;;
  *) false ;;
esac
check "the interrupt report matches the ledger" "$?"
export HUNG="$tmp/stopping"
setup_goal t-resume "bash '$tmp/stop.sh'"
signal_run KILL
[ "$rc" = 137 ] && [ -e "$HUNG" ] && [ "$(numbers)" = 1,2 ]
check "SIGKILL interrupts the runner after iteration two" "$?"
unset MEDHA_RUN
out="$(in_repo run --project atlas --resume "${launch[@]}")"; rc=$?
[ "$rc" = 19 ] && [ "$(numbers)" = 1,2,3 ] && [ "$(status_of "$slug")" = status::review ] &&
  [ "$(grep -c '^## Iteration ' "$state")" = 3 ] && grep -Eq '^\| 1 \| 1 \|' "$digest"
check "resume launches only iteration three and retains prior readings in the same digest" "$?"

export HUNG="$tmp/measuring"
cat > "$tmp/kpi.sh" <<'KPI'
if grep -qx 2 done.txt 2>/dev/null && [ ! -e "$HUNG" ]; then
  touch "$HUNG"
  sleep 2
fi
echo 1
KPI
setup_goal t-measure 'grep -qx 3 done.txt'
sed -i "s|^kpi: .*|kpi: bash '$tmp/kpi.sh' --direction up|" "$dir/loop.md"
signal_run KILL
[ "$rc" = 137 ] && [ -e "$HUNG" ] && [ "$(numbers)" = 1,2 ]
check "SIGKILL interrupts the KPI measurement after launch two" "$?"
unset MEDHA_RUN
out="$(in_repo run --project atlas --resume "${launch[@]}")"; rc=$?
[ "$rc" = 19 ] && [ "$(numbers)" = 1,2,3 ] && [ "$(status_of "$slug")" = status::review ] &&
  [ "$(grep -c '^## Iteration ' "$state")" = 3 ] && grep -Eq '^\| 2 \| 1 \|' "$digest"
check "resume measures the completed launch instead of repeating it" "$?"
finish "all goal checks passed"
