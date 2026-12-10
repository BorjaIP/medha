#!/usr/bin/env bash
# The verification runner: the acceptance command comes from the file a person wrote, a pass
# stamps `outcome passed` where the dependency rule already looks for it, a failure stamps
# `outcome failed` and exits non-zero rather than letting the task look finished.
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

# No verify.md: the whole point is that the caller cannot choose the command.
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
[ -s "$tmp/vault/medha/atlas/.verify/wire-it.log" ] || : # true prints nothing; the file exists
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

# The command is data, so an argument cannot smuggle another one in.
out="$(bash "$MEDHA_SCRIPTS/medha-verify.sh" "$note" wire-it -- true 2>&1)"; rc=$?
[ "$rc" = 2 ] && ok "an extra argument is refused" || bad "expected 2 for an extra argument, got $rc: $out"

# Writing the ledger from two verifications at once must not interleave.
printf 'written-by: me\ncommand: sleep 1 && true\n' > "$verify"
( bash "$MEDHA_SCRIPTS/medha-verify.sh" "$note" wire-it >/dev/null 2>&1 ) &
( bash "$MEDHA_SCRIPTS/medha-verify.sh" "$note" wire-it >/dev/null 2>&1 ) &
wait
[ "$(grep -c 'outcome passed' "$note")" = 1 ] && ok "two verifications leave one verdict" \
  || bad "two verifications produced $(grep -c 'outcome passed' "$note") verdicts"

# What the whole thing is for: a review task with a passing verdict settles the graph,
# and one without it is the reason a night stops after the first wave.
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


# The boundary: a pass that also rewrote something it was not allowed to touch is not
# a pass. This is the guard that stops an agent from editing the tests that grade it.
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


# A trace that cites a harvested transcript is testimony dressed as evidence: refuse it.
cat >> "$note" <<EOF

- [ ] #task owner::agent status::in-progress priority::high type::feature slug::from-a-transcript
  **Title:** from a transcript
  **Trace:** [2026-12-07-m1](pkm/private/sessions/hermes/2026-12-07-m1.md) · says it passed
EOF
printf 'written-by: me\ncommand: true\n' > "$verify"
out="$(run from-a-transcript 2>&1)"; rc=$?
[ "$rc" = 7 ] && printf '%s' "$out" | grep -q "testimony, not evidence" \
  && ok "a trace into sessions/ is refused (rc=7)" || bad "a transcript trace was verified (rc=$rc): $out"
# The receipt names the code that was judged: the commit and the size of the change
# against origin/main. A verdict with no commit beside it cannot be told apart from a
# verdict on an earlier state of the branch.
commit() { git -C "$1" -c user.email=test@example.com -c user.name=test commit -qm "$2"; }
work="$tmp/work"
mkdir -p "$work"
git -C "$work" init -q
printf 'one\n' > "$work/a.txt"
git -C "$work" add -A && commit "$work" base
git -C "$work" update-ref refs/remotes/origin/main HEAD
git -C "$work" checkout -q -b feat/stamp
printf 'one\ntwo\n' > "$work/a.txt"
printf 'x\ny\n' > "$work/b.txt"
git -C "$work" add -A && commit "$work" change

stamp="$tmp/vault/medha/stamp"
mkdir -p "$stamp"
cat > "$stamp/project.md" <<EOF
---
title: stamp
project: stamp
status: active
repo: $work
---

# stamp

- [ ] #task owner::agent status::in-progress priority::high type::feature slug::judged
  **Title:** judged
  **Run:** started 2026-12-07 09:00 · repo acme/work
EOF
printf 'written-by: me\ncommand: true\n' > "$stamp/verify.md"
run_line() { grep 'Run:' "$1"; }

head_sha="$(git -C "$work" rev-parse --short HEAD)"
out="$(bash "$MEDHA_SCRIPTS/medha-verify.sh" "$stamp/project.md" judged 2>&1)"; rc=$?
[ "$rc" = 0 ] && run_line "$stamp/project.md" | grep -qE "outcome passed · sha:$head_sha · diff:\+3/-0,2f( · confidence [0-9]+)?\$" \
  && ok "the receipt carries sha: and diff: beside the outcome" \
  || bad "no sha/diff in the receipt (rc=$rc): $(run_line "$stamp/project.md")"
run_line "$stamp/project.md" | grep -q "^  \*\*Run:\*\* started 2026-12-07 09:00 · repo acme/work · outcome passed" \
  && ok "the rest of the Run line is kept" || bad "the Run line lost its body: $(run_line "$stamp/project.md")"

# A second verification replaces the tokens: three shas on one line would say nothing.
printf 'one\ntwo\nthree\n' > "$work/a.txt"
git -C "$work" add -A && commit "$work" more
new_sha="$(git -C "$work" rev-parse --short HEAD)"
out="$(bash "$MEDHA_SCRIPTS/medha-verify.sh" "$stamp/project.md" judged 2>&1)"; rc=$?
line="$(run_line "$stamp/project.md")"
if [ "$rc" = 0 ] && [ "$(printf '%s\n' "$line" | grep -o 'sha:' | wc -l)" = 1 ] \
  && [ "$(printf '%s\n' "$line" | grep -o 'diff:' | wc -l)" = 1 ] \
  && printf '%s\n' "$line" | grep -qE "sha:$new_sha · diff:\+4/-0,2f( · confidence [0-9]+)?\$"; then
  ok "verifying again replaces sha: and diff: instead of adding them"
else
  bad "the receipt accumulated (rc=$rc): $line"
fi

# Uncommitted changes were part of what the command saw; the receipt says so.
printf 'scratch\n' >> "$work/b.txt"
out="$(bash "$MEDHA_SCRIPTS/medha-verify.sh" "$stamp/project.md" judged 2>&1)"; rc=$?
run_line "$stamp/project.md" | grep -qE "diff:\+4/-0,2f\+dirty( · confidence [0-9]+)?\$" \
  && ok "a dirty working tree is marked +dirty" || bad "dirty tree not marked: $(run_line "$stamp/project.md")"
git -C "$work" checkout -q -- b.txt

# No origin/main to compare with: the last commit is the change.
git -C "$work" update-ref -d refs/remotes/origin/main
out="$(bash "$MEDHA_SCRIPTS/medha-verify.sh" "$stamp/project.md" judged 2>&1)"; rc=$?
run_line "$stamp/project.md" | grep -qE "sha:$new_sha · diff:\+1/-0,1f( · confidence [0-9]+)?\$" \
  && ok "without origin/main the diff falls back to HEAD~1" \
  || bad "no fallback diff: $(run_line "$stamp/project.md")"

# Outside git there is no commit to name. That is said, and it never costs the verdict.
plain="$tmp/vault/medha/plain"
mkdir -p "$plain"
cat > "$plain/project.md" <<'EOF'
---
title: plain
project: plain
status: active
---

# plain

- [ ] #task owner::agent status::in-progress priority::high type::chore slug::no-repo
  **Title:** no repo
EOF
printf 'written-by: me\ncommand: true\n' > "$plain/verify.md"
out="$(bash "$MEDHA_SCRIPTS/medha-verify.sh" "$plain/project.md" no-repo 2>&1)"; rc=$?
if [ "$rc" = 0 ] && run_line "$plain/project.md" | grep -qE "outcome passed · sha:none( · confidence [0-9]+)?\$" \
  && ! grep -q 'diff:' "$plain/project.md"; then
  ok "outside a git repository the receipt says sha:none and the pass still exits 0"
else
  bad "non-git receipt wrong (rc=$rc): $(run_line "$plain/project.md")"
fi
case "$out" in
  *"sha:none"*) ok "the missing repository is said on stderr" ;;
  *) bad "nothing explains sha:none: $out" ;;
esac
printf 'written-by: me\ncommand: false\n' > "$plain/verify.md"
out="$(bash "$MEDHA_SCRIPTS/medha-verify.sh" "$plain/project.md" no-repo 2>&1)"; rc=$?
[ "$rc" = 5 ] && run_line "$plain/project.md" | grep -qE "outcome failed · sha:none( · confidence [0-9]+)?\$" \
  && ok "outside a git repository a failure still exits 5" \
  || bad "non-git failure wrong (rc=$rc): $(run_line "$plain/project.md")"

# A fresh project must not look verified: init writes verify.md with the command
# commented out, and the runner refuses a file that names no command.
fresh="$tmp/vault/medha/fresh"
out="$(bash "$MEDHA_SCRIPTS/medha-init.sh" "$fresh" 2>&1)"; rc=$?
expected="# medha/fresh/verify.md
# The acceptance command for this project. Uncomment and edit; the agent cannot pass one in.
# written-by: me
# command: bash tests/run.sh"
[ "$rc" = 0 ] && [ "$(cat "$fresh/verify.md" 2>/dev/null)" = "$expected" ] \
  && ok "init writes verify.md with the command commented out" \
  || bad "init did not write the template (rc=$rc): $(cat "$fresh/verify.md" 2>&1)"
cat > "$fresh/project.md" <<'EOF'
---
title: fresh
project: fresh
status: active
---

# fresh

- [ ] #task owner::agent status::in-progress priority::high type::chore slug::first
  **Title:** first
EOF
out="$(bash "$MEDHA_SCRIPTS/medha-verify.sh" "$fresh/project.md" first 2>&1)"; rc=$?
[ "$rc" = 2 ] && ! grep -q 'outcome' "$fresh/project.md" \
  && ok "the commented template verifies nothing" || bad "the template ran something (rc=$rc): $out"
printf 'written-by: me\ncommand: make check\n' > "$fresh/verify.md"
bash "$MEDHA_SCRIPTS/medha-init.sh" "$fresh" >/dev/null 2>&1
[ "$(cat "$fresh/verify.md")" = "written-by: me
command: make check" ] \
  && ok "init never rewrites a verify.md a person wrote" || bad "init overwrote verify.md"

# Lint says, without failing, when review has nothing to stand on: no verify.md for
# the project, or a Trace that names nothing a person can check. Only where it could
# be checked: a board whose repository is not on this machine is left alone.
lintp="$tmp/vault/medha/lintp"
mkdir -p "$lintp/notes"
cat > "$lintp/project.md" <<EOF
---
title: lintp
project: lintp
status: active
repo: $work
---

# lintp

- [ ] #task owner::agent status::review priority::high type::feature slug::by-sha
  **Title:** by sha
  **Baseline:** waived · fixture · 2026-12-08 11:20
  **Trace:** commit abc1234
- [ ] #task owner::agent status::review priority::high type::feature slug::by-pr
  **Title:** by pr
  **Baseline:** waived · fixture · 2026-12-08 11:20
  **Trace:** PR #32
- [ ] #task owner::agent status::review priority::high type::feature slug::by-url
  **Title:** by url
  **Baseline:** waived · fixture · 2026-12-08 11:20
  **Trace:** https://example.com/acme/work/pull/7
- [ ] #task owner::agent status::review priority::high type::feature slug::by-log
  **Title:** by log
  **Baseline:** waived · fixture · 2026-12-08 11:20
  **Trace:** .verify/by-log.log
EOF
out="$(bash "$MEDHA_SCRIPTS/medha-lint.sh" "$lintp/project.md" 2>&1)"; rc=$?
[ "$rc" = 0 ] && [ "$(printf '%s\n' "$out" | grep -c 'warning:')" = 1 ] \
  && printf '%s\n' "$out" | grep -q 'project.md:0: warning: project has 4 task(s) in review and no verify.md' \
  && ok "lint warns once about review without verify.md, and exits 0" \
  || bad "expected the verify.md warning alone (rc=$rc): $out"
printf 'command: true\n' > "$lintp/verify.md"
out="$(bash "$MEDHA_SCRIPTS/medha-lint.sh" "$lintp/project.md" 2>&1)"; rc=$?
[ "$rc" = 0 ] && [ -z "$out" ] \
  && ok "with verify.md and checkable traces lint is silent" || bad "lint is not silent (rc=$rc): $out"
cat >> "$lintp/project.md" <<'EOF'
- [ ] #task owner::agent status::review priority::low type::chore slug::by-word
  **Title:** by word
  **Baseline:** waived · fixture · 2026-12-08 11:20
  **Trace:** the tests pass on my machine
EOF
out="$(bash "$MEDHA_SCRIPTS/medha-lint.sh" "$lintp/project.md" 2>&1)"; rc=$?
[ "$rc" = 0 ] && [ "$(printf '%s\n' "$out" | grep -c 'warning:')" = 1 ] \
  && printf '%s\n' "$out" | grep -qE 'project\.md:[0-9]+: warning: status review has a \*\*Trace:\*\* with no verifiable identifier' \
  && ok "lint warns about a Trace that names nothing checkable, and exits 0" \
  || bad "expected the Trace warning alone (rc=$rc): $out"
rm -f "$lintp/verify.md"
sed -i.bak "s|^repo: .*|repo: $tmp/nowhere|" "$lintp/project.md" && rm -f "$lintp/project.md.bak"
out="$(bash "$MEDHA_SCRIPTS/medha-lint.sh" "$lintp/project.md" 2>&1)"; rc=$?
[ "$rc" = 0 ] && [ -z "$out" ] \
  && ok "a board whose repository is not here gets neither warning" || bad "lint judged a missing clone (rc=$rc): $out"

if [ "$fails" -gt 0 ]; then
  echo "$fails check(s) failed"
  exit 1
fi
echo "verify-test.sh passes"
