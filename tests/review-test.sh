#!/usr/bin/env bash
# The morning queue: what is waiting on a person, in the order that matters, and the two
# transitions that answer it. Closing a task with no trace is refused, because a box ticked
# on nothing is how a ledger starts lying.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

export XDG_CONFIG_HOME="$tmp/config"
export XDG_STATE_HOME="$tmp/state"
export NO_COLOR=1
mkdir -p "$XDG_CONFIG_HOME/medha" "$tmp/vault/medha/atlas" "$tmp/vault/medha/mail"
printf -- '---\nvault: %s\ndelivery:\n---\n' "$tmp/vault" > "$XDG_CONFIG_HOME/medha/config.md"

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

atlas="$tmp/vault/medha/atlas/project.md"
cat > "$atlas" <<'EOF'
---
title: atlas
project: atlas
status: active
---

# atlas

- [ ] #task owner::agent status::review priority::high type::feature slug::passed-one
  **Title:** passed one
  **Run:** verified 2026-12-07 09:10 · outcome passed
  **Trace:** commit 9a1c2f1 · diffstat 4 files, 61+/12-
- [ ] #task owner::agent status::review priority::high type::fix slug::failed-one
  **Title:** failed one
  **Run:** verified 2026-12-07 08:00 · outcome failed
  **Trace:** commit aa11bb2
- [ ] #task owner::agent status::review priority::low type::chore slug::naked-one
  **Title:** naked one
  **Trace:** commit ccc3333
- [ ] #task owner::agent status::backlog priority::low type::chore slug::not-yet
  **Title:** not yet
- [ ] #task owner::agent status::review priority::high type::chore slug::no-trace
  **Title:** no trace
- [ ] #task owner::agent status::review priority::low type::chore slug::one
  **Title:** one
  **Trace:** commit eee5555
- [ ] #task owner::agent status::review priority::low type::chore slug::one-two
  **Title:** one two
  **Trace:** commit fff6666
EOF
cat > "$tmp/vault/medha/mail/project.md" <<'EOF'
---
title: mail
project: mail
status: active
---

# mail

- [ ] #task owner::agent status::review priority::medium type::chore slug::other-project
  **Title:** other project
  **Run:** verified 2026-12-07 07:00 · outcome passed
  **Trace:** commit ddd4444
EOF

review() { bash "$root/scripts/medha-review.sh" "$@"; }

out="$(review)"; rc=$?
[ "$rc" = 0 ] || bad "the queue exited $rc: $out"
order="$(printf '%s\n' "$out" | grep -E '^(atlas|mail) ' | awk '{print $2}' | paste -sd, -)"
case "$order" in
  failed-one,naked-one,no-trace,one,one-two,passed-one,other-project)
    ok "failed, then no verdict, then passes; the other project is included" ;;
  *) bad "unexpected order: $order" ;;
esac
printf '%s\n' "$out" | grep -q "no verdict" && ok "a review without a verdict says so" || bad "the missing verdict is not visible"
printf '%s\n' "$out" | grep -q "commit aa11bb2" && ok "the evidence travels with the line" || bad "the trace is not shown"

out="$(review atlas)"; rc=$?
printf '%s\n' "$out" | grep -q "other-project" && bad "--project did not filter: $out" || ok "one project can be asked for on its own"

# Accept: the box and the status move together, and nothing else changes.
out="$(review --accept atlas passed-one)"; rc=$?
[ "$rc" = 0 ] && grep -q "^- \[x\] #task .*status::done .*slug::passed-one" "$atlas" \
  && ok "accept closes the task" || bad "accept did not close it (rc=$rc): $(grep passed-one "$atlas")"

out="$(review --accept atlas passed-one 2>&1)"; rc=$?
[ "$rc" = 4 ] && ok "accepting a closed task is refused" || bad "expected 4, got $rc: $out"

out="$(review --accept atlas no-trace 2>&1)"; rc=$?
[ "$rc" = 5 ] && ok "accept refuses a task with no trace to close on" || bad "expected 5, got $rc: $out"

out="$(review --back atlas failed-one 'the fixture fails on main' 2>&1)"; rc=$?
[ "$rc" = 0 ] && grep -q "status::in-progress .*slug::failed-one" "$atlas" \
  && ok "back returns the task to in-progress" || bad "back did not move it (rc=$rc)"
grep -q "back: the fixture fails on main" "$atlas" \
  && ok "back records why" || bad "the reason was not recorded"

out="$(review --back atlas notreview "not in review" 2>&1)"; rc=$?
[ "$rc" = 4 ] && ok "back on a task that is not in review is refused" || bad "expected 4 for a task not in review, got $rc: $out"

# A slug that is the prefix of another must not drag the wrong task: the guard that
# decides what can be closed is the one place this cannot be approximate.
out="$(review --accept atlas one 2>&1)"; rc=$?
[ "$rc" = 0 ] && grep -q "status::done .*slug::one$" "$atlas" \
  && grep -q "status::review .*slug::one-two" "$atlas" \
  && ok "a short slug does not close the longer one" || bad "slug prefix collision: $(grep -E 'slug::one' "$atlas")"

# Two people clicking accept at once must not both believe they won.
cp "$atlas" "$tmp/before.md"
( review --accept atlas naked-one >/dev/null 2>&1 ) &
( review --accept atlas naked-one >/dev/null 2>&1 ) &
wait
grep -c "status::done .*slug::naked-one" "$atlas" | grep -qx 1 \
  && ok "two accepts leave one done" || bad "two accepts produced $(grep -c 'slug::naked-one' "$atlas") changes"

# --- the rejected list: attempt 3 must not be attempt 1 -------------------------------
# A task that comes back three times has three dead ends. The receipt keeps them, so the
# next attempt reads them before it proposes the same idea again.
cat >> "$atlas" <<'EOF'

- [ ] #task owner::agent status::review priority::high type::feature slug::comes-back
  **Title:** comes back
  **Run:** started 2026-12-07 10:00 · ended 2026-12-07 10:20 · outcome failed
  **Trace:** commit abc1234 (PR #1)
EOF

review --back atlas comes-back "resolved the conflict by deleting the test" >/dev/null 2>&1
grep -qxF "  **Rejected:** 1 · commit abc1234 (PR #1) · resolved the conflict by deleting the test" "$atlas" \
  && ok "back appends one rejected line with the attempt number" \
  || bad "no rejected line: $(grep -F 'Rejected' "$atlas" || echo none)"

# The same round twice is one dead end, not two.
before="$(grep -cF 'Rejected' "$atlas")"
sed -i.bak 's/status::in-progress priority::high type::feature slug::comes-back/status::review priority::high type::feature slug::comes-back/' "$atlas"
review --back atlas comes-back "resolved the conflict by deleting the test" >/dev/null 2>&1
after="$(grep -cF 'Rejected' "$atlas")"
[ "$before" = "$after" ] && ok "the same round twice does not duplicate the line" \
  || bad "a repeated back added a line ($before -> $after)"

# A resumed attempt prints what was refused before it starts.
out="$(bash "$root/scripts/medha-start.sh" "$atlas" comes-back 2>&1)"
printf '%s' "$out" | grep -q "rejected before: 1 · commit abc1234 (PR #1)" \
  && ok "the resumed attempt reads the rejected list" \
  || bad "start did not print the rejected list: $out"

# Two runs and no rejection is a warning, never an error: a board written before the rule
# must not go red on the day it lands.
two_runs="$tmp/vault/medha/twice/project.md"
mkdir -p "$tmp/vault/medha/twice/notes"
cat > "$two_runs" <<'EOF'
---
title: twice
project: twice
status: active
---

- [ ] #task owner::agent status::in-progress priority::high type::feature slug::two-runs
  **Title:** twice
  **Run:** started 2026-12-07 10:00 · ended 2026-12-07 10:20 · outcome failed
  **Run:** started 2026-12-07 11:00 · ended 2026-12-07 11:20 · outcome failed
  **Trace:** commit abc1234 (PR #1)
EOF
out="$(bash "$root/scripts/medha-lint.sh" "$two_runs" 2>&1)"; rc=$?
[ "$rc" = 0 ] && printf '%s' "$out" | grep -q "two-runs has 2 runs and no \*\*Rejected:\*\* line" \
  && ok "lint warns about two runs with nothing rejected" \
  || bad "lint did not warn (rc=$rc): $out"

# A slug that is a prefix of another task's slug is still one task. `slug::p-one` is
# also a substring of `slug::p-one-two`, and a lookup that accepts the suffix match
# writes the dead end onto both blocks and counts both Run lines as one attempt.
prefix="$tmp/vault/medha/prefix/project.md"
mkdir -p "$tmp/vault/medha/prefix"
cat > "$prefix" <<'EOF'
---
title: prefix
project: prefix
status: active
---

- [ ] #task owner::agent status::review priority::high type::feature slug::p-one
  **Title:** p one
  **Run:** started 2026-12-07 10:00 · ended 2026-12-07 10:20 · outcome failed
  **Trace:** commit abc1234 (PR #1)
- [ ] #task owner::agent status::review priority::high type::feature slug::p-one-two
  **Title:** p one two
  **Run:** started 2026-12-07 11:00 · ended 2026-12-07 11:20 · outcome failed
  **Trace:** commit def5678 (PR #2)
EOF
review --back prefix p-one "resolved the conflict by deleting the test" >/dev/null 2>&1
n="$(grep -cF '**Rejected:**' "$prefix")"
[ "$n" = 1 ] && ok "one rejected line on a slug that shares a prefix" \
  || bad "a shared-prefix slug wrote $n rejected lines"
grep -A4 'slug::p-one-two' "$prefix" | grep -q 'Rejected' \
  && bad "the rejected line landed on the sibling slug" \
  || ok "the longer slug keeps no rejected line"

if [ "$fails" -gt 0 ]; then
  echo "$fails check(s) failed"
  exit 1
fi
echo "review-test.sh passes"
