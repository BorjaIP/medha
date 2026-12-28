#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"

dir="${note%/*}"
runs="$dir/.medha/runs"
log="$dir/.medha/loop-log.md"
mkdir -p "$runs"
touch "$log"
cat > "$dir/loop.md" <<'LOOP'
---
project: atlas
milestone: m1
round: 0
kpi: "echo 1 --direction up"
night-harness: hermes, codex
night-tasks: 1
gates: [plan, review]
budget:
  tokens: 400k
  wall: 3h
  calls: 400
  attempts: 9
stages:
  apply: {model: sonnet, tokens: 300k}
---
LOOP
cat >> "$XDG_CONFIG_HOME/medha/config.md" <<'CONFIG'
drivers:
  hermes:
    command: first-stub
    quota: first limit
  codex:
    command: second-stub {slug}
    quota: second limit
CONFIG
cat > "$tmp/bin/first-stub" <<'FIRST'
#!/usr/bin/env bash
[ "$MEDHA_TASK" != t-primary ] || exec "${LOG%/*}/driver.sh" "$MEDHA_TASK"
[ "$MEDHA_TASK" = t-error ] || echo 'first limit'
exit 7
FIRST
cat > "$tmp/bin/second-stub" <<'SECOND'
#!/usr/bin/env bash
if [ "$1" = t-both ] && [ ! -e "${LOG%/*}/available" ]; then
  echo 'second limit'
  exit 8
fi
exec "${LOG%/*}/driver.sh" "$1"
SECOND
chmod +x "$tmp/bin/"{first,second}-stub
night() { in_repo run --project atlas --preset night --no-pr --quota-total 1s "$@"; }
one() { task backlog high "$1" ' budget::1m,1a' | proj 5; }
attempts() { grep -Fc "**Attempt:** $1 ·" "$log"; }

one t-switch
out="$(MEDHA_RUN=switch night)"
[ "$?" = 0 ] && [ "$(status_of t-switch)" = status::review ] && [ "$(attempts t-switch)" = 1 ] &&
  ! grep -q ' · paused ' "$runs/switch.md"
check "a quota match changes drivers without pausing or spending another attempt" "$?"
grep -q 't-switch.*driver codex' "$runs/switch.md" && echo "$out" | grep -q 't-switch.*driver codex'
check "journal and report identify the completing driver" "$?"
grep -q 't-switch.*driver codex' "$dir/notes/run-switch.md"
check "the digest names the completing driver" "$?"
in_repo status --agents | grep -q 'atlas codex switch .*t-switch'
check "agent status attributes the task to the second driver" "$?"

{
  task backlog high t-primary ' budget::1m,1a'
  task backlog medium t-secondary ' budget::1m,1a'
} | proj 5
out="$(MEDHA_RUN=mixed night --tasks 2 --parallel 2)"
[ "$?" = 0 ] && in_repo status --agents --json | python3 -c '
import json, sys
rows = json.load(sys.stdin)["agents"]
assert sorted((r["slug"], r["harness"]) for r in rows if r.get("id") == "mixed") == [
    ("t-primary", "hermes"), ("t-secondary", "codex")
]
'
check "parallel tasks report their own driver exactly once" "$?"

one t-error
out="$(MEDHA_RUN=error night)"
[ "$?" = 6 ] && [ "$(status_of t-error)" = status::blocked ] && [ "$(attempts t-error)" = 1 ]
check "an ordinary failure still blocks the task" "$?"

one t-both
out="$(MEDHA_RUN=both night)"
[ "$?" = 24 ] && [ "$(status_of t-both)" = status::in-progress ] && [ "$(attempts t-both)" = 0 ] &&
  [ "$(grep -c ' · driver · pgid ' "$runs/both.md")" = 2 ] && grep -q ' · paused ' "$runs/both.md"
check "both quota patterns exhaust the list and pause without charging an attempt" "$?"
touch "$tmp/available"
out="$(in_repo run --project atlas --resume --quota-total 1s)"
[ "$?" = 0 ] && [ "$(status_of t-both)" = status::review ] && [ "$(attempts t-both)" = 1 ]
check "resume discounts every quota launch under a one-attempt cap" "$?"

sed -i '/^    quota:/d' "$XDG_CONFIG_HOME/medha/config.md"
mv "$tmp/bin/first-stub" "$tmp/first-stub"
one t-missing
out="$(MEDHA_RUN=missing night)"
[ "$?" = 0 ] && [ "$(status_of t-missing)" = status::review ] && [ "$(attempts t-missing)" = 1 ]
check "a missing executable falls back within the attempt cap" "$?"

mv "$tmp/bin/second-stub" "$tmp/second-stub"
one t-resume
out="$(MEDHA_RUN=unavailable night)"
[ "$?" = 24 ] && [ "$(attempts t-resume)" = 0 ] && grep -q ' · paused ' "$runs/unavailable.md" &&
  ! grep -q ' · driver · pgid ' "$runs/unavailable.md" && in_repo status --agents | grep -q 't-resume paused'
check "an unavailable list pauses with no driver pid or attempt" "$?"
mv "$tmp/second-stub" "$tmp/bin/second-stub"
out="$(in_repo run --project atlas --resume --quota-total 1s)"
[ "$?" = 0 ] && [ "$(status_of t-resume)" = status::review ] && [ "$(attempts t-resume)" = 1 ]
check "resume can finish on the restored second driver" "$?"
finish "all driver fallback checks passed"
