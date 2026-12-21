#!/usr/bin/env bash
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/tests/shims}"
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

task() {
  printf -- '- [%s] #task owner::agent status::%s priority::high type::feature slug::%s\n' \
    "$([ "$1" = done ] && echo x || echo ' ')" "$1" "$2"
  printf '  **Title:** %s\n' "$2"
  shift 2
  [ "$#" -eq 0 ] || printf '  %s\n' "$@"
  printf '\n'
}

contract() {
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

fresh() {
  rm -rf "$dir" "$repo"
  mkdir -p "$dir/notes" "$repo/tests"
  {
    printf -- '---\ntitle: atlas\nproject: atlas\nstatus: active\nrepo: %s\n---\n\n# atlas\n\n## Tasks\n\n' "$repo"
    task done closed-before '**Trace:** commits abc1234'
    task in-progress x '**Description:** the work' '**Run:** started 2026-12-08 09:00 · ended'
  } > "$note"
  printf 'written-by: me\ncommand: bash tests/run.sh\n' > "$dir/verify.md"
  contract "$@"
  printf '[ ! -f red ]\n' > "$repo/tests/run.sh"
  echo 5 > "$repo/kpi.txt"
  git -C "$repo" init -q
  git -C "$repo" add -A
  git -C "$repo" -c user.name=t -c user.email=t@t commit -qm one
}
commit() { git -C "$repo" -c user.name=t -c user.email=t@t commit -qm "$1" --allow-empty; }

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

fresh 'cat kpi.txt --direction up' 1000
at 10:00 loop round-start >/dev/null 2>&1
at 10:01 bash "$MEDHA_SCRIPTS/medha-exec.sh" "$note" x -- true >/dev/null 2>&1
expect 10 '^stop budget-tokens · unknown/1000$' "a spend the harness cannot report is unknown, not zero" -- at 10:05 loop check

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

suite_round() {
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

if [ "$fails" -gt 0 ]; then printf '\n%d test(s) failed\n' "$fails"; exit 1; fi
echo "loop-budget-test.sh passes"
