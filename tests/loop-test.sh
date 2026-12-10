#!/usr/bin/env bash
# The loop contract: loop.md, round bookkeeping, the plan gate and the eight stop conditions
# of scripts/medha-loop.sh. Fixtures only: a temp vault, a temp repository whose
# tests/run.sh and KPI read files the test controls, and MDN_NOW as the clock.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/scripts}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

export XDG_CONFIG_HOME="$tmp/config"
export XDG_STATE_HOME="$tmp/state"
export MEDHA_LOCK_DIR="$tmp/locks"
unset MEDHA_VAULT MEDHA_REPO MEDHA_PROJECT MDN_NOW
mkdir -p "$XDG_CONFIG_HOME/medha" "$tmp/vault/medha"
printf -- '---\nvault: %s\ndelivery:\n---\n' "$tmp/vault" > "$XDG_CONFIG_HOME/medha/config.md"

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

loop_sh="$MEDHA_SCRIPTS/medha-loop.sh"
dir="$tmp/vault/medha/atlas"
note="$dir/project.md"
loop_md="$dir/loop.md"
log="$dir/.medha/loop-log.md"
repo="$tmp/repo"

loop() { bash "$loop_sh" --project atlas "$@"; }
at() { MDN_NOW="2026-12-08 $1" "${@:2}"; }

task() { # task <status> <slug> [block lines...]
  printf -- '- [%s] #task owner::agent status::%s priority::high type::feature slug::%s\n' \
    "$([ "$1" = done ] && echo x || echo ' ')" "$1" "$2"
  printf '  **Title:** %s\n' "$2"
  shift 2
  [ "$#" -eq 0 ] || printf '  %s\n' "$@"
  printf '\n'
}

contract() { # contract [kpi] [tokens] [wall] [calls] [attempts]
  cat > "$loop_md" <<EOF
---
project: atlas
milestone: m2
round: 0
kpi: "${1:-cat kpi.txt --direction up}"
gates: [plan, review]
budget:
  tokens: ${2:-400k}
  wall: ${3:-3h}
  calls: ${4:-400}
  attempts: ${5:-9}
stages:
  plan:   {model: opus, tokens: 60k}
  apply:  {model: sonnet, tokens: 300k}
  verify: {model: none, tokens: 40k}
---

# Loop

Prose for humans only. The script never parses this body.
EOF
}

# A fresh project and repository. Extra arguments go to contract.
fresh() {
  rm -rf "$dir" "$repo"
  mkdir -p "$dir/notes" "$repo/tests"
  {
    printf -- '---\ntitle: atlas\nproject: atlas\nstatus: active\nrepo: %s\n---\n\n# atlas\n\n## Tasks\n\n' "$repo"
    task done closed-before '**Trace:** commits abc1234'
    task in-progress x '**Description:** the work' '**Run:** started 2026-12-08 09:00 · ended'
  } > "$note"
  printf 'command: bash tests/run.sh\n' > "$dir/verify.md"
  contract "$@"
  printf '[ ! -f red ]\n' > "$repo/tests/run.sh"
  echo 5 > "$repo/kpi.txt"
  git -C "$repo" init -q
  git -C "$repo" add -A
  git -C "$repo" -c user.name=t -c user.email=t@t commit -qm one
}
commit() { git -C "$repo" -c user.name=t -c user.email=t@t commit -qm "$1" --allow-empty; }

# expect <exit> <stdout regex> <name> -- <command...>
expect() {
  local want="$1" re="$2" name="$3" out rc
  shift 4
  out="$("$@" 2>"$tmp/err")"; rc=$?
  if [ "$rc" = "$want" ] && printf '%s\n' "$out" | grep -qE -- "$re"; then
    ok "$name"
  else
    bad "$name: want exit $want and /$re/, got $rc: $out $(cat "$tmp/err")"
  fi
}

# ── the contract is read strictly ────────────────────────────────────────────
invalid() { # invalid <name> <sed expression> <message regex>
  fresh
  sed -i "$2" "$loop_md"
  cp "$loop_md" "$tmp/loop.before"
  local out rc
  out="$(loop round-start 2>&1)"; rc=$?
  if [ "$rc" = 4 ] && printf '%s' "$out" | grep -qE -- "$3" && cmp -s "$loop_md" "$tmp/loop.before" && [ ! -e "$log" ]; then
    ok "$1 is exit 4 and writes nothing"
  else
    bad "$1: want exit 4 and /$3/, got $rc: $out"
  fi
}
invalid "loop.md with kpi missing" '/^kpi:/d' 'kpi'
invalid "budget.tokens: 80x" 's/tokens: 400k/tokens: 80x/' 'budget\.tokens.*80x'
invalid "an unknown key" 's/^milestone:/milestones:/' 'unknown key.*milestones'
invalid "a --direction that is not up|down|none" 's/--direction up/--direction sideways/' 'direction'
invalid "a kpi with no --direction" 's/ --direction up//' 'direction'
invalid "a stage without model" 's/{model: sonnet, /{/' 'stages\.apply.*model'
invalid "a missing budget dimension" '/^  calls:/d' 'budget\.calls'

# ── kpi and rounds ───────────────────────────────────────────────────────────
fresh
expect 0 '^5 up unknown$' "kpi prints value, direction and an unknown delta before any round" -- loop kpi
at 10:00 loop round-start >/dev/null 2>&1
at 10:10 loop round-start >/dev/null 2>&1
if grep -q '^round: 2$' "$loop_md" && [ "$(grep -c '^\*\*Round:\*\*' "$log")" = 2 ] \
  && grep -qxF '**Round:** 2 · started 2026-12-08 10:10 · kpi 5' "$log"; then
  ok "round-start twice: round is 2 and two Round lines are in the log"
else
  bad "round-start twice: $(grep '^round' "$loop_md"); $(cat "$log" 2>/dev/null)"
fi
expect 0 '^round 1 · incomplete' "a round with no round-end is still counted, as incomplete" -- loop status
echo 7 > "$repo/kpi.txt"
expect 0 '^7 up \+2$' "kpi prints the delta against the previous round" -- loop kpi
expect 0 'delta \+2' "round-end records the value and its delta" -- at 10:30 loop round-end --kpi 7
grep -qE '^\*\*Round-end:\*\* 2 · ended 2026-12-08 10:30 · kpi 7 · delta \+2$' "$log" \
  && ok "round-end appends to the loop log" || bad "log: $(cat "$log")"
expect 2 '' "a second round-end of the same round is refused" -- loop round-end --kpi 9

fresh
at 10:00 loop round-start >/dev/null 2>&1
expect 0 '^go$' "no recorded counts and no KPI movement is go" -- at 10:05 loop check

# ── the eight stops ──────────────────────────────────────────────────────────
usage_line='{"type":"assistant","message":{"usage":{"input_tokens":900,"output_tokens":100},"content":[{"type":"tool_use","id":"t1"},{"type":"tool_use","id":"t2"}]}}'
spend() { at "${1}" bash "$MEDHA_SCRIPTS/medha-exec.sh" "$note" x -- "printf '%s\n' '$usage_line'" >/dev/null 2>&1; }
budgeted() { sed -i '/slug::x$/ s/$/ budget::50k/' "$note"; }

fresh 'cat kpi.txt --direction up' 1000
budgeted
at 10:00 loop round-start >/dev/null 2>&1
spend 10:01
expect 10 '^stop budget-tokens · 1000/1000$' "exit 10: budget-tokens" -- at 10:05 loop check

fresh 'cat kpi.txt --direction up' 1000
budgeted
spend 09:00
at 10:00 loop round-start >/dev/null 2>&1
expect 0 '^go$' "tokens spent before the round are not charged to it" -- at 10:05 loop check

fresh
at 10:00 loop round-start >/dev/null 2>&1
expect 11 '^stop budget-wall · 10800s/10800s$' "exit 11: budget-wall" -- at 13:00 loop check
at 10:20 loop round-end --kpi 5 >/dev/null 2>&1
expect 0 '^go$' "the wall clock of an ended round stops at its end" -- at 23:00 loop check

fresh 'cat kpi.txt --direction up' 400k 3h 2
budgeted
at 10:00 loop round-start >/dev/null 2>&1
spend 10:01
expect 12 '^stop budget-calls · 2/2$' "exit 12: budget-calls" -- at 10:05 loop check

fresh 'cat kpi.txt --direction up' 400k 3h 400 2
at 10:00 loop round-start >/dev/null 2>&1
spend 10:01
spend 10:02
expect 13 '^stop budget-attempts · 2/2$' "exit 13: budget-attempts" -- at 10:05 loop check

# ── stall: the number of failing criteria stops shrinking ───────────────────
counted_round() { at 10:00 loop round-start >/dev/null 2>&1; at 10:01 loop round-end --kpi 5 --failing "$1" >/dev/null 2>&1; }
counts() { local k; fresh; for k in "$@"; do counted_round "$k"; done; }

counts 4 4 4
expect 14 '^stop stall · 4,4,4 · 2 rounds without shrinking$' "exit 14: stall, counts 4,4,4" -- at 10:05 loop check
commit moved
expect 14 '^stop stall · 4,4,4 ' "a new sha with the same count is still a stall" -- at 10:06 loop check
at 10:07 loop round-start >/dev/null 2>&1
expect 14 '^stop stall · 4,4,4 ' "a round that never ended does not reset the stall" -- at 10:08 loop check
at 10:09 loop stop stall >/dev/null 2>&1
grep -qxF '**Stop:** stall · 2026-12-08 10:09 · 4,4,4' "$loop_md" \
  && ok "stop stall writes the counts into loop.md" || bad "loop.md: $(grep Stop "$loop_md")"
at 10:10 loop round-end --kpi 5 --failing 3 >/dev/null 2>&1
expect 0 '^go$' "a smaller count ends the stall" -- at 10:11 loop check

counts 4 2 1
expect 0 '^go$' "counts 4,2,1 go on" -- at 10:05 loop check
counts 4 3 4
expect 14 '^stop stall · 4,3,4 ' "exit 14: stall, counts 4,3,4 oscillate" -- at 10:05 loop check
counts 4 4 3
expect 0 '^go$' "counts 4,4,3 are still shrinking" -- at 10:05 loop check
counts 4 4
expect 0 '^go$' "two rounds (4,4) are not enough for a stall" -- at 10:05 loop check
counts 9 4 4 3
expect 0 '^go$' "only the last three counts are compared" -- at 10:05 loop check
counts 0 0 0
expect 0 '^go$' "nothing failing is never a stall" -- at 10:05 loop check

counts 4
grep -qxF "**Round:** 1 · failing 4 · sha $(git -C "$repo" rev-parse --short=7 HEAD)" "$log" \
  && ok "round-end --failing 4 writes the count and the sha" || bad "log: $(cat "$log")"
expect 0 '^round 1 · ended 2026-12-08 10:01 · kpi 5 · delta 0$' "status still reads an ended round" -- loop status

suite_round() { # suite_round <name> <expected count> <tests/run.sh body>
  fresh
  at 10:00 loop round-start >/dev/null 2>&1
  printf '%s\n' "$3" > "$repo/tests/run.sh"
  at 10:01 loop round-end --kpi 5 >/dev/null 2>&1
  grep -q "^\*\*Round:\*\* 1 · failing $2 · sha " "$log" && ok "$1" || bad "$1: $(cat "$log")"
}
suite_round "without --failing the FAIL and not ok lines of the suite are counted" 3 \
  'printf "ok   a\nFAIL b\n     | FAIL detail\nnot ok 3 c\nFAILED d\n3 test(s) failed\n"; exit 1'
suite_round "a green suite counts zero" 0 'echo "ok   a"; echo "all tests passed"'
suite_round "a red suite that names nothing counts one" 1 'echo boom; exit 2'

for value in many -1 1.5; do
  fresh
  at 10:00 loop round-start >/dev/null 2>&1
  cp "$log" "$tmp/log.before"
  expect 2 '' "--failing $value is refused" -- loop round-end --kpi 5 --failing "$value"
  cmp -s "$log" "$tmp/log.before" || bad "--failing $value wrote to the log"
done

# ── the digest tells a stall from a spent budget ────────────────────────────
digest() { MEDHA_VAULT="$tmp/vault" bash "$MEDHA_SCRIPTS/medha-review.sh" --digest "$@"; }
usage_line='{"type":"assistant","message":{"usage":{"input_tokens":900,"output_tokens":100},"content":[]}}'
fresh 'cat kpi.txt --direction up' 1000
at 10:00 loop round-start >/dev/null 2>&1
spend 10:01
at 10:02 loop stop budget-tokens >/dev/null 2>&1
mv "$dir" "$tmp/vault/medha/borealis"
counts 4 4 4
at 10:05 loop stop stall >/dev/null 2>&1
want='stalled rounds
   - atlas · stop stall · 4,4,4 · 2 rounds without shrinking
rounds out of budget
   - borealis · stop budget-tokens · 1000/1000'
out="$(digest 2>&1)"; rc=$?
[ "$rc" = 0 ] && [ "$out" = "$want" ] \
  && ok "the digest prints a stall and a spent budget as different lines in different groups" \
  || bad "digest (rc=$rc): $out"
task review waiting '**Run:** started 2026-12-08 09:00 · ended 2026-12-08 09:30 · outcome passed' >> "$note"
out="$(MDN_NOW='2026-12-08 11:00' digest atlas 2>&1)"
[ "$(printf '%s\n' "$out" | head -2)" = $'atlas: 1\n3) needs eyes' ] \
  && [ "$(printf '%s\n' "$out" | tail -1)" = '   - atlas · stop stall · 4,4,4 · 2 rounds without shrinking' ] \
  && ok "the stop follows the review queue" || bad "digest with a queue: $out"
rm -rf "$tmp/vault/medha/borealis"
counts 4 4 4
at 10:05 loop stop stall >/dev/null 2>&1
at 10:06 loop round-start >/dev/null 2>&1
out="$(digest 2>&1)"; rc=$?
[ "$rc" = 1 ] && [ -z "$out" ] \
  && ok "a stop of an earlier round leaves the digest silent" || bad "old stop (rc=$rc): $out"

fresh
at 10:00 loop round-start >/dev/null 2>&1
at 10:01 loop round-end --kpi 4 >/dev/null 2>&1
expect 15 '^stop regression · 4/5$' "exit 15: regression, up but fell" -- at 10:02 loop check
fresh 'cat kpi.txt --direction down'
at 10:00 loop round-start >/dev/null 2>&1
at 10:01 loop round-end --kpi 5.5 >/dev/null 2>&1
expect 15 '^stop regression · 5.5/5$' "exit 15: regression, down but rose" -- at 10:02 loop check
fresh 'cat kpi.txt --direction none'
at 10:00 loop round-start >/dev/null 2>&1
at 10:01 loop round-end --kpi 1 >/dev/null 2>&1
expect 0 '^go$' "direction none never regresses" -- at 10:02 loop check

fresh
touch "$repo/red"
at 10:00 loop round-start >/dev/null 2>&1
rm "$repo/red"
expect 16 '^stop red-baseline · 1/0$' "exit 16: red-baseline, as measured at the start of the round" -- at 10:05 loop check

fresh
at 10:00 loop round-start >/dev/null 2>&1
bash "$MEDHA_SCRIPTS/medha-review.sh" --review atlas x >/dev/null 2>&1; rc=$?
[ "$rc" = 6 ] || bad "fixture: --review should refuse with 6, got $rc"
expect 17 '^stop gate · 1/0$' "exit 17: gate, --review refused with 6" -- at 10:05 loop check
at 10:10 loop round-start >/dev/null 2>&1
expect 0 '^go$' "a refusal belongs to its round only" -- at 10:11 loop check
sed -i 's/started 2026-12-08 09:00 · ended$/& · outcome passed/' "$note"
bash "$MEDHA_SCRIPTS/medha-review.sh" --review atlas x >/dev/null 2>&1; rc=$?
[ "$rc" = 5 ] || bad "fixture: --review should refuse with 5, got $rc"
expect 17 '^stop gate · 1/0$' "exit 17: gate, --review refused with 5" -- at 10:12 loop check

fresh
sed -i 's/^status: active$/&\nreview_wip_cap: 1/' "$note"
{ task review waiting; task backlog next; } >> "$note"
at 10:00 loop round-start >/dev/null 2>&1
bash "$MEDHA_SCRIPTS/medha-start.sh" "$note" next >/dev/null 2>&1; rc=$?
[ "$rc" = 7 ] || bad "fixture: start should refuse with 7, got $rc"
expect 17 '^stop gate · 1/0$' "exit 17: gate, the WIP cap refused with 7" -- at 10:05 loop check

fresh 'cat kpi.txt --direction up' 1000
budgeted
at 10:00 loop round-start >/dev/null 2>&1
spend 10:01
expect 10 '^stop budget-tokens ' "when two conditions hold, the first of the table wins" -- at 14:00 loop check

fresh 'cat kpi.txt --direction up' 2000
at 10:00 loop round-start >/dev/null 2>&1
spend 10:01
spend 10:02
expect 10 '^stop budget-tokens · 2000/2000$' "every run of a task is summed, with or without budget::" -- at 10:05 loop check

fresh 'cat kpi.txt --direction up' 1000
sed -i '/slug::x$/ s/$/ budget::50k,1a/' "$note"
at 10:00 loop round-start >/dev/null 2>&1
spend 10:01
sed -i 's/started 2026-12-08 09:00 · ended$/& · back: no/' "$note"
spend 10:02
grep -q 'stop attempts' "$note" || bad "fixture: the second run should be refused on attempts"
expect 10 '^stop budget-tokens · 1000/1000$' "an attempts refusal does not erase what the round spent" -- at 10:05 loop check

for sub_command in kpi status check round-start; do
  fresh
  expect 2 '' "--kpi on $sub_command is refused, not ignored" -- loop "$sub_command" --kpi 9
  expect 2 '' "--failing on $sub_command is refused, not ignored" -- loop "$sub_command" --failing 9
done

# ── stop ─────────────────────────────────────────────────────────────────────
fresh
at 10:00 loop round-start >/dev/null 2>&1
at 13:00 loop stop budget-wall >/dev/null 2>&1; rc=$?
if [ "$rc" = 0 ] && grep -qxF '**Stop:** budget-wall · 2026-12-08 13:00 · 10800s/10800s' "$loop_md" \
  && grep -q '^milestone: m2$' "$loop_md"; then
  ok "stop writes the Stop line into loop.md and leaves the milestone open"
else
  bad "stop: rc=$rc; $(cat "$loop_md")"
fi
expect 0 '^go$' "loop.md is still readable after a stop" -- at 10:01 loop check
expect 2 '' "stop refuses a condition that is not in the table" -- loop stop tired

# ── the plan gate ────────────────────────────────────────────────────────────
plan="$dir/.medha/plans/x.md"
proposal() {
  mkdir -p "$dir/.medha/plans"
  printf '# x\n\n## Proposal\n\nDo the thing.\n\n```sh\n## not a heading\n```\nlast step\n' > "$plan"
}
want_hash() { printf '\nDo the thing.\n\n```sh\n## not a heading\n```\nlast step\n' | sha256sum | cut -d' ' -f1; }

fresh
proposal
stamped="$(at 10:00 loop plan-stamp x 2>&1)"; rc=$?
if [ "$rc" = 0 ] && [ "$stamped" = "$(want_hash)" ] \
  && grep -qxF "  **Plan:** sha256:$stamped · 2026-12-08 10:00" "$note"; then
  ok "plan-stamp hashes the exact bytes under ## Proposal and writes the Plan line"
else
  bad "plan-stamp: rc=$rc out=$stamped want=$(want_hash)"
fi
expect 0 "^$stamped\$" "plan-verify on an untouched file is 0 with the same hash" -- loop plan-verify x
printf '## Log\n\nnotes outside the proposal\n' >> "$plan"
expect 0 "^$stamped\$" "text under another heading is not part of the plan" -- loop plan-verify x

changed() { # changed <name> <command that edits the plan>
  fresh
  proposal
  local old new out rc
  old="$(loop plan-stamp x)"
  eval "$2"
  out="$(loop plan-verify x 2>&1)"; rc=$?
  new="$(loop plan-stamp x 2>/dev/null)"
  if [ "$rc" = 6 ] && printf '%s' "$out" | grep -qF "plan changed after the stamp: ${old:0:7} -> ${new:0:7}"; then
    ok "$1 is exit 6 with both short hashes"
  else
    bad "$1: rc=$rc out=$out old=${old:0:7} new=${new:0:7}"
  fi
}
changed "one line appended to the proposal" 'echo "and one more" >> "$plan"'
changed "one more blank line" 'echo >> "$plan"'
changed "a line after a fenced pseudo-heading" 'sed -i "s/^last step$/other step/" "$plan"'

gate() { # gate <name> <command that breaks the plan>
  fresh
  proposal
  loop plan-stamp x >/dev/null
  eval "$2"
  expect 6 '' "$1 is exit 6" -- loop plan-verify x
}
fresh
proposal
printf '## Proposal\n\n## Steps\n- remove things\n' > "$plan"
expect 6 '' "an empty proposal cannot be stamped" -- loop plan-stamp x
grep -q '\*\*Plan:\*\*' "$note" && bad "an empty proposal left a Plan line"

gate "a missing plan file after a stamp" 'rm "$plan"'
gate "a second ## Proposal heading" 'printf "\n## Proposal\n\nsomething else\n" >> "$plan"'
fresh
proposal
expect 6 '' "plan-verify with no stamp is exit 6" -- loop plan-verify x
loop plan-stamp x >/dev/null
loop plan-stamp x >/dev/null
[ "$(grep -c '\*\*Plan:\*\*' "$note")" = 1 ] && ok "a new stamp replaces the old Plan line" || bad "Plan lines: $(grep Plan "$note")"
if command -v python3 >/dev/null 2>&1; then
  python3 -I -c '
import sys
sys.path.insert(0, sys.argv[1])
import board
task = [t for t in board.parse_tasks(open(sys.argv[2]).read()) if t["slug"] == "x"][0]
assert "sha256" not in task["description"] + task["run"] + task["note"], task
' "$root/src/medha" "$note" && ok "the board does not read the Plan line into another field" \
    || bad "the Plan line leaked into another board field"
fi

# ── the loop never writes done ───────────────────────────────────────────────
fresh
proposal
done_before="$(grep 'status::done' "$note")"
at 10:00 loop round-start >/dev/null 2>&1
loop plan-stamp x >/dev/null 2>&1
loop plan-verify x >/dev/null 2>&1
spend 10:01
bash "$MEDHA_SCRIPTS/medha-verify.sh" "$note" x >/dev/null 2>&1
bash "$MEDHA_SCRIPTS/medha-review.sh" --review atlas x >/dev/null 2>&1
at 10:30 loop round-end --kpi 6 >/dev/null 2>&1
loop check >/dev/null 2>&1
loop stop gate >/dev/null 2>&1
[ "$(grep 'status::done' "$note")" = "$done_before" ] \
  && ok "a whole round leaves the set of status::done lines unchanged" \
  || bad "done lines changed: $(grep 'status::done' "$note")"

# ── how the project is found, and the scaffold ───────────────────────────────
fresh
out="$(cd "$repo" && bash "$loop_sh" kpi 2>&1)"; rc=$?
[ "$rc" = 0 ] && ok "without --project the one whose repo: is the current repository is used" || bad "rc=$rc: $out"

rm -rf "$dir"
bash "$MEDHA_SCRIPTS/medha-init.sh" "$dir" >/dev/null
printf -- '---\ntitle: atlas\nproject: atlas\nstatus: active\nrepo: %s\n---\n\n# atlas\n\n## Tasks\n' "$repo" > "$note"
mkdir -p "$repo/scripts"
echo 'echo 3' > "$repo/scripts/medha-kpi.sh"
if grep -q '^round: 0$' "$loop_md" && grep -q -- '--direction up' "$loop_md" \
  && [ "$(loop kpi 2>&1)" = "3 up unknown" ] && bash "$MEDHA_SCRIPTS/medha-lint.sh" "$note" >/dev/null 2>&1; then
  ok "medha-init.sh scaffolds a valid loop.md with round 0 and --direction up"
else
  bad "scaffold: $(cat "$loop_md" 2>/dev/null) $(loop kpi 2>&1)"
fi
echo '# mine' > "$loop_md"
bash "$MEDHA_SCRIPTS/medha-init.sh" "$dir" >/dev/null
[ "$(cat "$loop_md")" = '# mine' ] && ok "medha-init.sh never rewrites an existing loop.md" || bad "loop.md was rewritten"

fresh 'echo many --direction up'
expect 4 '' "a KPI that does not print one number starts no round" -- loop round-start

if [ "$fails" -gt 0 ]; then printf '\n%d test(s) failed\n' "$fails"; exit 1; fi
echo "loop-test.sh passes"
