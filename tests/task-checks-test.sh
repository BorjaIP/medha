#!/usr/bin/env bash
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
MEDHA="${MEDHA_BIN:-$root/target/release/medha}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

export XDG_CONFIG_HOME="$tmp/config"
export XDG_STATE_HOME="$tmp/state"
export NO_COLOR=1
export MDN_NOW="2026-12-08 11:20"
mkdir -p "$XDG_CONFIG_HOME/medha" "$tmp/vault/medha"
printf -- '---\nvault: %s\n---\n' "$tmp/vault" > "$XDG_CONFIG_HOME/medha/config.md"

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

project="$tmp/vault/medha/atlas"
mkdir -p "$project/notes"
cat > "$project/project.md" <<'EOF'
---
title: atlas
project: atlas
status: active
---

- [ ] #task owner::agent status::backlog priority::high type::feature slug::one
  **Title:** one
  **Acceptance:** 1. `bash tests/run.sh` exits 0.
EOF

line='id: suite · kind: command · run: bash tests/run.sh'
out="$("$MEDHA" acceptance one --project atlas --check "$line" 2>&1)"; rc=$?
[ "$rc" = 0 ] && grep -qxF "  **Check:** $line" "$project/project.md" \
  && ok "acceptance --check writes the line on a backlog task" \
  || bad "acceptance --check (rc=$rc): $out"

out="$("$MEDHA" acceptance one --project atlas --check "$line" 2>&1)"; rc=$?
[ "$rc" = 2 ] && printf '%s\n' "$out" | grep -q 'duplicate id `suite`' \
  && ok "a repeated id is refused with exit 2" || bad "duplicate (rc=$rc): $out"

out="$("$MEDHA" acceptance one --project atlas --check 'id: bad · kind: http · run: x' 2>&1)"; rc=$?
[ "$rc" = 2 ] && printf '%s\n' "$out" | grep -q 'unknown kind' \
  && ok "an unknown kind is refused with exit 2" || bad "unknown kind (rc=$rc): $out"

out="$("$MEDHA" add "Another one" --project atlas --check 'id: fmt · kind: command · run: cargo fmt' 2>&1)"; rc=$?
[ "$rc" = 0 ] && grep -qxF '  **Check:** id: fmt · kind: command · run: cargo fmt' "$project/project.md" \
  && ok "add --check writes the line with the new task" || bad "add --check (rc=$rc): $out"

out="$("$MEDHA" add "Another one" --project atlas --if-absent 2>&1)"; rc=$?
[ "$rc" = 0 ] && ok "a repeated add --if-absent stays quiet" || bad "repeat (rc=$rc): $out"

out="$("$MEDHA" add "Another one" --project atlas --if-absent --check 'id: x · kind: manual' 2>&1)"; rc=$?
last="$(printf '%s\n' "$out" | tail -1)"
[ "$rc" = 3 ] && printf '%s\n' "$last" | grep -q 'medha acceptance atlas another-one --check' \
  && ok "a check on a task already there is refused with exit 3" \
  || bad "existing (rc=$rc): $out"

"$MEDHA" start one --project atlas >/dev/null 2>&1; rc=$?
baseline="$(grep '^  \*\*Baseline:\*\*' "$project/project.md" | head -1)"
[ "$rc" = 0 ] && printf '%s' "$baseline" | grep -qE ' · checks:[0-9a-f]{12}$' \
  && ok "start freezes the checks in the baseline" || bad "baseline (rc=$rc): $baseline"

before="$(grep '^  \*\*Check:\*\*' "$project/project.md")"
out="$("$MEDHA" acceptance one --project atlas --check 'id: late · kind: manual' 2>&1)"; rc=$?
last="$(printf '%s\n' "$out" | tail -1)"
[ "$rc" = 3 ] && printf '%s\n' "$last" | grep -q 'medha start atlas one --resume$' \
  && ok "past backlog the refusal ends with the command that fixes it" \
  || bad "frozen (rc=$rc): $out"
[ "$(grep '^  \*\*Check:\*\*' "$project/project.md")" = "$before" ] \
  && ok "the refusal writes nothing" || bad "the line was written"

"$MEDHA" lint "$project/project.md" >/dev/null 2>&1 \
  && ok "the board with checks lints" || bad "lint: $("$MEDHA" lint "$project/project.md" 2>&1)"

[ "$fails" -eq 0 ] && echo "all task-check cases passed" || echo "$fails case(s) failed"
exit "$([ "$fails" -eq 0 ] && echo 0 || echo 1)"
