#!/usr/bin/env bash
# A skill's description is the trigger: an agent decides whether to load the skill from that
# line alone. The rule is a warning, never an error, so a repository written before it does
# not go red on the day it lands.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/tests/shims}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

mk() { # mk <name> <frontmatter description block>
  mkdir -p "$tmp/$1"
  printf -- '%s\n' "$2" > "$tmp/$1/SKILL.md"
  echo "$tmp/$1/SKILL.md"
}

good="$(mk good '---
name: good
description: >
  Medha creation skill. Use when the user says "add a task" or runs /medha-add.
---')"
vague="$(mk vague '---
name: vague
description: >
  Medha creation skill. Handles task creation for the project in a structured way.
---')"
missing="$(mk missing '---
name: missing
---')"

out="$(bash "$MEDHA_SCRIPTS/medha-lint.sh" "$good" 2>&1)"; rc=$?
[ "$rc" = 0 ] && ! printf '%s' "$out" | grep -q warning \
  && ok "a description with a spoken trigger is silent" || bad "a good skill warned: $out"

out="$(bash "$MEDHA_SCRIPTS/medha-lint.sh" "$vague" 2>&1)"; rc=$?
[ "$rc" = 0 ] && printf '%s' "$out" | grep -q "vague/SKILL.md:.*warning: description has no trigger" \
  && ok "a vague description is named, with its file" || bad "the vague skill was not reported (rc=$rc): $out"

out="$(bash "$MEDHA_SCRIPTS/medha-lint.sh" "$missing" 2>&1)"; rc=$?
printf '%s' "$out" | grep -q 'missing "description"' \
  && ok "a skill with no description is reported" || bad "a missing description was not reported: $out"

# Quoted phrase alone is a trigger: not every skill has to start with "Use when".
quoted="$(mk quoted '---
name: quoted
description: >
  Adds a task to the board. Triggered by "queue this for later".
---')"
out="$(bash "$MEDHA_SCRIPTS/medha-lint.sh" "$quoted" 2>&1)"
printf '%s' "$out" | grep -q warning && bad "a quoted phrase was not accepted as a trigger: $out" \
  || ok "a quoted phrase is a trigger"

# The project rules must not leak into a skill, and the skill rules must not leak into a board.
board="$tmp/vault/medha/atlas/project.md"
mkdir -p "$tmp/vault/medha/atlas/notes"
cat > "$board" <<'EOF'
---
title: atlas
project: atlas
status: active
---

- [ ] #task owner::agent status::backlog priority::high type::feature slug::one
  **Title:** one
EOF
out="$(bash "$MEDHA_SCRIPTS/medha-lint.sh" "$board" 2>&1)"; rc=$?
[ "$rc" = 0 ] && ! printf '%s' "$out" | grep -q "description has no trigger" \
  && ok "a board is not linted as a skill" || bad "the skill rule leaked into a board: $out"

# Nothing here changes the exit status of a real board: warnings never fail the build.
out="$(bash "$MEDHA_SCRIPTS/medha-lint.sh" "$vague" "$good" 2>&1)"; rc=$?
[ "$rc" = 0 ] && ok "warnings never fail the run" || bad "a warning changed the exit status ($rc)"

if [ "$fails" -gt 0 ]; then echo "$fails check(s) failed"; exit 1; fi
echo "skill-desc-test.sh passes"
