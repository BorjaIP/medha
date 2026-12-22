#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"

export MDN_NOW="2026-12-19 03:00"
project="${note%/*}"
usage='{"type":"result","usage":{"input_tokens":10},"total_cost_usd":2}'
sed -i "2i echo '$usage'" "$tmp/driver.sh"
printf 'written-by: me\ncommand: test "$PWD" = "%s" || test -f done.txt\n' "$repo" > "$project/verify.md"
preset() { in_repo run --project atlas --preset night --no-pr "$@"; }
contract() {
  {
    printf -- '---\nproject: atlas\nmilestone: m1\nround: 0\nkpi: "echo 1 --direction up"\n'
    printf '%s\n' "$@"
    printf 'gates: [plan, review]\nbudget:\n  tokens: 400k\n  wall: 3h\n  calls: 400\n  attempts: 9\n'
    printf 'stages:\n  apply: {model: sonnet, tokens: 300k}\n---\n'
  } > "$project/loop.md"
}
printf 'drivers:\n  hermes:\n    command: "%s" {slug}\n' "$tmp/driver.sh" >> "$XDG_CONFIG_HOME/medha/config.md"
{
  task backlog high t-one ' budget::5m'
  task backlog medium t-two ' budget::5m'
  task backlog low t-three ' budget::5m'
} | proj 5

settings=('night: 22:00-06:00' 'night-days: mon-fri' 'night-harness: hermes' 'night-tasks: 2')
if [ "${1:-}" = --clock-fixture ]; then
  contract "${settings[@]}"
  (cd "$repo" && "$MEDHA_WINDOW_FIXTURE" --exact stops_between_tasks) &&
    [ "$(status_of t-one)" = status::review ] && [ "$(status_of t-two)" = status::backlog ] &&
    [ "$(grep -c '^t-' "$LOG")" = 1 ]
  exit $?
fi

out="$(preset)"
[ "$?" = 4 ] && [[ "$out" == *night-harness* ]] && [ ! -s "$LOG" ]
check "no settings explains how to select a night driver" "$?"
contract 'night-harness: hermes' 'night-merge: auto'
out="$(preset)"
[ "$?" = 4 ] && [[ "$out" == *'night-merge: auto'*'--no-auto'* ]] && [ ! -s "$LOG" ]
check "auto-merge is refused before dispatch" "$?"
contract 'night-harness: codex'
out="$(preset --dry-run --harness hermes)"
[ "$?" = 0 ] && [[ "$out" == *'up to 5 task(s)'* ]]
check "the night defaults to five tasks and accepts a driver override" "$?"

out="$(preset --dry-run -- "${driver[@]}")"
[ "$?" = 0 ] && [[ "$out" == *'up to 5 task(s)'* ]]
check "a command after -- supersedes the preset driver" "$?"
contract 'night-harness: hermes,codex'
out="$(preset --dry-run --model example)"
[ "$?" = 0 ] && [[ "$out" == *'t-one ->'* ]]
check "a legacy list uses its first driver and accepts --model" "$?"
out="$(preset --until 24:00)"
[ "$?" = 2 ] && [[ "$out" == *'HH:MM'* ]] && [ ! -s "$LOG" ]
check "invalid --until is a usage error before dispatch" "$?"
contract "${settings[@]}"
out="$(in_repo nightly timer --project atlas --print)"
[ "$?" = 0 ] && [[ "$out" == *"ExecStart=\"$bin\" run --project atlas --preset night --vault \"$MEDHA_VAULT\""* ]]
check "the timer runs the native night preset" "$?"
out="$(MDN_NOW='2026-12-19 06:00' preset)"
[ "$?" = 0 ] && [[ "$out" == *'stop: window'* ]] && [ ! -s "$LOG" ]
check "the closing minute excludes the first dispatch" "$?"
out="$(preset --until 03:00)"
[ "$?" = 0 ] && [[ "$out" == *'stop: window'* ]] && [ ! -s "$LOG" ]
check "an explicit --until overrides the night window" "$?"
out="$(MEDHA_RUN=friday preset)"
[ "$?" = 0 ] && [[ "$out" == *'stop: tasks (2 attempted)'* ]] && [ "$(grep -c '^t-' "$LOG")" = 2 ] && [ "$(status_of t-three)" = status::backlog ]
check "Friday's two tasks run after midnight and stop before the third" "$?"
block t-one | grep -q 'harness hermes' && block t-two | grep -q 'harness hermes' && [ -f "$project/notes/run-friday.md" ]
check "the declared hermes driver runs and writes a digest" "$?"
out="$(preset --tasks 1)"
[ "$?" = 0 ] && [[ "$out" == *'stop: tasks (1 attempted)'* ]] && [ "$(status_of t-three)" = status::review ]
check "explicit --tasks 1 overrides night-tasks" "$?"
{
  task backlog high t-four ' budget::5m'
  task backlog medium t-five ' budget::5m'
  task backlog low t-six ' budget::5m'
} | proj 5
: > "$LOG"
out="$(MDN_NOW='2026-12-19 06:00' MEDHA_RUN=closed preset --parallel 3)"
[ "$?" = 0 ] && [[ "$out" == *'stop: window'* ]] && [ ! -s "$LOG" ]
check "parallel admission respects the night closing minute" "$?"
journal="$project/.medha/runs/closed.md"
grep -q '"preset":"night"' "$journal" && grep -q '"harness":"hermes"' "$journal"
check "the journal preserves preset and driver identity" "$?"
sed -i '/^\*\*Stop:/d' "$journal"
out="$(MDN_NOW='2026-12-19 07:00' in_repo run --project atlas --resume)"
[ "$?" = 0 ] && [[ "$out" == *'stop: window'* ]] && [ ! -s "$LOG" ] && ! grep -q '^\*\*Stop:' "$journal"
check "resuming outside the original night window keeps the journal recoverable" "$?"
out="$(in_repo run --project atlas --resume)"
[ "$?" = 0 ] && [[ "$out" == *'stop: tasks (2 attempted)'* ]] && [ "$(grep -c '^t-' "$LOG")" = 2 ] &&
  [ "$(status_of t-six)" = status::backlog ] && block t-four | grep -q 'harness hermes' && block t-five | grep -q 'harness hermes'
check "parallel workers share the original night task total and declared driver" "$?"
digest="$project/notes/run-closed.md"
[ "$(grep -c '^Run ID: closed$' "$digest")" = 1 ] && [ "$(grep -c '^| t-.* | review |' "$digest")" = 2 ]
check "both workers appear in one digest under the original id" "$?"
{
  task backlog high t-fail ' budget::5m'
  task backlog high t-green ' budget::5m'
  task backlog medium t-red ' budget::5m'
  task backlog medium t-skip ''
  task backlog medium t-dirty ' budget::5m'
  task backlog low t-next ' budget::5m'
} | proj 5
contract 'max-fails: 0'
out="$(in_repo run --project atlas --tasks 5 -- "${driver[@]}")"
[ "$?" = 4 ] && [[ "$out" == *max-fails* ]] && [ "$(status_of t-fail)" = status::backlog ]
check "an invalid failure limit refuses dispatch" "$?"
contract 'max-fails: 2'
out="$(in_repo run --project atlas --tasks 5 -- "${driver[@]}")"
[ "$?" = 6 ] && [[ "$out" == *'stop: failures (2 consecutive blocked)'* ]] &&
  [ "$(status_of t-fail)" = status::blocked ] && [ "$(status_of t-green)" = status::review ] &&
  [ "$(status_of t-red)" = status::blocked ] && [ "$(status_of t-dirty)" = status::blocked ] &&
  [ "$(status_of t-next)" = status::backlog ]
check "review resets the streak, skips do not, and two blocks stop before the next task" "$?"
{
  for i in 1 2 3 4; do task backlog high "serial-$i" ' budget::5m'; done
} | proj 5
contract
out="$(preset -- bash -c "echo '$usage'; exit 1")"
[ "$?" = 6 ] && [[ "$out" == *'stop: failures (3 consecutive blocked)'* ]] && [ "$(status_of serial-4)" = status::backlog ]
check "the night preset defaults to three consecutive blocks" "$?"
{
  for i in 1 2 3; do task backlog high "parallel-$i" ' budget::5m'; done
} | proj 5
contract 'max-fails: 1'
out="$(preset --parallel 2 -- bash -c "echo '$usage'; exit 1")"
[ "$?" = 6 ] && [[ "$out" == *'stop: failures (1 consecutive blocked)'* ]] &&
  [ "$(status_of parallel-1)" = status::blocked ] && [ "$(status_of parallel-2)" = status::blocked ] &&
  [ "$(status_of parallel-3)" = status::backlog ]
check "the pool drains admitted workers but does not refill at the failure limit" "$?"
finish "all night preset checks passed"
