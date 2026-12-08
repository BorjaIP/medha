# shellcheck shell=bash
# medha-acceptance.sh - what the acceptance command is, where it runs, and what was
# recorded about it before the work. Sourced, never run: the baseline of medha-start.sh
# and the verdict of medha-verify.sh must read verify.md the same way, or the two halves
# of one receipt would be about different commands.

# medha_acceptance_command <verify.md>: the first `command:` line that is not a comment.
# Nothing is interpolated: the line is the whole command, run through bash -c as written.
medha_acceptance_command() {
  awk '
    /^[[:space:]]*#/ { next }
    /^[[:space:]]*command[[:space:]]*:/ {
      sub(/^[[:space:]]*command[[:space:]]*:[[:space:]]*/, "")
      sub(/[[:space:]]+$/, "")
      print
      exit
    }
  ' "$1"
}

# medha_run_dir <project.md>: where the command runs: the `repo:` the project declares,
# else the project folder. The directory is not checked.
medha_run_dir() {
  local dir repo
  dir="$(cd "$(dirname "$1")" && pwd)"
  repo="$(awk '
    NR == 1 && $0 != "---" { exit }
    /^---[[:space:]]*$/ { n++; if (n == 2) exit; next }
    /^repo[[:space:]]*:/ {
      sub(/^repo[[:space:]]*:[[:space:]]*/, "")
      gsub(/^["'"'"']|["'"'"']$/, "")
      print
      exit
    }
  ' "$1")"
  case "$repo" in
    '') printf '%s\n' "$dir" ;;
    /*) printf '%s\n' "$repo" ;;
    *)  printf '%s\n' "$dir/$repo" ;;
  esac
}

# medha_loop_record <project-dir> <line>: one line for the loop round, which
# scripts/medha-loop.sh counts. A project that never started a round has no log and
# nothing is written. Appending one line needs no lock.
medha_loop_record() {
  local log="$1/.medha/loop-log.md"
  [ -f "$log" ] || return 0
  printf '%s\n' "$2" >>"$log" || echo "${0##*/}: warning: not recorded in $log: $2" >&2
}

# medha_loop_refused <project-dir> <exit> <slug>: what the `gate` stop counts.
medha_loop_refused() {
  medha_loop_record "$1" "**Gate:** exit $2 · $3 · ${MDN_NOW:-$(date '+%Y-%m-%d %H:%M')}"
}

# medha_baseline_of <project.md> <slug>: the text of the task's **Baseline:** line, or
# nothing.
medha_baseline_of() {
  awk -v slug="$2" '
    /^- \[[ xX]\] #task/ { inside = ($0 ~ ("slug::" slug "([ \t\r]|$)")); next }
    inside && /^[ \t]+\*\*Baseline:\*\*/ {
      sub(/^[ \t]+\*\*Baseline:\*\*[ \t]*/, "")
      sub(/\r$/, "")
      print
      exit
    }
    inside && !/^[ \t]/ { inside = 0 }
  ' "$1"
}
