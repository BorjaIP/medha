#!/usr/bin/env bash
# medha-start.sh - mark a task as in-progress and stamp when the work began.
#
# Usage: medha-start.sh <project.md> <slug> [run-body]
#
# A task that is being worked on and still says status::backlog makes the board
# lie for as long as the work lasts. This sets status::in-progress and, when the
# task has no **Run:** line yet, writes one with the start time so a stuck task is
# distinguishable from one nobody touched.
#
# The run-body defaults to "started <YYYY-MM-DD HH:MM>". Pass the repo to keep
# the receipt useful: medha-start.sh medha/project.md fix-login "started ... · repo BorjaIP/medha"
#
# Exit status: 0 changed or already in progress, 1 task not found, 2 usage,
#              3 the task is done, 4 the line has no status:: field.
# Requires only bash, awk and sed.

set -u

usage() {
  echo "usage: ${0##*/} <project.md> <slug> [run-body]" >&2
  exit 2
}

[ "$#" -ge 2 ] || usage
file="$1"
slug="$2"
stamp="${3:-started $(date '+%Y-%m-%d %H:%M')}"

[ -f "$file" ] || { echo "${0##*/}: no such file: $file" >&2; exit 2; }

# A resumed attempt starts by reading what was already refused. Without this the third try
# re-proposes the idea the reviewer killed on the first, because the criterion is all it sees.
print_rejected() {
  awk -v slug="$slug" '
    $0 ~ /^- \[[ xX]\] #task/ {
      inside = ($0 ~ ("slug::" slug "([ \t]|$)"))
      next
    }
    inside && /^[ \t]+\*\*Rejected:\*\*/ {
      line = $0
      sub(/^[ \t]+\*\*Rejected:\*\*[ ]*/, "", line)
      printf "rejected before: %s\n", line
      next
    }
    inside && !/^[ \t]/ { inside = 0 }
  ' "$file"
}

# Same lock as the rest: an append from medha_add or medha_done lands here otherwise
# between the read of the line and the rewrite of the note, and one of the two is lost.
here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=medha-lock.sh
. "$here/medha-lock.sh"
case "$slug" in
  ''|*[!a-z0-9-]*) echo "${0##*/}: slug must be kebab-case: $slug" >&2; exit 2 ;;
esac

# The line that declares the task, and nothing that merely mentions the slug.
line="$(awk -v s="slug::$slug" '
  $0 ~ /^- \[[ x]\] #task/ && index($0, s) > 0 { print NR; exit }
' "$file")"
if [ -z "$line" ]; then
  echo "${0##*/}: task $slug not found in $file" >&2
  exit 1
fi

head="$(sed -n "${line}p" "$file")"
case "$head" in
  *"status::"*) ;;
  *) echo "${0##*/}: $slug has no status:: field" >&2; exit 4 ;;
esac
case "$head" in
  *"status::done"*) echo "${0##*/}: $slug is already done" >&2; exit 3 ;;
esac

medha_lock_acquire "$(dirname "$file")" || exit $?

if ! printf '%s\n' "$head" | grep -q 'status::in-progress'; then
  sed -i.bak "${line}s/status::[a-z-]*/status::in-progress/" "$file" || exit 1
  rm -f "${file}.bak"
  changed=1
else
  changed=0
fi

# The block runs while the following lines are indented field lines.
end="$(awk -v n="$line" 'NR > n { if ($0 ~ /^  /) { last = NR; next } exit } END { print (last ? last : n) }' "$file")"
if ! sed -n "$((line + 1)),${end}p" "$file" | grep -q '\*\*Run:\*\*'; then
  body="$(printf '%s' "$stamp" | sed 's/[\\&|]/\\&/g')"
  sed -i.bak "${end}a\\
  **Run:** ${body}" "$file" || exit 1
  rm -f "${file}.bak"
  changed=1
fi

print_rejected
printf 'started: %s (%s)\n' "$slug" "$file"
[ "$changed" = 1 ] && exit 0
exit 0
