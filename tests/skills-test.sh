#!/usr/bin/env bash
# Structural checks on skills/*/SKILL.md (pure bash/grep).
# NOTE: skills are markdown instructions for a model. This test checks the contract
# tokens (scripts, exit codes, status values, trace fields) and not headings or wording,
# so a skill can be rewritten shorter; it does NOT check how a model behaves.
# Usage: bash tests/skills-test.sh
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
sk="$root/skills"
fail=0

pass() { printf 'ok   %s\n' "$1"; }
bad()  { printf 'FAIL %s\n' "$1"; fail=$((fail + 1)); }
has()  { grep -qF -- "$2" "$1"; }

skills=()
for d in "$sk"/*/; do skills+=("$(basename "$d")"); done
[ "${#skills[@]}" -gt 0 ] || { echo "no skills found in $sk"; exit 1; }

# Every skill has name/description frontmatter, and name matches the folder.
for s in "${skills[@]}"; do
  f="$sk/$s/SKILL.md"
  if [ -f "$f" ] && [ "$(sed -n 1p "$f")" = "---" ] \
     && awk 'NR>1 && /^---$/ {exit} NR>1' "$f" | grep -q "^name: $s\$" \
     && awk 'NR>1 && /^---$/ {exit} NR>1' "$f" | grep -q '^description:'; then
    pass "$s: frontmatter has name and description"
  else
    bad "$s: frontmatter must have name: $s and description:"
  fi
done

# Every skill except medha-init carries the init guard. The contract is what the guard
# checks and says, not its heading or its exact words.
for s in "${skills[@]}"; do
  [ "$s" = "medha-init" ] && continue
  f="$sk/$s/SKILL.md"
  if has "$f" 'running /medha-init first' && has "$f" 'config.md' && has "$f" 'project.md'; then
    pass "$s: guards on initialization"
  else
    bad "$s: must say it runs /medha-init first when the config or project.md is missing"
  fi
done

# medha-init: the 140 limit, never invent, idempotent re-run, notes/ through the script.
f="$sk/medha-init/SKILL.md"
has "$f" '140' && pass "medha-init: 140 character limit" || bad "medha-init: missing 140 limit"
has "$f" 'never invent' && pass "medha-init: never invent rule" || bad "medha-init: missing 'never invent'"
has "$f" 'already initialized' && pass "medha-init: idempotent re-run message" || bad "medha-init: missing 'already initialized'"
has "$f" 'notes/' && has "$f" 'medha-init.sh' && pass "medha-init: creates notes/ through medha-init.sh" || bad "medha-init: missing the notes/ folder step"

# medha-run: the contract, not the wording. Each check names a token a rewrite must keep.
run_skill="$sk/medha-run/SKILL.md"
rx() { grep -qEi -- "$2" "$1"; }
# Invariant 1: in-progress before the first write, through medha-start.sh.
if has "$run_skill" 'medha-start.sh' && has "$run_skill" 'in-progress' && has "$run_skill" 'status::review'; then
  pass "medha-run: invariant 1, in-progress through medha-start.sh before the work"
else bad "medha-run: lost invariant 1 (medha-start.sh, in-progress, status::review)"; fi
# Invariant 2: one board write at a time (the vault lock).
if rx "$run_skill" 'lock' && has "$run_skill" 'medha-log.sh'; then
  pass "medha-run: invariant 2, board writes are serialised by the lock"
else bad "medha-run: lost invariant 2 (the vault lock)"; fi
# Invariant 3: Run and Trace come from medha-trace.sh start and finish.
if has "$run_skill" 'medha-trace.sh start' && has "$run_skill" 'medha-trace.sh finish'; then
  pass "medha-run: invariant 3, Run and Trace come from medha-trace.sh"
else bad "medha-run: lost invariant 3 (medha-trace.sh start and finish)"; fi
# Exit codes: 7 is the review queue at its cap, 8 is a budget stop.
rx "$run_skill" 'exit( code)? 7' && has "$run_skill" '--override-wip' \
  && pass "medha-run: exit 7 stops at the review cap" || bad "medha-run: lost exit 7 (review cap, --override-wip)"
rx "$run_skill" 'exit( code)? 8' && has "$run_skill" 'budget' \
  && pass "medha-run: exit 8 is a budget stop" || bad "medha-run: lost exit 8 (budget stop)"
# Script resolution: the braced plugin root, the only form Claude Code substitutes.
has "$run_skill" '${CLAUDE_PLUGIN_ROOT' && pass "medha-run: scripts resolve through \${CLAUDE_PLUGIN_ROOT}" || bad "medha-run: scripts must resolve through \${CLAUDE_PLUGIN_ROOT}"
# Trace fields the run writes.
if has "$run_skill" '**Run:**' && has "$run_skill" '**Baseline:**' && has "$run_skill" '**Trace:**'; then
  pass "medha-run: writes the Run, Baseline and Trace fields"
else bad "medha-run: lost one of **Run:**, **Baseline:**, **Trace:**"; fi
# Only the human closes a task, and a blocked run says why.
has "$run_skill" 'status::done' && has "$run_skill" 'status::blocked' && pass "medha-run: done is the human's, blocked is recorded" || bad "medha-run: lost the done/blocked rule"
# Batches and durable notes.
rx "$run_skill" 'batch' && has "$run_skill" 'medha-loop.sh' && pass "medha-run: batches and loop contracts" || bad "medha-run: lost the batch rule"
has "$run_skill" '/medha-note' && pass "medha-run: sends durable decisions to /medha-note" || bad "medha-run: missing the /medha-note step"

# No skill references retired terms.
# `medha-loop` was a skill; `medha-loop.sh` is the loop script and may be named.
for s in "${skills[@]}"; do
  if grep -nEi 'planning|approved|medha-plan|medha-approve|medha-reviewer|medha-checkpoint|medha-generator|medha-loop($|[^.]|\.($|[^s]))|medha-load|medha-sync' "$sk/$s/SKILL.md" >/dev/null; then
    bad "$s: references a retired term: $(grep -noEi 'planning|approved|medha-plan|medha-approve|medha-reviewer|medha-checkpoint|medha-generator|medha-loop($|[^.]|\.($|[^s]))|medha-load|medha-sync' "$sk/$s/SKILL.md" | head -3 | tr '\n' ' ')"
  else
    pass "$s: no retired terms"
  fi
done

# Logs and digest wiring (structure only: checks phrases, not model behavior).
has "$sk/medha-archive/SKILL.md" 'medha-log.sh archive' && pass "medha-archive: uses medha-log.sh archive" || bad "medha-archive: missing 'medha-log.sh archive'"
has "$sk/medha-note/SKILL.md" 'One subject, one file' && pass "medha-note: one note per subject" || bad "medha-note: missing the one-file rule"
has "$sk/medha-note/SKILL.md" 'notes/' && pass "medha-note: writes under notes/" || bad "medha-note: does not name notes/"
for s in medha-add medha-run medha-done medha-init medha-note; do
  has "$sk/$s/SKILL.md" 'medha-log.sh event' && pass "$s: logs with medha-log.sh event" || bad "$s: missing 'medha-log.sh event'"
  has "$sk/$s/SKILL.md" 'never fail or block' && pass "$s: logging never blocks" || bad "$s: missing 'never fail or block' logging rule"
done
for ev in 'created' ; do has "$sk/medha-add/SKILL.md" "$ev <slug>" && pass "medha-add: logs created" || bad "medha-add: missing created event"; done
for ev in run-started run-finished blocked; do
  has "$sk/medha-run/SKILL.md" "$ev" && pass "medha-run: logs $ev" || bad "medha-run: missing $ev event"
done
has "$sk/medha-done/SKILL.md" 'reopened' && has "$sk/medha-done/SKILL.md" 'done <slug>' && pass "medha-done: logs done and reopened" || bad "medha-done: missing done/reopened events"
has "$sk/medha-init/SKILL.md" 'init - ' && pass "medha-init: logs init" || bad "medha-init: missing init event"
for s in medha-daily medha-status; do
  has "$sk/$s/SKILL.md" 'medha-index.sh' && pass "$s: uses medha-index.sh" || bad "$s: missing medha-index.sh"
  has "$sk/$s/SKILL.md" 'Never read `logs/`' && pass "$s: never reads logs" || bad "$s: missing 'Never read logs/' rule"
done
has "$sk/medha-status/SKILL.md" '/medha-archive' && has "$sk/medha-status/SKILL.md" 'archive_hint' && pass "medha-status: archive hint" || bad "medha-status: missing archive_hint"
if grep -rqiE 'dashboard|dataview' "$sk" "$root/templates"; then bad "skills or templates still mention a dashboard"; else pass "no skill or template mentions a dashboard"; fi

# Text safety: skills that write free text carry the backtick rule.
for s in medha-add medha-run medha-done medha-init; do
  has "$sk/$s/SKILL.md" 'Text safety' && has "$sk/$s/SKILL.md" 'backticks' \
    && pass "$s: carries the Text safety rule" || bad "$s: missing 'Text safety' rule about backticks"
done

# TASK_HISTORY is gone from skills, README and docs (protocol.md may keep a labeled historical row).
if grep -rl 'TASK_HISTORY' "$sk" "$root/README.md" "$root/docs" --exclude=protocol.md 2>/dev/null | grep -q .; then
  bad "TASK_HISTORY still referenced: $(grep -rl 'TASK_HISTORY' "$sk" "$root/README.md" "$root/docs" --exclude=protocol.md | tr '\n' ' ')"
else pass "no TASK_HISTORY outside protocol.md"; fi

if [ "$fail" -eq 0 ]; then echo "all skills tests passed"; else echo "$fail skills test(s) failed"; exit 1; fi
