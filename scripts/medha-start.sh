#!/usr/bin/env bash
# medha-start.sh - mark a task as in-progress and stamp when the work began.
#
# Usage: medha-start.sh <project.md> <slug> [run-body] [--override-wip "<reason>"]
#
# A task that is being worked on and still says status::backlog makes the board
# lie for as long as the work lasts. This sets status::in-progress and, when the
# task has no **Run:** line yet, writes one with the start time so a stuck task is
# distinguishable from one nobody touched.
#
# The run-body defaults to "started <YYYY-MM-DD HH:MM>". Pass the repo to keep
# the receipt useful: medha-start.sh medha/project.md fix-login "started ... · repo BorjaIP/medha"
#
# The review queue has a cap, and here is where it holds. Before an owner::agent task
# starts, the tasks of the same project in status::review are counted: at or above the
# cap the start is refused with exit 7, naming them and the command that reviews them.
# Work that nobody has looked at is not a reason to produce more of it. The cap is
# `review_wip_cap:` in the frontmatter of project.md, 5 when it is not set. It is soft:
# --override-wip "<reason>" starts the task anyway and appends
# `override-wip: <slug> · <reason> · <date>` to logs/<YYYY-MM>.md, so an override is a
# decision somebody can count later. A person's task (owner::me) is never capped.
#
# Exit status: 0 changed or already in progress, 1 task not found, 2 usage,
#              3 the task is done, 4 the line has no status:: field,
#              7 the review queue of the project is at its cap.
# Requires only bash, awk and sed. MDN_NOW="YYYY-MM-DD HH:MM" overrides the clock of
# the override line (tests).

set -u

usage() {
  echo "usage: ${0##*/} <project.md> <slug> [run-body] [--override-wip \"<reason>\"]" >&2
  exit 2
}

override=""
override_set=0
args=()
while [ "$#" -gt 0 ]; do
  case "$1" in
    --override-wip)
      [ "$#" -ge 2 ] || usage
      override="$2"; override_set=1; shift 2 ;;
    --override-wip=*)
      override="${1#--override-wip=}"; override_set=1; shift ;;
    *) args+=("$1"); shift ;;
  esac
done
[ "${#args[@]}" -ge 2 ] || usage
file="${args[0]}"
slug="${args[1]}"
stamp="${args[2]:-started $(date '+%Y-%m-%d %H:%M')}"
# One line, and not an empty one: the reason is the whole point of the override.
override="$(printf '%s' "$override" | tr '\n\r' '  ' | sed 's/^[[:space:]]*//; s/[[:space:]]*$//')"
if [ "$override_set" = 1 ] && [ -z "$override" ]; then
  echo "${0##*/}: --override-wip needs a reason" >&2
  exit 2
fi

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

# The cap. Counted under the lock, so two starts cannot both see the last free slot.
# Only an agent's task that is not already running is held back; a task that is itself
# in review is leaving the queue, not adding to it.
overridden=0
if printf '%s\n' "$head" | grep -Eq '(^| )owner::agent( |$)' \
   && ! printf '%s\n' "$head" | grep -Eq 'status::(in-progress|review)( |$)'; then
  cap="$(awk '
    NR == 1 && $0 != "---" { exit }
    /^---[[:space:]]*$/ { n++; if (n == 2) exit; next }
    /^review_wip_cap[[:space:]]*:/ {
      sub(/^review_wip_cap[[:space:]]*:[[:space:]]*/, "")
      sub(/[[:space:]]+#.*$/, "")
      sub(/[[:space:]]+$/, "")
      print
      exit
    }
  ' "$file")"
  case "$cap" in
    '') cap=5 ;;
    *[!0-9]*)
      echo "${0##*/}: review_wip_cap: $cap is not a number, using 5" >&2
      cap=5 ;;
  esac
  in_review="$(awk '
    /^- \[[ xX]\] #task/ && /status::review([ \t]|$)/ {
      if (match($0, /slug::[a-z0-9-]+/)) print substr($0, RSTART + 6, RLENGTH - 6)
    }
  ' "$file")"
  count=0
  [ -z "$in_review" ] || count="$(printf '%s\n' "$in_review" | wc -l | tr -d ' ')"
  if [ "$count" -ge "$cap" ]; then
    if [ "$override_set" != 1 ]; then
      project="$(basename "$(cd "$(dirname "$file")" && pwd)")"
      {
        echo "${0##*/}: refusing to start $slug: $count task(s) of $project are in review (review_wip_cap $cap)"
        echo "  in review: $(printf '%s\n' "$in_review" | paste -sd, - | sed 's/,/, /g')"
        echo "  review them first: medha-review.sh $project"
        echo "  or start anyway and say why: --override-wip \"<reason>\""
      } >&2
      exit 7
    fi
    overridden=1
  fi
fi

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

# An override is written down where the month's history is, under the same lock as the
# start it allowed. A log that cannot be written does not undo the start.
if [ "$overridden" = 1 ]; then
  now="${MDN_NOW:-$(date '+%Y-%m-%d %H:%M')}"
  logs="$(dirname "$file")/logs"
  log="$logs/${now:0:7}.md"
  if mkdir -p "$logs" 2>/dev/null \
     && { [ -e "$log" ] || printf '# Log %s\n\n' "${now:0:7}" > "$log"; } \
     && printf -- '- override-wip: %s · %s · %s\n' "$slug" "$override" "${now:0:10}" >> "$log"; then
    echo "override-wip: $slug · $override (logged in ${log#"$(dirname "$file")"/})" >&2
  else
    echo "${0##*/}: warning: the override of $slug could not be logged in $log" >&2
  fi
fi

print_rejected
printf 'started: %s (%s)\n' "$slug" "$file"
[ "$changed" = 1 ] && exit 0
exit 0
