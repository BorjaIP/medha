#!/usr/bin/env bash
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/tests/shims}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

export XDG_CONFIG_HOME="$tmp/config"
export XDG_STATE_HOME="$tmp/state"
mkdir -p "$XDG_CONFIG_HOME/medha" "$tmp/vault/medha/atlas" "$tmp/repo"
printf -- '---\nvault: %s\ndelivery:\n---\n' "$tmp/vault" > "$XDG_CONFIG_HOME/medha/config.md"

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

note="$tmp/vault/medha/atlas/project.md"
verify="$tmp/vault/medha/atlas/verify.md"
logdir="$tmp/vault/medha/atlas/.verify"
cat > "$note" <<EOF
---
title: atlas
repo: $tmp/repo
---

# atlas

- [ ] #task owner::agent status::in-progress priority::high type::feature slug::wire-it
  **Title:** wire it
EOF

run() { bash "$MEDHA_SCRIPTS/medha-verify.sh" "$note" "$@"; }

cat > "$verify" <<'EOF'
written-by: me

## Checks
- id: one · kind: command · run: echo one
- id: two · kind: command · run: echo two
EOF
out="$(run wire-it 2>&1)"; rc=$?
if [ "$rc" = 0 ] && printf '%s\n' "$out" | grep -q "checks 2/2"; then
  ok "two passing checks exit 0 and the tally is printed"
else
  bad "expected 0 and checks 2/2, got $rc: $out"
fi
expected="$(printf -- '--- check one ---\none\n--- check two ---\ntwo')"
if [ "$(cat "$logdir/wire-it.log")" = "$expected" ]; then
  ok "the log keeps one header per check, in written order"
else
  bad "the log is: $(cat "$logdir/wire-it.log" 2>/dev/null)"
fi
if [ -f "$logdir/wire-it.json" ] && grep -q '"id": "two"' "$logdir/wire-it.json"; then
  ok "the json holds one row per check"
else
  bad "no .verify/wire-it.json with a row per check"
fi
grep -q ' · cmd:[0-9a-f]\{12\} · ' "$verify" \
  && ok "the Runs line carries the contract digest" || bad "the Runs line has no 12-hex cmd digest"
grep -q ' · checks:2/2' "$note" && ok "the receipt carries checks:passed/required" \
  || bad "the receipt has no checks segment: $(grep Run: "$note")"

cat > "$verify" <<'EOF'
written-by: me

## Checks
- id: one · kind: command · run: true
- id: two · kind: command · run: exit 4
EOF
out="$(run wire-it 2>&1)"; rc=$?
if [ "$rc" = 5 ] && grep -q ' · checks:1/2' "$note"; then
  ok "a failing required check exits 5 and the tally says 1/2"
else
  bad "expected 5 and checks:1/2, got $rc: $out"
fi

cat > "$verify" <<'EOF'
written-by: me

## Checks
- id: one · kind: command · run: true
- id: two · kind: command · run: exit 4 · required: no
EOF
out="$(run wire-it 2>&1)"; rc=$?
[ "$rc" = 0 ] && ok "a failing optional check leaves the run passed" \
  || bad "expected 0 for an optional failure, got $rc: $out"

cat > "$verify" <<'EOF'
written-by: me

## Checks
- id: one · kind: command · run: true
- id: guide · kind: file-exists · path: docs/a.md
EOF
out="$(run wire-it 2>&1)"; rc=$?
if [ "$rc" = 0 ] && printf '%s\n' "$out" | grep -q "check guide (file-exists): skipped" && grep -q ' · checks:1/1' "$note"; then
  ok "a kind that is not run yet is skipped and never counted as passed"
else
  bad "expected 0, a skipped guide check and checks:1/1, got $rc: $out"
fi

out="$(run wire-it --json 2>&1)"; rc=$?
if [ "$rc" = 0 ] && printf '%s\n' "$out" | grep -q '"result": "skipped"'; then
  ok "--json reports the skipped check"
else
  bad "expected a skipped row in --json, got $rc: $out"
fi

cat > "$verify" <<'EOF'
written-by: me

## Checks
- id: one · kind: command · run: true
EOF
sed -i 's/  \*\*Title:\*\* wire it/  **Baseline:** red · exit 1 · no-git · 2026-12-09 09:00 · `false` · checks:0123456789ab\n  **Title:** wire it/' "$note"
out="$(run wire-it 2>&1)"; rc=$?
if [ "$rc" = 18 ] && printf '%s\n' "$out" | grep -q -- "--resume"; then
  ok "a frozen digest that no longer matches exits 18 and names --resume"
else
  bad "expected 18 on drift, got $rc: $out"
fi
sed -i '/\*\*Baseline:\*\*/d' "$note"

printf 'written-by: me\ncommand: echo legacy\n' > "$verify"
out="$(run wire-it 2>&1)"; rc=$?
if [ "$rc" = 0 ] && [ "$(cat "$logdir/wire-it.log")" = "$(printf -- '--- check command ---\nlegacy')" ]; then
  ok "a command-only file still runs as the single check command"
else
  bad "expected 0 and a check command header, got $rc: $out"
fi

if [ "$fails" -eq 0 ]; then echo "all checks tests passed"; else echo "$fails test(s) failed"; exit 1; fi
