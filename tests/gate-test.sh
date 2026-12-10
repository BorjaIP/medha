#!/usr/bin/env bash
# The gate: in-progress -> review only with a passing receipt, and a board that contradicts
# itself is an error rather than a quiet morning.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/tests/shims}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
vault="$tmp/vault"
mkdir -p "$vault/medha/atlas/notes" "$tmp/config/medha"
export XDG_CONFIG_HOME="$tmp/config"
export MEDHA_VAULT="$vault"
printf -- '---\nvault: %s\ndelivery:\n---\n' "$vault" > "$tmp/config/medha/config.md"

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

cat > "$vault/medha/atlas/project.md" <<'EOF'
---
title: atlas
project: atlas
status: active
---

- [ ] #task owner::agent status::in-progress priority::high type::feature slug::no-receipt
  **Title:** no receipt
  **Run:** run 2026-12-07 · started, nothing recorded yet
  **Acceptance:**
  1. exits 0 (`true`)

- [ ] #task owner::agent status::in-progress priority::high type::feature slug::failed-receipt
  **Title:** failed receipt
  **Run:** run 2026-12-07 · outcome failed · commit abc1234
  **Acceptance:**
  1. exits 0 (`true`)

- [ ] #task owner::agent status::in-progress priority::high type::feature slug::passed-receipt
  **Title:** passed receipt
  **Baseline:** waived · fixture · 2026-12-08 11:20
  **Run:** run 2026-12-07 · outcome passed · commit abc1234
  **Acceptance:**
  1. exits 0 (`true`)
EOF

out="$(bash "$MEDHA_SCRIPTS/medha-review.sh" --review atlas no-receipt 2>&1)"; rc=$?
[ "$rc" = 6 ] && printf '%s' "$out" | grep -q "refusing to review" \
  && ok "a task with no receipt is refused (rc=6)" || bad "no receipt got through (rc=$rc): $out"

out="$(bash "$MEDHA_SCRIPTS/medha-review.sh" --review atlas failed-receipt 2>&1)"; rc=$?
[ "$rc" = 6 ] && ok "a failed receipt is refused" || bad "a failed receipt got through (rc=$rc): $out"

# The receipt is read from the task's own block: a later block that mentions the slug in
# prose must not donate its own `outcome passed` to the task being reviewed.
mkdir -p "$vault/medha/rescue"
cat > "$vault/medha/rescue/project.md" <<'EOF'
---
title: rescue
project: rescue
status: active
---

- [ ] #task owner::agent status::in-progress priority::high type::feature slug::target
  **Title:** target, whose own receipt says failed
  **Run:** run 2026-12-07 · outcome failed · commit abc1234
  **Acceptance:**
  1. exits 0 (`true`)

- [ ] #task owner::agent status::in-progress priority::high type::feature slug::other
  **Title:** other, split out of slug::target
  **Run:** run 2026-12-07 · outcome passed · commit def5678
  **Acceptance:**
  1. exits 0 (`true`)
EOF
out="$(bash "$MEDHA_SCRIPTS/medha-review.sh" --review rescue target 2>&1)"; rc=$?
new="$(awk '/slug::target/{print}' "$vault/medha/rescue/project.md")"
[ "$rc" = 6 ] && printf '%s' "$new" | grep -q "status::in-progress" \
  && ok "a later block naming the slug does not donate its receipt" \
  || bad "a neighbour's receipt rescued the task (rc=$rc): $new"

out="$(bash "$MEDHA_SCRIPTS/medha-review.sh" --review atlas passed-receipt 2>&1)"; rc=$?
grep -q "slug::passed-receipt" -A0 "$vault/medha/atlas/project.md" >/dev/null 2>&1
new="$(awk '/slug::passed-receipt/{print}' "$vault/medha/atlas/project.md")"
[ "$rc" = 0 ] && printf '%s' "$new" | grep -q "status::review" \
  && ok "a passing receipt reaches review" || bad "a passing receipt did not move the task (rc=$rc): $new"

out="$(bash "$MEDHA_SCRIPTS/medha-review.sh" --review atlas passed-receipt 2>&1)"; rc=$?
[ "$rc" = 4 ] && ok "reviewing twice is refused" || bad "a second review was allowed (rc=$rc): $out"

# Lint, case 1: a review with no outcome is a warning, for every task and not only the awaited.
board="$tmp/board1/medha/atlas/project.md"
mkdir -p "$(dirname "$board")"
cat > "$board" <<'EOF'
---
title: atlas
project: atlas
status: active
---

- [ ] #task owner::agent status::review priority::high type::feature slug::lonely
  **Title:** lonely
  **Baseline:** waived · fixture · 2026-12-08 11:20
  **Trace:** 3503693 (PR #45)
  **Acceptance:**
  1. exits 0 (`true`)
EOF
out="$(bash "$MEDHA_SCRIPTS/medha-lint.sh" "$board" 2>&1)"; rc=$?
printf '%s' "$out" | grep -q "lonely is in review" && bad "an unawaited review was reported: $out" \
  || ok "an unawaited review is not reported (it blocks nothing yet)"
[ "$rc" = 0 ] && ok "a missing outcome is a warning, not an error" || bad "a missing outcome failed the lint ($rc)"

# Lint, case 2: review + failed outcome is a contradiction, and that is an error.
board="$tmp/board2/medha/atlas/project.md"
mkdir -p "$(dirname "$board")"
cat > "$board" <<'EOF'
---
title: atlas
project: atlas
status: active
---

- [ ] #task owner::agent status::review priority::high type::feature slug::broken
  **Title:** broken
  **Baseline:** waived · fixture · 2026-12-08 11:20
  **Run:** run 2026-12-07 · outcome failed · commit abc1234
  **Trace:** abc1234 (PR #1)
  **Acceptance:**
  1. exits 0 (`true`)
EOF
out="$(bash "$MEDHA_SCRIPTS/medha-lint.sh" "$board" 2>&1)"; rc=$?
printf '%s' "$out" | grep -q "error: broken is in review with a failed outcome" \
  && [ "$rc" = 1 ] && ok "a review of failed work is an error" || bad "the contradiction passed (rc=$rc): $out"

# Lint, case 3: the last run decides. A retry that ends in a pass is not a contradiction,
# or the one sanctioned way into review would produce a board the lint rejects.
board="$tmp/board3/medha/atlas/project.md"
mkdir -p "$(dirname "$board")"
cat > "$board" <<'EOF'
---
title: atlas
project: atlas
status: active
---

- [ ] #task owner::agent status::review priority::high type::feature slug::retried
  **Title:** retried
  **Baseline:** waived · fixture · 2026-12-08 11:20
  **Run:** started 2026-12-07 10:00 · ended 2026-12-07 10:20 · outcome failed
  **Run:** started 2026-12-07 11:00 · ended 2026-12-07 11:20 · outcome passed
  **Rejected:** 2026-12-07 · the first attempt broke the export
  **Trace:** abc1234 (PR #1)
  **Acceptance:**
  1. exits 0 (`true`)
EOF
out="$(bash "$MEDHA_SCRIPTS/medha-lint.sh" "$board" 2>&1)"; rc=$?
[ "$rc" = 0 ] && ok "a retry that ends in a pass is not a failed outcome" \
  || bad "the last run did not decide the outcome (rc=$rc): $out"

if [ "$fails" -gt 0 ]; then echo "$fails check(s) failed"; exit 1; fi
echo "gate-test.sh passes"
