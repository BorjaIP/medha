#!/usr/bin/env bash
# Structural checks on skills/*/SKILL.md (pure bash/grep).
# NOTE: skills are markdown instructions for a model. This test checks that the
# conditions a skill must state (verbs, exit codes, trace fields) are still there,
# whatever the wording, headings or line wrapping; it does NOT check how a model
# behaves when it follows them. Use `says` for a condition, `has` only for a literal.
# Usage: bash tests/skills-test.sh
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
sk="$root/skills"
fail=0

pass() { printf 'ok   %s\n' "$1"; }
bad()  { printf 'FAIL %s\n' "$1"; fail=$((fail + 1)); }
has()  { grep -qF -- "$2" "$1"; }
says() { tr '\n' ' ' < "$1" | tr -s ' ' | grep -qiE -- "$2"; }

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

# Every skill except medha-init checks that Medha is initialized and falls back to /medha-init.
for s in "${skills[@]}"; do
  [ "$s" = "medha-init" ] && continue
  f="$sk/$s/SKILL.md"
  if says "$f" 'config\.md' && says "$f" 'vault:' && says "$f" 'project\.md' && says "$f" 'running /medha-init first'; then
    pass "$s: guards on config, vault and project, then runs /medha-init"
  else
    bad "$s: must check config.md, vault:, project.md and say 'running /medha-init first'"
  fi
done

# medha-init: description derivation, 140 limit, auto mode, never invent.
f="$sk/medha-init/SKILL.md"
says "$f" 'description' && says "$f" '140' && pass "medha-init: derives a description within 140 characters" || bad "medha-init: missing the 140 character description limit"
says "$f" 'auto mode' && pass "medha-init: auto mode" || bad "medha-init: missing auto mode"
says "$f" 'never invent' && pass "medha-init: never invent rule" || bad "medha-init: missing 'never invent'"
says "$f" 'already initialized' && pass "medha-init: idempotent re-run message" || bad "medha-init: missing 'already initialized'"
says "$f" 'notes/' && says "$f" 'medha init' && pass "medha-init: creates notes/ through medha init" || bad "medha-init: missing the notes/ folder step"

# The run skill: Medha asks three things (in-progress first, one board write at a time,
# Run and Trace from the verbs), reports two exit codes and logs three events.
run_skill="$sk/medha-run/SKILL.md"
says "$run_skill" 'in-progress' && says "$run_skill" 'before the first write' && says "$run_skill" 'medha start' \
  && says "$run_skill" '\*\*Run:\*\*' && says "$run_skill" '\*\*Baseline:\*\*' \
  && pass "medha-run: invariant 1, in-progress before the first write through medha start" || bad "medha-run: lost 'in-progress before the first write' through medha start"
says "$run_skill" 'one board write at a time' && says "$run_skill" 'lock' \
  && pass "medha-run: invariant 2, one board write at a time under the lock" || bad "medha-run: lost 'one board write at a time' and the lock"
says "$run_skill" 'medha trace start' && says "$run_skill" 'medha trace finish' && says "$run_skill" 'medha review' \
  && says "$run_skill" 'never from memory' \
  && pass "medha-run: invariant 3, Run and Trace from medha trace, never from memory" || bad "medha-run: lost 'Run and Trace from medha trace, never from memory'"
says "$run_skill" 'exit 7' && pass "medha-run: exit 7 stops at the review cap" || bad "medha-run: lost exit 7"
says "$run_skill" 'exit 8' && pass "medha-run: exit 8 is a budget stop" || bad "medha-run: lost exit 8"
for field in started ended repo branch base; do
  says "$run_skill" "--run .*$field " && pass "medha-run: Run line carries $field" || bad "medha-run: Run line lost $field"
done
for ev in run-started run-finished blocked; do
  says "$run_skill" "$ev" && pass "medha-run: logs $ev" || bad "medha-run: missing $ev event"
done
says "$run_skill" 'medha add' && says "$run_skill" 'medha ready' && says "$run_skill" 'medha lint' \
  && pass "medha-run: picks, adds and lints through verbs" || bad "medha-run: lost medha add, ready or lint"
says "$run_skill" 'status::done' && says "$run_skill" 'human' && pass "medha-run: done belongs to the human" || bad "medha-run: does not say only the human sets done"
says "$run_skill" 'no two workers' && pass "medha-run: no two workers on one file" || bad "medha-run: no shared-file rule"
harnesses=0
for h in Hermes "Claude Code" Codex OpenCode; do
  grep -qE "^\| \*\*$h\*\*" "$run_skill" && harnesses=$((harnesses + 1))
done
[ "$harnesses" -ge 3 ] && pass "medha-run: harness table names $harnesses harnesses" || bad "medha-run: fewer than 3 harness rows ($harnesses)"
says "$run_skill" '/medha-note <topic>' && says "$run_skill" 'create' && says "$run_skill" 'append' \
  && pass "medha-run: durable decisions go to /medha-note, created or appended" || bad "medha-run: lost the /medha-note step"

# Skills name verbs of the binary, never a script.
if grep -nE 'medha-[a-z-]+\.sh|scripts/' "$sk"/*/SKILL.md >/dev/null; then
  bad "a skill names a script: $(grep -noE 'medha-[a-z-]+\.sh|scripts/[a-z./-]*' "$sk"/*/SKILL.md | head -3 | tr '\n' ' ')"
else pass "no skill names a script"; fi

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
has "$sk/medha-archive/SKILL.md" 'medha archive' && pass "medha-archive: uses medha archive" || bad "medha-archive: missing 'medha archive'"
has "$sk/medha-note/SKILL.md" 'One subject, one file' && pass "medha-note: one note per subject" || bad "medha-note: missing the one-file rule"
has "$sk/medha-note/SKILL.md" 'notes/' && pass "medha-note: writes under notes/" || bad "medha-note: does not name notes/"
has "$sk/medha-note/SKILL.md" 'it belongs in `medha log event`, not here' && pass "medha-note: what happened goes to the log" || bad "medha-note: does not separate a note from a log line"
# The verbs write their own log line; the two flows with no verb log through `medha log event`.
for s in medha-run medha-init; do
  has "$sk/$s/SKILL.md" 'medha log event' && pass "$s: logs with medha log event" || bad "$s: missing 'medha log event'"
done
for s in medha-add medha-run medha-done medha-init; do
  has "$sk/$s/SKILL.md" 'never fail or block' && pass "$s: logging never blocks" || bad "$s: missing 'never fail or block' logging rule"
done
has "$sk/medha-add/SKILL.md" 'logs `created <owner>/<type>` itself' && pass "medha-add: logs created" || bad "medha-add: missing created event"
has "$sk/medha-done/SKILL.md" 'logs `done` itself' && pass "medha-done: logs done itself" || bad "medha-done: missing the done log line"
for ev in run-started run-finished blocked; do
  has "$sk/medha-run/SKILL.md" "$ev" && pass "medha-run: logs $ev" || bad "medha-run: missing $ev event"
done
has "$sk/medha-done/SKILL.md" 'reopened' && has "$sk/medha-done/SKILL.md" 'done <slug>' && pass "medha-done: logs done and reopened" || bad "medha-done: missing done/reopened events"
has "$sk/medha-init/SKILL.md" 'init - ' && pass "medha-init: logs init" || bad "medha-init: missing init event"
for s in medha-daily medha-status; do
  has "$sk/$s/SKILL.md" 'medha index' && pass "$s: uses medha index" || bad "$s: missing medha index"
  has "$sk/$s/SKILL.md" 'Never read `logs/`' && pass "$s: never reads logs" || bad "$s: missing 'Never read logs/' rule"
done
has "$sk/medha-status/SKILL.md" '/medha-archive' && has "$sk/medha-status/SKILL.md" 'archive_hint' && pass "medha-status: archive hint" || bad "medha-status: missing archive_hint"
if grep -rqiE 'dashboard|dataview' "$sk" "$root/templates"; then bad "skills or templates still mention a dashboard"; else pass "no skill or template mentions a dashboard"; fi

# Free text on a command line is one quoted argument, not raw interpolation.
for s in medha-add medha-note medha-done medha-run medha-track; do
  has "$sk/$s/SKILL.md" 'one shell argument' && pass "$s: quotes the text it puts on a command line" || bad "$s: missing the shell-quoting rule"
done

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
