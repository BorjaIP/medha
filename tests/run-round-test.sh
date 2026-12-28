#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"

project="${note%/*}"
usage='{"type":"result","usage":{"input_tokens":10},"total_cost_usd":2}'
sed -i "2i echo '$usage'" "$tmp/driver.sh"
log="$project/.medha/loop-log.md"
printf 'written-by: me\ncommand: true\n' > "$project/verify.md"
run() { in_repo run --project atlas --no-pr --tasks 3 "$@" -- "${driver[@]}"; }
task backlog high plain ' budget::5m' | proj 5
out="$(run)"
[ "$?" = 0 ] && [ "$(status_of plain)" = status::review ] && [ ! -e "$log" ]
check "without loop.md no round is written" "$?"

cat > "$project/loop.md" <<'END'
---
project: atlas
milestone: m1
round: 0
kpi: "wc -l < $LOG --direction up"
plateau: 2
gates: [plan, review]
budget:
  tokens: 400k
  wall: 3h
  calls: 400
  attempts: 9
stages:
  apply: {model: sonnet, tokens: 300k}
---
END
: > "$LOG"
{
  task backlog high first ' budget::5m'
  task backlog medium second ' budget::5m'
} | proj 5
out="$(run)"
[ "$?" = 0 ] && [ "$(status_of second)" = status::review ] &&
  grep -q '^\*\*Round:\*\* 1 · started .* · kpi 0$' "$log" &&
  grep -q '^\*\*Round-baseline:\*\* 1 · exit 0$' "$log" &&
  grep -q '^\*\*Round-end:\*\* 1 · ended .* · kpi 2 ·' "$log" &&
  [ "$(grep -c '^\*\*Round-end:' "$log")" = 1 ] && grep -q '^round: 1$' "$project/loop.md"
check "a single round records both KPI readings around two tasks" "$?"

sed -i 's/wc -l < $LOG/echo 2/' "$project/loop.md"
{
  task backlog high one ' budget::5m'
  task backlog medium two ' budget::5m'
  task backlog low three ' budget::5m'
} | proj 5
out="$(run)"
[ "$?" = 21 ] && [[ "$out" == *"stop: plateau"* ]] && [ "$(status_of two)" = status::review ] &&
  [ "$(status_of three)" = status::backlog ] && grep -q '^\*\*Round-end:\*\* 2 · ended .* · kpi 2 ·' "$log"
check "plateau stops before a third task with exit 21 and closes the round" "$?"

task backlog high t-fail ' budget::5m' | proj 5
out="$(run)"
[ "$?" = 6 ] && [ "$(status_of t-fail)" = status::blocked ] && grep -q '^\*\*Round-end:\*\* 3 · ended ' "$log"
check "a failed task still closes the round" "$?"

sed -i '/^budget:/a\  usd: 2usd' "$project/loop.md"
{
  task backlog high priced ' budget::5m'
  task backlog medium untaken ' budget::5m'
} | proj 5
out="$(run)"
[ "$?" = 23 ] && [[ "$out" == *"stop: budget-usd"* ]] && [ "$(status_of untaken)" = status::backlog ] &&
  grep -q '^\*\*Round-end:\*\* 4 · ended ' "$log"
check "reported spend stops the next task with exit 23 and closes the round" "$?"

sed -i '/^  usd:/d' "$project/loop.md"
{
  task backlog high left ' budget::5m'
  task backlog medium right ' budget::5m'
} | proj 5
out="$(run --parallel 2)"
[ "$?" = 0 ] && [ "$(status_of left)" = status::review ] && [ "$(status_of right)" = status::review ] &&
  grep -q '^\*\*Round-end:\*\* 5 · ended ' "$log" && grep -q '^round: 5$' "$project/loop.md"
check "parallel workers share one round" "$?"

task backlog high t-hang ' budget::5m' | proj 5
(cd "$repo" && exec "$bin" run --project atlas --no-pr -- "${driver[@]}" > "$tmp/int.out" 2>&1) &
pid=$!
for _ in $(seq 100); do [ -e "$HUNG" ] && break; sleep 0.1; done
kill -INT "$pid"
wait "$pid"
[ "$?" = 130 ] && [ -e "$HUNG" ] && grep -q '^\*\*Round-end:\*\* 6 · ended ' "$log"
check "an interrupt closes the round and preserves exit 130" "$?"
finish "all native board round checks passed"
