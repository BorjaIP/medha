#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"

dir="$(dirname "$note")"
cat > "$dir/loop.md" <<'CONTRACT'
---
project: atlas
milestone: m2
round: 0
kpi: "echo 1 --direction up"
gates: [plan, review]
budget:
  tokens: 400k
  wall: 3h
  calls: 400
  attempts: 9
  usd: 5usd
stages:
  apply: {model: sonnet, tokens: 300k}
---
CONTRACT
{
  task backlog high t-one ' budget::5m,4usd'
  task backlog medium t-two ''
  task backlog low t-three ' budget::5m'
} | proj 5
cat > "$tmp/priced.sh" <<'DRIVER'
#!/usr/bin/env bash
[ "$MEDHA_TASK" != t-late ] || sleep 2
echo '{"type":"result","usage":{"input_tokens":10},"total_cost_usd":3}'
exec "$@"
DRIVER

loop() { in_repo loop --project atlas "$@"; }
loop round-start >/dev/null
out="$(in_repo run --project atlas --tasks 3 --no-pr --budget 5m,4usd -- bash "$tmp/priced.sh" "${driver[@]}")"; rc=$?
[ "$rc" = 23 ] && [[ $out == *budget-usd* ]] && [ "$(cut -d'|' -f1 "$LOG" | paste -sd, -)" = t-one,t-two ] && [ "$(status_of t-three)" = status::backlog ]
check "two three-dollar launches fit before run refuses the third with exit 23" "$?"
block t-one | grep -F '**Budget:**' | grep -qF '$3.00'
check "total_cost_usd appears in the task Budget line" "$?"
out="$(loop check)"; rc=$?
[ "$rc" = 23 ] && [[ $out == 'stop budget-usd · $6.00/$5.00' ]]
check "loop check sees the same six dollars" "$?"

{
  task backlog high t-fast ' budget::5m'
  task backlog medium t-late ' budget::5m'
  task backlog low t-extra ' budget::5m'
} | proj 5
: > "$LOG"
loop round-start >/dev/null
out="$(in_repo run --project atlas --tasks 3 --parallel 2 --no-pr -- bash "$tmp/priced.sh" "${driver[@]}")"; rc=$?
[ "$rc" = 23 ] && [[ $out == *'budget-usd ($6.00/$5.00)'* ]] && [ "$(status_of t-extra)" = status::backlog ] &&
  [ "$(cut -d'|' -f1 "$LOG" | sort | paste -sd, -)" = t-fast,t-late ]
check "parallel admission waits for both costs and refuses a third launch" "$?"

task in-progress high t-free ' budget::5m' | proj 5
loop round-start >/dev/null
in_repo exec "$note" t-free -- echo '{"usage":{"input_tokens":1}}' >/dev/null
out="$(loop check)"; rc=$?
[ "$rc" = 23 ] && [[ $out == 'stop budget-usd · unknown/$5.00' ]] && block t-free | grep -qF 'unknown usd'
check "a new round resets spend and missing cost stops it as unknown" "$?"

task in-progress high t-over ' budget::1usd' | proj 5
in_repo exec "$note" t-over -- echo '{"usage":{"cost_usd":2}}' >/dev/null; rc=$?
[ "$rc" = 8 ] && [ "$(status_of t-over)" = status::blocked ] && block t-over | grep -qF 'stop usd · $2.00/$1.00'
check "the task is blocked post-hoc with the reported cost and limit" "$?"
task backlog high t-quota ' budget::1m,1a' | proj 5
loop round-start >/dev/null
cat > "$tmp/quota.sh" <<'DRIVER'
if [ ! -e "$LOG.hit" ]; then
  touch "$LOG.hit"
  echo 429
  exit 7
fi
exec bash "$@"
DRIVER
out="$(MEDHA_QUOTA_SCALE=0.001 in_repo run --project atlas --no-pr --quota 429 --quota-wait 1s -- bash "$tmp/quota.sh" "$tmp/priced.sh" "${driver[@]}")"; rc=$?
[ "$rc" = 0 ] && [ "$(status_of t-quota)" = status::review ] &&
  [ "$(grep -Fc ' · t-quota · ' "$dir/.medha/loop-log.md" | tr -d ' ')" = 1 ]
check "quota retry under a USD cap charges only the success (exit $rc)" "$?"

loop round-start >/dev/null
for cost in -1 '"NaN"' NaN 1e100 1e500; do
  task in-progress high t-cost ' budget::1usd' | proj 5
  in_repo exec "$note" t-cost -- echo "{\"cost_usd\":$cost}" >/dev/null; rc=$?
  [ "$rc" = 8 ] && [ "$(status_of t-cost)" = status::blocked ] && block t-cost | grep -qF 'stop usd · $184467440737095516.15/$1.00'
  check "hostile cost $cost saturates above the task cap (exit $rc)" "$?"
done
out="$(loop check)"; rc=$?
[ "$rc" = 23 ] && [[ $out == 'stop budget-usd · $184467440737095516.15/$5.00' ]]
check "saturated costs stay over-cap when added together" "$?"

sed -i '/^  usd:/d' "$dir/loop.md"
{
  task backlog high t-first ' budget::200k'
  task backlog medium t-second ''
  task backlog low t-third ' budget::200k'
} | proj 5
: > "$LOG"
loop round-start >/dev/null
out="$(in_repo run --project atlas --tasks 3 --parallel 3 --budget 200k --no-pr -- bash "$tmp/priced.sh" "${driver[@]}")"; rc=$?
[ "$rc" = 10 ] && [[ $out == *'stop: budget-tokens'* ]] && [ "$(status_of t-third)" = status::backlog ] &&
  [ "$(cut -d'|' -f1 "$LOG" | sort | paste -sd, -)" = t-first,t-second ] || { echo "$out"; false; }
check "three workers reserve two 200k launches against a 400k round" "$?"
task backlog high t-full ' budget::400k' | proj 5
out="$(in_repo run --project atlas --no-pr -- "${driver[@]}")"; rc=$?
[ "$rc" = 10 ] && [[ $out == *'stop: budget-tokens'* ]] && [ "$(status_of t-full)" = status::backlog ]
check "sequential admission subtracts reported usage before reserving" "$?"
finish "all round budget checks passed"
