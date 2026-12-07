#!/usr/bin/env bash
# medha-review.sh - the morning queue: what is waiting on a person, with its evidence.
#
# Usage:
#   medha-review.sh [<project>] [--no-color]   the queue
#   medha-review.sh --accept <project> <slug>... [--force]   close one or more as done
#   medha-review.sh --accept-merged <project> [--yes] [--dry-run]
#                                              close what is already on origin/main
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
# Closing costs what undoing it would cost, so every line says which kind it is. The
# class is derived when the queue is read and is never written anywhere:
#   merged      the stamped sha, or a sha named in the **Trace:**, is an ancestor of
#               origin/main: the decision was already taken when it was merged
#   reversible  not merged, a pass on the current head, and every file changed against
#               origin/main is documentation or a test (docs/**, *.md, tests/**,
#               CHANGELOG*)
#   inspect     everything else, and anything stale or failed
# The class is printed in front of the line when the repository is found and nothing
# is printed when it is not. The order stays urgency first, then merged, reversible,
# inspect.
#
# --accept takes several slugs, holds the vault lock once and rewrites the note once.
# It is idempotent: a slug that is already done prints `already done` and is neither
# rewritten nor logged again. Each task it closes gets one `done` line in logs/. When
# some slugs cannot be closed the others still are, each refusal is reported by name
# and the exit status is the highest of their codes.
# --accept-merged closes only the tasks classified merged. Without --yes (or with
# --dry-run) it prints what it would close and writes nothing.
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
       medha-review.sh --accept <project> <slug>... [--force]
       medha-review.sh --accept-merged <project> [--yes] [--dry-run]
       medha-review.sh --back <project> <slug> <reason>

Lists the tasks in review with their verdict, class (merged, reversible, inspect)
and evidence, or closes some, or sends one back. A pass whose stamped sha is no
longer the head of the repo is shown as [stale]; --accept refuses a stale or failed
verdict unless --force is given, and says `already done` for a closed task.
--accept-merged closes only what is already on origin/main, and only with --yes.
Exit status: 0 ok, 1 nothing to do, 2 usage, 3 no such task, 4 not in review,
5 no Trace to close on, 6 the verdict does not match the head. With several slugs
the valid ones are closed and the status is the highest code among the refusals.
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

# classify <repo> <outcome> <sha> <trace-shas>: the class of a close. Sets CLASS
# (merged, reversible, inspect, or empty when the repository cannot be found), STALE
# (1 when the pass was given on a commit that is no longer the head) and PROOF (the
# sha that was found on origin/main). One function for the queue and for the accept
# path, so what is printed and what is enforced cannot disagree.
classify() {
  local repo="$1" outcome="$2" sha="$3" tshas="$4" c path paths
  CLASS=""; STALE=0; PROOF=""
  [ -n "$repo" ] || return 0
  CLASS="inspect"
  case "$outcome" in failed|budget-stop|aborted) return 0 ;; esac
  for c in $sha ${tshas//,/ }; do
    if git -C "$repo" merge-base --is-ancestor "${c}^{commit}" origin/main 2>/dev/null; then
      CLASS="merged"; PROOF="$c"
      return 0
    fi
  done
  [ "$outcome" = "passed" ] || return 0
  if verdict_is_stale "$repo" "$sha"; then STALE=1; return 0; fi
  # A pass with no sha beside it cannot be tied to the head it would be reversible on.
  [ -n "$sha" ] || return 0
  paths="$(git -C "$repo" diff --name-only origin/main...HEAD 2>/dev/null)" || return 0
  [ -n "$paths" ] || return 0
  while IFS= read -r path; do
    case "$path" in
      docs/*|*.md|tests/*|CHANGELOG*) ;;
      *) return 0 ;;
    esac
  done <<< "$paths"
  CLASS="reversible"
  return 0
}

# task_rows <note>: one line per task,
# `slug|status|outcome|sha|trace-shas|has_trace|evidence`. The evidence is last
# because it is free text and may hold the separator.
task_rows() {
  awk '
    function clean(s) { sub(/^[ \t]*\*\*[A-Za-z]+:\*\*[ \t]*/, "", s); return s }
    # Every token of the Trace that could be a commit: 7 to 40 hex digits.
    function hexes(s,    n, tok, i, out) {
      n = split(s, tok, /[^A-Za-z0-9]+/); out = ""
      for (i = 1; i <= n; i++)
        if (length(tok[i]) >= 7 && length(tok[i]) <= 40 && tok[i] ~ /^[0-9a-f]+$/)
          out = out (out == "" ? "" : ",") tok[i]
      return out
    }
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
      printf "%s|%s|%s|%s|%s|%d|%s\n", cur, st, outcome, sha, hexes(trace), has_trace, evidence
    }
    END { if (cur != "") emit() }
  ' "$1"
}

list_queue() {
  local only="${1:-}" rows="" note project repo
  local slug status outcome sha tshas has_trace evidence verdict rank order
  for note in "$MEDHA_VAULT"/medha/*/project.md; do
    [ -f "$note" ] || continue
    project="$(basename "$(dirname "$note")")"
    if [ -n "$only" ] && [ "$project" != "$only" ]; then continue; fi
    repo="$(note_repo "$note")"
    while IFS='|' read -r slug status outcome sha tshas has_trace evidence; do
      [ "$status" = "review" ] || continue
      classify "$repo" "$outcome" "$sha" "$tshas"
      verdict="$outcome"
      [ "$STALE" = 1 ] && verdict="stale"
      # A stale pass ranks with the failures: both wait on a decision, not on a read.
      case "$verdict" in
        failed|budget-stop|aborted|stale) rank=0 ;;
        "") rank=1 ;;
        *) rank=2 ;;
      esac
      case "$CLASS" in
        merged) order=0 ;;
        reversible) order=1 ;;
        inspect) order=2 ;;
        *) order=3 ;;
      esac
      rows="$rows$rank|$order|$project|$slug|$verdict|$CLASS|$evidence"$'\n'
    done < <(task_rows "$note")
  done
  rows="$(printf '%s' "$rows" | grep -v '^$' | sort -t'|' -k1,1n -k2,2n -k3,3 -k4,4)"

  if [ -z "$rows" ]; then
    echo "nothing to review"
    exit 1
  fi

  local green="\033[32m" red="\033[31m" yellow="\033[33m" off="\033[0m" label class
  if ! [ -t 1 ] || [ -n "${NO_COLOR:-}" ]; then green=""; red=""; yellow=""; off=""; fi
  while IFS='|' read -r rank order project slug verdict class evidence; do
    case "$verdict" in
      passed) label="${green}passed${off}" ;;
      stale) label="${red}[stale]${off}" ;;
      failed|budget-stop|aborted) label="${red}${verdict}${off}" ;;
      *) label="${yellow}no verdict${off}" ;;
    esac
    printf '%s%-10s %-28s %b\n           %s\n' "${class:+$class · }" "$project" "$slug" "$label" "$evidence"
  done <<< "$rows"
  local n
  n="$(printf '%s\n' "$rows" | wc -l | tr -d ' ')"
  printf '\n%s waiting\n' "$n"
  exit 0
}

# refuse <code> <message>: one slug that will not be closed. The others still are;
# the exit status is the highest code seen.
refuse() {
  echo "${0##*/}: $2" >&2
  [ "$1" -gt "$worst" ] && worst="$1"
  return 0
}

# accept_tasks <project> <force> <only-merged> <slug>...: close every slug that can
# be closed, under one lock and with one rewrite of the note.
accept_tasks() {
  local project="$1" force="$2" only_merged="$3"
  shift 3
  local note dir repo rows row slug seen=" " closing="" worst=0
  local status outcome sha tshas has_trace evidence
  note="$(find_note "$project")"
  [ -n "$note" ] || die "no project $project in $MEDHA_VAULT/medha"
  dir="$(dirname "$note")"

  # Read, decide and write under the same lock: a decision taken on a note that
  # another writer is about to change is a decision about a task that no longer exists.
  # shellcheck source=medha-lock.sh
  . "$here/medha-lock.sh"
  medha_lock_acquire "$dir" || exit $?

  repo="$(note_repo "$note")"
  rows="$(task_rows "$note")"
  for slug in "$@"; do
    case "$seen" in *" $slug "*) continue ;; esac
    seen="$seen$slug "
    row="$(printf '%s\n' "$rows" | awk -F'|' -v slug="$slug" '$1 == slug { print; exit }')"
    if [ -z "$row" ]; then refuse 3 "$slug not found in $project"; continue; fi
    IFS='|' read -r _ status outcome sha tshas has_trace evidence <<< "$row"
    if [ "$status" = "done" ]; then printf '%s: already done\n' "$slug"; continue; fi
    if [ "$status" != "review" ]; then refuse 4 "$slug is not in review"; continue; fi
    # Closing on nothing is how a ledger starts lying: the trace has to exist before
    # the box is ticked.
    if [ "$has_trace" != 1 ]; then
      refuse 5 "$slug has no **Trace:**, so there is nothing to close on"
      continue
    fi
    classify "$repo" "$outcome" "$sha" "$tshas"
    if [ "$only_merged" = 1 ] && [ "$CLASS" != "merged" ]; then
      refuse 6 "refusing: $slug cannot be proven an ancestor of origin/main"
      continue
    fi
    # A verdict that is not a pass on the current head is not a reason to close: the
    # person can still decide to, and says so with --force.
    if [ "$force" != 1 ]; then
      case "$outcome" in
        failed|budget-stop|aborted)
          refuse 6 "refusing: the verdict does not match the head ($slug is [$outcome]; --force closes it anyway)"
          continue ;;
      esac
      if [ "$STALE" = 1 ]; then
        refuse 6 "refusing: the verdict does not match the head ($slug is [stale]: verified at $sha; verify again, or --force)"
        continue
      fi
    fi
    closing="$closing$slug,"
  done

  if [ -n "$closing" ]; then
    # One awk pass, matched on the exact slug: a pattern anchored on `slug::one` also
    # rewrites `slug::one-two`, and this is the guard that decides what is closed.
    awk -v list="$closing" '
      BEGIN { n = split(list, name, ","); for (i = 1; i <= n; i++) if (name[i] != "") want[name[i]] = 1 }
      /^- \[[ xX]\] #task/ && /status::review/ && match($0, /slug::[a-z0-9-]+/) {
        if (substr($0, RSTART + 6, RLENGTH - 6) in want) {
          sub(/^- \[ \]/, "- [x]")
          sub(/status::review/, "status::done")
        }
      }
      { print }
    ' "$note" > "${note}.new" && mv -f "${note}.new" "$note" || exit 1
    local IFS=','
    for slug in $closing; do
      [ -n "$slug" ] || continue
      printf '%s: done\n' "$slug"
      # The log line is written under the same lock as the note. Logging never fails
      # the close: the task is done whether or not the line landed.
      if [ -r "$here/medha-log.sh" ]; then
        bash "$here/medha-log.sh" event "$dir" done "$slug" >/dev/null 2>&1 \
          || echo "${0##*/}: warning: $slug is done but was not logged" >&2
      fi
    done
  fi
  exit "$worst"
}

# accept_merged <project> <yes>: the tasks in review that are already on origin/main.
# A plan unless <yes> is 1; the close itself goes through accept_tasks, which proves
# each one again under the lock.
accept_merged() {
  local project="$1" yes="$2" note repo plan="" slugs=()
  local slug status outcome sha tshas has_trace evidence
  note="$(find_note "$project")"
  [ -n "$note" ] || die "no project $project in $MEDHA_VAULT/medha"
  repo="$(note_repo "$note")"
  if [ -z "$repo" ]; then
    echo "${0##*/}: the repository of $project is not on this machine, so nothing can be proven merged" >&2
    exit 1
  fi
  while IFS='|' read -r slug status outcome sha tshas has_trace evidence; do
    [ "$status" = "review" ] || continue
    classify "$repo" "$outcome" "$sha" "$tshas"
    [ "$CLASS" = "merged" ] || continue
    slugs+=("$slug")
    plan="$plan  $slug · sha $PROOF"$'\n'
  done < <(task_rows "$note")
  if [ "${#slugs[@]}" -eq 0 ]; then
    echo "nothing in review in $project is on origin/main"
    exit 1
  fi
  if [ "$yes" != 1 ]; then
    printf '%s: %s task(s) in review are already on origin/main\n%s' "$project" "${#slugs[@]}" "$plan"
    echo "nothing written; run again with --yes to close them"
    exit 0
  fi
  accept_tasks "$project" 0 1 "${slugs[@]}"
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
  --accept-merged) mode="accept-merged"; shift ;;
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
    [ "${#args[@]}" -ge 2 ] || usage
    accept_tasks "${args[0]}" "$force" 0 "${args[@]:1}"
    ;;
  accept-merged)
    yes=0
    dry=0
    args=()
    for arg in "$@"; do
      case "$arg" in
        --yes) yes=1 ;;
        --dry-run) dry=1 ;;
        -*) usage ;;
        *) args+=("$arg") ;;
      esac
    done
    [ "${#args[@]}" -eq 1 ] || usage
    # --dry-run wins over --yes: asking for both is asking to look.
    [ "$dry" = 1 ] && yes=0
    accept_merged "${args[0]}" "$yes"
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
