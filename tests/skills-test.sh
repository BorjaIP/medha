#!/usr/bin/env bash
# Structural checks on skills/*/SKILL.md (pure bash/grep).
# NOTE: skills are markdown instructions for a model. This test checks that the
# required sections and phrases are present and consistent; it does NOT check
# how a model behaves when it follows them.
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

# Every skill except medha-init carries the identical init guard.
guard_ref=""
for s in "${skills[@]}"; do
  [ "$s" = "medha-init" ] && continue
  f="$sk/$s/SKILL.md"
  if has "$f" '## Init guard' && has "$f" 'running /medha-init first'; then
    pass "$s: has Init guard"
  else
    bad "$s: missing '## Init guard' section or 'running /medha-init first'"
    continue
  fi
  # The block (heading to next heading) must be identical across skills.
  block="$(awk '/^## Init guard$/ {p=1; print; next} p && /^## / {exit} p' "$f")"
  if [ -z "$guard_ref" ]; then guard_ref="$block"
  elif [ "$block" = "$guard_ref" ]; then pass "$s: Init guard text identical to the others"
  else bad "$s: Init guard text differs from the other skills"; fi
done

# medha-init: description derivation, 140 limit, auto mode, never invent.
f="$sk/medha-init/SKILL.md"
has "$f" '## Description derivation' && pass "medha-init: description derivation section" || bad "medha-init: missing '## Description derivation'"
has "$f" '140' && pass "medha-init: 140 character limit" || bad "medha-init: missing 140 limit"
has "$f" '## Auto mode' && pass "medha-init: auto mode section" || bad "medha-init: missing '## Auto mode'"
has "$f" 'never invent' && pass "medha-init: never invent rule" || bad "medha-init: missing 'never invent'"
has "$f" 'already initialized' && pass "medha-init: idempotent re-run message" || bad "medha-init: missing 'already initialized'"
has "$f" 'notes/' && has "$f" 'medha init' && pass "medha-init: creates notes/ through medha init" || bad "medha-init: missing the notes/ folder step"

# The run skill hands execution to the harness and only asks Medha's three things.
has "$sk/medha-run/SKILL.md" 'the harness does' && pass "medha-run: execution belongs to the harness" || bad "medha-run: does not say who executes"
has "$sk/medha-run/SKILL.md" 'medha start' && pass "medha-run: starts the task through medha start" || bad "medha-run: never mentions medha start"
has "$sk/medha-run/SKILL.md" 'Splitting a batch' && pass "medha-run: says how a batch is split" || bad "medha-run: no batch section"
has "$sk/medha-run/SKILL.md" 'share a file' && pass "medha-run: forbids two workers on one file" || bad "medha-run: no shared-file rule"

# The harness table says what each harness brings and which three things Medha asks
# of it; fewer than three harnesses would make it a single-tool note.
run_skill="$sk/medha-run/SKILL.md"
harnesses=0
for h in Hermes "Claude Code" Codex OpenCode; do
  grep -qE "^\| \*\*$h\*\*" "$run_skill" && harnesses=$((harnesses + 1))
done
if has "$run_skill" '## What the harness brings, what Medha requires' && [ "$harnesses" -ge 3 ]; then
  pass "medha-run: harness table names $harnesses harnesses"
else
  bad "medha-run: missing '## What the harness brings, what Medha requires' or fewer than 3 harness rows ($harnesses)"
fi

# A durable decision belongs in a note, not only in the conversation.
has "$run_skill" '/medha-note <topic>' && pass "medha-run: sends durable decisions to /medha-note" || bad "medha-run: missing the /medha-note step after the run"

# The durable note is its own step: when to write it, where and what it is not.
has "$run_skill" '### 6. Write the durable note' && pass "medha-run: durable note step" || bad "medha-run: missing '### 6. Write the durable note'"
has "$run_skill" 'create the file if the topic is new' && has "$run_skill" 'append if a note on that topic already exists' \
  && pass "medha-run: names the append-or-create rule" || bad "medha-run: missing the append-or-create rule"
has "$run_skill" 'not a log of the run' && pass "medha-run: a note is not a log of the run" || bad "medha-run: missing 'not a log of the run'"
has "$run_skill" 'not a summary of the diff' && pass "medha-run: a note is not a summary of the diff" || bad "medha-run: missing 'not a summary of the diff'"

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
