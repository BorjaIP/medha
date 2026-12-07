#!/usr/bin/env bash
# medha-verify.sh - run the acceptance command a human wrote and stamp the outcome.
#
# Usage: medha-verify.sh <project.md> <slug> [--dry-run]
#
# The loop has a rule and no way to satisfy it: a dependency is settled when its
# blocker is `done`, or `review` with a passing receipt (`outcome passed` in the
# **Run:** line). Nothing wrote that word, so a night of work could never advance
# the graph and `blocked_by` deadlocked exactly as the design note warned.
#
# The command is not an argument. It comes from `verify.md` next to the project
# note, which the human writes and the worker cannot pass in:
#
#   # medha/atlas/verify.md
#   command: bash tests/run.sh
#
# So an agent can ask for verification and cannot choose what verification means.
# The command runs in the project's `repo:` when the note declares one, otherwise
# in the project folder, with stdout and stderr captured to `.verify/<slug>.log`
# and a sha256 of that output recorded in the receipt: a pass that cannot be
# reproduced from the log is a pass the next person cannot check.
#
# The receipt also says which code was judged: `sha:<short>` is the HEAD of the repo
# the command ran in and `diff:+A/-D,Nf` is the size of the change against
# origin/main (HEAD~1 when there is no origin/main), with `+dirty` when the working
# tree held uncommitted changes. A verdict with no commit beside it cannot be told
# apart from a verdict on some earlier state of the branch, and scripts/medha-review.sh
# reads the sha to say `[stale]` once the head has moved. Outside a git repository the
# receipt says `sha:none` and carries no `diff:`; that never fails the verification.
#
# Exit status:
#   0  the command passed, the receipt says outcome passed
#   1  the task was not found
#   2  usage, or no verify.md, or verify.md has no command
#   3  the task is done; there is nothing left to verify
#   4  the task has no status:: field
#   5  the command failed, the receipt says outcome failed
#   6  the task is still backlog: verification is for work that exists
#   7  the task traces to a session transcript: a transcript is testimony, not evidence
#
# Requires bash, awk, sed, sha256sum (or shasum) and GNU date.

set -u

usage() {
  echo "usage: ${0##*/} <project.md> <slug> [--dry-run]" >&2
  exit 2
}

die() { echo "${0##*/}: $*" >&2; exit 2; }

[ "$#" -ge 2 ] || usage
file="$1"
slug="$2"
shift 2
dry_run=0
while [ "$#" -gt 0 ]; do
  case "$1" in
    --dry-run) dry_run=1; shift ;;
    *) usage ;;
  esac
done

[ -f "$file" ] || die "no such file: $file"
case "$slug" in
  ''|*[!a-z0-9-]*) die "slug must be kebab-case: $slug" ;;
esac

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=medha-lock.sh
. "$here/medha-lock.sh"

project_dir="$(cd "$(dirname "$file")" && pwd)"
verify_md="$project_dir/verify.md"
[ -f "$verify_md" ] || die "no $verify_md: the acceptance command is written by a person, not passed by the caller"

# First `command:` line that is not a comment. Nothing is interpolated: the line is
# the whole command, run through bash -c as written.
command_line="$(awk '
  /^[[:space:]]*#/ { next }
  /^[[:space:]]*command[[:space:]]*:/ {
    sub(/^[[:space:]]*command[[:space:]]*:[[:space:]]*/, "")
    sub(/[[:space:]]+$/, "")
    print
    exit
  }
' "$verify_md")"
[ -n "$command_line" ] || die "$verify_md has no 'command:' line"

# The task line, and only a line that declares a task.
line="$(awk -v s="slug::$slug" '
  $0 ~ /^- \[[ x]\] #task/ && index($0, s) > 0 { print NR; exit }
' "$file")"
[ -n "$line" ] || { echo "${0##*/}: task $slug not found in $file" >&2; exit 1; }

head_line="$(sed -n "${line}p" "$file")"
# A harvested transcript is another model's words. Stamping a verdict onto a trace that cites
# one turns testimony into evidence, which is the injection path the harvest marker exists for.
if awk -v s="$slug" '
    $0 ~ "slug::" s "([ \t]|$)" { intask = 1; next }
    intask && /^- \[[ x]\] #task/ { intask = 0 }
    intask && /\*\*Trace:\*\*/ && /sessions\// { found = 1 }
    END { exit(found ? 0 : 1) }
  ' "$file"; then
  echo "${0##*/}: refusing to verify $slug: its **Trace:** points into sessions/." >&2
  echo "  A harvested transcript is testimony, not evidence. Trace the commit." >&2
  exit 7
fi

case "$head_line" in
  *"status::"*) ;;
  *) echo "${0##*/}: $slug has no status:: field" >&2; exit 4 ;;
esac
case "$head_line" in
  *"status::done"*)
    echo "${0##*/}: $slug is done, there is nothing left to verify" >&2
    exit 3 ;;
  *"status::backlog"*)
    echo "${0##*/}: $slug is still backlog, start it before verifying" >&2
    exit 6 ;;
esac

# Where the command runs: the repo the project declares, else the project folder.
repo="$(awk '
  NR == 1 && $0 != "---" { exit }
  /^---[[:space:]]*$/ { n++; if (n == 2) exit; next }
  /^repo[[:space:]]*:/ {
    sub(/^repo[[:space:]]*:[[:space:]]*/, "")
    gsub(/^["'"'"']|["'"'"']$/, "")
    print
    exit
  }
' "$file")"
run_dir="$project_dir"
if [ -n "$repo" ]; then
  case "$repo" in
    /*) run_dir="$repo" ;;
    *)  run_dir="$project_dir/$repo" ;;
  esac
fi
[ -d "$run_dir" ] || die "the command would run in $run_dir, which does not exist"

if [ "$dry_run" = 1 ]; then
  printf 'would run in %s:\n  %s\n' "$run_dir" "$command_line"
  exit 0
fi

medha_lock_acquire "$project_dir" || exit $?

mkdir -p "$project_dir/.verify" || exit 2
log="$project_dir/.verify/$slug.log"
started="$(date +%s)"

# timeout keeps a hung acceptance command from owning the night. It is a cap, not
# a policy: the value comes from the environment and the default matches the note.
wall_cap="${MEDHA_VERIFY_TIMEOUT:-1800}"
( cd "$run_dir" && timeout "$wall_cap" bash -c "$command_line" ) >"$log" 2>&1
rc=$?
ended="$(date +%s)"
seconds=$(( ended - started ))

if command -v sha256sum >/dev/null 2>&1; then
  digest="$(sha256sum "$log" | cut -c1-12)"
else
  digest="$(shasum -a 256 "$log" | cut -c1-12)"
fi

# The boundary, when the task declares one: `touch::src/api/**,tests/api/*`. A pass
# that also rewrote the workflow, or the tests that grade it, is not a pass. Only
# checked when the command succeeded, because a failure already stops the graph.
boundary_note=""
touch_list="$(sed -n "${line}p" "$file" | grep -o 'touch::[^ ]*' | sed 's/^touch:://' | head -1)"
if [ -n "$touch_list" ] && [ "$rc" -eq 0 ]; then
  if ! git -C "$run_dir" rev-parse --git-dir >/dev/null 2>&1; then
    echo "${0##*/}: $slug declares touch:: but $run_dir is not a git repository" >&2
    exit 2
  fi
  changed="$( { git -C "$run_dir" diff --name-only HEAD; git -C "$run_dir" ls-files --others --exclude-standard; } 2>/dev/null | sort -u )"
  offending=""
  globs="$(printf '%s' "$touch_list" | tr ',' ' ')"
  # Pathname expansion off while the globs are split, or `src/**` becomes the files in
  # the current directory that happen to match it and the boundary silently widens.
  set -f
  while IFS= read -r path; do
    [ -n "$path" ] || continue
    inside=0
    for glob in $globs; do
      # shellcheck disable=SC2053
      case "$path" in $glob) inside=1; break ;; esac
    done
    [ "$inside" = 1 ] || offending="$offending $path"
  done <<< "$changed"
  set +f
  if [ -n "$offending" ]; then
    rc=1
    boundary_note=" · boundary:$offending"
    echo "${0##*/}: $slug changed files outside touch::$touch_list:$offending" >&2
  fi
fi

if [ "$rc" -eq 0 ]; then outcome="passed"; else outcome="failed"; fi

# What was judged: the commit and the size of the change. Derived from git after the
# command ran; a missing git or a folder that is not a repository is reported and
# written as `sha:none`, never a reason to lose the verdict.
sha_token="sha:none"
diff_token=""
if ! command -v git >/dev/null 2>&1; then
  echo "${0##*/}: git is not available, the receipt says sha:none" >&2
elif ! short="$(git -C "$run_dir" rev-parse --short HEAD 2>/dev/null)" || [ -z "$short" ]; then
  echo "${0##*/}: $run_dir is not a git repository with a commit, the receipt says sha:none" >&2
else
  sha_token="sha:$short"
  if ! shortstat="$(git -C "$run_dir" diff --shortstat origin/main...HEAD 2>/dev/null)"; then
    if ! shortstat="$(git -C "$run_dir" diff --shortstat HEAD~1..HEAD 2>/dev/null)"; then
      # A first commit has no parent: its change is the whole tree.
      empty_tree="$(git -C "$run_dir" hash-object -t tree /dev/null 2>/dev/null)"
      shortstat="$(git -C "$run_dir" diff --shortstat "$empty_tree" HEAD 2>/dev/null)" || shortstat=""
    fi
  fi
  diff_token="diff:$(printf '%s\n' "$shortstat" | awk '
    {
      for (i = 1; i < NF; i++) {
        if ($(i + 1) ~ /^file/) files = $i
        else if ($(i + 1) ~ /^insertion/) added = $i
        else if ($(i + 1) ~ /^deletion/) deleted = $i
      }
    }
    END { printf "+%d/-%d,%df", added, deleted, files }
  ')"
  if [ -n "$(git -C "$run_dir" status --porcelain 2>/dev/null)" ]; then
    diff_token="${diff_token}+dirty"
  fi
fi
receipt=" · $sha_token"
[ -z "$diff_token" ] || receipt="$receipt · $diff_token"

# Rewrite the **Run:** line: drop a previous outcome word and the sha:/diff: tokens of
# an earlier verification, append the new ones. When the task has no Run line yet, one
# is written after **Title:** so the receipt has a home.
tmp="$(mktemp "${file}.XXXXXX")" || exit 2
awk -v start="$line" -v outcome="$outcome" -v extra="$receipt$boundary_note" -v stamp="$(date '+%Y-%m-%d %H:%M')" '
  function strip(text) {
    sub(/[[:space:]]*·[[:space:]]*outcome[[:space:]]+[a-z-]+/, "", text)
    sub(/[[:space:]]*·[[:space:]]*sha:[^[:space:]]+/, "", text)
    sub(/[[:space:]]*·[[:space:]]*diff:[^[:space:]]+/, "", text)
    return text
  }
  { rows[NR] = $0 }
  END {
    end = start
    for (i = start + 1; i <= NR; i++) { if (rows[i] ~ /^  /) end = i; else break }
    run = 0
    for (i = start + 1; i <= end; i++) if (rows[i] ~ /\*\*Run:\*\*/) { run = i; break }
    if (run > 0) {
      rows[run] = strip(rows[run]) " · outcome " outcome extra
    } else {
      insert_after = start
      for (i = start + 1; i <= end; i++) if (rows[i] ~ /\*\*Title:\*\*/) { insert_after = i; break }
      for (i = 1; i <= NR; i++) {
        if (i == insert_after) {
          print rows[i]
          print "  **Run:** verified " stamp " · outcome " outcome extra
        } else {
          print rows[i]
        }
      }
      exit
    }
    for (i = 1; i <= NR; i++) print rows[i]
  }
' "$file" >"$tmp" || { rm -f "$tmp"; exit 2; }
chmod --reference="$file" "$tmp" 2>/dev/null || chmod 0644 "$tmp"
mv -f "$tmp" "$file" || exit 2

printf '%s: %s in %ss (rc=%s, log %s, sha %s)\n' "$slug" "$outcome" "$seconds" "$rc" "${log#"$project_dir"/}" "$digest"
printf '%s: judged %s%s\n' "$slug" "$sha_token" "${diff_token:+ $diff_token}"
if [ -s "$log" ]; then
  echo "--- last lines of the acceptance command ---" >&2
  tail -n 15 "$log" >&2
fi

[ "$outcome" = passed ] || exit 5
exit 0
