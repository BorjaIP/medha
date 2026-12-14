#!/usr/bin/env bash
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/tests/shims}"
mig="$MEDHA_SCRIPTS/medha-migrate.sh"
fx="$root/tests/fixtures/old-project"
golden="$root/tests/fixtures/old-project.expected.md"
tmp="$(mktemp -d)"
export XDG_STATE_HOME="$tmp/state"
export MDN_NOW="2026-12-08 11:20"
trap 'rm -rf "$tmp"' EXIT
fail=0

pass() { printf 'ok   %s\n' "$1"; }
bad()  { printf 'FAIL %s\n' "$1"; fail=$((fail + 1)); }
check() { if [ "$2" = 0 ]; then pass "$1"; else bad "$1"; fi; }
sum() { (cd "$1" && find . -type f | LC_ALL=C sort | xargs -d '\n' sha256sum | sha256sum); }

before="$(sum "$fx")"

dest="$tmp/dry/proj"
out="$(bash "$mig" "$fx" --dest "$dest" --repo /home/user/sample 2>&1)"; rc=$?
check "dry-run exits 0" "$rc"
diff -u "$golden" "$dest/project.md" >"$tmp/diff.txt" 2>&1
check "dry-run project.md matches golden" "$?"
printf '%s\n' "$out" | grep -q "verify.md has a command: and no written-by: or approved-sha256:; medha acceptance proj --approve"
check "report names the old verify.md and its approval command" "$?"
cmp -s "$fx/verify.md" "$dest/verify.md"; check "verify.md copied byte-for-byte" "$?"
! grep -qE '^(written-by|approved-by|approved-sha256):' "$dest/verify.md"
check "migrate writes no approval lines into verify.md" "$?"
[ "$(sum "$fx")" = "$before" ]; check "dry-run leaves source untouched (checksum)" "$?"
bash "$MEDHA_SCRIPTS/medha-lint.sh" "$dest/project.md" >/dev/null 2>&1
check "migrated project.md passes lint" "$?"
printf '%s\n' "$out" | grep -q 'Tasks converted: 6'; check "report counts tasks" "$?"
printf '%s\n' "$out" | grep -q 'fix-login-redirect-2'; check "report lists collision slug" "$?"
printf '%s\n' "$out" | grep -q 'planning -> backlog'; check "report lists status change" "$?"
grep -q 'slug::fix-login-redirect-2$' "$dest/project.md"; check "collision slug gets -2 suffix" "$?"
! grep -q 'status::planning' "$dest/project.md"; check "planning mapped to backlog" "$?"
grep -q 'was in planning before migration' "$dest/project.md"; check "planning task noted" "$?"
! grep -qE 'Artifact:|Task note:|## Plans|## Sources' "$dest/project.md"; check "legacy fields and sections dropped" "$?"
! grep -q '^created:' "$dest/project.md"; check "created dropped" "$?"
al="$dest/archive-legacy"
[ -f "$al/plans/old-plan.md" ] && [ -f "$al/tasks/integrate-memory.md" ] \
  && [ -f "$al/tasks-history.md" ] && [ -f "$al/project.legacy.md" ]
check "legacy files archived" "$?"
[ -z "$(ls -A "$dest/plans")$(ls -A "$dest/tasks")" ]; check "old plans/ and tasks/ emptied" "$?"
grep -q 'Sources' "$al/project.legacy.md"; check "project.legacy.md is the old project.md" "$?"

mkdir -p "$tmp/full"; echo keep > "$tmp/full/x"
bash "$mig" "$fx" --dest "$tmp/full" >/dev/null 2>&1; rc=$?
[ "$rc" -ne 0 ] && [ "$(ls -A "$tmp/full")" = "x" ]; check "non-empty --dest refused" "$?"

out="$(bash "$mig" "$dest" --dest "$tmp/dry2/proj" 2>&1)"; rc=$?
[ "$rc" -eq 0 ] && printf '%s\n' "$out" | grep -q 'nothing to migrate' && [ ! -e "$tmp/dry2" ]
check "already migrated: nothing to migrate" "$?"

mkdir -p "$tmp/ph"; cp -a "$fx/." "$tmp/ph/"
sed -i 's/^> Sample project used.*/> TODO: add a one-line description of this project./' "$tmp/ph/project.md"
out="$(bash "$mig" "$tmp/ph" --dest "$tmp/ph-out/proj" 2>&1)"; rc=$?
[ "$rc" -eq 0 ] && grep -q '^> TODO:' "$tmp/ph-out/proj/project.md" && printf '%s\n' "$out" | grep -qi 'warning.*description'
check "placeholder description warns" "$?"

repo="$tmp/repo"; mkdir -p "$repo/vault"
git -C "$repo" init -q; git -C "$repo" config user.email t@example.com; git -C "$repo" config user.name t
cp -a "$fx" "$repo/vault/proj"
git -C "$repo" add -A; git -C "$repo" commit -qm init
bash "$mig" "$repo/vault/proj" --apply --repo /home/user/sample >"$tmp/apply.out" 2>&1; rc=$?
check "--apply exits 0" "$rc"
printf '%s\n' "$(cat "$tmp/apply.out")" | grep -q "medha acceptance proj --approve"
check "--apply names the approval command for the old verify.md" "$?"
cmp -s "$fx/verify.md" "$repo/vault/proj/verify.md"; check "--apply leaves verify.md bytes untouched" "$?"
! grep -qE '^(written-by|approved-by|approved-sha256):' "$repo/vault/proj/verify.md"
check "--apply writes no approval lines into verify.md" "$?"
diff -q "$golden" "$repo/vault/proj/project.md" >/dev/null; check "--apply writes expected project.md" "$?"
[ -f "$repo/vault/proj/archive-legacy/project.legacy.md" ] && [ ! -e "$repo/vault/proj/plans/old-plan.md" ]
check "--apply archives legacy files" "$?"
out="$(bash "$mig" "$repo/vault/proj" --apply 2>&1)"; rc=$?
[ "$rc" -eq 0 ] && printf '%s\n' "$out" | grep -q 'nothing to migrate'; check "second --apply is idempotent" "$?"

rm -rf "$repo"; mkdir -p "$repo/vault"
git -C "$repo" init -q; git -C "$repo" config user.email t@example.com; git -C "$repo" config user.name t
cp -a "$fx" "$repo/vault/proj"
git -C "$repo" add -A; git -C "$repo" commit -qm init
echo dirty >> "$repo/vault/proj/project.md"
b2="$(sum "$repo/vault/proj")"
bash "$mig" "$repo/vault/proj" --apply >/dev/null 2>&1; rc=$?
[ "$rc" -ne 0 ] && [ "$(sum "$repo/vault/proj")" = "$b2" ]; check "--apply refuses a dirty tree" "$?"

rm -rf "$repo"; mkdir -p "$repo/vault"
git -C "$repo" init -q; git -C "$repo" config user.email t@example.com; git -C "$repo" config user.name t
echo "vault/" > "$repo/.gitignore"
git -C "$repo" add -A; git -C "$repo" commit -qm init
cp -a "$fx" "$repo/vault/proj"
b3="$(sum "$repo/vault/proj")"
out="$(bash "$mig" "$repo/vault/proj" --apply 2>&1)"; rc=$?
[ "$rc" -ne 0 ] && [ "$(sum "$repo/vault/proj")" = "$b3" ]; check "--apply refuses a git-ignored dir and changes nothing" "$?"
printf '%s\n' "$out" | grep -q -- '--force-ignored' && printf '%s\n' "$out" | grep -qi 'tarball'
check "refusal names --force-ignored and recommends a tarball" "$?"
bash "$mig" "$repo/vault/proj" --dest "$tmp/ign-dry/proj" >/dev/null 2>&1; rc=$?
check "dry-run on a git-ignored dir still works" "$rc"
bash "$mig" "$repo/vault/proj" --apply --force-ignored >/dev/null 2>&1; rc=$?
check "--apply --force-ignored proceeds" "$rc"
[ -f "$repo/vault/proj/archive-legacy/project.legacy.md" ]; check "--force-ignored applied the migration" "$?"

bash "$mig" "$fx" >/dev/null 2>&1; rc=$?
[ "$rc" -ne 0 ]; check "no mode given is an error" "$?"
[ "$(sum "$fx")" = "$before" ]; check "fixture unchanged at the end" "$?"

if [ "$fail" -eq 0 ]; then echo "all migrate tests passed"; else echo "$fail migrate test(s) failed"; exit 1; fi
