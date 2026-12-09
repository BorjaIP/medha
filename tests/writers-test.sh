#!/usr/bin/env bash
# One writer per operation. The shell script owns each operation and the Python writer is a
# copy that must give the same answer: the same note, byte for byte, when it closes or sends
# a task back, and the same refusal when it must not. Two vaults, one fixture; the shell acts
# on one and the Python package on the other.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

export XDG_STATE_HOME="$tmp/state"
export MDN_NOW="2026-12-08 10:00"
export MEDHA_LOCK_TIMEOUT=5
export NO_COLOR=1
export MEDHA_REPOS="$tmp/repos"
fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

fixture() {
  cat <<'FIX'
---
title: atlas
project: atlas
status: active
---

# atlas

## Tasks

- [ ] #task owner::agent status::review priority::high type::feature slug::reviewed
  **Title:** reviewed work
  **Run:** started 2026-12-07 09:00 · verified 2026-12-07 09:10 · outcome passed
  **Trace:** commit 9a1c2f1 · diffstat 4 files
- [ ] #task owner::agent status::review priority::high type::fix slug::reviewed-too
  **Title:** reviewed too
  **Run:** started 2026-12-07 09:00 · verified 2026-12-07 09:10 · outcome passed
  **Trace:** commit 9a1c2f2
- [ ] #task owner::agent status::review priority::high type::fix slug::red
  **Title:** red work
  **Run:** started 2026-12-07 09:00 · verified 2026-12-07 09:10 · outcome failed
  **Trace:** commit 9a1c2f3
- [ ] #task owner::agent status::in-progress priority::low type::chore slug::running
  **Title:** running work
  **Run:** started 2026-12-08 08:00
- [ ] #task owner::agent status::backlog priority::low type::chore slug::fresh
  **Title:** fresh work
- [ ] #task owner::me status::backlog priority::low type::chore slug::mine
  **Title:** my own errand
- [ ] #task owner::agent status::backlog priority::low type::chore slug::child blocked_by::fresh
  **Title:** child work
- [ ] #task owner::agent status::backlog priority::low type::chore slug::early blocked_by::reviewed
  **Title:** waits on a review that has a pass
- [ ] #task owner::agent status::backlog priority::low type::chore slug::world blocked_by::external:a-credential
  **Title:** waits on the world
- [ ] #task owner::agent status::in-progress priority::low type::chore slug::resumed blocked_by::fresh
  **Title:** already running
  **Run:** started 2026-12-08 08:00
FIX
}

# Two vaults, a config for the shell and the same fixture in both.
for side in sh py; do
  mkdir -p "$tmp/$side/vault/medha/atlas" "$tmp/$side/config/medha"
  fixture > "$tmp/$side/vault/medha/atlas/project.md"
  printf -- '---\nvault: %s\ndelivery:\n---\n' "$tmp/$side/vault" > "$tmp/$side/config/medha/config.md"
done
note() { echo "$tmp/$1/vault/medha/atlas/project.md"; }

sh_review() { XDG_CONFIG_HOME="$tmp/sh/config" bash "$root/scripts/medha-review.sh" "$@"; }
sh_start()  { bash "$root/scripts/medha-start.sh" "$(note sh)" "$@"; }
# py <function> <args as python literals>: the package against the second vault.
py() {
  XDG_CONFIG_HOME="$tmp/py/config" PYTHONPATH="$root/src" python3 -c '
import json, sys
from medha import board
name, args = sys.argv[1], json.loads(sys.argv[2])
try:
    out = getattr(board, name)(*args, vault=sys.argv[3])
except board.MedhaError as exc:
    print("REFUSED: " + str(exc)); sys.exit(3)
print(json.dumps(out, default=str))
' "$1" "$2" "$tmp/py/vault"
}

same() {  # same <label> <relative file>
  if cmp -s "$tmp/sh/vault/medha/atlas/$2" "$tmp/py/vault/medha/atlas/$2"; then
    ok "$1"
  else
    bad "$1"
    diff "$tmp/sh/vault/medha/atlas/$2" "$tmp/py/vault/medha/atlas/$2" | sed 's/^/     | /' | head -12
  fi
}

lesson="read the verdict before the box is ticked"

# ── done: the same note, the same lesson, the same log line ──────────────────────────────
sh_review --accept atlas reviewed --lesson "$lesson" >/dev/null 2>&1
py accept '["atlas", ["reviewed"]]' >/dev/null 2>&1   # no lesson: refused, nothing written
cmp -s "$(note py)" <(fixture) && ok "python accept without a lesson writes nothing" \
  || bad "python accept without a lesson changed the note"
PYTHONPATH="$root/src" XDG_CONFIG_HOME="$tmp/py/config" python3 -c '
import sys
from medha import board
r = board.accept("atlas", ["reviewed"], lesson=sys.argv[2], vault=sys.argv[1])
assert r["closed"] == ["reviewed"], r
' "$tmp/py/vault" "$lesson"
same "done: project.md is the same from the shell and from python" project.md
same "done: notes/lessons.md is the same" notes/lessons.md
same "done: the month log is the same" logs/2026-12.md

# ── done is refused from every other status, by both ─────────────────────────────────────
sh_review --accept atlas running --lesson "$lesson" >/dev/null 2>&1; rc=$?
[ "$rc" = 4 ] && ok "shell: done from in-progress is refused with exit 4" || bad "shell: done from in-progress exited $rc"
out="$(py done_task '["atlas", "running", "commit abc1234", "", "'"$lesson"'"]' 2>&1)"; rc=$?
[ "$rc" = 3 ] && [[ $out == *"not in review"* ]] && ok "python: done_task from in-progress is refused" \
  || bad "python: done_task from in-progress: rc=$rc $out"
out="$(py done_task '["atlas", "fresh", "commit abc1234", "", "'"$lesson"'"]' 2>&1)"; rc=$?
[ "$rc" = 3 ] && [[ $out == *"not in review"* ]] && ok "python: done_task from backlog is refused" \
  || bad "python: done_task from backlog: rc=$rc $out"
out="$(py done_task '["atlas", "red", "commit abc1234", "", "'"$lesson"'"]' 2>&1)"; rc=$?
[ "$rc" = 3 ] && [[ $out == *"does not match the head"* ]] && ok "python: done_task refuses a failed verdict" \
  || bad "python: done_task on a failed verdict: rc=$rc $out"
grep -q 'commit abc1234' "$(note py)" && bad "a refused done_task left its trace behind" \
  || ok "a refused done_task leaves the note as it was"
out="$(py done_task '["atlas", "reviewed-too", "commit abc1234", "", ""]' 2>&1)"; rc=$?
[ "$rc" = 3 ] && [[ $out == *"needs a lesson"* ]] && ok "python: done_task without a lesson is refused" \
  || bad "python: done_task without a lesson: rc=$rc $out"
sh_review --accept atlas reviewed-too >/dev/null 2>&1; rc=$?
[ "$rc" = 9 ] && ok "shell: done without a lesson is refused with exit 9" || bad "shell: done without a lesson exited $rc"

# ── a person's own task closes from any open status, with a lesson, in both ───────────────
sh_review --accept atlas mine --lesson "$lesson" >/dev/null 2>&1
PYTHONPATH="$root/src" XDG_CONFIG_HOME="$tmp/py/config" python3 -c '
import sys
from medha import board
r = board.accept("atlas", ["mine"], lesson=sys.argv[2], vault=sys.argv[1])
assert r["closed"] == ["mine"], r
' "$tmp/py/vault" "$lesson"
grep -q 'status::done .*slug::mine' "$(note sh)" && grep -q 'status::done .*slug::mine' "$(note py)" \
  && ok "owner::me closes from backlog in both" || bad "owner::me did not close from backlog"

# ── back: the same Rejected line, the same Run suffix, the same log line ─────────────────
sh_review --back atlas reviewed-too "needs the migration" >/dev/null 2>&1
py back_task '["atlas", "reviewed-too", "needs the migration"]' >/dev/null 2>&1
same "back: project.md is the same from the shell and from python" project.md
same "back: the month log is the same" logs/2026-12.md
grep -q '^  \*\*Rejected:\*\* 1 · commit 9a1c2f2 · needs the migration$' "$(note py)" \
  && ok "back: python writes the Rejected line" || bad "back: python wrote no Rejected line"

# A secret in the reason is stopped by medha-log.sh, which python now asks.
py back_task '["atlas", "red", "HASS_TOKEN=abc123def456 was in the output"]' >/dev/null 2>&1
grep -rq 'abc123def456' "$tmp/py/vault/medha/atlas/logs" \
  && bad "python logged a secret: it did not go through medha-log.sh" \
  || ok "python logs through medha-log.sh: a secret never reaches the log"
grep -q ' · reopened · red' "$tmp/py/vault/medha/atlas/logs/2026-12.md" \
  && bad "the reopened line of a secret should be dropped" || ok "the event that carries a secret is dropped, as medha-log.sh does"

# ── start: the same dependency rules in both ─────────────────────────────────────────────
sh_start child >/dev/null 2>&1; rc=$?
[ "$rc" = 5 ] && ok "shell: start waits on a blocker that is not done (exit 5)" || bad "shell: start of child exited $rc"
out="$(py start_task '["atlas", "child"]' 2>&1)"; rc=$?
[ "$rc" = 3 ] && [[ $out == *"waiting on: fresh"* ]] && ok "python: start waits on the same blocker" \
  || bad "python: start of child: rc=$rc $out"
sh_start world >/dev/null 2>&1; rc=$?
[ "$rc" = 6 ] && ok "shell: start refuses an external blocker (exit 6)" || bad "shell: start of world exited $rc"
out="$(py start_task '["atlas", "world"]' 2>&1)"; rc=$?
[ "$rc" = 3 ] && [[ $out == *"waiting on the world"* ]] && ok "python: start refuses an external blocker" \
  || bad "python: start of world: rc=$rc $out"
sh_start resumed >/dev/null 2>&1; rc=$?
[ "$rc" = 0 ] && ok "shell: a task already running resumes whatever its blockers say" || bad "shell: resume exited $rc"
out="$(py start_task '["atlas", "resumed"]' 2>&1)"; rc=$?
[ "$rc" = 0 ] && ok "python: a task already running resumes too" || bad "python: resume: rc=$rc $out"
# A blocker in review with a passing receipt is met, in both. `reviewed` was closed above, so
# the child of a done task is the case here.
sh_start early >/dev/null 2>&1; rc=$?
[ "$rc" = 0 ] && ok "shell: a blocker that is done is met" || bad "shell: start of early exited $rc"
out="$(py start_task '["atlas", "early"]' 2>&1)"; rc=$?
[ "$rc" = 0 ] && ok "python: a blocker that is done is met" || bad "python: start of early: rc=$rc $out"

[ "$fails" = 0 ]
