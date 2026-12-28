#!/usr/bin/env bash
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/tests/shims}"
trace="$MEDHA_SCRIPTS/medha-trace.sh"
tmp="$(mktemp -d)"
tmp="$(cd "$tmp" && pwd -P)"
export MEDHA_CONFIG="$tmp/config.md"
trap 'rm -rf "$tmp"' EXIT
fail=0

pass() { printf 'ok   %s\n' "$1"; }
bad()  { printf 'FAIL %s\n' "$1"; fail=$((fail + 1)); }

val() { printf '%s\n' "$1" | sed -n "s/^$2=//p" | head -n 1; }
has() { printf '%s\n' "$1" | grep -qxF -- "$2"; }
check() { if [ "$2" = 0 ]; then pass "$1"; else bad "$1"; fi; }

mkrepo() {
  mkdir -p "$1"
  git -C "$1" init -q
  git -C "$1" config user.email t@example.com
  git -C "$1" config user.name t
}
commit() {
  mkdir -p "$(dirname "$1/$2")"
  printf '%s\n' "$3" > "$1/$2"
  git -C "$1" add -A
  git -C "$1" commit -q -m "c $2"
}

r="$tmp/nocommit"; mkrepo "$r"
out="$("$trace" start "$r" 2>&1)"; rc=$?
check "no commits: start succeeds" "$rc"
[ -z "$(val "$out" base)" ] && [ "$(val "$out" repo)" = "$r" ]; check "no commits: base empty, repo absolute" "$?"
printf '%s\n' "$out" | grep -q '^started=[0-9-]\{10\} [0-9:]\{5\}$'; check "no commits: started format" "$?"
printf '%s\n' "$out" > "$tmp/snap1"
commit "$r" a.txt one
fin="$("$trace" finish "$r" "" "$tmp/snap1" 2>&1)"; rc=$?
check "no commits: finish with empty base succeeds" "$rc"
[ "$(printf '%s' "$(val "$fin" commits)" | tr ',' '\n' | grep -c .)" = 1 ]; check "no commits: one commit after empty base" "$?"

r="$tmp/commits"; mkrepo "$r"; commit "$r" a.txt one
out="$("$trace" start "$r")"; base="$(val "$out" base)"
printf '%s\n' "$out" > "$tmp/snap2"
[ -n "$base" ]; check "commits: base is HEAD sha" "$?"
commit "$r" b.txt two; commit "$r" c.txt three
fin="$("$trace" finish "$r" "$base" "$tmp/snap2")"
[ "$(printf '%s' "$(val "$fin" commits)" | tr ',' '\n' | grep -c .)" = 2 ]; check "commits: two commits listed" "$?"
val "$fin" diffstat_committed | grep -q '2 files changed'; check "commits: committed diffstat" "$?"
[ -z "$(val "$fin" doc)" ]; check "commits: no docs" "$?"
[ -n "$(val "$fin" ended)" ] && [ -n "$(val "$fin" branch)" ]; check "commits: ended and branch present" "$?"
echo dirty >> "$r/a.txt"
fin="$("$trace" finish "$r" "$base" "$tmp/snap2")"
val "$fin" diffstat_uncommitted | grep -q '1 file changed'; check "commits: uncommitted diffstat" "$?"
git -C "$r" checkout -q -- a.txt

fin="$("$trace" finish "$r" "$(git -C "$r" rev-parse --short HEAD)" "$tmp/snap2")"
[ -z "$(val "$fin" commits)" ]; check "no new commits: commits empty" "$?"

r="$tmp/docs"; mkrepo "$r"; commit "$r" docs/tasks/old.md "v1"; commit "$r" docs/tasks/keep.md "k"
out="$("$trace" start "$r" 2>"$tmp/warn")"
[ -z "$(val "$out" doc_snapshot)" ] && [ ! -s "$tmp/warn" ]; check "unset: no snapshot or warning" "$?"
echo "trace.docs: docs/tasks/" > "$MEDHA_CONFIG"
"$trace" start "$r" --json | python3 -c 'import json,sys; v=json.load(sys.stdin); assert len(v["doc_snapshots"]) == 2 and "odd_snapshots" not in v'
check "configured: JSON snapshots without legacy names" "$?"
out="$("$trace" start "$r")"; base="$(val "$out" base)"
printf '%s\n' "$out" > "$tmp/snap3"
printf '%s\n' "$out" | grep -q '^doc_snapshot=docs/tasks/keep.md'; check "docs: snapshot lists docs" "$?"
echo "v2" > "$r/docs/tasks/old.md"
echo "new" > "$r/docs/tasks/fresh.md"
fin="$("$trace" finish "$r" "$base" "$tmp/snap3")"
has "$fin" "doc=docs/tasks/old.md" && has "$fin" "doc=docs/tasks/fresh.md"; check "docs: new and changed detected" "$?"
! has "$fin" "doc=docs/tasks/keep.md"; check "docs: unchanged doc ignored" "$?"

fin="$("$trace" finish "$r" "$base" "$tmp/snap3" --slug fresh)"
[ "$(val "$fin" doc)" = "docs/tasks/fresh.md" ]; check "slug: matching doc listed first" "$?"
"$trace" finish "$r" "$base" "$tmp/snap3" --json | python3 -c 'import json,sys; v=json.load(sys.stdin); assert v["docs"] == ["docs/tasks/fresh.md","docs/tasks/old.md"] and "odd_docs" not in v'
check "configured: JSON docs without legacy names" "$?"
fin="$("$trace" finish "$r" "$base" "$tmp/snap3" --slug keep)"
[ "$(val "$fin" doc)" = "docs/tasks/keep.md" ]; check "slug: unchanged slug doc still listed first" "$?"
echo "keep2" > "$r/docs/tasks/keep.md"
fin="$("$trace" finish "$r" "$base" "$tmp/snap3" --slug keep)"
[ "$(val "$fin" doc)" = "docs/tasks/keep.md" ]; check "slug: changed slug doc listed first" "$?"

r="$tmp/with space/repo dir"; mkrepo "$r"; commit "$r" a.txt one
out="$("$trace" start "$r")"; base="$(val "$out" base)"
printf '%s\n' "$out" > "$tmp/snap4"
[ "$(val "$out" repo)" = "$r" ]; check "spaces: repo path preserved" "$?"
mkdir -p "$r/docs/tasks"; echo x > "$r/docs/tasks/my feat.md"
fin="$("$trace" finish "$r" "$base" "$tmp/snap4")"
has "$fin" "doc=docs/tasks/my feat.md"; check "spaces: doc with space detected" "$?"
val "$fin" unc_link | grep -q 'my feat.md'; check "spaces: unc link keeps name" "$?"

if command -v wslpath >/dev/null 2>&1; then
  expect="$(wslpath -w "$r/docs/tasks/my feat.md")"
  [ "$(val "$fin" unc_link)" = "$expect" ]; check "unc: wslpath used when present" "$?"
fi
nowsl="$tmp/nowsl"; mkdir -p "$nowsl"
for t in bash git sed awk grep sort date mkdir dirname basename cat head tr find cksum wc ls readlink mktemp rm cut env paste timeout; do
  p="$(command -v "$t" 2>/dev/null)" && ln -sf "$p" "$nowsl/$t"
done
fin2="$(PATH="$nowsl" "$trace" finish "$r" "$base" "$tmp/snap4")"; rc=$?
check "unc: finish works without wslpath" "$rc"
[ "$(val "$fin2" unc_link)" = "$r/docs/tasks/my feat.md" ]; check "unc: plain path fallback" "$?"

r="$tmp/compat"; mkrepo "$r"; commit "$r" odd/tasks/old.md "v1"
: > "$MEDHA_CONFIG"
out="$("$trace" start "$r" 2>"$tmp/warn")"; base="$(val "$out" base)"
[ "$(grep -cxF 'trace.docs: odd/tasks' "$tmp/warn")" = 1 ]; check "compat: warn once with migration line" "$?"
[ -n "$(val "$out" doc_snapshot)" ] && [ "$(val "$out" doc_snapshot)" = "$(val "$out" odd_snapshot)" ]; check "compat: both snapshot names" "$?"
"$trace" start "$r" --json 2>"$tmp/warn" | python3 -c 'import json,sys; v=json.load(sys.stdin); assert v["doc_snapshots"] == v["odd_snapshots"]'
check "compat: JSON snapshot aliases" "$?"
printf '%s\n' "$out" | grep '^odd_snapshot=' > "$tmp/legacy"
echo new > "$r/odd/tasks/new.md"
fin="$("$trace" finish "$r" "$base" "$tmp/legacy" 2>"$tmp/warn")"
[ "$(grep -cxF 'trace.docs: odd/tasks' "$tmp/warn")" = 1 ]; check "compat: finish warns once" "$?"
has "$fin" "doc=odd/tasks/new.md" && has "$fin" "odd_doc=odd/tasks/new.md" && ! has "$fin" "doc=odd/tasks/old.md"; check "compat: read legacy snapshot and emit both names" "$?"
"$trace" finish "$r" "$base" "$tmp/legacy" --json 2>"$tmp/warn" | python3 -c 'import json,sys; v=json.load(sys.stdin); assert v["docs"] == v["odd_docs"] == ["odd/tasks/new.md"]'
check "compat: JSON docs aliases" "$?"
echo 'trace.docs: odd/tasks' > "$MEDHA_CONFIG"
fin="$("$trace" finish "$r" "$base" "$tmp/legacy" 2>"$tmp/warn")"
has "$fin" "doc=odd/tasks/new.md" && [ -z "$(val "$fin" odd_doc)" ] && [ ! -s "$tmp/warn" ]; check "explicit: no aliases or warning" "$?"
for dir in ../compat "$r" external; do
  if [ "$dir" = external ]; then ln -s "$tmp/docs" "$r/external"; fi
  echo "trace.docs: $dir" > "$MEDHA_CONFIG"
  "$trace" start "$r" >/dev/null 2>&1; [ "$?" = 2 ]; check "reject outside directory: $dir" "$?"
done
mkdir -p "$r/docs"
echo kept > "$r/docs/tasks.md"
echo 'trace.docs: docs/tasks.md' > "$MEDHA_CONFIG"
"$trace" start "$r" >/dev/null 2>&1; [ "$?" = 2 ]; check "reject a file standing where the directory should be" "$?"
[ -f "$r/docs/tasks.md" ]; check "reject: the file is left alone" "$?"
: > "$MEDHA_CONFIG"

r="$tmp/detached"; mkrepo "$r"; commit "$r" a.txt one; commit "$r" b.txt two
git -C "$r" checkout -q --detach HEAD~1
out="$("$trace" start "$r")"; base="$(val "$out" base)"
printf '%s\n' "$out" > "$tmp/snap5"
[ -n "$(val "$out" branch)" ]; check "detached: branch non-empty" "$?"
[ -z "$(printf '%s\n' "$out" | sed -n 's/^doc_snapshot=//p')" ]; check "no dir: empty snapshot" "$?"

fin="$(PATH="$nowsl" "$trace" finish "$r" "$base" "$tmp/snap5" --pr)"; rc=$?
check "pr: finish --pr succeeds without gh" "$rc"
[ -z "$(val "$fin" pr)" ]; check "pr: empty without gh" "$?"

mkdir -p "$tmp/plain"
msg="$("$trace" start "$tmp/plain" 2>&1)"; rc=$?
[ "$rc" -ne 0 ] && printf '%s' "$msg" | grep -qi 'not a git'; check "error: non-git dir" "$?"
out="$(cd "$r" && "$trace" start 2>&1)"; rc=$?
check "no argument: start succeeds in the current repository" "$rc"
[ "$(val "$out" repo)" = "$(cd "$r" && pwd -P)" ]; check "no argument: repo names the current repository" "$?"
msg="$(cd "$tmp/plain" && "$trace" start 2>&1)"; rc=$?
[ "$rc" -eq 2 ] && printf '%s' "$msg" | grep -q 'not a git repository: \.'; check "no argument: outside a repository exits 2" "$?"
"$trace" finish "$r" >/dev/null 2>&1; [ $? -ne 0 ]; check "error: finish missing args" "$?"
"$trace" bogus >/dev/null 2>&1; [ $? -ne 0 ]; check "error: unknown subcommand" "$?"

if [ "$fail" -eq 0 ]; then echo "all tests passed"; else echo "$fail test(s) failed"; exit 1; fi
