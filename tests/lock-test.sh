#!/usr/bin/env bash
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/tests/shims}"
lock="$MEDHA_SCRIPTS/medha-lock.sh"
log="$MEDHA_SCRIPTS/medha-log.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
export XDG_STATE_HOME="$tmp/state"
fail=0

passed=0
failed=""
pass() { printf 'ok   %s\n' "$1"; passed=$((passed + 1)); }
bad()  { printf 'FAIL %s\n' "$1"; fail=$((fail + 1)); failed="$failed$1"$'\n'; }
check() { if [ "$2" = 0 ]; then pass "$1"; else bad "$1"; fi; }

vault="$tmp/vault"; proj="$vault/medha/atlas"; mkdir -p "$proj"
cat > "$proj/project.md" <<'MD'
---
title: Atlas
project: atlas
status: active
---
# Atlas

## Tasks
MD
held="$(bash "$lock" path "$proj")"

writer() {
  MEDHA_LOCK_TIMEOUT="${MEDHA_LOCK_TIMEOUT:-60}" MEDHA_LOCK_DEBUG=1 bash "$lock" run "$proj" -- bash -c '
    p="$1"; slug="$2"; title="$3"; d="$4"; log="$5"
    printf "%s\n" "- [ ] #task owner::agent status::backlog priority::low type::chore slug::$slug" >> "$p/project.md"
    sleep "$d"
    printf "%s\n" "  **Title:** $title" >> "$p/project.md"
    sleep "$d"
    printf "%s\n" "  **Description:** $slug." >> "$p/project.md"
    sleep "$d"
    MDN_NOW="2026-11-20 10:00" "$log" event "$p" created "$slug"
  ' _ "$proj" "$1" "$2" "$3" "$log" 2>"$tmp/w-$1.err"
}
writer writer-one "Writer one" 0.2 & w1=$!
writer writer-two "Writer two" 0.2 & w2=$!
wait "$w1"; r1=$?
wait "$w2"; r2=$?
[ "$r1" = 0 ] && [ "$r2" = 0 ]; check "parallel: both writers exit 0 (got $r1, $r2)" "$?"

[ "$(grep -c 'slug::writer-' "$proj/project.md")" = 2 ]; check "parallel: both tasks are in project.md" "$?"
[ -f "$proj/logs/2026-11.md" ] || bad "parallel: no month log at logs/2026-11.md (found: $(cd "$proj" && ls -R . | tr '\n' ' '))"
[ "$(grep -c "^- 2026-11-20 10:00 · created · writer-" "$proj/logs/2026-11.md" 2>/dev/null)" = 2 ]; check "parallel: both log lines are in the month log" "$?"

printf '%s\n' \
  "- [ ] #task owner::agent status::backlog priority::low type::chore slug::writer-one" \
  "  **Title:** Writer one" \
  "  **Description:** writer-one." > "$tmp/block-one"
printf '%s\n' \
  "- [ ] #task owner::agent status::backlog priority::low type::chore slug::writer-two" \
  "  **Title:** Writer two" \
  "  **Description:** writer-two." > "$tmp/block-two"
cat "$tmp/block-one" "$tmp/block-two" > "$tmp/order-ab"
cat "$tmp/block-two" "$tmp/block-one" > "$tmp/order-ba"
tail -n 6 "$proj/project.md" > "$tmp/got"
if cmp -s "$tmp/got" "$tmp/order-ab" || cmp -s "$tmp/got" "$tmp/order-ba"; then
  pass "parallel: each block stays contiguous (no interleaving)"
else
  bad "parallel: block lines interleaved: $(tr '\n' '|' < "$tmp/got") | files: $(cd "$proj" && ls -R . | tr '\n' ' ') | w1: $(tail -3 "$tmp/w-writer-one.err" | tr '\n' '|') | w2: $(tail -3 "$tmp/w-writer-two.err" | tr '\n' '|')"
fi

mkdir -p "$held"
printf '%s\n' "$$" > "$held/pid"
printf '%s\n' "$(date +%s)" > "$held/started"
before="$( [ -f "$proj/logs/2026-11.md" ] && cksum < "$proj/logs/2026-11.md" || echo absent)"
start="$(date +%s)"
out="$(MEDHA_LOCK_TIMEOUT=1 bash "$log" event "$proj" done writer-one 2>"$tmp/err")"; rc=$?
elapsed=$(( $(date +%s) - start ))
err="$(cat "$tmp/err")"
[ "$rc" = 3 ] && [ "$elapsed" -le 5 ] && [ -z "$out" ]
check "held lock: exit 3 within the timeout, message on stderr (rc=$rc, ${elapsed}s)" "$?"
printf '%s\n' "$err" | grep -qF "$held" && printf '%s\n' "$err" | grep -q 'timed out'
check "held lock: message names the lock path" "$?"
[ "$before" = "$( [ -f "$proj/logs/2026-11.md" ] && cksum < "$proj/logs/2026-11.md" || echo absent )" ]; check "held lock: nothing was written" "$?"
MEDHA_LOCK_TIMEOUT=1 bash "$lock" run "$proj" -- true >/dev/null 2>&1; rc=$?
[ "$rc" = 3 ]; check "held lock: run exits 3 too (rc=$rc)" "$?"
rm -rf "$held"

sleep 0.05 & dead=$!
wait "$dead" 2>/dev/null
mkdir -p "$held"
printf '%s\n' "$dead" > "$held/pid"
printf '%s\n' "$(( $(date +%s) - 400 ))" > "$held/started"
out="$(MDN_NOW="2026-11-21 09:00" MEDHA_LOCK_TIMEOUT=2 bash "$log" event "$proj" reopened writer-one "stale lock" 2>&1)"; rc=$?
[ "$rc" = 0 ]; check "stale lock: writer proceeds (rc=$rc)" "$?"
printf '%s\n' "$out" | grep -qF "reclaimed stale lock $held"; check "stale lock: reclaim reported on stderr" "$?"
grep -q '· reopened · writer-one · stale lock' "$proj/logs/2026-11.md"; check "stale lock: event appended" "$?"
[ ! -e "$held" ]; check "stale lock: lock removed after the write" "$?"

sleep 0.05 & dead=$!
wait "$dead" 2>/dev/null
mkdir -p "$held"
printf '%s\n' "$dead" > "$held/pid"
printf '%s\n' "$(( $(date +%s) - 5 ))" > "$held/started"
out="$(MDN_NOW="2026-11-21 09:01" MEDHA_LOCK_TIMEOUT=2 bash "$log" event "$proj" reopened writer-one "fresh orphan" 2>&1)"; rc=$?
[ "$rc" = 0 ]; check "orphan lock 5s old: reclaimed without waiting 300s (rc=$rc)" "$?"
grep -q '· reopened · writer-one · fresh orphan' "$proj/logs/2026-11.md"; check "orphan lock 5s old: event appended" "$?"

mkdir -p "$held"
MEDHA_LOCK_GRACE_SECONDS=30 MEDHA_LOCK_TIMEOUT=1 bash "$lock" run "$proj" -- true >/dev/null 2>"$tmp/c3.err"; rc=$?
[ "$rc" = 3 ] && [ -d "$held" ]; check "half-taken lock: contender waits instead of stealing (rc=$rc)" "$?"
rm -rf "$held"

bash "$log" event "$proj" review writer-two; rc=$?
[ "$rc" = 0 ] && [ ! -e "$held" ]; check "clean exit: no lock dir left by medha-log.sh" "$?"
bash "$lock" run "$proj" -- true; rc=$?
[ "$rc" = 0 ] && [ ! -e "$held" ]; check "clean exit: no lock dir left by run" "$?"
[ -z "$(find "$XDG_STATE_HOME/medha/locks" -maxdepth 1 -name '*.lock' 2>/dev/null)" ]
check "clean exit: state dir holds no lock" "$?"

bash "$lock" run "$proj" -- false; rc=$?
[ "$rc" = 1 ] && [ ! -e "$held" ]; check "failed command: status 1, lock released" "$?"
base="$(cksum < "$proj/project.md")"
out="$(MEDHA_LOCK_TIMEOUT=1 bash "$log" archive "$proj" "$proj/project.md" ghost 2>&1)"; rc=$?
[ "$rc" = 3 ] && [ "$base" = "$(cksum < "$proj/project.md")" ] && [ ! -e "$held" ]
check "failed archive: exit 3, project untouched, lock released" "$?"

mkdir -p "$vault/medha/other" "$tmp/plain"
[ "$(bash "$lock" path "$proj")" = "$(bash "$lock" path "$vault/medha/other")" ]
check "scope: projects of one vault share a lock" "$?"
[ "$(bash "$lock" path "$proj")" != "$(bash "$lock" path "$tmp/plain")" ]
check "scope: an unrelated directory has its own lock" "$?"

out="$(MEDHA_LOCK_TIMEOUT=lots bash "$log" event "$proj" created writer-one 2>&1)"; rc=$?
[ "$rc" = 2 ] && printf '%s\n' "$out" | grep -q 'invalid MEDHA_LOCK_TIMEOUT'; check "bad MEDHA_LOCK_TIMEOUT exits 2" "$?"

echo
if [ "$fail" -eq 0 ]; then
  echo "all tests passed ($passed checks)"
else
  printf 'failed checks (%s of %s):\n' "$fail" "$((fail + passed))"
  printf '%s' "$failed" | sed 's/^/  - /'
  exit 1
fi
