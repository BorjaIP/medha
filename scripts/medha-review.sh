#!/usr/bin/env bash
# medha-review.sh - the morning queue: what is waiting on a person, with its evidence.
#
# Usage:
#   medha-review.sh [<project>] [--no-color]   the queue
#   medha-review.sh --review <project> <slug>  in-progress -> review, only with a passing receipt
#   medha-review.sh --accept <project> <slug>  close it as done
#   medha-review.sh --back   <project> <slug> <reason>   send it back to in-progress
#
# A board answers "what is happening". This answers the only question the morning
# actually has: what needs me, and is it verified. Nothing here is a new field: the
# verdict is `outcome passed|failed` that scripts/medha-verify.sh wrote, the evidence
# is the **Trace:** the agent wrote, and the age is the stamp on the **Run:** line.
#
# Order is by urgency, not by date: a failed verdict first, because that work is
# waiting on a decision rather than on a read; then the ones with no verdict, which
# cannot settle anything they block; then the passes. Inside a rank, project and slug,
# so the list is stable between runs.
#
# Exit status: 0 listed or changed, 1 nothing to do, 2 usage, 3 task not found,
#              4 the task is not in review, 5 refusing: no **Trace:** to close on,
#              6 refusing: no passing receipt to move it to review.
# Requires bash, awk and sed; the writes take the same lock as every other writer.

set -u

CONFIG_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/medha"
CONFIG="${CONFIG_DIR}/config.md"

usage() {
  cat >&2 <<'EOF'
usage: medha-review.sh [<project>] [--no-color]
       medha-review.sh --review <project> <slug>
       medha-review.sh --accept <project> <slug>
       medha-review.sh --back <project> <slug> <reason>

Lists the tasks in review with their verdict and evidence, or closes one, or sends
it back. Exit status: 0 ok, 1 nothing to review, 2 usage, 3 no such task,
4 not in review, 5 no Trace to close on.
EOF
  exit 2
}

die() { echo "${0##*/}: $*" >&2; exit 2; }

here="$(cd "$(dirname "$0")" && pwd)"

trim() {
  local s="$1"
  s="${s#"${s%%[![:space:]]*}"}"
  s="${s%"${s##*[![:space:]]}"}"
  printf '%s' "$s"
}

frontmatter_get() {
  local f="$1" key="$2" line v opened=0
  while IFS= read -r line || [ -n "$line" ]; do
    if [ "$opened" -eq 0 ]; then
      [ "$line" = "---" ] || return 0
      opened=1
      continue
    fi
    [ "$line" = "---" ] && return 0
    case "$line" in
      "${key}:"*)
        v="${line#"${key}":}"
        trim "$v"
        return 0
        ;;
    esac
  done < "$f"
  return 0
}

vault_root() {
  [ -f "$CONFIG" ] || die "no $CONFIG: run install.sh or write 'vault: <path>' there"
  local v
  v="$(frontmatter_get "$CONFIG" vault)"
  [ -n "$v" ] || v="$(awk '/^vault[[:space:]]*:/ { sub(/^vault[[:space:]]*:[[:space:]]*/, ""); gsub(/^["'"'"']|["'"'"']$/, ""); print; exit }' "$CONFIG")"
  [ -n "$v" ] || die "$CONFIG has no vault: line"
  printf '%s' "$v"
}

MEDHA_VAULT="$(vault_root)"
[ -d "$MEDHA_VAULT/medha" ] || die "no medha/ folder in $MEDHA_VAULT"

# find_note <project>: the project.md for a project name, or empty.
find_note() {
  local p="$1"
  for candidate in "$MEDHA_VAULT/medha/$p/project.md" "$MEDHA_VAULT/medha/$p"; do
    [ -f "$candidate" ] && { printf '%s' "$candidate"; return 0; }
  done
  return 0
}

# task_status <file> <slug>: the status:: value of the task line.
task_status() {
  awk -v slug="$2" '
    $0 ~ /^- \[[ xX]\] #task/ && $0 ~ ("slug::" slug "([ \t]|$)") {
      if (match($0, /status::[a-z-]+/)) { print substr($0, RSTART + 8, RLENGTH - 8); exit }
      exit
    }
  ' "$1"
}

queue_line() {
  local note="$1" project="$2"
  awk -v project="$project" '
    function clean(s) { sub(/^[ \t]*\*\*[A-Za-z]+:\*\*[ \t]*/, "", s); return s }
    /^- \[[ xX]\] #task/ {
      if (cur != "") emit()
      cur = ""
      if (match($0, /slug::[a-z0-9-]+/)) cur = substr($0, RSTART + 6, RLENGTH - 6)
      st = ""
      if (match($0, /status::[a-z-]+/)) st = substr($0, RSTART + 8, RLENGTH - 8)
      run = ""; trace = ""; outcome = ""; stamp = ""
      next
    }
    cur != "" && /^[ \t]+\*\*Run:\*\*/ {
      run = clean($0)
      if (match(run, /outcome[ \t]+(passed|failed|budget-stop|aborted)/)) {
        outcome = substr(run, RSTART + 8, RLENGTH - 8)
      }
      if (match(run, /verified[ \t][0-9-]+[ \t][0-9:]+/)) stamp = substr(run, RSTART + 9, RLENGTH - 9)
      next
    }
    cur != "" && /^[ \t]+\*\*Trace:\*\*/ { trace = clean($0); next }
    function emit(   rank, evidence) {
      if (cur == "" || st != "review") return
      if (outcome == "failed" || outcome == "budget-stop" || outcome == "aborted") rank = 0
      else if (outcome == "") rank = 1
      else rank = 2
      evidence = trace
      if (stamp != "" && evidence != "") evidence = evidence " · verified " stamp
      else if (stamp != "") evidence = "verified " stamp
      if (evidence == "") evidence = "no evidence yet"
      printf "%d|%s|%s|%s|%s\n", rank, project, cur, (outcome == "" ? "NO VERDICT" : outcome), evidence
    }
    END { if (cur != "") emit() }
  ' "$note"
}

list_queue() {
  local only="${1:-}" rows="" note project
  for note in "$MEDHA_VAULT"/medha/*/project.md; do
    [ -f "$note" ] || continue
    project="$(basename "$(dirname "$note")")"
    if [ -n "$only" ] && [ "$project" != "$only" ]; then continue; fi
    local part
    part="$(queue_line "$note" "$project")"
    [ -n "$part" ] && rows="$rows$part"$'\n'
  done
  rows="$(printf '%s' "$rows" | grep -v '^$' | sort -t'|' -k1,1n -k2,2 -k3,3)"

  if [ -z "$rows" ]; then
    echo "nothing to review"
    exit 1
  fi

  local color=1
  [ -t 1 ] && [ -z "${NO_COLOR:-}" ] || color=0
  printf '%s\n' "$rows" | awk -F'|' -v color="$color" '
    BEGIN {
      green = "\033[32m"; red = "\033[31m"; yellow = "\033[33m"; off = "\033[0m"
      if (color == 0) { green = ""; red = ""; yellow = ""; off = "" }
    }
    {
      if ($4 == "passed") label = green "passed" off
      else if ($4 == "failed" || $4 == "budget-stop" || $4 == "aborted") label = red $4 off
      else label = yellow "no verdict" off
      printf "%-10s %-28s %s\n           %s\n", $2, $3, label, $5
    }
  '
  local n
  n="$(printf '%s\n' "$rows" | wc -l | tr -d ' ')"
  printf '\n%s waiting\n' "$n"
  exit 0
}

accept_task() {
  local project="$1" slug="$2" note
  note="$(find_note "$project")"
  [ -n "$note" ] || die "no project $project in $MEDHA_VAULT/medha"
  [ "$(task_status "$note" "$slug")" = "review" ] || { echo "${0##*/}: $slug is not in review" >&2; exit 4; }

  # Closing on nothing is how a ledger starts lying: the trace has to exist before
  # the box is ticked.
  local has_trace
  has_trace="$(awk -v slug="$slug" '
    $0 ~ /^- \[[ xX]\] #task/ && $0 ~ ("slug::" slug "([ \t]|$)") { inside = 1; next }
    inside && /^  / { if ($0 ~ /\*\*Trace:\*\*/) { print "yes"; exit } ; next }
    inside { exit }
  ' "$note")"
  [ "$has_trace" = "yes" ] || { echo "${0##*/}: $slug has no **Trace:**, so there is nothing to close on" >&2; exit 5; }

  # shellcheck source=medha-lock.sh
  . "$here/medha-lock.sh"
  medha_lock_acquire "$(dirname "$note")" || exit $?

  # One awk pass, matched on the exact slug: a sed pattern anchored on `slug::one`
  # also rewrites `slug::one-two`, and this is the guard that decides what is closed.
  awk -v slug="$slug" '
    $0 ~ /^- \[[ xX]\] #task/ && $0 ~ ("slug::" slug "([ \t]|$)") {
      sub(/^- \[ \]/, "- [x]")
      sub(/status::review/, "status::done")
      print
      next
    }
    { print }
  ' "$note" > "${note}.new" && mv -f "${note}.new" "$note" || exit 1
  printf '%s: done\n' "$slug"
  exit 0
}

back_task() {
  local project="$1" slug="$2" reason="$3" note
  note="$(find_note "$project")"
  [ -n "$note" ] || die "no project $project in $MEDHA_VAULT/medha"
  [ "$(task_status "$note" "$slug")" = "review" ] || { echo "${0##*/}: $slug is not in review" >&2; exit 4; }

  # shellcheck source=medha-lock.sh
  . "$here/medha-lock.sh"
  medha_lock_acquire "$(dirname "$note")" || exit $?

  awk -v slug="$slug" '
    $0 ~ /^- \[[ xX]\] #task/ && $0 ~ ("slug::" slug "([ \t]|$)") {
      sub(/status::review/, "status::in-progress")
      print
      next
    }
    { print }
  ' "$note" > "${note}.new" && mv -f "${note}.new" "$note" || exit 1
  rm -f "${note}.bak"

  # Attempt N was refused. The dead end is written down so attempt N+1 does not propose the
  # same idea again: `<attempt> · <what was proposed> · <why it was refused>`.
  attempt="$(awk -v slug="$slug" '
    $0 ~ /^- \[[ xX]\] #task/ {
      inside = ($0 ~ ("slug::" slug "([ \t]|$)"))
      next
    }
    inside && /^[ \t]+\*\*Run:\*\*/ { runs++ }
    inside && !/^[ \t]/ { inside = 0 }
    END { print runs + 0 }
  ' "$note")"
  proposed="$(awk -v slug="$slug" '
    $0 ~ /^- \[[ xX]\] #task/ {
      inside = ($0 ~ ("slug::" slug "([ \t]|$)"))
      next
    }
    inside && /^[ \t]+\*\*Trace:\*\*/ {
      line = $0
      sub(/^[ \t]+\*\*Trace:\*\*[ ]*/, "", line)
      split(line, parts, " · ")
      print parts[1]
      exit
    }
    inside && !/^[ \t]/ { inside = 0 }
  ' "$note")"
  case "$proposed" in ''|*'!'*) proposed="no trace yet" ;; esac
  # A task sent back without a single Run line is attempt one: 0 would read as "none yet".
  [ "${attempt:-0}" -ge 1 ] 2>/dev/null || attempt=1
  entry="  **Rejected:** ${attempt} · ${proposed} · ${reason}"
  if grep -qxF "$entry" "$note"; then
    printf '%s: back to in-progress (%s) · already in the rejected list\n' "$slug" "$reason"
    exit 0
  fi
  # After **Trace:** when there is one (the order docs/protocol.md defines), otherwise at the
  # end of the task's block: a review that never wrote a trace still has a dead end to record.
  awk -v entry="$entry" -v slug="$slug" '
    function flush() { if (inside && !placed) print entry; inside = 0; placed = 0 }
    $0 ~ /^- \[[ xX]\] #task/ {
      flush()
      inside = ($0 ~ ("slug::" slug "([ \t]|$)"))
      print
      next
    }
    inside && /^[ \t]+\*\*Trace:\*\*/ { print; print entry; placed = 1; next }
    inside && !/^[ \t]/ { flush(); print; next }
    { print }
    END { flush() }
  ' "$note" > "${note}.new" && mv -f "${note}.new" "$note" || exit 1

  # The reason goes on the Run line so the next session reads why it came back.
  if grep -q '^\s*\*\*Run:\*\*' "$note"; then
    awk -v slug="$slug" -v why="$reason" '
      $0 ~ /^- \[[ xX]\] #task/ && $0 ~ ("slug::" slug "([ \t]|$)") { inside = 1; print; next }
      inside && /^[ \t]+\*\*Run:\*\*/ { print $0 " · back: " why; inside = 0; next }
      inside && /^  / { print; next }
      { inside = 0; print }
    ' "$note" > "${note}.new" && mv -f "${note}.new" "$note"
  fi
  printf '%s: back to in-progress (%s)\n' "$slug" "$reason"
  exit 0
}


# review_task <project> <slug>: the only sanctioned way from in-progress to review.
# A review is a claim that the work passes its own acceptance command. If the receipt
# has no `outcome passed`, there is nothing to review and the task stays where it is:
# letting it through makes the morning queue an opinion poll.
review_task() {
  local project="$1" slug="$2" file line status receipt
  file="$(find_note "$project")" || exit 3
  [ -n "$file" ] || { echo "${0##*/}: no project.md for '$project'" >&2; exit 3; }
  line="$(grep -n "slug::$slug\b" "$file" | head -1 | cut -d: -f1)"
  [ -n "$line" ] || { echo "${0##*/}: task '$slug' not found in $file" >&2; exit 3; }
  status="$(task_status "$file" "$slug")"
  [ "$status" = "in-progress" ] || {
    echo "${0##*/}: '$slug' is $status, not in-progress" >&2; exit 4; }
  receipt="$(awk -v s="$slug" '
    /^ *- \[[ xX]\] #task/ { intask = ($0 ~ ("slug::" s "([ \t]|$)")); next }
    intask && /\*\*Run:\*\*/ { last = $0 }
    END { if (last ~ /outcome[ \t]+passed/) print "passed"; else if (last ~ /outcome[ \t]+failed/) print "failed" }
  ' "$file")"
  if [ "$receipt" != "passed" ]; then
    echo "${0##*/}: refusing to review '$slug': the receipt says '${receipt:-nothing}'." >&2
    echo "  Run scripts/medha-verify.sh $project $slug first; a review without a pass is a claim." >&2
    exit 6
  fi
  bash "$(dirname "$0")/medha-lock.sh" run "$(dirname "$file")" -- \
    awk -v s="$slug" 'BEGIN { done = 0 }
      !done && $0 ~ "slug::" s "([ \t]|$)" { sub(/status::in-progress/, "status::review"); done = 1 }
      { print }' "$file" > "$file.tmp" && mv "$file.tmp" "$file"
  printf '%s: in-progress -> review (outcome passed)\n' "$slug"
  exit 0
}

mode="list"
case "${1:-}" in
  --accept) mode="accept"; shift ;;
  --back)   mode="back";   shift ;;
  --review) mode="review"; shift ;;
  -h|--help) usage ;;
esac

case "$mode" in
  accept)
    [ "$#" -eq 2 ] || usage
    accept_task "$1" "$2"
    ;;
  back)
    [ "$#" -eq 3 ] || usage
    back_task "$1" "$2" "$3"
    ;;
  review)
    [ "$#" -eq 2 ] || usage
    review_task "$1" "$2"
    ;;
  list)
    project=""
    for arg in "$@"; do
      case "$arg" in
        --no-color) NO_COLOR=1 ;;
        -*) usage ;;
        *) project="$arg" ;;
      esac
    done
    list_queue "$project"
    ;;
esac
