#!/usr/bin/env bash
# medha-preflight.sh - refuse to start an unattended round on a broken environment.
#
# Usage: medha-preflight.sh [--json]
#
# Six checks in a fixed order, one `ok <check>` or `fail <check>: <why>` line each. The first
# failure stops the run. --json prints one object with `checks`, `warnings` and `verdict`.
#
# The repository is $MEDHA_REPO, else `repo:` in config.md. The vault is $MEDHA_VAULT, else
# `vault:` in config.md. The project is the one whose `repo:` names that repository, else
# the folder named like it. The lock is the one of medha-lock.sh: it is read, never taken.
#
# Environment:
#   MEDHA_BASELINE       command run in the repository (default: bash tests/run.sh)
#   MEDHA_HOST           accepted for `host::` besides `hostname -s`
#   MEDHA_PREFLIGHT_LOG  default ${XDG_STATE_HOME:-$HOME/.local/state}/medha/preflight.log
#
# Exit status: 0 every check passed, 2 usage, 8 a check failed.
# Requires bash, git, awk and sed.

set -u

CONFIG="${XDG_CONFIG_HOME:-${HOME}/.config}/medha/config.md"
LOG="${MEDHA_PREFLIGHT_LOG:-${XDG_STATE_HOME:-${HOME}/.local/state}/medha/preflight.log}"

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=medha-lock.sh
. "$here/medha-lock.sh"

json=0
case "$#:${1:-}" in
  0:) ;;
  1:--json) json=1 ;;
  *) echo "usage: ${0##*/} [--json]" >&2; exit 2 ;;
esac

checks=""
warnings=""

json_string() {
  printf '"%s"' "$(printf '%s' "$1" | tr '\000-\037' ' ' | sed 's/\\/\\\\/g; s/"/\\"/g')"
}

# frontmatter_get <file> <key>: value of `key:` in the frontmatter without quotes or comment.
frontmatter_get() {
  [ -r "$1" ] || return 0
  awk -v key="$2" '
    NR == 1 && $0 != "---" { exit }
    /^---[[:space:]]*$/ { n++; if (n == 2) exit; next }
    index($0, key ":") == 1 {
      v = substr($0, length(key) + 2)
      sub(/[[:space:]]+#.*$/, "", v)
      gsub(/^[[:space:]]+|[[:space:]]+$/, "", v)
      gsub(/^["'"'"']|["'"'"']$/, "", v)
      print v
      exit
    }
  ' "$1"
}

expand_home() {
  case "$1" in
    "~/"*) printf '%s' "$HOME/${1#"~/"}" ;;
    *) printf '%s' "$1" ;;
  esac
}

log_line() {
  mkdir -p "$(dirname "$LOG")" 2>/dev/null \
    && printf '%s %s\n' "$(date '+%Y-%m-%dT%H:%M:%S%z')" "$1" 2>/dev/null >> "$LOG" \
    || echo "warning: cannot write $LOG" >&2
}

warn() {
  warnings="${warnings:+$warnings,}$(json_string "$1")"
  echo "warning: $1" >&2
}

record() {
  checks="${checks:+$checks,}{\"check\":$(json_string "$1"),\"ok\":$2,\"why\":$(json_string "$3")}"
}

emit_json() {
  [ "$json" = 1 ] || return 0
  printf '{"checks":[%s],"warnings":[%s],"verdict":"%s"}\n' "$checks" "$warnings" "$1"
}

pass() {
  record "$1" true ""
  [ "$json" = 1 ] || echo "ok $1"
}

fail() {
  local why
  why="$(printf '%s' "$2" | tr '\n\r' '  ')"
  record "$1" false "$why"
  [ "$json" = 1 ] || echo "fail $1: $why"
  log_line "fail $1: $why"
  emit_json fail
  exit 8
}

repo="${MEDHA_REPO:-$(frontmatter_get "$CONFIG" repo)}"
repo="$(expand_home "$repo")"
vault="${MEDHA_VAULT:-$(frontmatter_get "$CONFIG" vault)}"
vault="$(expand_home "$vault")"

# 1. tree clean
[ -n "$repo" ] || fail "tree clean" "no repository: set MEDHA_REPO or 'repo:' in $CONFIG"
dirty="$(git -C "$repo" status --porcelain --untracked-files=normal 2>&1)" \
  || fail "tree clean" "git status failed in $repo: $dirty"
[ -z "$dirty" ] || fail "tree clean" "$repo has changes: $dirty"
pass "tree clean"

# 2. baseline green. Its output is dropped so that stdout stays one line per check.
baseline="${MEDHA_BASELINE:-bash tests/run.sh}"
(cd "$repo" && bash -c "$baseline") </dev/null >/dev/null 2>&1
rc=$?
[ "$rc" -eq 0 ] || fail "baseline green" "'$baseline' exited $rc"
pass "baseline green"

# 3. config readable
[ -f "$CONFIG" ] && [ -r "$CONFIG" ] || fail "config readable" "cannot read $CONFIG"
[ -n "$(frontmatter_get "$CONFIG" vault)" ] || fail "config readable" "$CONFIG has no vault: line"
pass "config readable"

# find_projects: the project folders of the vault that belong to the repository.
find_projects() {
  local top origin note raw dir name found=""
  top="$(git -C "$repo" rev-parse --show-toplevel 2>/dev/null)" || return 0
  origin="$(git -C "$repo" remote get-url origin 2>/dev/null)"
  origin="${origin%/}"; origin="${origin%.git}"; origin="${origin##*/}"; origin="${origin##*:}"
  for note in "$vault"/medha/*/project.md; do
    raw="$(frontmatter_get "$note" repo)"
    [ -n "$raw" ] || continue
    raw="$(expand_home "$raw")"
    case "$raw" in
      /*) dir="$raw" ;;
      *) dir="$(dirname "$note")/$raw" ;;
    esac
    if [ -d "$dir" ]; then
      [ "$(git -C "$dir" rev-parse --show-toplevel 2>/dev/null)" = "$top" ] || continue
    else
      case "$raw" in /*) continue ;; esac
      name="${raw%/}"; name="${name%.git}"; name="${name##*/}"; name="${name##*:}"
      [ "$name" = "${top##*/}" ] || [ "$name" = "$origin" ] || continue
    fi
    found="${found}$(dirname "$note")"$'\n'
  done
  if [ -z "$found" ] && [ -f "$vault/medha/${top##*/}/project.md" ]; then
    found="$vault/medha/${top##*/}"$'\n'
  fi
  printf '%s' "$found"
}

# 4. lock free
projects="$(find_projects)"
[ -n "$projects" ] || fail "lock free" "no project in $vault/medha for $repo"
case "$projects" in
  *$'\n'*) fail "lock free" "several projects claim $repo: $projects" ;;
esac
project="$projects"
lock="$(medha_lock_path "$project")" || fail "lock free" "cannot resolve the lock of $project"
if { [ -e "$lock" ] || [ -L "$lock" ]; } && ! medha_lock_is_stale "$lock"; then
  fail "lock free" "$lock is held by pid $(cat "$lock/pid" 2>/dev/null || echo unknown)"
fi
pass "lock free"

# 5. host matches
note="$project/project.md"
[ -r "$note" ] || fail "host matches" "cannot read $note"
wanted="$(awk '/^[[:space:]]*(-[[:space:]]+)?host::/ { sub(/^[[:space:]]*(-[[:space:]]+)?host::[[:space:]]*/, ""); sub(/[[:space:]]+$/, ""); print; exit }' "$note")"
if [ -z "$wanted" ]; then
  warn "no host:: in $note"
else
  actual="$(hostname -s 2>/dev/null)"
  [ "$wanted" = "$actual" ] || [ "$wanted" = "${MEDHA_HOST:-}" ] \
    || fail "host matches" "$note wants $wanted, this is ${MEDHA_HOST:-${actual:-unknown}}"
fi
pass "host matches"

# 6. KPI command
kpi=""
if [ -e "$project/loop.md" ]; then
  [ -r "$project/loop.md" ] || fail "KPI command" "cannot read $project/loop.md"
  kpi="$(awk '
    function scalar(v,   q, at) {
      sub(/^[[:space:]]+/, "", v)
      sub(/[[:space:]]+$/, "", v)
      q = substr(v, 1, 1)
      if (q == "\"" || q == "\047") {
        at = index(substr(v, 2), q)
        if (at > 0) return substr(v, 2, at - 1)
      }
      sub(/[[:space:]]+#.*$/, "", v)
      sub(/[[:space:]]+$/, "", v)
      return v
    }
    NR == 1 && $0 != "---" { exit }
    NR == 1 { next }
    /^---[[:space:]]*$/ { exit }
    /^kpi[[:space:]]*:/ {
      v = $0
      sub(/^kpi[[:space:]]*:[[:space:]]*/, "", v)
      v = scalar(v)
      sub(/[[:space:]]+--direction[[:space:]]+[^[:space:]]+$/, "", v)
      sub(/[[:space:]]+$/, "", v)
      if (v ~ /^`.*`$/) v = substr(v, 2, length(v) - 2)
      print v
      exit
    }
  ' "$project/loop.md")"
fi
if [ -n "$kpi" ]; then
  (cd "$repo" && bash -c "$kpi") </dev/null >/dev/null 2>&1
  rc=$?
  [ "$rc" -eq 0 ] || fail "KPI command" "'$kpi' exited $rc"
fi
pass "KPI command"

log_line "pass all checks for $repo"
emit_json pass
exit 0
