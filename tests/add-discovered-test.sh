#!/usr/bin/env bash
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
bin="${MEDHA_BIN:-$root/target/release/medha}"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
export XDG_STATE_HOME="$tmp/state"
export XDG_CONFIG_HOME="$tmp/config" MEDHA_VAULT="$tmp/vault" MEDHA_HOST="$(hostname -s 2>/dev/null || echo test)"
unset MEDHA_RUN MEDHA_TASK MEDHA_HARNESS
mkdir -p "$XDG_CONFIG_HOME/medha" "$MEDHA_VAULT/medha/atlas/notes"
printf 'vault: %s\n' "$MEDHA_VAULT" > "$XDG_CONFIG_HOME/medha/config.md"
note="$MEDHA_VAULT/medha/atlas/project.md"
cat > "$note" <<'EOF'
---
title: Atlas
project: atlas
status: active
repo: /nonexistent/atlas
---

- [ ] #task owner::agent status::in-progress priority::medium type::feature slug::source
  **Title:** source
  **Run:** started 2026-12-01 09:00 · repo owner/atlas · branch main · harness:codex
- [ ] #task owner::agent status::backlog priority::medium type::chore slug::waiting
  **Title:** waiting
- [x] #task owner::agent status::done priority::medium type::chore slug::finished
  **Title:** finished
  **Run:** started 2026-11-30 09:00 · ended 2026-11-30 10:00 · repo owner/atlas · branch main
  **Trace:** commits abc1234
EOF
fails=0
ok()  { printf 'ok   %s\n' "$1"; }
bad() { printf 'FAIL %s\n' "$1"; fails=$((fails + 1)); }
check() { [ "$2" = 0 ] && ok "$1" || bad "$1"; }
add() { "$bin" add "$@" --project atlas 2>&1; }
count() { grep -c "$1" "$note"; }

out="$(add "Found a flaky test" --slug flaky --discovered-by source)"; rc=$?
[ "$rc" = 0 ] && [ "$out" = flaky ]; check "a discovered task is created and its slug printed" "$?"
grep -q '^- \[ \] #task owner::me status::backlog .* slug::flaky$' "$note"; check "the owner defaults to me and the status is backlog" "$?"
grep -qE '^  \*\*Origin:\*\* discovered by source · run 2026-12-01 09:00 · codex · [0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2}$' "$note"
check "the Origin block names the source, the run, the harness and the time" "$?"

cp "$note" "$tmp/before.md"
out="$(add "Found a flaky test" --slug flaky --discovered-by source)"; rc=$?
[ "$rc" = 0 ] && [ "$out" = flaky ]; check "a repeat exits 0 and prints the existing slug" "$?"
cmp -s "$note" "$tmp/before.md"; check "a repeat leaves the project file byte-identical" "$?"
[ "$(count 'slug::flaky$')" = 1 ]; check "a repeat creates no second task" "$?"
grep -qE '· seen again · flaky' "$MEDHA_VAULT"/medha/atlas/logs/*.md; check "a repeat logs one seen again event" "$?"
[ "$(grep -hc ' · seen again · flaky' "$MEDHA_VAULT"/medha/atlas/logs/*.md)" = 1 ]; check "only one event per repeat" "$?"

out="$(add "Found a flaky test" --slug flaky --discovered-by source --if-absent)"; rc=$?
[ "$rc" = 0 ] && [ "$out" = flaky ]; check "--if-absent composes with --discovered-by" "$?"

out="$(MEDHA_RUN=run-42 MEDHA_TASK=source add "Second finding" --slug second --discovered-by source --blocked-by waiting)"; rc=$?
[ "$rc" = 0 ] && grep -q 'slug::second blocked_by::waiting$' "$note"; check "--blocked-by composes with --discovered-by" "$?"
grep -q '^  \*\*Origin:\*\* discovered by source · run run-42 · codex · ' "$note"; check "MEDHA_RUN names the run" "$?"

out="$(add "From a backlog task" --slug nope --discovered-by waiting)"; rc=$?
[ "$rc" = 6 ] && printf '%s\n' "$out" | grep -q 'not in-progress'; check "a source that is not in-progress is refused with exit 6" "$?"
out="$(add "From nowhere" --slug ghost --discovered-by missing)"; rc=$?
[ "$rc" = 6 ] && printf '%s\n' "$out" | grep -q 'does not exist'; check "a missing source is refused with exit 6" "$?"
out="$(add "Urgent finding" --slug urgent --discovered-by source --priority high)"; rc=$?
[ "$rc" = 6 ] && printf '%s\n' "$out" | grep -q 'never priority high'; check "priority high is refused with exit 6" "$?"
grep -qE 'slug::(nope|ghost|urgent)' "$note" && bad "a refused call wrote a task" || ok "a refused call writes nothing"

out="$(add "Finished again" --slug finished --discovered-by source)"; rc=$?
[ "$rc" = 0 ] && [ "$out" = finished ] && [ "$(count 'slug::finished')" = 1 ]; check "a done slug is a no-op" "$?"

out="$("$bin" lint "$note" 2>&1)"; rc=$?
[ "$rc" = 0 ] && printf '%s\n' "$out" | grep -q ' 0 error(s)' && ! printf '%s\n' "$out" | grep -qiE 'origin|flaky|second'; check "medha lint reports no error and nothing on the discovered tasks" "$?"

"$bin" archive atlas finished >/dev/null 2>&1; rc=$?
[ "$rc" = 0 ] && grep -q '^## finished$' "$MEDHA_VAULT/medha/atlas/archived.md"; check "the done task is archived" "$?"
cp "$note" "$tmp/archived-before.md"
out="$(add "Finished again" --slug finished --discovered-by source)"; rc=$?
[ "$rc" = 0 ] && [ "$out" = finished ] && [ "$(count 'slug::finished')" = 1 ]; check "an archived slug is a no-op" "$?"
awk '!/^- \[x\] #task .*slug::finished$/ && !/^  \*\*(Title|Run|Trace):\*\* (finished|started 2026-11-30|the whole block)/' "$note" > "$tmp/stripped.md"
cp "$tmp/stripped.md" "$note"
out="$(add "Finished again" --slug finished --discovered-by source)"; rc=$?
[ "$rc" = 0 ] && [ "$out" = finished ] && [ "$(count 'slug::finished')" = 0 ]; check "a slug only the archive holds is a no-op" "$?"

cp "$note" "$tmp/before-owner.md"
out="$(add "Self-assigned" --slug self-assigned --discovered-by source --owner agent)"; rc=$?
[ "$rc" = 6 ] && [[ "$out" == *"--discovered-by:"*"--owner agent"* ]]; check "without opt-in --owner agent is refused with exit 6 (got $rc: $out)" "$?"
cmp -s "$note" "$tmp/before-owner.md"; check "refusing agent ownership leaves the ledger unchanged" "$?"

loop_md="$MEDHA_VAULT/medha/atlas/loop.md"
printf -- '---\ndiscovered-owner: me\n---\ndiscovered-owner: agent\n' > "$loop_md"
out="$(add "Body override" --slug body-override --discovered-by source --owner agent)"; rc=$?
[ "$rc" = 6 ] && cmp -s "$note" "$tmp/before-owner.md"; check "loop body text cannot grant agent ownership" "$?"

printf -- '---\ndiscovered: 9/20\ndiscovered-owner: agent\n---\n' > "$loop_md"
out="$(add "Delegated" --slug delegated --discovered-by source)"; rc=$?
[ "$rc" = 0 ] && grep -q 'owner::agent status::backlog .* slug::delegated$' "$note"; check "loop opt-in defaults discoveries to agent" "$?"
out="$(add "Explicit" --slug explicit --discovered-by source --owner agent)"; rc=$?
[ "$rc" = 0 ] && grep -q 'owner::agent status::backlog .* slug::explicit$' "$note"; check "loop opt-in allows explicit agent ownership" "$?"
out="$(add "Mine" --slug mine --discovered-by source --owner me)"; rc=$?
[ "$rc" = 0 ] && grep -q 'owner::me status::backlog .* slug::mine$' "$note"; check "explicit me still wins with opt-in" "$?"

if [ "$fails" -eq 0 ]; then echo "all add --discovered-by checks passed"; else echo "$fails check(s) failed"; exit 1; fi
