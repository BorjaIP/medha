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
cat > "$note" <<EOF
---
title: atlas
repo: $tmp/repo
---

# atlas

- [ ] #task owner::agent status::in-progress priority::high type::feature slug::wire-it
  **Title:** wire it
- [ ] #task owner::agent status::backlog priority::low type::chore slug::later
  **Title:** later
- [x] #task owner::agent status::done priority::low type::chore slug::old
  **Title:** old
EOF

run() { bash "$MEDHA_SCRIPTS/medha-verify.sh" "$note" "$@"; }

out="$(run wire-it 2>&1)"; rc=$?
[ "$rc" = 2 ] && ok "without verify.md nothing runs" || bad "expected 2 without verify.md, got $rc: $out"

printf 'written-by: me\ncommand: true\n' > "$verify"
out="$(run later 2>&1)"; rc=$?
[ "$rc" = 6 ] && ok "a backlog task is not verified" || bad "expected 6 for backlog, got $rc: $out"

out="$(run old 2>&1)"; rc=$?
[ "$rc" = 3 ] && ok "a done task is not verified" || bad "expected 3 for done, got $rc: $out"

out="$(run missing 2>&1)"; rc=$?
[ "$rc" = 1 ] && ok "an unknown slug is refused" || bad "expected 1 for unknown slug, got $rc: $out"

out="$(run wire-it 2>&1)"; rc=$?
if [ "$rc" = 0 ] && grep -q "outcome passed" "$note"; then
  ok "a passing command stamps outcome passed"
else
  bad "expected 0 and outcome passed, got $rc: $out"
fi
grep -q "\*\*Run:\*\* verified .* · outcome passed" "$note" \
  && ok "the receipt carries the time and the verdict" || bad "the Run line is not a receipt: $(grep Run: "$note")"
[ -s "$tmp/vault/medha/atlas/.verify/wire-it.log" ] || :
[ -f "$tmp/vault/medha/atlas/.verify/wire-it.log" ] && ok "the output is kept next to the project" || bad "no .verify log"

printf 'written-by: me\ncommand: echo boom && false\n' > "$verify"
out="$(run wire-it 2>&1)"; rc=$?
if [ "$rc" = 5 ] && grep -q "outcome failed" "$note"; then
  ok "a failing command stamps outcome failed and exits 5"
else
  bad "expected 5 and outcome failed, got $rc: $out"
fi
[ "$(grep -c 'outcome' "$note")" = 1 ] && ok "the verdict is replaced, not appended twice" \
  || bad "the Run line holds more than one verdict: $(grep Run: "$note")"

out="$(bash "$MEDHA_SCRIPTS/medha-verify.sh" "$note" wire-it -- true 2>&1)"; rc=$?
[ "$rc" = 2 ] && ok "an extra argument is refused" || bad "expected 2 for an extra argument, got $rc: $out"

printf 'written-by: me\ncommand: sleep 1 && true\n' > "$verify"
( bash "$MEDHA_SCRIPTS/medha-verify.sh" "$note" wire-it >/dev/null 2>&1 ) &
( bash "$MEDHA_SCRIPTS/medha-verify.sh" "$note" wire-it >/dev/null 2>&1 ) &
wait
[ "$(grep -c 'outcome passed' "$note")" = 1 ] && ok "two verifications leave one verdict" \
  || bad "two verifications produced $(grep -c 'outcome passed' "$note") verdicts"

graph="$tmp/vault/medha/graph"
mkdir -p "$graph"
cat > "$graph/project.md" <<'EOF'
---
title: graph
project: graph
status: active
---

# graph

- [ ] #task owner::agent status::review priority::high type::feature slug::base
  **Title:** base
  **Trace:** commit abc1234
- [ ] #task owner::agent status::backlog priority::high type::feature slug::child blocked_by::base
  **Title:** child
EOF
printf 'written-by: me\ncommand: true\n' > "$graph/verify.md"
out="$(bash "$MEDHA_SCRIPTS/medha-lint.sh" "$graph/project.md" 2>&1)"
case "$out" in
  *"review with no outcome"*) ok "lint says a review without a verdict cannot unblock its children" ;;
  *) bad "the missing verdict was not reported: $out" ;;
esac
vrc=0
bash "$MEDHA_SCRIPTS/medha-verify.sh" "$graph/project.md" base >/dev/null 2>&1 || vrc=$?
[ "$vrc" = 0 ] && ok "a review task can be verified" || bad "verify on a review task exited $vrc"
out="$(bash "$MEDHA_SCRIPTS/medha-lint.sh" "$graph/project.md" 2>&1)"
case "$out" in
  *"review with no outcome"*) bad "the warning survived a passing verification: $out" ;;
  *) ok "after a pass the warning is gone" ;;
esac


repo="$tmp/repo"
git -C "$repo" init -q
git -C "$repo" config user.email test@example.com
git -C "$repo" config user.name test
mkdir -p "$repo/src"
printf 'x = 1\n' > "$repo/src/app.py"
printf 'readme\n' > "$repo/README.md"
git -C "$repo" add -A && git -C "$repo" commit -qm base

bound="$tmp/vault/medha/bound"
mkdir -p "$bound"
cat > "$bound/project.md" <<EOF
---
title: bound
project: bound
status: active
repo: $repo
---

# bound

- [ ] #task owner::agent status::in-progress priority::high type::feature slug::inside touch::src/**
  **Title:** inside
- [ ] #task owner::agent status::in-progress priority::high type::feature slug::outside touch::src/**
  **Title:** outside
EOF
printf 'written-by: me\ncommand: true\n' > "$bound/verify.md"

printf 'x = 2\n' > "$repo/src/app.py"
out="$(bash "$MEDHA_SCRIPTS/medha-verify.sh" "$bound/project.md" inside 2>&1)"; rc=$?
[ "$rc" = 0 ] && grep -q "outcome passed" "$bound/project.md" \
  && ok "a change inside touch:: passes" || bad "an inside change failed (rc=$rc): $out"

printf 'readme changed\n' > "$repo/README.md"
out="$(bash "$MEDHA_SCRIPTS/medha-verify.sh" "$bound/project.md" outside 2>&1)"; rc=$?
if [ "$rc" = 5 ] && grep -q "boundary: README.md" "$bound/project.md"; then
  ok "a change outside touch:: fails and names the file"
else
  bad "the boundary was not enforced (rc=$rc): $out / $(grep outside -A2 "$bound/project.md")"
fi
case "$out" in
  *"changed files outside touch::src/**"*) ok "the refusal says what the boundary was" ;;
  *) bad "the refusal does not name the boundary: $out" ;;
esac

receipt="$tmp/vault/medha/receipt"
mkdir -p "$receipt"
cat > "$receipt/project.md" <<EOF
---
title: receipt
project: receipt
status: active
repo: $repo
---

# receipt

- [ ] #task owner::agent status::in-progress priority::high type::feature slug::tiered model::sonnet
  **Title:** tiered
  **Run:** started 2026-12-09 09:00 · repo $repo · harness claude-code:opus · tier:sonnet>opus · escalate two fixes failed on sonnet
EOF
printf 'written-by: me\ncommand: true\n' > "$receipt/verify.md"
out="$(bash "$MEDHA_SCRIPTS/medha-verify.sh" "$receipt/project.md" tiered 2>&1)"; rc=$?
if [ "$rc" = 0 ] \
  && grep -qE '^\s+\*\*Run:\*\* started .*tier:sonnet>opus · escalate two fixes failed on sonnet.*outcome passed' "$receipt/project.md"; then
  ok "the receipt keeps the requested and actual tier start recorded"
else
  bad "the tier pair did not survive verification (rc=$rc): $(grep Run: "$receipt/project.md")"
fi

if [ "$fails" -gt 0 ]; then
  echo "$fails check(s) failed"
  exit 1
fi
echo "verify-test.sh passes"
