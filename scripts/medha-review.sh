#!/usr/bin/env bash
# medha-review.sh - the morning queue: what is waiting on a person, with its evidence.
#
# Usage:
#   medha-review.sh [<project>] [--no-color]   the queue
#   medha-review.sh --accept <project> <slug> [--force]   close it as done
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
# A verdict belongs to a commit. medha-verify.sh stamps `sha:<short>` beside the
# outcome, and the queue compares it with the head of the project's repository (the
# `repo:` of the note: a path, or a URL or owner/name whose last segment is looked up
# under $MEDHA_REPOS, default ~/projects). When the head has moved past the stamped
# commit and that commit is not on origin/main yet, the pass is printed as `[stale]`:
# it was true of some other code. A repository that cannot be found is not evidence of
# drift, so the sha is printed as it is and the verdict is left alone.
#
# Exit status: 0 listed or changed, 1 nothing to do, 2 usage, 3 task not found,
#              4 the task is not in review, 5 refusing: no **Trace:** to close on,
#              6 refusing: the verdict does not match the head (stale or failed;
#                --force closes it anyway).
# Requires bash, awk and sed, and git for the freshness check; the writes take the
# same lock as every other writer.

set -u

CONFIG_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/medha"
CONFIG="${CONFIG_DIR}/config.md"

usage() {
  cat >&2 <<'EOF'
usage: medha-review.sh [<project>] [--no-color]
       medha-review.sh --accept <project> <slug> [--force]
       medha-review.sh --back <project> <slug> <reason>

Lists the tasks in review with their verdict and evidence, or closes one, or sends
it back. A pass whose stamped sha is no longer the head of the repo is shown as
[stale]; --accept refuses a stale or failed verdict unless --force is given.
Exit status: 0 ok, 1 nothing to review, 2 usage, 3 no such task,
4 not in review, 5 no Trace to close on, 6 the verdict does not match the head.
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

# note_repo <note>: the git repository the project's `repo:` names, or nothing.
# A path is used as written (relative ones are tried beside the note first); a URL or
# an owner/name is mapped by its last segment to $MEDHA_REPOS/<name>. Anything that is
# not a git repository on this machine resolves to nothing, and the callers treat
# nothing as "cannot tell", never as drift.
note_repo() {
  local note="$1" raw dir name
  raw="$(frontmatter_get "$note" repo)"
  raw="${raw%%[[:space:]]#*}"
  raw="$(trim "$raw")"
  raw="${raw#[\"\']}"
  raw="${raw%[\"\']}"
  [ -n "$raw" ] || return 0
  case "$raw" in
    /*) dir="$raw" ;;
    "~/"*) dir="$HOME/${raw#"~/"}" ;;
    *)
      dir="$(dirname "$note")/$raw"
      if [ ! -d "$dir" ]; then
        name="${raw%/}"
        name="${name%.git}"
        name="${name##*/}"
        name="${name##*:}"
        [ -n "$name" ] || return 0
        dir="${MEDHA_REPOS:-$HOME/projects}/$name"
      fi
      ;;
  esac
  git -C "$dir" rev-parse --git-dir >/dev/null 2>&1 || return 0
  printf '%s' "$dir"
}

# verdict_is_stale <repo> <sha>: true when the verdict was given on a commit that is
# no longer the head. A commit that already reached origin/main is exempt: the head
# moving on is then main moving on, not work changing under its verdict.
verdict_is_stale() {
  local repo="$1" sha="$2" head full
  [ -n "$repo" ] && [ -n "$sha" ] || return 1
  head="$(git -C "$repo" rev-parse HEAD 2>/dev/null)" || return 1
  full="$(git -C "$repo" rev-parse --verify -q "${sha}^{commit}" 2>/dev/null)" || full=""
  [ "$full" = "$head" ] && return 1
  if [ -n "$full" ] && git -C "$repo" merge-base --is-ancestor "$full" origin/main 2>/dev/null; then
    return 1
  fi
  return 0
}

# task_rows <note>: one line per task, `slug|status|outcome|sha|has_trace|evidence`.
# The evidence is last because it is free text and may hold the separator.
task_rows() {
  awk '
    function clean(s) { sub(/^[ \t]*\*\*[A-Za-z]+:\*\*[ \t]*/, "", s); return s }
    /^- \[[ xX]\] #task/ {
      if (cur != "") emit()
      cur = ""
      if (match($0, /slug::[a-z0-9-]+/)) cur = substr($0, RSTART + 6, RLENGTH - 6)
      st = ""
      if (match($0, /status::[a-z-]+/)) st = substr($0, RSTART + 8, RLENGTH - 8)
      run = ""; trace = ""; outcome = ""; stamp = ""; sha = ""; has_trace = 0
      next
    }
    cur != "" && /^[ \t]+\*\*Run:\*\*/ {
      run = clean($0)
      if (match(run, /outcome[ \t]+(passed|failed|budget-stop|aborted)/)) {
        outcome = substr(run, RSTART + 8, RLENGTH - 8)
      }
      if (match(run, /verified[ \t][0-9-]+[ \t][0-9:]+/)) stamp = substr(run, RSTART + 9, RLENGTH - 9)
      if (match(run, /(^|[ \t])sha:[0-9a-f]+/)) {
        sha = substr(run, RSTART, RLENGTH)
        sub(/^[ \t]*sha:/, "", sha)
      }
      next
    }
    cur != "" && /^[ \t]+\*\*Trace:\*\*/ { trace = clean($0); has_trace = 1; next }
    cur != "" && !/^  / { emit(); cur = "" }
    function emit(   evidence) {
      if (cur == "") return
      evidence = trace
      if (stamp != "" && evidence != "") evidence = evidence " · verified " stamp
      else if (stamp != "") evidence = "verified " stamp
      if (sha != "") evidence = (evidence == "" ? "" : evidence " · ") "sha " sha
      if (evidence == "") evidence = "no evidence yet"
      printf "%s|%s|%s|%s|%d|%s\n", cur, st, outcome, sha, has_trace, evidence
    }
    END { if (cur != "") emit() }
  ' "$1"
}

list_queue() {
  local only="${1:-}" rows="" note project repo
  local slug status outcome sha has_trace evidence verdict rank
  for note in "$MEDHA_VAULT"/medha/*/project.md; do
    [ -f "$note" ] || continue
    project="$(basename "$(dirname "$note")")"
    if [ -n "$only" ] && [ "$project" != "$only" ]; then continue; fi
    repo="$(note_repo "$note")"
    while IFS='|' read -r slug status outcome sha has_trace evidence; do
      [ "$status" = "review" ] || continue
      verdict="$outcome"
      if [ "$outcome" = "passed" ] && verdict_is_stale "$repo" "$sha"; then verdict="stale"; fi
      # A stale pass ranks with the failures: both wait on a decision, not on a read.
      case "$verdict" in
        failed|budget-stop|aborted|stale) rank=0 ;;
        "") rank=1 ;;
        *) rank=2 ;;
      esac
      rows="$rows$rank|$project|$slug|$verdict|$evidence"$'\n'
    done < <(task_rows "$note")
  done
  rows="$(printf '%s' "$rows" | grep -v '^$' | sort -t'|' -k1,1n -k2,2 -k3,3)"

  if [ -z "$rows" ]; then
    echo "nothing to review"
    exit 1
  fi

  local green="\033[32m" red="\033[31m" yellow="\033[33m" off="\033[0m" label
  if ! [ -t 1 ] || [ -n "${NO_COLOR:-}" ]; then green=""; red=""; yellow=""; off=""; fi
  while IFS='|' read -r rank project slug verdict evidence; do
    case "$verdict" in
      passed) label="${green}passed${off}" ;;
      stale) label="${red}[stale]${off}" ;;
      failed|budget-stop|aborted) label="${red}${verdict}${off}" ;;
      *) label="${yellow}no verdict${off}" ;;
    esac
    printf '%-10s %-28s %b\n           %s\n' "$project" "$slug" "$label" "$evidence"
  done <<< "$rows"
  local n
  n="$(printf '%s\n' "$rows" | wc -l | tr -d ' ')"
  printf '\n%s waiting\n' "$n"
  exit 0
}

accept_task() {
  local project="$1" slug="$2" force="$3" note
  note="$(find_note "$project")"
  [ -n "$note" ] || die "no project $project in $MEDHA_VAULT/medha"
  [ "$(task_status "$note" "$slug")" = "review" ] || { echo "${0##*/}: $slug is not in review" >&2; exit 4; }

  local row status outcome sha has_trace evidence
  row="$(task_rows "$note" | awk -F'|' -v slug="$slug" '$1 == slug { print; exit }')"
  IFS='|' read -r _ status outcome sha has_trace evidence <<< "$row"

  # Closing on nothing is how a ledger starts lying: the trace has to exist before
  # the box is ticked.
  [ "$has_trace" = "1" ] || { echo "${0##*/}: $slug has no **Trace:**, so there is nothing to close on" >&2; exit 5; }

  # A verdict that is not a pass on the current head is not a reason to close: the
  # person can still decide to, and says so with --force.
  if [ "$force" != 1 ]; then
    case "$outcome" in
      failed|budget-stop|aborted)
        echo "${0##*/}: refusing: the verdict does not match the head ($slug is [$outcome]; --force closes it anyway)" >&2
        exit 6 ;;
      passed)
        if verdict_is_stale "$(note_repo "$note")" "$sha"; then
          echo "${0##*/}: refusing: the verdict does not match the head ($slug is [stale]: verified at $sha; verify again, or --force)" >&2
          exit 6
        fi ;;
    esac
  fi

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

mode="list"
case "${1:-}" in
  --accept) mode="accept"; shift ;;
  --back)   mode="back";   shift ;;
  -h|--help) usage ;;
esac

case "$mode" in
  accept)
    force=0
    args=()
    for arg in "$@"; do
      case "$arg" in
        --force) force=1 ;;
        -*) usage ;;
        *) args+=("$arg") ;;
      esac
    done
    [ "${#args[@]}" -eq 2 ] || usage
    accept_task "${args[0]}" "${args[1]}" "$force"
    ;;
  back)
    [ "$#" -eq 3 ] || usage
    back_task "$1" "$2" "$3"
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
