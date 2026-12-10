#!/usr/bin/env bash
# The morning queue: what is waiting on a person, in the order that matters, and the two
# transitions that answer it. Closing a task with no trace is refused, because a box ticked
# on nothing is how a ledger starts lying.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/tests/shims}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

export XDG_CONFIG_HOME="$tmp/config"
export XDG_STATE_HOME="$tmp/state"
export NO_COLOR=1
# Repositories named by URL or owner/name are looked up here, never in ~/projects.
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
# A close costs a lesson; what it says is lesson-test.sh's business.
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

# Accept: the box and the status move together, and nothing else changes.
out="$(review --accept atlas passed-one --lesson "$lesson")"; rc=$?
[ "$rc" = 0 ] && grep -q "^- \[x\] #task .*status::done .*slug::passed-one" "$atlas" \
  && ok "accept closes the task" || bad "accept did not close it (rc=$rc): $(grep passed-one "$atlas")"

# Accepting twice is not an error: the second call says so and changes nothing.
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

# A slug that is the prefix of another must not drag the wrong task: the guard that
# decides what can be closed is the one place this cannot be approximate.
out="$(review --accept atlas one --lesson "$lesson" 2>&1)"; rc=$?
[ "$rc" = 0 ] && grep -q "status::done .*slug::one$" "$atlas" \
  && grep -q "status::review .*slug::one-two" "$atlas" \
  && ok "a short slug does not close the longer one" || bad "slug prefix collision: $(grep -E 'slug::one' "$atlas")"

# Two people clicking accept at once must not both believe they won.
cp "$atlas" "$tmp/before.md"
( review --accept atlas naked-one --lesson "$lesson" >/dev/null 2>&1 ) &
( review --accept atlas naked-one --lesson "$lesson" >/dev/null 2>&1 ) &
wait
grep -c "status::done .*slug::naked-one" "$atlas" | grep -qx 1 \
  && ok "two accepts leave one done" || bad "two accepts produced $(grep -c 'slug::naked-one' "$atlas") changes"

# A verdict belongs to a commit. The runner stamps the sha it judged; once the branch
# has a newer commit the pass is about other code, and the queue says so.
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
# The same repository named by URL: the last segment is looked up under MEDHA_REPOS.
sed -e 's/^title: fresh/title: byurl/' -e 's/^project: fresh/project: byurl/' \
  -e 's|^repo: .*|repo: https://example.com/acme/work.git|' "$fresh" > "$tmp/vault/medha/byurl/project.md"
# A project whose clone is not on this machine.
sed -e 's/^title: fresh/title: gone/' -e 's/^project: fresh/project: gone/' \
  -e "s|^repo: .*|repo: $tmp/nowhere|" "$fresh" > "$tmp/vault/medha/gone/project.md"

# A queue line is `[<class> · ]<project> <slug> <verdict>`: find the slug wherever it is.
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

# What closing costs is what undoing it would cost, so the queue says which kind each
# task is: already on main, documentation and tests only, or work that needs eyes.
paper="$tmp/repos/paper"
mkdir -p "$paper/docs" "$tmp/vault/medha/paper"
git -C "$paper" init -q
printf 'one\n' > "$paper/a.txt"
printf 'guide\n' > "$paper/docs/guide.md"
git -C "$paper" add -A && commit "$paper" base
paper_base="$(git -C "$paper" rev-parse --short HEAD)"
git -C "$paper" update-ref refs/remotes/origin/main HEAD
git -C "$paper" checkout -q -b docs/more
mkdir -p "$paper/tests"
printf 'guide, longer\n' > "$paper/docs/guide.md"
printf 'true\n' > "$paper/tests/a-test.sh"
printf 'notes\n' > "$paper/CHANGELOG.md"
printf 'readme\n' > "$paper/README.md"
git -C "$paper" add -A && commit "$paper" "docs and tests"
paper_head="$(git -C "$paper" rev-parse --short HEAD)"

docs="$tmp/vault/medha/paper/project.md"
cat > "$docs" <<EOF
---
title: paper
project: paper
status: active
repo: $paper
---

# paper

- [ ] #task owner::agent status::review priority::low type::chore slug::aa-nosha
  **Title:** a pass nobody tied to a commit
  **Run:** verified 2026-12-07 08:00 · outcome passed
  **Trace:** branch docs/more
- [ ] #task owner::agent status::review priority::low type::chore slug::bb-docs
  **Title:** docs and tests only
  **Trace:** branch docs/more
- [ ] #task owner::agent status::review priority::low type::chore slug::cc-landed
  **Title:** verified and merged
  **Run:** verified 2026-12-07 08:00 · outcome passed · sha:$paper_base
  **Trace:** branch main
- [ ] #task owner::agent status::review priority::low type::chore slug::dd-bytrace
  **Title:** merged, known only by its trace
  **Trace:** commit $paper_base · PR #7
- [ ] #task owner::agent status::review priority::low type::chore slug::ee-unmerged
  **Title:** not on main
  **Trace:** commit $paper_head
- [ ] #task owner::agent status::review priority::low type::chore slug::ff-failed-on-main
  **Title:** on main and red
  **Run:** verified 2026-12-07 08:00 · outcome failed · sha:$paper_base
  **Trace:** commit $paper_base
- [ ] #task owner::agent status::review priority::low type::chore slug::gg-no-trace
  **Title:** nothing to close on
- [ ] #task owner::agent status::review priority::low type::chore slug::zz-failed
  **Title:** red on the head
  **Run:** verified 2026-12-07 08:00 · outcome failed · sha:$paper_head
  **Trace:** commit $paper_head
EOF
printf 'written-by: me\ncommand: true\n' > "$tmp/vault/medha/paper/verify.md"
bash "$MEDHA_SCRIPTS/medha-verify.sh" "$docs" bb-docs >/dev/null 2>&1

classes="$(for t in aa-nosha bb-docs cc-landed dd-bytrace ee-unmerged ff-failed-on-main zz-failed; do printf '%s=%s ' "$t" "$(class_of paper "$t")"; done)"
[ "$classes" = "aa-nosha=inspect bb-docs=reversible cc-landed=merged dd-bytrace=merged ee-unmerged=inspect ff-failed-on-main=inspect zz-failed=inspect " ] \
  && ok "each task is classed merged, reversible or inspect" || bad "unexpected classes: $classes"
[ "$(class_of paper zz-failed)" = "inspect" ] && [ "$(class_of paper ff-failed-on-main)" = "inspect" ] \
  && ok "a failed verdict is never reversible, nor merged" || bad "a failure was given a cheap class: $classes"
[ "$(class_of gone landed)" = "none" ] \
  && ok "without the repository no class is printed" || bad "a class was invented: $(review gone 2>&1)"
order="$(slugs_of paper)"
[ "$order" = "ff-failed-on-main,zz-failed,dd-bytrace,ee-unmerged,gg-no-trace,cc-landed,bb-docs,aa-nosha" ] \
  && ok "urgency first, then merged, reversible, inspect" || bad "unexpected order: $order"

# --accept-merged closes what main already holds and nothing else, and only when told to.
cp "$docs" "$tmp/paper-before.md"
out="$(review --accept-merged paper 2>&1)"; rc=$?
if [ "$rc" = 0 ] && cmp -s "$docs" "$tmp/paper-before.md" \
  && printf '%s\n' "$out" | grep -q "cc-landed" && printf '%s\n' "$out" | grep -q "dd-bytrace" \
  && ! printf '%s\n' "$out" | grep -qE "ee-unmerged|ff-failed-on-main|bb-docs"; then
  ok "--accept-merged without --yes prints the plan and writes nothing"
else
  bad "the plan is wrong or something was written (rc=$rc): $out"
fi
out="$(review --accept-merged paper --yes --dry-run 2>&1)"; rc=$?
[ "$rc" = 0 ] && cmp -s "$docs" "$tmp/paper-before.md" \
  && ok "--dry-run writes nothing even with --yes" || bad "--dry-run wrote (rc=$rc): $out"
out="$(review --accept-merged paper --yes --lesson "$lesson" 2>&1)"; rc=$?
[ "$rc" = 0 ] && grep -q "^- \[x\] #task .*status::done .*slug::cc-landed" "$docs" \
  && grep -q "^- \[x\] #task .*status::done .*slug::dd-bytrace" "$docs" \
  && ok "--accept-merged --yes closes the merged tasks" || bad "merged tasks not closed (rc=$rc): $out"
grep -q "status::review .*slug::ee-unmerged" "$docs" && grep -q "status::review .*slug::ff-failed-on-main" "$docs" \
  && [ "$(grep -c 'status::review' "$docs")" = 6 ] \
  && ok "an unmerged commit is never accepted by --accept-merged, nor a failed one" \
  || bad "--accept-merged closed something it could not prove: $(grep -c 'status::review' "$docs") left in review"
out="$(review --accept-merged paper --yes 2>&1)"; rc=$?
[ "$rc" = 1 ] && ok "with nothing merged left there is nothing to do" || bad "expected 1, got $rc: $out"
out="$(review --accept-merged gone --yes 2>&1)"; rc=$?
[ "$rc" = 1 ] && grep -q "status::review .*slug::landed" "$tmp/vault/medha/gone/project.md" \
  && ok "without the repository nothing can be proven merged" || bad "expected 1 with no clone, got $rc: $out"

# Several slugs: one lock, one rewrite, and a second run that changes nothing.
log_lines() { cat "$tmp"/vault/medha/paper/logs/*.md 2>/dev/null | grep -c " · done · $1\$"; }
out="$(MEDHA_LOCK_DEBUG=1 review --accept paper bb-docs aa-nosha --lesson "$lesson" 2>&1)"; rc=$?
[ "$rc" = 0 ] && grep -q "status::done .*slug::bb-docs" "$docs" && grep -q "status::done .*slug::aa-nosha" "$docs" \
  && ok "two slugs are closed by one call" || bad "batch accept failed (rc=$rc): $out"
[ "$(printf '%s\n' "$out" | grep -c 'acquired ')" = 1 ] \
  && ok "the batch takes the vault lock once" || bad "expected one lock acquisition: $out"
[ "$(log_lines bb-docs)" = 1 ] && [ "$(log_lines aa-nosha)" = 1 ] && [ "$(log_lines cc-landed)" = 1 ] \
  && ok "each close is logged once" || bad "log lines: bb-docs=$(log_lines bb-docs) aa-nosha=$(log_lines aa-nosha) cc-landed=$(log_lines cc-landed)"
[ "$(grep -cE '`(bb-docs|aa-nosha)` · Read the evidence' "$tmp/vault/medha/paper/notes/lessons.md")" = 2 ] \
  && ok "a batch records one lesson block per task" || bad "the batch did not record one block per task"
cp "$docs" "$tmp/paper-closed.md"
out="$(review --accept paper bb-docs aa-nosha 2>&1)"; rc=$?
if [ "$rc" = 0 ] && cmp -s "$docs" "$tmp/paper-closed.md" && [ "$(log_lines bb-docs)" = 1 ] \
  && printf '%s\n' "$out" | grep -qx "bb-docs: already done" && printf '%s\n' "$out" | grep -qx "aa-nosha: already done"; then
  ok "a second run is idempotent: already done, no rewrite, no second log line"
else
  bad "the second run was not idempotent (rc=$rc, log=$(log_lines bb-docs)): $out"
fi

# One bad slug does not hold the good ones back, and it is named.
out="$(review --accept paper ee-unmerged gg-no-trace nope --lesson "$lesson" 2>&1)"; rc=$?
if [ "$rc" = 5 ] && grep -q "status::done .*slug::ee-unmerged" "$docs" \
  && grep -q "status::review .*slug::gg-no-trace" "$docs" \
  && printf '%s\n' "$out" | grep -q "gg-no-trace has no" && printf '%s\n' "$out" | grep -q "nope not found"; then
  ok "a partial failure closes the valid ones, names the others and exits with the highest code"
else
  bad "partial failure handled wrong (rc=$rc): $out"
fi

# How long a task has waited is derived from its Run line every time the queue is read.
mkdir -p "$tmp/vault/medha/aged" "$tmp/vault/medha/quiet" "$tmp/vault/medha/mix" "$tmp/vault/medha/many"
aged="$tmp/vault/medha/aged/project.md"
cat > "$aged" <<'EOF'
---
title: aged
project: aged
status: active
---

# aged

- [ ] #task owner::agent status::review priority::low type::chore slug::fresh-one
  **Title:** a day old
  **Run:** started 2026-12-09 09:00 · ended 2026-12-09 10:00 · repo acme/aged
  **Trace:** commit abc1234
- [ ] #task owner::agent status::review priority::low type::chore slug::aging-one
  **Title:** three days old
  **Run:** started 2026-12-01 09:00 · ended 2026-12-07 09:00 · repo acme/aged
  **Trace:** commit abc1234
- [ ] #task owner::agent status::review priority::low type::chore slug::stale-one
  **Title:** nine days old
  **Run:** started 2026-12-01 09:00 · ended 2026-12-01 10:00 · repo acme/aged
  **Trace:** commit abc1234
- [ ] #task owner::agent status::review priority::low type::chore slug::date-only
  **Title:** a date and nothing else
  **Run:** lilith · 2026-12-01 · checked by hand
  **Trace:** commit abc1234
- [ ] #task owner::agent status::review priority::low type::chore slug::no-date
  **Title:** no date at all
  **Run:** lilith · checked by hand
  **Trace:** commit abc1234
EOF
cp "$aged" "$tmp/aged-before.md"
tags_of() { MDN_NOW="2026-12-10 10:00" review aged 2>&1 | awk -v slug="$1" '$2 == slug { $1 = ""; $2 = ""; sub(/^ +/, ""); print; exit }'; }
[ "$(tags_of fresh-one)" = "no verdict" ] && ok "a task a day old carries no age tag" || bad "fresh-one: $(tags_of fresh-one)"
[ "$(tags_of aging-one)" = "no verdict [aging]" ] && ok "past 48 hours a task is [aging]" || bad "aging-one: $(tags_of aging-one)"
[ "$(tags_of stale-one)" = "no verdict [aging] [stale]" ] && ok "past 7 days it is [aging] [stale]" || bad "stale-one: $(tags_of stale-one)"
[ "$(tags_of date-only)" = "no verdict [aging] [stale]" ] && ok "without ended, the first date on the Run line counts" || bad "date-only: $(tags_of date-only)"
[ "$(tags_of no-date)" = "no verdict" ] && ok "an unknown age is not an old age" || bad "no-date: $(tags_of no-date)"
cmp -s "$aged" "$tmp/aged-before.md" && ok "the age is never written into the board" || bad "listing the queue changed the note"

# The digest: the same queue as a message, and silence when there is nothing to say.
cat > "$tmp/vault/medha/quiet/project.md" <<'EOF'
---
title: quiet
project: quiet
status: active
---

# quiet

- [ ] #task owner::agent status::backlog priority::low type::chore slug::later
  **Title:** later
EOF
out="$(review --digest quiet 2>&1)"; rc=$?
[ "$rc" = 1 ] && [ -z "$out" ] && ok "an empty queue prints nothing at all and exits 1" || bad "expected silence and 1, got $rc: $out"

cat > "$tmp/vault/medha/mix/project.md" <<EOF
---
title: mix
project: mix
status: active
repo: $paper
---

# mix

- [ ] #task owner::agent status::review priority::low type::chore slug::eyes-two
  **Title:** no run at all
  **Trace:** commit $paper_head
- [ ] #task owner::agent status::review priority::low type::chore slug::eyes-one
  **Title:** docs, verified on the head
  **Run:** started 2026-12-08 09:00 · ended 2026-12-08 10:00 · outcome passed · sha:$paper_head · diff:+12/-3,2f
  **Trace:** branch docs/more
- [ ] #task owner::agent status::review priority::low type::chore slug::main-one
  **Title:** merged long ago
  **Run:** started 2026-12-01 09:00 · ended 2026-12-01 10:00
  **Trace:** commit $paper_base
- [ ] #task owner::agent status::review priority::low type::chore slug::red-one
  **Title:** red since yesterday
  **Run:** verified 2026-12-09 10:00 · outcome failed
  **Trace:** commit $paper_head
- [ ] #task owner::agent status::review priority::low type::chore slug::old-one
  **Title:** nobody looked for nine days
  **Run:** started 2026-12-01 09:00 · ended 2026-12-01 10:00 · outcome passed
  **Trace:** branch docs/more
EOF
expected="mix: 5
1) failed/stale
   - old-one · 9d · [stale]
   - red-one · 1d · failed · sha $paper_head
2) already on main
   - main-one · 9d · merged · sha $paper_base
3) needs eyes
   - eyes-one · 2d · reversible · diff +12/-3,2f
   - eyes-two · unknown · inspect · sha $paper_head"
out="$(MDN_NOW="2026-12-10 10:00" review --digest mix 2>&1)"; rc=$?
[ "$rc" = 0 ] && [ "$out" = "$expected" ] \
  && ok "a mixed queue is grouped: failed/stale, already on main, needs eyes" \
  || bad "unexpected digest (rc=$rc): $out"

{
  printf -- '---\ntitle: many\nproject: many\nstatus: active\n---\n\n# many\n\n'
  for n in 01 02 03 04 05 06 07 08 09 10 11 12; do
    printf -- '- [ ] #task owner::agent status::review priority::low type::chore slug::task-%s\n' "$n"
    printf '  **Title:** task %s\n  **Trace:** commit abc1234\n' "$n"
  done
} > "$tmp/vault/medha/many/project.md"
out="$(review --digest many 2>&1)"; rc=$?
[ "$rc" = 0 ] && [ "$(printf '%s\n' "$out" | grep -c '^   - ')" = 10 ] \
  && [ "$(printf '%s\n' "$out" | tail -n 1)" = "+2 more" ] \
  && ok "the digest stops at ten tasks and says how many more" || bad "the cap is wrong (rc=$rc): $out"
out="$(review --digest 2>&1)"; rc=$?
[ "$rc" = 0 ] && printf '%s\n' "$out" | head -n 1 | grep -qE '^many: 12 · [a-z0-9-]+: [0-9]+( · [a-z0-9-]+: [0-9]+)*$' \
  && ! printf '%s' "$out" | grep -q "$(printf '\033')" \
  && [ "$(printf '%s\n' "$out" | grep -c '^   - ')" = 10 ] \
  && ok "the vault digest counts every project, largest first, without color" \
  || bad "unexpected vault digest (rc=$rc): $out"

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
out="$(bash "$MEDHA_SCRIPTS/medha-start.sh" "$atlas" comes-back --resume 2>&1)"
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
out="$(bash "$MEDHA_SCRIPTS/medha-lint.sh" "$two_runs" 2>&1)"; rc=$?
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
