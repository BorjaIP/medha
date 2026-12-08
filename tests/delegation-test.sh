#!/usr/bin/env bash
# Who may write what: .github/CODEOWNERS routes every root path, and the matrix in
# docs/delegation.md names the four writers and only paths that are really there.
# Usage: bash tests/delegation-test.sh
set -u
cd "$(dirname "$0")/.." || exit 1

owners=.github/CODEOWNERS
doc=docs/delegation.md
fail=0
bad() { echo "FAIL: $1"; fail=1; }

for f in "$owners" "$doc"; do
  [ -f "$f" ] || { echo "FAIL: $f does not exist"; exit 1; }
done

# 1. Every root path is covered. `ls -1` finds the visible ones, git the tracked dot
# paths, so a local untracked dotfile is nobody's problem. A pattern with no owner
# unassigns a path in GitHub, so it does not count.
patterns="$(awk '!/^[[:space:]]*#/ && NF >= 2 && $2 ~ /^@/ { print $1 }' "$owners")"
covered() {
  local path="$1" p
  # `*` owns everything, now and for a directory nobody has created yet.
  grep -qxF '*' <<<"$patterns" && return 0
  while IFS= read -r p; do
    p="${p#/}"
    [ "$p" = "$path" ] && return 0
    [ -d "$path" ] && [ "$p" = "$path/" ] && return 0
  done <<<"$patterns"
  return 1
}
seen=0
while IFS= read -r path; do
  git check-ignore -q "$path" && continue
  seen=$((seen + 1))
  covered "$path" || bad "no CODEOWNERS pattern covers $path"
done < <({ ls -1; git ls-files | cut -d/ -f1 | grep '^\.'; } | sort -u)
[ "$seen" -gt 0 ] || bad "no root paths found"

# A path that does not exist yet is covered by `*` without editing this file.
tmpdir='zz-new-root-path'
mkdir -p "$tmpdir"
covered "$tmpdir" || bad "a directory created after CODEOWNERS is not covered"
rmdir "$tmpdir"


# The matrix: the table under the exact header, without its separator line.
matrix="$(awk '
  $0 == "| Writer | May read | May write | Never |" { inside = 1; getline; next }
  inside && !/^\|/ { exit }
  inside { print }' "$doc")"
[ -n "$matrix" ] || { echo "FAIL: $doc has no | Writer | May read | May write | Never | table"; exit 1; }

cell() { # cell <row> <column 1-4>, trimmed
  printf '%s\n' "$1" | awk -F'|' -v n="$2" '{ v = $(n + 1); gsub(/^[[:space:]]+|[[:space:]]+$/, "", v); print v }'
}

# 2. Every path the matrix names exists here. A path under medha/<project>/ or pkm/ is in
# a vault, not in this repository; anything else may be absent only if the doc says so.
checked=0
while IFS= read -r hit; do
  path="${hit#\`}"; path="${path%%\`*}"
  case "$path" in
    'medha/<project>/'*|pkm/*) continue ;;
    */*|*.md|*.sh) ;;
    *) continue ;;
  esac
  case "$hit" in *'(created on first round)') continue ;; esac
  checked=$((checked + 1))
  [ -e "$path" ] || bad "$doc names $path, which does not exist"
done < <(printf '%s\n' "$matrix" | grep -oE '`[^`]+`( \(created on first round\))?')
[ "$checked" -gt 0 ] || bad "no repository path found in the matrix"

# 3 and 4. The four writers, in order; only the person has an empty "Never" and only the
# person may write main.
writers=('The person' 'A delegated coding agent' 'The vault agent' 'Medha at runtime')
rows=$(printf '%s\n' "$matrix" | wc -l)
[ "$rows" -eq 4 ] || bad "the matrix has $rows rows, expected 4"
for i in 0 1 2 3; do
  row="$(printf '%s\n' "$matrix" | sed -n "$((i + 1))p")"
  name="${writers[$i]}"
  case "$(cell "$row" 1)" in
    "**$name**"*) ;;
    *) bad "row $((i + 1)) should be $name, got: $(cell "$row" 1)"; continue ;;
  esac
  never="$(cell "$row" 4)"
  if [ "$i" -eq 0 ]; then
    [ -z "$never" ] || bad "$name must have an empty Never, got: $never"
  else
    [ -n "$never" ] || bad "$name has an empty Never"
    cell "$row" 3 | grep -qw main && bad "$name claims main as writable"
  fi
done

[ "$fail" -eq 0 ] && echo "delegation: $seen root paths routed, 4 writers"
exit "$fail"
