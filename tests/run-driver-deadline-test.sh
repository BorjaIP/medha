#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"

dir="${note%/*}"
log="$dir/.medha/loop-log.md"
mkdir -p "$dir/.medha"
touch "$log"
contract() {
  cat > "$dir/loop.md" <<LOOP
---
project: atlas
milestone: m1
round: 0
kpi: "echo 1 --direction up"
night-harness: hermes, codex
gates: [plan, review]
stop: test -f finished
task-wall: $1
budget:
  tokens: 400k
  wall: 1s
  calls: 400
  attempts: 9
stages:
  apply: {model: sonnet, tokens: 300k}
---
LOOP
}
cat > "$tmp/bin/silent" <<'DRIVER'
#!/usr/bin/env bash
echo "$MEDHA_TASK" >> "$LOG"
(sleep 3; touch "$LOG.$MEDHA_TASK") &
wait
DRIVER
chmod +x "$tmp/bin/silent"
run() { in_repo run --project atlas --no-pr "$@"; }
stopped() {
  [ "$(status_of "$1")" = status::blocked ] &&
    block "$1" | grep -q 'blocked: deadline$' &&
    block "$1" | grep -Eq 'stop deadline · [0-9]+s/1s' &&
    [ "$(grep -Fc "**Attempt:** $1 ·" "$log")" = 1 ] &&
    grep -q 'Usage:.*"reason":"deadline"' "$dir/.medha/runs/$1.md"
}

contract 1s
task backlog high silent-task ' budget::1k' | proj 5
out="$(MEDHA_RUN=silent-task run --budget 1s -- silent)"
grep -qx silent-task "$LOG" && stopped silent-task
check "the deadline spends and journals one attempt for a silent token-only driver" "$?"

contract 5s
task backlog high short-task ' budget::1s' | proj 5
out="$(MEDHA_RUN=short-task run -- silent)"
stopped short-task
check "a smaller task wall wins" "$?"
task backlog high normal ' budget::1k' | proj 5
out="$(run -- "${driver[@]}")"
[ "$?" = 0 ] && [ "$(status_of normal)" = status::review ]
check "a successful driver still reaches review" "$?"

contract 1s
{
  printf "written-by: me\ncommand: true\n" > "$dir/verify.md"
  task backlog high goal-task ' budget::1k mode::goal'
  echo '  **Acceptance:** Check the result'
} | proj 5
out="$(MEDHA_RUN=goal-task run --goal goal-task --iterations 1 -- silent)"
stopped goal-task
check "a goal iteration uses the same deadline" "$?"
[ ! -e "$LOG.silent-task" ] && [ ! -e "$LOG.short-task" ]
check "the deadline also kills the sleeping descendants" "$?"

: > "$log"
cat >> "$XDG_CONFIG_HOME/medha/config.md" <<'CONFIG'
drivers:
  hermes:
    command: unavailable-deadline-driver
  codex:
    command: silent
CONFIG
task backlog high fallback-task ' budget::1k,1a' | proj 5
out="$(MEDHA_RUN=fallback-task run --preset night --tasks 1)"
grep -q 'fallback-task.*driver codex' "$dir/.medha/runs/fallback-task.md" && stopped fallback-task
check "the fallback driver gets a deadline and spends only its own attempt" "$?"

contract 25m
in_repo loop contract --project atlas >/dev/null
check "task-wall accepts the wall duration grammar" "$?"
contract 1.5m
out="$(in_repo loop contract --project atlas)"
[ "$?" = 4 ] && [[ "$out" == *task-wall* ]]
check "a token-valued task-wall is a contract error" "$?"
finish "Driver deadlines passed"
