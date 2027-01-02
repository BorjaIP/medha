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

cat >> "$note" <<EOF

- [ ] #task owner::agent status::in-progress priority::high type::feature slug::from-a-transcript
  **Title:** from a transcript
  **Trace:** [2026-12-07-m1](pkm/private/sessions/hermes/2026-12-07-m1.md) · says it passed
EOF
printf 'written-by: me\ncommand: true\n' > "$verify"
out="$(run from-a-transcript 2>&1)"; rc=$?
[ "$rc" = 7 ] && printf '%s' "$out" | grep -q "testimony, not evidence" \
  && ok "a trace into sessions/ is refused (rc=7)" || bad "a transcript trace was verified (rc=$rc): $out"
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
[ "$rc" = 0 ] && run_line "$stamp/project.md" | grep -qE "outcome passed · sha:$head_sha · diff:\+3/-0,2f( · confidence [0-9]+)?( · checks:[0-9]+/[0-9]+)?\$" \
  && ok "the receipt carries sha: and diff: beside the outcome" \
  || bad "no sha/diff in the receipt (rc=$rc): $(run_line "$stamp/project.md")"
run_line "$stamp/project.md" | grep -qE "^  \*\*Run:\*\* started 2026-12-07 09:00 · ended [0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2} · repo acme/work · outcome passed" \
  && ok "the rest of the Run line is kept, and the end is recorded after the start" || bad "the Run line lost its body: $(run_line "$stamp/project.md")"

printf 'one\ntwo\nthree\n' > "$work/a.txt"
git -C "$work" add -A && commit "$work" more
new_sha="$(git -C "$work" rev-parse --short HEAD)"
out="$(bash "$MEDHA_SCRIPTS/medha-verify.sh" "$stamp/project.md" judged 2>&1)"; rc=$?
line="$(run_line "$stamp/project.md")"
if [ "$rc" = 0 ] && [ "$(printf '%s\n' "$line" | grep -o 'sha:' | wc -l)" = 1 ] \
  && [ "$(printf '%s\n' "$line" | grep -o 'diff:' | wc -l)" = 1 ] \
  && [ "$(printf '%s\n' "$line" | grep -o 'ended ' | wc -l)" = 1 ] \
  && printf '%s\n' "$line" | grep -qE "sha:$new_sha · diff:\+4/-0,2f( · confidence [0-9]+)?( · checks:[0-9]+/[0-9]+)?\$"; then
  ok "verifying again replaces sha:, diff: and the end instead of adding them"
else
  bad "the receipt accumulated (rc=$rc): $line"
fi

printf 'scratch\n' >> "$work/b.txt"
out="$(bash "$MEDHA_SCRIPTS/medha-verify.sh" "$stamp/project.md" judged 2>&1)"; rc=$?
run_line "$stamp/project.md" | grep -qE "diff:\+4/-0,2f\+dirty( · confidence [0-9]+)?( · checks:[0-9]+/[0-9]+)?\$" \
  && ok "a dirty working tree is marked +dirty" || bad "dirty tree not marked: $(run_line "$stamp/project.md")"
git -C "$work" checkout -q -- b.txt

git -C "$work" update-ref -d refs/remotes/origin/main
out="$(bash "$MEDHA_SCRIPTS/medha-verify.sh" "$stamp/project.md" judged 2>&1)"; rc=$?
run_line "$stamp/project.md" | grep -qE "sha:$new_sha · diff:\+1/-0,1f( · confidence [0-9]+)?( · checks:[0-9]+/[0-9]+)?\$" \
  && ok "without origin/main the diff falls back to HEAD~1" \
  || bad "no fallback diff: $(run_line "$stamp/project.md")"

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
if [ "$rc" = 0 ] && run_line "$plain/project.md" | grep -qE "outcome passed · sha:none( · confidence [0-9]+)?( · checks:[0-9]+/[0-9]+)?\$" \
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
[ "$rc" = 5 ] && run_line "$plain/project.md" | grep -qE "outcome failed · sha:none( · confidence [0-9]+)?( · checks:[0-9]+/[0-9]+)?\$" \
  && ok "outside a git repository a failure still exits 5" \
  || bad "non-git failure wrong (rc=$rc): $(run_line "$plain/project.md")"

fresh="$tmp/vault/medha/fresh"
out="$(bash "$MEDHA_SCRIPTS/medha-init.sh" "$fresh" 2>&1)"; rc=$?
expected="$(printf "%s\n" \
  "# medha/fresh/verify.md" \
  "# The acceptance command for this project. Uncomment and edit; the agent cannot pass one in." \
  "# written-by: me" \
  "# command: bash tests/run.sh")"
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

lintp="$tmp/vault/medha/lintp"
mkdir -p "$lintp/notes"
printf -- '- 2026-12-01 · a receipt that says failed and nobody re-reads the diff\n- 2026-12-01 · a board of tasks nobody dares to delete\n- 2026-12-01 · a release note for a feature nobody uses\n' > "$lintp/notes/anti-vision.md"
cp "$root/tests/fixtures/with-notes/notes/taste.md" "$lintp/notes/taste.md"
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
printf 'command: true\nsource: person\napproved-by: me · 2026-12-09 10:00 · tty\napproved-sha256: 85340805049696bbcf4dd2eb971af829228e761d8b8db493d831f1d297395f1f\n' > "$lintp/verify.md"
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
echo "verify-receipt-test.sh passes"
