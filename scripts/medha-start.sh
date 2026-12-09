#!/usr/bin/env bash
# medha-start.sh - mark a task as in-progress and stamp when the work began.
#
# Usage: medha-start.sh <project.md> <slug> [run-body] [--override-wip "<reason>"]
#                       [--no-baseline "<reason>"]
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
# A pass after the change means little when nobody saw the command before it. On a
# backlog -> in-progress transition the acceptance command of verify.md is run and one
# line is written into the task, replacing an older one:
#   **Baseline:** red|green · exit <n> · <sha|no-git> · <date> · `<command>`
#   **Baseline:** skipped · <why> · <date>     no verify.md, or it ran over 300s
#   **Baseline:** waived · <reason> · <date>   --no-baseline "<reason>"
# A red baseline is the normal case and never changes the exit status. The command runs
# without the vault lock, so other writers are not held for as long as it takes.
# --no-baseline also writes its waiver on a task that is already running, which is the
# way out for one that was started without a baseline.
#
# Exit status: 0 changed or already in progress, 1 task not found, 2 usage,
#              3 the task is done, 4 the line has no status:: field,
#              5 a task in blocked_by is not done (or in review with a pass),
#              6 blocked_by names something outside the project (`external:`),
#              7 the review queue of the project is at its cap.
# Requires bash, awk and sed; the baseline also uses git and timeout (or gtimeout) when
# they are there. MDN_NOW="YYYY-MM-DD HH:MM" overrides the clock of the override and
# baseline lines (tests); MEDHA_BASELINE_TIMEOUT shortens the 300s cap (tests).

set -u

usage() {
  echo "usage: ${0##*/} <project.md> <slug> [run-body] [--override-wip \"<reason>\"] [--no-baseline \"<reason>\"]" >&2
  exit 2
}

override=""
override_set=0
waiver=""
waiver_set=0
args=()
while [ "$#" -gt 0 ]; do
  case "$1" in
    --override-wip)
      [ "$#" -ge 2 ] || usage
      override="$2"; override_set=1; shift 2 ;;
    --override-wip=*)
      override="${1#--override-wip=}"; override_set=1; shift ;;
    --no-baseline)
      [ "$#" -ge 2 ] || usage
      waiver="$2"; waiver_set=1; shift 2 ;;
    --no-baseline=*)
      waiver="${1#--no-baseline=}"; waiver_set=1; shift ;;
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
waiver="$(printf '%s' "$waiver" | tr '\n\r\t' '   ' | sed 's/^[[:space:]]*//; s/[[:space:]]*$//')"
if [ "$waiver_set" = 1 ] && [ -z "$waiver" ]; then
  echo "${0##*/}: --no-baseline needs a reason" >&2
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
# shellcheck source=medha-acceptance.sh
. "$here/medha-acceptance.sh"
case "$slug" in
  ''|*[!a-z0-9-]*) echo "${0##*/}: slug must be kebab-case: $slug" >&2; exit 2 ;;
esac

# measure_baseline: run the acceptance command and set `baseline` to what happened.
# Whatever goes wrong is a fact to record, never a reason to fail the start.
measure_baseline() {
  local verify_md command_line run_dir sha cap runner began rc
  verify_md="$(dirname "$file")/verify.md"
  if [ ! -f "$verify_md" ]; then baseline="skipped · no verify.md · $now"; return; fi
  command_line="$(medha_acceptance_command "$verify_md")"
  if [ -z "$command_line" ]; then baseline="skipped · no command in verify.md · $now"; return; fi
  run_dir="$(medha_run_dir "$file")"
  if [ ! -d "$run_dir" ]; then baseline="skipped · repo not found · $now"; return; fi
  runner="$(command -v timeout || command -v gtimeout)"
  if [ -z "$runner" ]; then baseline="skipped · no timeout command · $now"; return; fi
  cap="${MEDHA_BASELINE_TIMEOUT:-300}"
  case "$cap" in ''|0*|*[!0-9]*) cap=300 ;; esac
  [ "$cap" -le 300 ] || cap=300
  sha="$(git -C "$run_dir" rev-parse --short HEAD 2>/dev/null)" || sha=""
  echo "${0##*/}: running the baseline of $slug (up to ${cap}s): $command_line" >&2
  began="$(date +%s)"
  ( cd "$run_dir" && "$runner" -k 5 "$cap" bash -c "$command_line" ) </dev/null >/dev/null 2>&1
  rc=$?
  # 124 and 137 are what timeout returns, and also what a command may return by itself.
  if { [ "$rc" = 124 ] || [ "$rc" = 137 ]; } && [ $(( $(date +%s) - began )) -ge "$cap" ]; then
    baseline="skipped · command exceeded ${cap}s · $now"
    return
  fi
  local colour=red
  [ "$rc" != 0 ] || colour=green
  baseline="$colour · exit $rc · ${sha:-no-git} · $now · \`${command_line//\`/\'}\`"
}

# write_baseline: one **Baseline:** line in the task's block, after the last **Run:**.
# The block is found again by slug: the note may have changed while the command ran.
write_baseline() {
  local tmp
  tmp="$(mktemp "${file}.XXXXXX")" || return 1
  MDN_ENTRY="  **Baseline:** $baseline" awk -v slug="$slug" '
    { rows[NR] = $0 }
    !start && /^- \[[ xX]\] #task/ && $0 ~ ("slug::" slug "([ \t\r]|$)") { start = NR }
    END {
      if (!start) exit 1
      end = start
      for (i = start + 1; i <= NR; i++) { if (rows[i] ~ /^  /) end = i; else break }
      after = end
      for (i = start + 1; i <= end; i++) if (rows[i] ~ /^[ \t]+\*\*Run:\*\*/) after = i
      # The anchor must survive the stripping below.
      while (after > start && rows[after] ~ /^[ \t]+\*\*Baseline:\*\*/) after--
      for (i = 1; i <= NR; i++) {
        if (i > start && i <= end && rows[i] ~ /^[ \t]+\*\*Baseline:\*\*/) continue
        print rows[i]
        if (i == after) print ENVIRON["MDN_ENTRY"]
      }
    }
  ' "$file" > "$tmp" || { rm -f "$tmp"; return 1; }
  chmod --reference="$file" "$tmp" 2>/dev/null || chmod 0644 "$tmp"
  mv -f "$tmp" "$file"
}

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

# Dependencies. The same rule as board.start_task() and `medha ready`: a blocker is met when it
# is done, or in review with `outcome passed`. A task that is already running is not started
# again, so a blocker that moved after the start does not refuse the resume. Read under the
# lock, so a blocker closed a moment ago is seen as it is.
if ! printf '%s\n' "$head" | grep -Eq 'status::in-progress( |$)'; then
  unmet="$(awk -v slug="$slug" '
    /^- \[[ xX]\] #task/ {
      n++
      if (match($0, /slug::[a-z0-9-]+/)) s[n] = substr($0, RSTART + 6, RLENGTH - 6)
      if (match($0, /status::[a-z-]+/))  st[n] = substr($0, RSTART + 8, RLENGTH - 8)
      if (match($0, /blocked_by::[^ ]+/)) by[n] = substr($0, RSTART + 12, RLENGTH - 12)
      cur = n
      next
    }
    cur && /^[ \t]+\*\*Run:\*\*/ { if ($0 ~ /outcome[ \t]+passed/) ok[cur] = 1; else delete ok[cur] }
    cur && !/^[ \t]/ { cur = 0 }
    END {
      for (i = 1; i <= n; i++) if (s[i] == slug) me = i
      m = split(by[me], dep, ",")
      for (j = 1; j <= m; j++) {
        if (dep[j] == "") continue
        if (dep[j] ~ /^external:/) { world = world (world == "" ? "" : ", ") substr(dep[j], 10); continue }
        met = 0
        for (i = 1; i <= n; i++) if (s[i] == dep[j] && (st[i] == "done" || (st[i] == "review" && ok[i]))) met = 1
        if (!met) wait = wait (wait == "" ? "" : ", ") dep[j]
      }
      print wait "|" world
    }
  ' "$file")"
  waiting="${unmet%%|*}"
  world="${unmet#*|}"
  if [ -n "$waiting" ]; then
    echo "${0##*/}: refusing to start $slug: it is waiting on $waiting (blocked_by)" >&2
    echo "  start or close them first, or remove them from blocked_by if the dependency is gone" >&2
    medha_loop_refused "$(dirname "$file")" 5 "$slug"
    exit 5
  fi
  if [ -n "$world" ]; then
    echo "${0##*/}: refusing to start $slug: it is waiting on the world: $world" >&2
    echo "  no run can make that true; remove it from blocked_by once it is" >&2
    medha_loop_refused "$(dirname "$file")" 6 "$slug"
    exit 6
  fi
fi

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
      medha_loop_refused "$(dirname "$file")" 7 "$slug"
      exit 7
    fi
    overridden=1
  fi
fi

# Read again under the lock: of two concurrent starts only one sees backlog.
from_backlog=0
sed -n "${line}p" "$file" | grep -Eq 'status::backlog([[:space:]]|$)' && from_backlog=1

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

if [ "$waiver_set" = 1 ] || [ "$from_backlog" = 1 ]; then
  now="${MDN_NOW:-$(date '+%Y-%m-%d %H:%M')}"
  if [ "$waiver_set" = 1 ]; then
    # Tag-like text goes in backticks (docs/protocol.md, "Text safety").
    baseline="waived · $(printf '%s' "$waiver" | sed 's/`//g; s/<\/\{0,1\}[A-Za-z][^<>]*>/`&`/g') · $now"
  else
    # Only release a lock this process took: under `medha-lock.sh run` it is the caller's.
    [ "${MEDHA_LOCK_PID:-}" != "$$" ] || medha_lock_release
    measure_baseline
    medha_lock_acquire "$(dirname "$file")" || baseline_unlocked=1
  fi
  if [ "${baseline_unlocked:-0}" != 1 ] && write_baseline; then
    printf 'baseline: %s\n' "$baseline"
  else
    echo "${0##*/}: warning: $slug started but its baseline was not written: $baseline" >&2
  fi
fi

print_rejected
printf 'started: %s (%s)\n' "$slug" "$file"
[ "$changed" = 1 ] && exit 0
exit 0
