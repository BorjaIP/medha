#!/usr/bin/env bash
# medha-review.sh - the morning queue: what is waiting on a person, with its evidence.
#
# Usage:
#   medha-review.sh [<project>] [--no-color]   the queue
#   medha-review.sh --review <project> <slug>  in-progress -> review, only with a passing receipt
#                                              and a baseline
#   medha-review.sh --accept <project> <slug>... --lesson "<one line>" [--force]
#                                              close one or more as done
#   medha-review.sh --accept-merged <project> [--yes --lesson "<one line>"] [--dry-run]
#                                              close what is already on origin/main
#   medha-review.sh --back   <project> <slug> <reason>   send it back to in-progress
#   medha-review.sh --digest [<project>]       the queue in a few lines, for a message
#   medha-review.sh --weekly [<project>]       the lessons of the week and the unruled ones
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
# --review also asks for the **Baseline:** medha-start.sh wrote before the work. A red one
# is satisfied only by a pass stamped on another commit than the red one: the same commit
# failing and then passing is not evidence of work. --digest prints the reason of a
# waived baseline.
#
# --accept takes several slugs, holds the vault lock once and rewrites the note once.
# It is idempotent: a slug that is already done prints `already done` and is neither
# rewritten nor logged again. Each task it closes gets one `done` line in logs/. When
# some slugs cannot be closed the others still are, each refusal is reported by name
# and the exit status is the highest of their codes.
# --accept-merged closes only the tasks classified merged. Without --yes (or with
# --dry-run) it prints what it would close and writes nothing.
#
# A queue that only grows is a queue nobody reads, so each line carries how long it
# has waited. The age is derived from the **Run:** line (`ended YYYY-MM-DD HH:MM`,
# else the first date on that line, else unknown) and never written: past 48 hours the
# line says `[aging]`, past 7 days `[aging] [stale]`.
#
# --digest prints the same queue as a short grouped summary: one line of counts per
# project, then at most ten tasks under `1) failed/stale`, `2) already on main` and
# `3) needs eyes`, then `+N more`. No color. When nothing is in review it prints
# nothing at all and exits 1, so a scheduler can send the output as it is and stay
# silent on an empty queue.
# After the queue, --digest lists every project whose latest loop round was stopped
# (the last **Stop:** of loop.md), under `stalled rounds`, `rounds out of budget` or
# `rounds stopped`; a stop is reason enough to print, with nothing in review.
#
# A close costs one lesson. --lesson is required whenever something is about to be
# closed, must not be blank and must not restate the title. It is appended to
# notes/lessons.md (never rewritten) and the **Trace:** of the task links it. One call
# with several slugs records the same sentence once per task.
# --weekly lists the lessons of the last seven days, then `candidates for a rule:` with
# the older ones that no rule quotes. A rule quotes a lesson when the sentence or its
# first six words appear in docs/**/*.md or loop.md, in the project folder or in its
# repository.
#
# MDN_NOW="YYYY-MM-DD HH:MM" overrides the clock (tests).
#
# Exit status: 0 listed or changed, 1 nothing to do, 2 usage, 3 task not found,
#              4 the task is not in review, 5 refusing: no **Trace:** to close on, or
#                --review found no **Baseline:**,
#              6 refusing on the receipt: --review found no passing receipt to move
#                the task to review (nothing overrides that), or --accept found a
#                verdict that does not match the head (stale or failed; --force
#                closes it anyway), 9 no usable lesson to close with.
# Requires bash, awk and sed, git for the freshness check and GNU date for the age;
# the writes take the same lock as every other writer.

set -u

CONFIG_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/medha"
CONFIG="${CONFIG_DIR}/config.md"

usage() {
  cat >&2 <<'EOF'
usage: medha-review.sh [<project>] [--no-color]
       medha-review.sh --review <project> <slug>
       medha-review.sh --accept <project> <slug>... --lesson "<one line>" [--force]
       medha-review.sh --accept-merged <project> [--yes --lesson "<one line>"] [--dry-run]
       medha-review.sh --back <project> <slug> <reason>
       medha-review.sh --digest [<project>]
       medha-review.sh --weekly [<project>]

Lists the tasks in review with their verdict, class (merged, reversible, inspect)
and evidence, or closes some, or sends one back. A task waiting more than 48 hours
is marked [aging], more than 7 days [aging] [stale]. --digest prints a grouped
summary of at most ten tasks, then the loop rounds that are stopped, and nothing at all
(exit 1) when there is neither.
--review moves an in-progress task to review only when its last Run says
`outcome passed`. A pass whose stamped sha is no
longer the head of the repo is shown as [stale]; --accept refuses a stale or failed
verdict unless --force is given, and says `already done` for a closed task.
--accept-merged closes only what is already on origin/main, and only with --yes.
Every close needs --lesson. --weekly prints the recent lessons and the older ones
that no rule in docs/ or loop.md quotes.
Exit status: 0 ok, 1 nothing to do, 2 usage, 3 no such task, 4 not in review
(or, for --review, not in-progress), 5 no Trace to close on or no Baseline to
review on, 6 no passing receipt (after a red baseline, on a new commit)
to review on, or the verdict does not match the head. With several slugs
the valid ones are closed and the status is the highest code among the refusals.
9 means no usable lesson to close with.
EOF
  exit 2
}

die() { echo "${0##*/}: $*" >&2; exit 2; }

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=medha-acceptance.sh
. "$here/medha-acceptance.sh"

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

# task_owner <note> <slug>: `me` or `agent`, nothing when the line has none.
task_owner() {
  awk -v slug="$2" '
    $0 ~ /^- \[[ xX]\] #task/ && $0 ~ ("slug::" slug "([ \t]|$)") {
      if (match($0, /owner::[a-z]+/)) { print substr($0, RSTART + 7, RLENGTH - 7) }
      exit
    }
  ' "$1"
}

# log_event <project-dir> <event> <slug> [text]: through medha-log.sh, the one writer of
# logs/. Logging never fails the change it records.
log_event() {
  [ -r "$here/medha-log.sh" ] || return 0
  bash "$here/medha-log.sh" event "$@" >/dev/null 2>&1 \
    || echo "${0##*/}: warning: $2 of $3 was not logged" >&2
  return 0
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

# age_of <when>: how long ago `YYYY-MM-DD[ HH:MM]` was. Sets AGE_S (seconds, empty
# when it cannot be told) and AGE (`3d`, `5h`, or `unknown`). Derived, never written.
NOW_S="$(date -d "${MDN_NOW:-now}" +%s 2>/dev/null)" || NOW_S="$(date +%s)"
AGING_S=172800
STALE_S=604800
age_of() {
  local when="$1" then hours
  AGE_S=""; AGE="unknown"
  [ -n "$when" ] || return 0
  then="$(date -d "$when" +%s 2>/dev/null)" || return 0
  AGE_S=$(( NOW_S - then ))
  [ "$AGE_S" -ge 0 ] || AGE_S=0
  hours=$(( AGE_S / 3600 ))
  if [ "$hours" -ge 24 ]; then AGE="$(( hours / 24 ))d"; else AGE="${hours}h"; fi
  return 0
}

# task_rows <note>: one line per task,
# `slug|status|outcome|sha|trace-shas|has_trace|when|diff|evidence`. `when` is the
# stamp the age is derived from, `diff` the size the verifier stamped. The evidence is
# last because it is free text and may hold the separator.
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
      when = ""; diff = ""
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
      if (match(run, /(^|[ \t])diff:[^ \t]+/)) {
        diff = substr(run, RSTART, RLENGTH)
        sub(/^[ \t]*diff:/, "", diff)
      }
      # When the wait began: the end of the run, else the first date on the line.
      if (match(run, /ended[ \t]+[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9][ \t]+[0-9][0-9]:[0-9][0-9]/)) {
        when = substr(run, RSTART, RLENGTH)
        sub(/^ended[ \t]+/, "", when)
      } else if (match(run, /[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]([ \t]+[0-9][0-9]:[0-9][0-9])?/)) {
        when = substr(run, RSTART, RLENGTH)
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
      printf "%s|%s|%s|%s|%s|%d|%s|%s|%s\n", cur, st, outcome, sha, hexes(trace), has_trace, when, diff, evidence
    }
    END { if (cur != "") emit() }
  ' "$1"
}

list_queue() {
  local only="${1:-}" rows="" note project repo
  local slug status outcome sha tshas has_trace when diff evidence verdict rank order tags
  for note in "$MEDHA_VAULT"/medha/*/project.md; do
    [ -f "$note" ] || continue
    project="$(basename "$(dirname "$note")")"
    if [ -n "$only" ] && [ "$project" != "$only" ]; then continue; fi
    repo="$(note_repo "$note")"
    while IFS='|' read -r slug status outcome sha tshas has_trace when diff evidence; do
      [ "$status" = "review" ] || continue
      classify "$repo" "$outcome" "$sha" "$tshas"
      verdict="$outcome"
      [ "$STALE" = 1 ] && verdict="stale"
      # The wait is said on the line and changes nothing else: the order is still
      # the verdict's, so a queue read twice in a week keeps its shape.
      age_of "$when"
      tags=""
      if [ -n "$AGE_S" ] && [ "$AGE_S" -gt "$AGING_S" ]; then
        tags=" [aging]"
        if [ "$AGE_S" -gt "$STALE_S" ] && [ "$verdict" != "stale" ]; then tags="$tags [stale]"; fi
      fi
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
      rows="$rows$rank|$order|$project|$slug|$verdict|$CLASS|$tags|$evidence"$'\n'
    done < <(task_rows "$note")
  done
  rows="$(printf '%s' "$rows" | grep -v '^$' | sort -t'|' -k1,1n -k2,2n -k3,3 -k4,4)"

  if [ -z "$rows" ]; then
    echo "nothing to review"
    exit 1
  fi

  local green="\033[32m" red="\033[31m" yellow="\033[33m" off="\033[0m" label class
  if ! [ -t 1 ] || [ -n "${NO_COLOR:-}" ]; then green=""; red=""; yellow=""; off=""; fi
  local tags
  while IFS='|' read -r rank order project slug verdict class tags evidence; do
    case "$verdict" in
      passed) label="${green}passed${off}" ;;
      stale) label="${red}[stale]${off}" ;;
      failed|budget-stop|aborted) label="${red}${verdict}${off}" ;;
      *) label="${yellow}no verdict${off}" ;;
    esac
    printf '%s%-10s %-28s %b%s\n           %s\n' "${class:+$class · }" "$project" "$slug" "$label" "$tags" "$evidence"
  done <<< "$rows"
  local n
  n="$(printf '%s\n' "$rows" | wc -l | tr -d ' ')"
  printf '\n%s waiting\n' "$n"
  exit 0
}

# The sentence --lesson carried, trimmed to one line. Empty until a close is asked for.
LESSON=""

# normalize <text>: lower case words between single spaces, so that case, punctuation
# and line wrapping never decide whether two sentences are the same one.
normalize() {
  printf ' %s ' "$1" | tr '[:upper:]' '[:lower:]' | tr '[:punct:][:space:]' ' ' | tr -s ' '
}

# safe_text <text>: tag-like tokens outside inline code go in backticks, the same rule
# medha-log.sh applies (docs/protocol.md, "Text safety").
safe_text() {
  MDN_TXT="$1" awk '
    function wrap(seg,    out) {
      out = ""
      while (match(seg, /<\/?[A-Za-z][A-Za-z0-9._:-]*([ \t][^<>`]*)?\/?>/)) {
        out = out substr(seg, 1, RSTART - 1) "`" substr(seg, RSTART, RLENGTH) "`"
        seg = substr(seg, RSTART + RLENGTH)
      }
      return out seg
    }
    BEGIN {
      n = split(ENVIRON["MDN_TXT"], part, "`")
      for (i = 1; i <= n; i++)
        printf "%s%s", (i > 1 ? "`" : ""), (i % 2 == 1 ? wrap(part[i]) : part[i])
    }'
}

# task_title <note> <slug>: the **Title:** of the task's own block.
task_title() {
  awk -v slug="$2" '
    /^- \[[ xX]\] #task/ { inside = ($0 ~ ("slug::" slug "([ \t\r]|$)")); next }
    inside && /^[ \t]+\*\*Title:\*\*/ { sub(/^[ \t]+\*\*Title:\*\*[ \t]*/, ""); print; exit }
  ' "$1"
}

# append_lessons <project-dir> <slug>...: one block per task at the end of
# notes/lessons.md. Only ever appends.
append_lessons() {
  local file="$1/notes/lessons.md" slug day text
  shift
  day="$(date -d "@$NOW_S" +%F)"
  text="$(safe_text "$LESSON")"
  mkdir -p "${file%/*}" || return 1
  if [ ! -s "$file" ]; then
    printf '# Lessons\n\n' > "$file" || return 1
  elif [ -n "$(tail -c 1 "$file")" ]; then
    printf '\n' >> "$file" || return 1
  fi
  for slug in "$@"; do
    printf -- '- %s · `%s` · %s\n' "$day" "$slug" "$text" >> "$file" || return 1
  done
}

# lesson_rows <file>: `date|slug|sentence`, one per block. A block somebody wrapped by
# hand is joined back into its sentence.
lesson_rows() {
  awk '
    function emit() { if (day != "") print day "|" slug "|" text; day = "" }
    { sub(/\r$/, "") }
    /^- [0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9] · `[a-z0-9-]+` · / {
      emit()
      day = substr($0, 3, 10)
      match($0, /`[a-z0-9-]+`/)
      slug = substr($0, RSTART + 1, RLENGTH - 2)
      text = substr($0, RSTART + RLENGTH)
      sub(/^ · /, "", text)
      next
    }
    day != "" && /^[ \t]+[^ \t]/ { line = $0; sub(/^[ \t]+/, "", line); text = text " " line; next }
    { emit() }
    END { emit() }
  ' "$1"
}

# rules_text <root>...: everything a rule can be written in, as one normalized string.
rules_text() {
  local root all=""
  for root in "$@"; do
    [ -n "$root" ] || continue
    if [ -d "$root/docs" ]; then
      all="$all $(find "$root/docs" -type f -name '*.md' -exec cat {} + 2>/dev/null)"
    fi
    [ -f "$root/loop.md" ] && all="$all $(cat "$root/loop.md")"
  done
  normalize "$all"
}

# weekly [<project>]: what was learned in the last seven days, then what is older and
# still not a rule. Read-only.
weekly() {
  local only="${1:-}" note project dir rules cutoff day slug text line recent="" old=""
  local words
  if [ -n "$only" ] && [ -z "$(find_note "$only")" ]; then die "no project $only in $MEDHA_VAULT/medha"; fi
  cutoff="$(date -d "$(date -d "@$NOW_S" +%F) 7 days ago" +%F)"
  for note in "$MEDHA_VAULT"/medha/*/project.md; do
    [ -f "$note" ] || continue
    dir="$(dirname "$note")"
    project="$(basename "$dir")"
    if [ -n "$only" ] && [ "$project" != "$only" ]; then continue; fi
    [ -f "$dir/notes/lessons.md" ] || continue
    rules="$(rules_text "$dir" "$(note_repo "$note")")"
    while IFS='|' read -r day slug text; do
      line="$day · $slug · $text"
      if [[ ! "$day" < "$cutoff" ]]; then
        recent="$recent$line"$'\n'
        continue
      fi
      read -r -a words <<< "$(normalize "$text")"
      # The first six words are a prefix of the sentence, so they cover both cases.
      case "$rules" in *" ${words[*]:0:6} "*) continue ;; esac
      old="$old$line"$'\n'
    done < <(lesson_rows "$dir/notes/lessons.md")
  done
  if [ -n "$recent" ]; then printf '%s' "$recent" | sort; else echo "no lessons this week"; fi
  echo "candidates for a rule:"
  [ -z "$old" ] || printf '%s' "$old" | sort
  weekly_blind_spots "$only"
  exit 0
}

# weekly_blind_spots [<project>]: every KPI beside the blind spot it declares. A number without
# its blind spot is the half of the picture that flatters, so the line is printed even when there
# is no number to put next to it. The command is never run here: this reads what the last run
# recorded (`value::`), and says `unknown` when nothing did.
weekly_blind_spots() {
  local only="${1:-}" note dir project loop
  for note in "$MEDHA_VAULT"/medha/*/project.md; do
    [ -f "$note" ] || continue
    dir="$(dirname "$note")"
    project="$(basename "$dir")"
    if [ -n "$only" ] && [ "$project" != "$only" ]; then continue; fi
    loop="$dir/loop.md"
    [ -f "$loop" ] || continue
    awk -v project="$project" '
      /^[ \t]*(-[ \t]+)?kpi::/ {
        line = $0
        sub(/^[ \t]*(-[ \t]+)?kpi::[ \t]*/, "", line)
        cmd = line; sub(/[ \t]+(direction|blind|value)::.*$/, "", cmd)
        blind = line
        if (line ~ /[ \t]blind::/) { sub(/^.*[ \t]blind::[ \t]*/, "", blind); sub(/[ \t]+value::.*$/, "", blind) }
        else blind = "(no blind:: declared; medha-lint fails this)"
        value = "unknown"
        if (line ~ /[ \t]value::/) { value = line; sub(/^.*[ \t]value::[ \t]*/, "", value); sub(/[ \t]+$/, "", value) }
        printf "%s: kpi %s: %s · blind: %s\n", project, cmd, value, blind
      }
    ' "$loop"
  done
}

# refuse <code> <message>: one slug that will not be closed. The others still are;
# the exit status is the highest code seen.
refuse() {
  echo "${0##*/}: $2" >&2
  # `dir` and `slug` are those of accept_tasks, the only caller.
  case "$1" in 5|6) medha_loop_refused "$dir" "$1" "$slug" ;; esac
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
    IFS='|' read -r _ status outcome sha tshas has_trace _ _ evidence <<< "$row"
    if [ "$status" = "done" ]; then printf '%s: already done\n' "$slug"; continue; fi
    # A person's own task is closed by the person, from wherever it is: there is no run to
    # review, no trace and no verdict. It still costs a lesson, like every close.
    if [ "$(task_owner "$note" "$slug")" = "me" ]; then
      case "$status" in
        backlog|in-progress|review|blocked) ;;
        *) refuse 4 "$slug is $status, which cannot be closed"; continue ;;
      esac
      if [ -n "$LESSON" ] && [ "$(normalize "$LESSON")" = "$(normalize "$(task_title "$note" "$slug")")" ]; then
        refuse 9 "the lesson restates the title of $slug: say what you would want to know next time"
        continue
      fi
      closing="$closing$slug,"
      continue
    fi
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
    if [ -n "$LESSON" ] && [ "$(normalize "$LESSON")" = "$(normalize "$(task_title "$note" "$slug")")" ]; then
      refuse 9 "the lesson restates the title of $slug: say what you would want to know next time"
      continue
    fi
    closing="$closing$slug,"
  done

  # Asked only when something is about to close: a refusal or an `already done` needs none.
  if [ -n "$closing" ] && [ "$(normalize "$LESSON")" = " " ]; then
    refuse 9 'closing a task needs a lesson: --lesson "<what you would want to know next time>"'
    closing=""
  fi

  if [ -n "$closing" ]; then
    # One awk pass, matched on the exact slug: a pattern anchored on `slug::one` also
    # rewrites `slug::one-two`, and this is the guard that decides what is closed.
    awk -v list="$closing" '
      BEGIN { n = split(list, name, ","); for (i = 1; i <= n; i++) if (name[i] != "") want[name[i]] = 1 }
      # The link goes at the end of the Trace of a task closed here, before a CR if any.
      function flush(   i, cr) {
        if (trace && !index(held[trace], "[[notes/lessons#" cur "]]")) {
          cr = sub(/\r$/, "", held[trace]) ? "\r" : ""
          held[trace] = held[trace] " · lesson: [[notes/lessons#" cur "]]" cr
        }
        for (i = 1; i <= count; i++) print held[i]
        count = 0; trace = 0; cur = ""
      }
      cur != "" && !/^  / { flush() }
      /^- \[[ xX]\] #task/ && /status::(review|backlog|in-progress|blocked)/ && match($0, /slug::[a-z0-9-]+/) {
        if (substr($0, RSTART + 6, RLENGTH - 6) in want) {
          cur = substr($0, RSTART + 6, RLENGTH - 6)
          sub(/^- \[ \]/, "- [x]")
          sub(/status::(review|backlog|in-progress|blocked)/, "status::done")
        }
      }
      cur != "" { held[++count] = $0; if ($0 ~ /^[ \t]+\*\*Trace:\*\*/) trace = count; next }
      { print }
      END { flush() }
    ' "$note" > "${note}.new" || exit 1
    local IFS=','
    # The lesson lands before the note moves: a task must not read as done with a link
    # to a lesson that could not be written.
    # shellcheck disable=SC2086
    append_lessons "$dir" $closing || { rm -f "${note}.new"; die "cannot write $dir/notes/lessons.md"; }
    mv -f "${note}.new" "$note" || exit 1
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
  while IFS='|' read -r slug status outcome sha tshas has_trace _ _ evidence; do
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

# loop_stop <project-dir>: `<condition>|<detail>` of the stop of the latest loop round, or
# nothing. An older stop belongs to a round somebody has already moved past.
loop_stop() {
  local started
  [ -r "$1/loop.md" ] && [ -r "$1/.medha/loop-log.md" ] || return 0
  started="$(awk -F' · ' '
    { sub(/\r$/, "") }
    /^\*\*Round:\*\* / && $2 ~ /^started / { date = substr($2, 9) }
    END { print date }
  ' "$1/.medha/loop-log.md")"
  [ -n "$started" ] || return 0
  awk -F' · ' -v started="$started" '
    { sub(/\r$/, "") }
    /^\*\*Stop:\*\* / { condition = substr($1, 11); date = $2; detail = $3 }
    END { if (condition != "" && date >= started) print condition "|" detail }
  ' "$1/loop.md"
}

# digest [<project>]: the queue as a message. Groups by what the person has to do:
# decide on a red or stale verdict, tick what main already holds, read the rest.
# Oldest first inside a group, then the stopped loop rounds. Prints nothing and exits 1
# when nothing is in review and no round is stopped.
digest() {
  local only="${1:-}" rows="" counts="" note project repo n
  local slug status outcome sha tshas has_trace when diff evidence group label ref detail
  local baseline reason stops="" stop rank
  for note in "$MEDHA_VAULT"/medha/*/project.md; do
    [ -f "$note" ] || continue
    project="$(basename "$(dirname "$note")")"
    if [ -n "$only" ] && [ "$project" != "$only" ]; then continue; fi
    repo="$(note_repo "$note")"
    stop="$(loop_stop "$(dirname "$note")")"
    if [ -n "$stop" ]; then
      case "$stop" in
        stall\|*) rank=1 ;;
        budget-*) rank=2 ;;
        *) rank=3 ;;
      esac
      stops="$stops$rank|$project|$stop"$'\n'
    fi
    n=0
    while IFS='|' read -r slug status outcome sha tshas has_trace when diff evidence; do
      [ "$status" = "review" ] || continue
      n=$((n + 1))
      classify "$repo" "$outcome" "$sha" "$tshas"
      age_of "$when"
      case "$outcome" in
        failed|budget-stop|aborted) group=1; label="$outcome" ;;
        *)
          if [ "$CLASS" = "merged" ]; then
            group=2; label="merged"
          elif [ "$STALE" = 1 ] || { [ -n "$AGE_S" ] && [ "$AGE_S" -gt "$STALE_S" ]; }; then
            group=1; label="[stale]"
          else
            group=3; label="${CLASS:-${outcome:-no verdict}}"
          fi ;;
      esac
      ref="$sha"
      [ -n "$ref" ] || ref="$PROOF"
      [ -n "$ref" ] || ref="${tshas%%,*}"
      if [ "$group" = 3 ] && [ -n "$diff" ]; then detail="diff $diff"
      elif [ -n "$ref" ]; then detail="sha $ref"
      else detail=""
      fi
      baseline="$(medha_baseline_of "$note" "$slug")"
      case "$baseline" in
        "waived · "*)
          reason="${baseline#waived · }"
          detail="${detail:+$detail · }waived: ${reason% · *}" ;;
      esac
      rows="$rows$group|${AGE_S:--1}|$project|$slug|$AGE|$label|$detail"$'\n'
    done < <(task_rows "$note")
    [ "$n" -gt 0 ] && counts="$counts$n|$project"$'\n'
  done
  [ -n "$rows$stops" ] || exit 1

  [ -z "$counts" ] || printf '%s' "$counts" | sort -t'|' -k1,1nr -k2,2 | awk -F'|' '
    { line = line (NR > 1 ? " · " : "") $2 ": " $1 }
    END { print line }
  '
  local shown=0 total=0 last="" age
  while IFS='|' read -r group _ project slug age label detail; do
    [ -n "$group" ] || continue
    total=$((total + 1))
    [ "$shown" -lt 10 ] || continue
    if [ "$group" != "$last" ]; then
      case "$group" in
        1) echo "1) failed/stale" ;;
        2) echo "2) already on main" ;;
        3) echo "3) needs eyes" ;;
      esac
      last="$group"
    fi
    printf '   - %s · %s · %s%s\n' "$slug" "$age" "$label" "${detail:+ · $detail}"
    shown=$((shown + 1))
  done < <(printf '%s' "$rows" | sort -t'|' -k1,1n -k2,2nr -k3,3 -k4,4)
  [ "$total" -le "$shown" ] || printf '+%s more\n' "$((total - shown))"
  last=""
  while IFS='|' read -r rank project stop detail; do
    [ -n "$rank" ] || continue
    if [ "$rank" != "$last" ]; then
      case "$rank" in
        1) echo "stalled rounds" ;;
        2) echo "rounds out of budget" ;;
        3) echo "rounds stopped" ;;
      esac
      last="$rank"
    fi
    [ "$stop" != stall ] || detail="$detail · 2 rounds without shrinking"
    printf '   - %s · stop %s · %s\n' "$project" "$stop" "$detail"
  done < <(printf '%s' "$stops" | sort -t'|' -k1,1n -k2,2)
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
  log_event "$(dirname "$note")" reopened "$slug" "$reason"
  printf '%s: back to in-progress (%s)\n' "$slug" "$reason"
  exit 0
}


# check_baseline <note> <slug>: exits when the pass has no first half.
check_baseline() {
  local file="$1" slug="$2" baseline base_sha sha
  baseline="$(medha_baseline_of "$file" "$slug")"
  if [ -z "$baseline" ]; then
    echo "checks-fail-first: $slug has no baseline" >&2
    echo "  medha-start.sh writes it before the work; for one already under way:" >&2
    echo "  scripts/medha-start.sh $file $slug --no-baseline \"<reason>\"" >&2
    medha_loop_refused "$(dirname "$file")" 5 "$slug"
    exit 5
  fi
  case "$baseline" in "red · "*) ;; *) return 0 ;; esac
  base_sha="$(printf '%s\n' "$baseline" | awk -F' · ' '{ print $3 }')"
  # Without a repository there is no commit to compare, which is not evidence either way.
  [ "$base_sha" != "no-git" ] || return 0
  sha="$(awk -v s="$slug" '
    /^ *- \[[ xX]\] #task/ { intask = ($0 ~ ("slug::" s "([ \t]|$)")); next }
    intask && /\*\*Run:\*\*/ { last = $0 }
    END {
      if (match(last, /(^|[ \t])sha:[0-9a-f]+/)) {
        sha = substr(last, RSTART, RLENGTH); sub(/^[ \t]*sha:/, "", sha); print sha
      }
    }
  ' "$file")"
  # Short shas grow with the repository, so one being a prefix of the other is the same.
  if [ -n "$sha" ] && [[ "$sha" != "$base_sha"* ]] && [[ "$base_sha" != "$sha"* ]]; then
    return 0
  fi
  echo "checks-fail-first: $slug was red at $base_sha and its pass is stamped ${sha:-with no sha}" >&2
  echo "  commit the work, then run scripts/medha-verify.sh $file $slug again" >&2
  medha_loop_refused "$(dirname "$file")" 6 "$slug"
  exit 6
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
    medha_loop_refused "$(dirname "$file")" 6 "$slug"
    exit 6
  fi
  check_baseline "$file" "$slug"
  bash "$(dirname "$0")/medha-lock.sh" run "$(dirname "$file")" -- \
    awk -v s="$slug" 'BEGIN { done = 0 }
      !done && $0 ~ "slug::" s "([ \t]|$)" { sub(/status::in-progress/, "status::review"); done = 1 }
      { print }' "$file" > "$file.tmp" && mv "$file.tmp" "$file"
  log_event "$(dirname "$file")" review "$slug"
  printf '%s: in-progress -> review (outcome passed)\n' "$slug"
  exit 0
}

# A lesson is one line: newlines would start blocks of their own in an append-only file.
one_line_lesson() {
  LESSON="$(trim "$(printf '%s' "$LESSON" | tr '\n\r\t' '   ')")"
}

mode="list"
case "${1:-}" in
  --accept) mode="accept"; shift ;;
  --accept-merged) mode="accept-merged"; shift ;;
  --back)   mode="back";   shift ;;
  --digest) mode="digest"; shift ;;
  --review) mode="review"; shift ;;
  --weekly) mode="weekly"; shift ;;
  -h|--help) usage ;;
esac

case "$mode" in
  accept)
    force=0
    args=()
    while [ "$#" -gt 0 ]; do
      case "$1" in
        --force) force=1 ;;
        --lesson) LESSON="${2:-}"; [ "$#" -gt 1 ] && shift ;;
        -*) usage ;;
        *) args+=("$1") ;;
      esac
      shift
    done
    [ "${#args[@]}" -ge 2 ] || usage
    one_line_lesson
    accept_tasks "${args[0]}" "$force" 0 "${args[@]:1}"
    ;;
  accept-merged)
    yes=0
    dry=0
    args=()
    while [ "$#" -gt 0 ]; do
      case "$1" in
        --yes) yes=1 ;;
        --dry-run) dry=1 ;;
        --lesson) LESSON="${2:-}"; [ "$#" -gt 1 ] && shift ;;
        -*) usage ;;
        *) args+=("$1") ;;
      esac
      shift
    done
    [ "${#args[@]}" -eq 1 ] || usage
    # --dry-run wins over --yes: asking for both is asking to look.
    [ "$dry" = 1 ] && yes=0
    one_line_lesson
    accept_merged "${args[0]}" "$yes"
    ;;
  digest)
    [ "$#" -le 1 ] || usage
    case "${1:-}" in -*) usage ;; esac
    digest "${1:-}"
    ;;
  weekly)
    [ "$#" -le 1 ] || usage
    case "${1:-}" in -*) usage ;; esac
    weekly "${1:-}"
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
