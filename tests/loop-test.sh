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


for sub_command in kpi status check round-start; do
  fresh
  expect 2 '' "--kpi on $sub_command is refused, not ignored" -- loop "$sub_command" --kpi 9
  expect 2 '' "--failing on $sub_command is refused, not ignored" -- loop "$sub_command" --failing 9
done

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

changed() {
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

gate() {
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

fresh
out="$(cd "$repo" && bash "$loop_sh" kpi 2>&1)"; rc=$?
[ "$rc" = 0 ] && ok "without --project the one whose repo: is the current repository is used" || bad "rc=$rc: $out"

rm -rf "$dir"
bash "$MEDHA_SCRIPTS/medha-init.sh" "$dir" >/dev/null
printf -- '---\ntitle: atlas\nproject: atlas\nstatus: active\nrepo: %s\n---\n\n# atlas\n\n## Tasks\n' "$repo" > "$note"
mkdir -p "$repo/scripts"
echo 'echo 3' > "$repo/scripts/kpi.sh"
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
