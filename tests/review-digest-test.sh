#!/usr/bin/env bash
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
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

review() { bash "$MEDHA_SCRIPTS/medha-review.sh" "$@"; }
lesson="Read the evidence before closing."
commit() { git -C "$1" -c user.email=test@example.com -c user.name=test commit -qm "$2"; }
class_of() { review "$1" 2>&1 | awk -v slug="$2" '{ for (i = 1; i < NF; i++) if ($i == slug) { print ($2 == "·" ? $1 : "none"); exit } }'; }
slugs_of() { review "$1" 2>&1 | awk -v p="$1" '{ for (i = 1; i < NF; i++) if ($i == p) { print $(i + 1); break } }' | paste -sd, -; }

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
  **Run:** outcome passed
  **Trace:** commit $paper_base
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
order="$(slugs_of paper)"
[ "$order" = "ff-failed-on-main,zz-failed,ee-unmerged,gg-no-trace,cc-landed,dd-bytrace,bb-docs,aa-nosha" ] \
  && ok "urgency first, then merged, reversible, inspect" || bad "unexpected order: $order"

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

out="$(review --accept paper ee-unmerged gg-no-trace nope --lesson "$lesson" 2>&1)"; rc=$?
if [ "$rc" = 5 ] && grep -q "status::done .*slug::ee-unmerged" "$docs" \
  && grep -q "status::review .*slug::gg-no-trace" "$docs" \
  && printf '%s\n' "$out" | grep -q "gg-no-trace has no" && printf '%s\n' "$out" | grep -q "nope not found"; then
  ok "a partial failure closes the valid ones, names the others and exits with the highest code"
else
  bad "partial failure handled wrong (rc=$rc): $out"
fi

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
  **Run:** started 2026-12-01 09:00 · ended 2026-12-01 10:00 · outcome passed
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


if [ "$fails" -gt 0 ]; then
  echo "$fails check(s) failed"
  exit 1
fi
echo "review-digest-test.sh passes"
