#!/usr/bin/env bash
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
bin="${MEDHA_BIN:-$root/target/release/medha}"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
export XDG_CONFIG_HOME="$tmp/config" MEDHA_VAULT="$tmp/vault" MEDHA_LOCK_DIR="$tmp/locks" MEDHA_HOST="$(hostname -s 2>/dev/null || echo test)"
unset MEDHA_RUN MEDHA_TASK MEDHA_HARNESS
mkdir -p "$XDG_CONFIG_HOME/medha" "$MEDHA_VAULT/medha/atlas/notes"
printf 'vault: %s\n' "$MEDHA_VAULT" > "$XDG_CONFIG_HOME/medha/config.md"
dir="$MEDHA_VAULT/medha/atlas"
note="$dir/project.md"
loop_md="$dir/loop.md"
fails=0
ok()  { printf 'ok   %s\n' "$1"; }
bad() { printf 'FAIL %s\n' "$1"; fails=$((fails + 1)); }
check() { [ "$2" = 0 ] && ok "$1" || bad "$1"; }
add() { "$bin" add "$@" --project atlas 2>&1; }
discovered() { grep -c '\*\*Origin:\*\*' "$note"; }
events() { cat "$dir"/logs/*.md 2>/dev/null | grep -c ' · discovered-capped · '; }

reset() {
  cat > "$note" <<'EOF'
---
title: Atlas
project: atlas
status: active
repo: /nonexistent/atlas
---

- [ ] #task owner::agent status::in-progress priority::medium type::feature slug::s1
  **Title:** s1
  **Run:** started 2026-12-01 09:00 · repo owner/atlas · branch main · harness:codex
- [ ] #task owner::agent status::in-progress priority::medium type::feature slug::s2
  **Title:** s2
  **Run:** started 2026-12-01 09:00 · repo owner/atlas · branch main · harness:codex
- [ ] #task owner::agent status::in-progress priority::medium type::feature slug::s3
  **Title:** s3
  **Run:** started 2026-12-01 09:00 · repo owner/atlas · branch main · harness:codex
- [ ] #task owner::agent status::in-progress priority::medium type::feature slug::s4
  **Title:** s4
  **Run:** started 2026-12-01 09:00 · repo owner/atlas · branch main · harness:codex
- [ ] #task owner::agent status::backlog priority::medium type::chore slug::waiting
  **Title:** waiting
EOF
  rm -rf "$dir/logs"
  if [ "$#" -gt 0 ]; then
    { printf -- '---\nproject: atlas\n'; printf '%s\n' "$@"; printf -- '---\n'; } > "$loop_md"
  else
    rm -f "$loop_md"
  fi
}

reset
created=0; refused=0; last=0
for i in $(seq 1 50); do
  out="$(add "Finding $i" --slug "f$i" --discovered-by s1)"; rc=$?
  if [ "$rc" = 0 ]; then created=$((created + 1)); else refused=$((refused + 1)); last=$rc; fi
done
[ "$created" = 3 ] && [ "$refused" = 47 ]; check "50 findings from one source create 3 and refuse 47 by default" "$?"
[ "$last" = 6 ]; check "the refusal exits 6" "$?"
[ "$(discovered)" = 3 ]; check "only three Origin blocks exist" "$?"
printf '%s\n' "$out" | grep -q "per-task cap of 3"; check "the message names the per-task cap and its value" "$?"
[ "$(events)" = 47 ]; check "each refusal logs one discovered-capped event" "$?"
grep -q ' · discovered-capped · f50 · ' "$dir"/logs/*.md; check "the event names the refused slug" "$?"
grep -q 'slug::f4' "$note" && bad "a refused call wrote a task" || ok "a refused call writes nothing"

out="$(add "Finding 1" --slug f1 --discovered-by s1)"; rc=$?
[ "$rc" = 0 ] && [ "$out" = f1 ]; check "a repeated slug past the cap is still a no-op exit 0" "$?"
[ "$(events)" = 47 ]; check "a repeat past the cap logs no capped event" "$?"
out="$(add "Other" --slug other --discovered-by s2)"; rc=$?
[ "$rc" = 0 ]; check "another source still has its own per-task budget" "$?"

reset
for src in s1 s2 s3; do
  for i in 1 2 3; do
    MEDHA_RUN=runA MEDHA_TASK=$src add "$src $i" --slug "$src-$i" --discovered-by $src >/dev/null
  done
done
[ "$(discovered)" = 9 ]; check "three sources of one run file nine" "$?"
MEDHA_RUN=runA MEDHA_TASK=s4 add "Tenth" --slug tenth --discovered-by s4 >/dev/null; rc=$?
[ "$rc" = 0 ] && [ "$(discovered)" = 10 ]; check "the tenth task of the run is allowed by default" "$?"
out="$(MEDHA_RUN=runA MEDHA_TASK=s4 add "Eleventh" --slug eleventh --discovered-by s4 2>&1)"; rc=$?
[ "$rc" = 6 ] && printf '%s\n' "$out" | grep -q "per-run cap of 10"; check "the eleventh task of the run is refused by the default per-run cap" "$?"
out="$(MEDHA_RUN=runA MEDHA_TASK=s1 add "Tenth" --slug tenth --discovered-by s1 2>&1)"; rc=$?
[ "$rc" = 0 ] && [ "$(discovered)" = 10 ]; check "a repeat inside a capped run is still a no-op exit 0" "$?"

reset 'discovered: 5/10'
for src in s1 s2; do
  for i in 1 2 3 4 5; do
    MEDHA_RUN=runB MEDHA_TASK=$src add "$src $i" --slug "$src-$i" --discovered-by $src >/dev/null
  done
done
[ "$(discovered)" = 10 ]; check "per-run 10 is reached across two sources" "$?"
out="$(MEDHA_RUN=runB MEDHA_TASK=s3 add "Eleventh" --slug eleventh --discovered-by s3 2>&1)"; rc=$?
[ "$rc" = 6 ] && printf '%s\n' "$out" | grep -q "per-run cap of 10"; check "the eleventh of the run is refused naming the per-run cap" "$?"
grep -q ' · discovered-capped · eleventh · per-run cap 10' "$dir"/logs/*.md; check "the per-run refusal logs its event" "$?"
out="$(MEDHA_RUN=runC MEDHA_TASK=s3 add "New run" --slug new-run --discovered-by s3 2>&1)"; rc=$?
[ "$rc" = 0 ]; check "another run id has its own per-run budget" "$?"

reset 'discovered: 1/2'
add "One" --slug one --discovered-by s1 >/dev/null; rc=$?
out="$(add "Two" --slug two --discovered-by s1)"; rc2=$?
[ "$rc" = 0 ] && [ "$rc2" = 6 ] && printf '%s\n' "$out" | grep -q "per-task cap of 1"; check "discovered: 1/2 caps one task per source" "$?"
add "Three" --slug three --discovered-by s2 >/dev/null; rc=$?
out="$(add "Four" --slug four --discovered-by s3)"; rc2=$?
[ "$rc" = 0 ] && [ "$rc2" = 6 ] && printf '%s\n' "$out" | grep -q "per-run cap of 2"; check "discovered: 1/2 caps two tasks per run" "$?"

reset 'discovered: 1/2' 'discovered-owner: agent'
add "One" --slug one --discovered-by s1 >/dev/null
grep -q '^- \[ \] #task owner::agent status::backlog .* slug::one$' "$note"; check "discovered-owner: agent gives owner agent and backlog" "$?"
add "Two" --slug two --discovered-by s2 --owner me >/dev/null
grep -q '^- \[ \] #task owner::me status::backlog .* slug::two$' "$note"; check "an explicit --owner wins over discovered-owner" "$?"

reset 'discovered-owner: me'
add "One" --slug one --discovered-by s1 >/dev/null
grep -q '^- \[ \] #task owner::me status::backlog .* slug::one$' "$note"; check "discovered-owner: me keeps owner me" "$?"

reset 'discovered: 0/5'
out="$(add "One" --slug one --discovered-by s1)"; rc=$?
[ "$rc" = 4 ] && printf '%s\n' "$out" | grep -q 'discovered:'; check "a malformed discovered value stops add with exit 4" "$?"
grep -q 'slug::one' "$note" && bad "a malformed contract still wrote a task" || ok "a malformed contract writes nothing"
for bad_value in '3' '3/x' '1/0' '3/10/1' '-1/5'; do
  reset "discovered: $bad_value"
  add "One" --slug one --discovered-by s1 >/dev/null; rc=$?
  [ "$rc" = 4 ]; check "discovered: $bad_value is rejected" "$?"
done
reset 'discovered-owner: robot'
out="$(add "One" --slug one --discovered-by s1)"; rc=$?
[ "$rc" = 4 ] && printf '%s\n' "$out" | grep -q 'discovered-owner'; check "discovered-owner: robot is rejected" "$?"

contract() {
  cat > "$loop_md" <<EOF
---
project: atlas
milestone: m2
round: 0
kpi: "cat kpi.txt --direction up"
gates: [plan, review]
budget:
  tokens: 400k
  wall: 3h
  calls: 400
  attempts: 9
stages:
  plan:   {model: opus, tokens: 60k}
  apply:  {model: sonnet, tokens: 300k}
  verify: {model: none, tokens: 40k}
$1
---

# Loop
EOF
}
contract 'discovered: 2/6'
out="$("$bin" loop contract --project atlas 2>&1)"; rc=$?
[ "$rc" = 0 ]; check "a full contract with discovered: 2/6 is accepted" "$?"
contract 'discovered: 0/6'
out="$("$bin" loop contract --project atlas 2>&1)"; rc=$?
[ "$rc" = 4 ] && printf '%s\n' "$out" | grep -q 'discovered: expected'; check "medha loop contract rejects discovered: 0/6" "$?"
contract 'discovered-owner: robot'
out="$("$bin" loop contract --project atlas 2>&1)"; rc=$?
[ "$rc" = 4 ] && printf '%s\n' "$out" | grep -q 'discovered-owner'; check "medha loop contract rejects discovered-owner: robot" "$?"
contract 'discovered: 2/6
discovered: 2/6'
out="$("$bin" loop contract --project atlas 2>&1)"; rc=$?
[ "$rc" = 4 ]; check "a declared-twice discovered is rejected" "$?"

reset
before="$("$bin" ready --project atlas 2>&1)"
for i in 1 2 3; do add "F$i" --slug "g$i" --discovered-by s1 >/dev/null; done
after="$("$bin" ready --project atlas 2>&1)"
[ "$before" = "$after" ] && printf '%s\n' "$after" | grep -q waiting && ! printf '%s\n' "$after" | grep -q 'g[123]'; check "owner-me discovered tasks never enter the ready queue" "$?"
reset 'discovered-owner: agent'
for i in 1 2 3; do add "F$i" --slug "g$i" --discovered-by s1 >/dev/null; done
"$bin" ready --project atlas 2>&1 | grep -q g1; check "discovered-owner: agent puts the task in the ready queue" "$?"

reset
"$bin" add "Plain" --slug plain --project atlas >/dev/null 2>&1
grep -q '^- \[ \] #task owner::agent status::backlog .* slug::plain$' "$note"; check "a plain add keeps owner agent" "$?"

if [ "$fails" -eq 0 ]; then echo "all discovered limits checks passed"; else echo "$fails check(s) failed"; exit 1; fi
