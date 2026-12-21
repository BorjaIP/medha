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
  task backlog high t-one ' budget::4usd'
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
out="$(in_repo run --project atlas --tasks 3 --no-pr --budget 4usd -- bash "$tmp/priced.sh" "${driver[@]}")"; rc=$?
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
finish "all USD budget checks passed"
