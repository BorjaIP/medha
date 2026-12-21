#!/usr/bin/env bash
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
loop="$root/integrations/night/run.sh"
fail=0
pass() { printf 'ok   %s\n' "$1"; }
bad()  { printf 'FAIL %s\n' "$1"; fail=$((fail + 1)); }

tmp="$(mktemp -d)"
trap '[ "${KEEP:-0}" = 1 ] || rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin" "$tmp/repo" "$tmp/vault/medha/atlas"

. "$root/tests/night-loop-stubs.sh"

git -C "$tmp/repo" init -q -b main
git -C "$tmp/repo" config user.name t
git -C "$tmp/repo" config user.email t@t
mkdir -p "$tmp/repo/tests"
printf '#!/usr/bin/env bash\necho "all tests passed"\n' > "$tmp/repo/tests/run.sh"
printf 'x\n' > "$tmp/repo/README.md"
git -C "$tmp/repo" add -A
git -C "$tmp/repo" -c user.name=t -c user.email=t@t commit -qm "base"
git init -q --bare "$tmp/origin.git"
git -C "$tmp/repo" remote add origin "$tmp/origin.git"
git -C "$tmp/repo" push -q origin main

night() {
  rm -f "$tmp/gh-called" "$tmp/pr-args" "$tmp/pr-rendered"
  : > "$tmp/gh-called"
  printf '%s\n' "$2" > "$tmp/queue.txt"
  STUB_DIR="$tmp" PATH="$tmp/bin:$PATH" ORDER=claude \
    MEDHA="$tmp/bin/medha" VAULT="$tmp/vault" PROJECT="atlas" REPO="$tmp/repo" \
    OUT="$tmp/$1" MAX_TASKS=1 bash "$loop" > "$tmp/$1.out" 2>&1
}

printf '# atlas\n' > "$tmp/vault/medha/atlas/project.md"

printf -- '---\nproject: atlas\n---\n' > "$tmp/vault/medha/atlas/loop.md"
night default one-task
grep -q -- '--no-auto' "$tmp/pr-args" 2>/dev/null \
  && pass "without night-merge the night passes --no-auto to medha pr" \
  || bad "medha pr args: $(cat "$tmp/pr-args" 2>/dev/null)"
grep -q 'pr merge' "$tmp/gh-called" \
  && bad "gh saw pr merge with the default loop.md" \
  || pass "without night-merge gh never sees pr merge"

printf -- '---\nproject: atlas\nnight-merge: auto\n---\n' > "$tmp/vault/medha/atlas/loop.md"
night optin two-task
grep -q -- '--no-auto' "$tmp/pr-args" 2>/dev/null \
  && bad "night-merge: auto still passed --no-auto" \
  || pass "night-merge: auto does not pass --no-auto"
grep -q 'pr merge' "$tmp/gh-called" \
  && pass "night-merge: auto lets gh see pr merge" \
  || bad "gh never saw pr merge with night-merge: auto"

printf -- '---\nproject: atlas\nnight-merge: yes\n---\n' > "$tmp/vault/medha/atlas/loop.md"
night other three-task
grep -q -- '--no-auto' "$tmp/pr-args" 2>/dev/null && ! grep -q 'pr merge' "$tmp/gh-called" \
  && pass "any value other than auto keeps --no-auto" \
  || bad "night-merge: yes armed auto-merge"

if [ "$fail" -gt 0 ]; then
  printf '%s failure(s)\n' "$fail" >&2
  exit 1
fi
echo "night merge: all checks passed"
