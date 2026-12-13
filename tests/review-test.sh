#!/usr/bin/env bash
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
export MEDHA_BIN="${MEDHA_BIN:-$root/target/release/medha}"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/tests/shims}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
export XDG_CONFIG_HOME="$tmp/config"
export XDG_STATE_HOME="$tmp/state"
export NO_COLOR=1
export MEDHA_REPOS="$tmp/repos"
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
review() { bash "$MEDHA_SCRIPTS/medha-review.sh" "$@"; }
lesson="Read the evidence before closing."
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
out="$(review --accept atlas passed-one --lesson "$lesson")"; rc=$?
[ "$rc" = 0 ] && grep -q "^- \[x\] #task .*status::done .*slug::passed-one" "$atlas" \
  && ok "accept closes the task" || bad "accept did not close it (rc=$rc): $(grep passed-one "$atlas")"

cp "$atlas" "$tmp/closed.md"
out="$(review --accept atlas passed-one 2>&1)"; rc=$?
[ "$rc" = 0 ] && [ "$out" = "passed-one: already done" ] && cmp -s "$atlas" "$tmp/closed.md" \
  && ok "accepting a closed task says already done and changes nothing" || bad "expected 0 and already done, got $rc: $out"
out="$(review --accept atlas not-yet 2>&1)"; rc=$?
[ "$rc" = 4 ] && ok "accepting a task that is not in review is refused" || bad "expected 4, got $rc: $out"

out="$(review --accept atlas no-trace 2>&1)"; rc=$?
[ "$rc" = 5 ] && ok "accept refuses a task with no trace to close on" || bad "expected 5, got $rc: $out"

out="$(review --back atlas failed-one 'the fixture fails on main' 2>&1)"; rc=$?
[ "$rc" = 0 ] && grep -q "status::in-progress .*slug::failed-one" "$atlas" \
  && ok "back returns the task to in-progress" || bad "back did not move it (rc=$rc)"
grep -q "back: the fixture fails on main" "$atlas" \
  && ok "back records why" || bad "the reason was not recorded"

out="$(review --back atlas notreview "not in review" 2>&1)"; rc=$?
[ "$rc" = 4 ] && ok "back on a task that is not in review is refused" || bad "expected 4 for a task not in review, got $rc: $out"

out="$(review --accept atlas one --lesson "$lesson" 2>&1)"; rc=$?
[ "$rc" = 0 ] && grep -q "status::done .*slug::one$" "$atlas" \
  && grep -q "status::review .*slug::one-two" "$atlas" \
  && ok "a short slug does not close the longer one" || bad "slug prefix collision: $(grep -E 'slug::one' "$atlas")"

cp "$atlas" "$tmp/before.md"
( review --accept atlas naked-one --lesson "$lesson" >/dev/null 2>&1 ) &
( review --accept atlas naked-one --lesson "$lesson" >/dev/null 2>&1 ) &
wait
grep -c "status::done .*slug::naked-one" "$atlas" | grep -qx 1 \
  && ok "two accepts leave one done" || bad "two accepts produced $(grep -c 'slug::naked-one' "$atlas") changes"

commit() { git -C "$1" -c user.email=test@example.com -c user.name=test commit -qm "$2"; }
work="$tmp/repos/work"
mkdir -p "$work" "$tmp/vault/medha/fresh" "$tmp/vault/medha/byurl" "$tmp/vault/medha/gone"
git -C "$work" init -q
printf 'one\n' > "$work/a.txt"
git -C "$work" add -A && commit "$work" base
base_sha="$(git -C "$work" rev-parse --short HEAD)"
git -C "$work" update-ref refs/remotes/origin/main HEAD
git -C "$work" checkout -q -b feat/judged
printf 'one\ntwo\n' > "$work/a.txt"
git -C "$work" add -A && commit "$work" change

fresh="$tmp/vault/medha/fresh/project.md"
cat > "$fresh" <<EOF
---
title: fresh
project: fresh
status: active
repo: $work
---

# fresh

- [ ] #task owner::agent status::review priority::high type::feature slug::judged
  **Title:** judged
  **Trace:** branch feat/judged
- [ ] #task owner::agent status::review priority::high type::fix slug::broken
  **Title:** broken
  **Run:** verified 2026-12-07 08:00 · outcome failed
  **Trace:** branch feat/judged
- [ ] #task owner::agent status::review priority::low type::chore slug::landed
  **Title:** landed
  **Run:** verified 2026-12-07 08:00 · outcome passed · sha:$base_sha
  **Trace:** commit $base_sha
EOF
printf 'written-by: me\ncommand: true\n' > "$tmp/vault/medha/fresh/verify.md"
bash "$MEDHA_SCRIPTS/medha-verify.sh" "$fresh" judged >/dev/null 2>&1
judged_sha="$(git -C "$work" rev-parse --short HEAD)"
sed -e 's/^title: fresh/title: byurl/' -e 's/^project: fresh/project: byurl/' \
  -e 's|^repo: .*|repo: https://example.com/acme/work.git|' "$fresh" > "$tmp/vault/medha/byurl/project.md"
sed -e 's/^title: fresh/title: gone/' -e 's/^project: fresh/project: gone/' \
  -e "s|^repo: .*|repo: $tmp/nowhere|" "$fresh" > "$tmp/vault/medha/gone/project.md"

verdict_of() { review "$1" 2>&1 | awk -v slug="$2" '{ for (i = 1; i < NF; i++) if ($i == slug) { print $(i + 1); exit } }'; }
class_of() { review "$1" 2>&1 | awk -v slug="$2" '{ for (i = 1; i < NF; i++) if ($i == slug) { print ($2 == "·" ? $1 : "none"); exit } }'; }
slugs_of() { review "$1" 2>&1 | awk -v p="$1" '{ for (i = 1; i < NF; i++) if ($i == p) { print $(i + 1); break } }' | paste -sd, -; }

out="$(review fresh)"
[ "$(verdict_of fresh judged)" = "passed" ] && printf '%s\n' "$out" | grep -q "sha $judged_sha" \
  && ok "a verdict on the head is a pass, shown with its sha" || bad "fresh verdict wrong: $out"

printf 'one\ntwo\nthree\n' > "$work/a.txt"
git -C "$work" add -A && commit "$work" "after the verdict"

[ "$(verdict_of fresh judged)" = "[stale]" ] \
  && ok "a new commit on the branch turns the pass into [stale]" \
  || bad "expected [stale], got '$(verdict_of fresh judged)': $(review fresh 2>&1)"
[ "$(verdict_of byurl judged)" = "[stale]" ] \
  && ok "a repo named by URL is found under MEDHA_REPOS" \
  || bad "the URL did not resolve: $(review byurl 2>&1)"
out="$(review gone 2>&1)"
[ "$(verdict_of gone judged)" = "passed" ] && printf '%s\n' "$out" | grep -q "sha $judged_sha" \
  && ok "a missing clone prints the sha as it is, never [stale]" || bad "a missing clone was judged: $out"
[ "$(verdict_of fresh landed)" = "passed" ] \
  && ok "a verdict on a commit already on origin/main does not go stale" \
  || bad "a merged sha went stale: $(review fresh 2>&1)"
order="$(slugs_of fresh)"
[ "$order" = "broken,judged,landed" ] \
  && ok "a stale pass is listed with the failures, before the passes" || bad "unexpected order: $order"

out="$(review --accept fresh judged 2>&1)"; rc=$?
[ "$rc" = 6 ] && grep -q "status::review .*slug::judged" "$fresh" \
  && ok "accept refuses a stale verdict with exit 6" || bad "expected 6 for stale, got $rc: $out"
case "$out" in
  *"refusing: the verdict does not match the head"*) ok "the refusal says why" ;;
  *) bad "the refusal does not say why: $out" ;;
esac
out="$(review --accept fresh broken 2>&1)"; rc=$?
[ "$rc" = 6 ] && grep -q "status::review .*slug::broken" "$fresh" \
  && ok "accept refuses a failed verdict with exit 6" || bad "expected 6 for failed, got $rc: $out"
out="$(review --accept fresh judged --force --lesson "$lesson" 2>&1)"; rc=$?
[ "$rc" = 0 ] && grep -q "^- \[x\] #task .*status::done .*slug::judged" "$fresh" \
  && ok "--force closes a stale verdict" || bad "--force did not close it (rc=$rc): $out"
out="$(review --accept --force fresh broken --lesson "$lesson" 2>&1)"; rc=$?
[ "$rc" = 0 ] && grep -q "^- \[x\] #task .*status::done .*slug::broken" "$fresh" \
  && ok "--force closes a failed verdict" || bad "--force did not close the failure (rc=$rc): $out"
out="$(review --accept gone judged --lesson "$lesson" 2>&1)"; rc=$?
[ "$rc" = 0 ] && ok "a missing clone does not block accept" || bad "expected 0 with no clone, got $rc: $out"

[ "$(class_of gone landed)" = "none" ] \
  && ok "without the repository no class is printed" || bad "a class was invented: $(review gone 2>&1)"

out="$(review --accept-merged gone --yes 2>&1)"; rc=$?
[ "$rc" = 1 ] && grep -q "status::review .*slug::landed" "$tmp/vault/medha/gone/project.md" \
  && ok "without the repository nothing can be proven merged" || bad "expected 1 with no clone, got $rc: $out"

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

before="$(grep -cF 'Rejected' "$atlas")"
sed -i.bak 's/status::in-progress priority::high type::feature slug::comes-back/status::review priority::high type::feature slug::comes-back/' "$atlas"
review --back atlas comes-back "resolved the conflict by deleting the test" >/dev/null 2>&1
after="$(grep -cF 'Rejected' "$atlas")"
[ "$before" = "$after" ] && ok "the same round twice does not duplicate the line" \
  || bad "a repeated back added a line ($before -> $after)"

out="$(bash "$MEDHA_SCRIPTS/medha-start.sh" "$atlas" comes-back --resume 2>&1)"
printf '%s' "$out" | grep -q "rejected before: 1 · commit abc1234 (PR #1)" \
  && ok "the resumed attempt reads the rejected list" \
  || bad "start did not print the rejected list: $out"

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
out="$(bash "$MEDHA_SCRIPTS/medha-lint.sh" "$two_runs" 2>&1)"; rc=$?
[ "$rc" = 0 ] && printf '%s' "$out" | grep -q "two-runs has 2 runs and no \*\*Rejected:\*\* line" \
  && ok "lint warns about two runs with nothing rejected" \
  || bad "lint did not warn (rc=$rc): $out"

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

gate_board() {
  local dir="$tmp/vault/medha/$1"
  mkdir -p "$dir/notes"
  printf -- '---\ntitle: %s\nproject: %s\nstatus: active\n---\n\n- [ ] #task owner::agent status::in-progress priority::high type::feature slug::gate\n  **Title:** gate\n  **Baseline:** waived · fixture · 2026-12-08 11:20\n  **Run:** started 2026-12-08 11:20 · outcome passed · sha:abc1234\n' "$1" "$1" > "$dir/project.md"
}

gate_board tasted
printf 'bar: one sentence a reviewer holds a diff against\n' > "$tmp/vault/medha/tasted/notes/taste.md"
out="$(MEDHA_BIN="$root/target/release/medha" review --review tasted gate 2>&1)"; rc=$?
[ "$rc" = 0 ] && printf '%s\n' "$out" | grep -qx 'taste: one sentence a reviewer holds a diff against' \
  && printf '%s\n' "$out" | grep -qx 'gate: review' \
  && ok "the review prints the bar before the verdict" || bad "bar missing (rc=$rc): $out"
gate_board untasted
out="$(MEDHA_BIN="$root/target/release/medha" review --review untasted gate 2>&1)"; rc=$?
[ "$rc" = 0 ] && printf '%s\n' "$out" | grep -qx 'taste: none' \
  && ok "a project without taste prints none" || bad "taste none missing (rc=$rc): $out"

if [ "$fails" -gt 0 ]; then
  echo "$fails check(s) failed"
  exit 1
fi
echo "review-test.sh passes"
