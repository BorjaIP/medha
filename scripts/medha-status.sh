#!/usr/bin/env bash
# medha-status.sh - health check for the Medha vault configured in config.md.
#
# Usage: medha-status.sh [--no-color]
#
# Reads `vault:` from ${XDG_CONFIG_HOME:-$HOME/.config}/medha/config.md and prints:
#   - the projects found and their task counts by status
#   - the same counts as a total
#   - logs whose last dated entry is more than 31 days old
#   - projects without a notes/ folder
#   - the Obsidian plugin version, when its manifest.json is installed
#
# Exit status: 0 when the ledger is coherent, 1 when a project has no readable
# project.md or the plugin manifest is not valid JSON, 2 on usage errors.
# Colors are used only when stdout is a TTY; NO_COLOR or --no-color disables them.
# Requires only bash (no awk, no jq, no date parsing beyond `date +%F`).

set -u

usage() {
  echo "usage: ${0##*/} [--no-color]" >&2
  echo "Prints a health report for the vault in ${XDG_CONFIG_HOME:-$HOME/.config}/medha/config.md." >&2
  echo "Exit status: 0 coherent, 1 problems found, 2 usage error." >&2
}

COLOR=1
for arg in "$@"; do
  case "$arg" in
    --no-color) COLOR=0 ;;
    -h|--help)  usage; exit 0 ;;
    *)          usage; exit 2 ;;
  esac
done

if [ "$COLOR" -eq 1 ] && [ -t 1 ] && [ -z "${NO_COLOR:-}" ]; then
  C_RESET=$'\033[0m'; C_BOLD=$'\033[1m'; C_DIM=$'\033[2m'
  C_RED=$'\033[31m'; C_YELLOW=$'\033[33m'; C_GREEN=$'\033[32m'
else
  C_RESET=''; C_BOLD=''; C_DIM=''; C_RED=''; C_YELLOW=''; C_GREEN=''
fi

CONFIG_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/medha"
CONFIG="${CONFIG_DIR}/config.md"
PROBLEMS=0
WARNINGS=0

problem() { printf '%s\n' "${C_RED}problem:${C_RESET} $*"; PROBLEMS=$((PROBLEMS + 1)); }
warn()    { printf '%s\n' "${C_YELLOW}warning:${C_RESET} $*"; WARNINGS=$((WARNINGS + 1)); }

# trim <string>: strip leading and trailing spaces and tabs.
trim() {
  local s="$1"
  s="${s#"${s%%[![:space:]]*}"}"
  s="${s%"${s##*[![:space:]]}"}"
  printf '%s' "$s"
}

# frontmatter_get <file> <key>: value of `key:` in the YAML frontmatter, empty if absent.
frontmatter_get() {
  local f="$1" key="$2" line v opened=0
  while IFS= read -r line || [ -n "$line" ]; do
    if [ "$opened" -eq 0 ]; then
      [ "$line" = "---" ] || return 0   # no frontmatter: nothing to read
      opened=1
      continue
    fi
    [ "$line" = "---" ] && return 0
    case "$line" in
      "${key}:"*)
        v="${line#"${key}":}"
        v="$(trim "$v")"
        printf '%s' "$v"
        return 0
        ;;
    esac
  done < "$f"
  return 0
}

# task_counts <project.md>: print "<backlog> <in-progress> <review> <done> <blocked> <other>".
task_counts() {
  local f="$1" line st t
  local cb=0 ci=0 cr=0 cd=0 ck=0 cx=0
  local fm=0 fence=0
  local task_re='^- \[[ xX]\] #task([[:space:]]|$)'
  while IFS= read -r line || [ -n "$line" ]; do
    if [ "$fm" -eq 0 ]; then
      [ "$line" = "---" ] && fm=1
      continue
    fi
    if [ "$fm" -eq 1 ]; then
      [ "$line" = "---" ] && fm=2
      continue
    fi
    case "$line" in
      '```'*) if [ "$fence" -eq 0 ]; then fence=1; else fence=0; fi; continue ;;
    esac
    [ "$fence" -eq 1 ] && continue
    [[ "$line" =~ $task_re ]] || continue
    st=""
    local -a toks=()
    read -r -a toks <<< "$line"
    for t in "${toks[@]}"; do
      case "$t" in
        status::*) st="${t#status::}" ;;
      esac
    done
    case "$st" in
      backlog)     cb=$((cb + 1)) ;;
      in-progress) ci=$((ci + 1)) ;;
      review)      cr=$((cr + 1)) ;;
      done)        cd=$((cd + 1)) ;;
      blocked)     ck=$((ck + 1)) ;;
      *)           cx=$((cx + 1)) ;;
    esac
  done < "$f"
  printf '%s %s %s %s %s %s\n' "$cb" "$ci" "$cr" "$cd" "$ck" "$cx"
}

# days_since_epoch <YYYY-MM-DD>: days since 1970-01-01, pure integer arithmetic.
days_since_epoch() {
  local y=$((10#${1:0:4})) m=$((10#${1:5:2})) d=$((10#${1:8:2}))
  local era yoe doy doe
  (( m <= 2 )) && y=$((y - 1))
  era=$(( (y >= 0 ? y : y - 399) / 400 ))
  yoe=$(( y - era * 400 ))
  doy=$(( (153 * (m + (m > 2 ? -3 : 9)) + 2) / 5 + d - 1 ))
  doe=$(( yoe * 365 + yoe / 4 - yoe / 100 + doy ))
  printf '%s' $(( era * 146097 + doe - 719468 ))
}

# json_valid <file>: structural check with bash only: one root object, balanced
# braces/brackets outside strings, no trailing garbage.
json_valid() {
  local s i ch depth=0 instr=0 esc=0 root_end=-1 prev=''
  s="$(< "$1")" || return 1
  s="${s#"${s%%[![:space:]]*}"}"
  [ "${s:0:1}" = "{" ] || return 1
  for (( i = 0; i < ${#s}; i++ )); do
    ch="${s:i:1}"
    if [ "$instr" -eq 1 ]; then
      if [ "$esc" -eq 1 ]; then
        esc=0
      elif [ "$ch" = '\' ]; then
        esc=1
      elif [ "$ch" = '"' ]; then
        instr=0; prev='v'
      fi
      continue
    fi
    case "$ch" in
      '"')        instr=1 ;;
      '{'|'[')
        prev="$ch"
        depth=$((depth + 1))
        ;;
      '}'|']')
        # A comma or colon directly before a closer is not valid JSON.
        case "$prev" in ','|':') return 1 ;; esac
        depth=$((depth - 1))
        [ "$depth" -ge 0 ] || return 1
        [ "$depth" -eq 0 ] && root_end=$i
        prev="$ch"
        ;;
      ':')        prev=':' ;;
      ',')        prev=',' ;;
      ' '|$'\t'|$'\n'|$'\r') ;;
      '-')        prev='v' ;;
      '+'|'.'|'e'|'E'|'0'|'1'|'2'|'3'|'4'|'5'|'6'|'7'|'8'|'9'|'t'|'r'|'u'|'f'|'a'|'l'|'s'|'n')
        prev='v'
        ;;
      *)          return 1 ;;
    esac
  done
  [ "$instr" -eq 0 ] && [ "$depth" -eq 0 ] && [ "$root_end" -ge 0 ] || return 1
  # Only whitespace may follow the root object.
  local rest="${s:root_end+1}"
  [ -z "$(trim "$rest")" ] || return 1
  return 0
}

# json_get_string <file> <key>: first string value for a top-level-ish key.
json_get_string() {
  local s
  s="$(< "$1")" || return 1
  if [[ "$s" =~ \"$2\"[[:space:]]*:[[:space:]]*\"([^\"]*)\" ]]; then
    printf '%s' "${BASH_REMATCH[1]}"
    return 0
  fi
  return 1
}

# ── Config ───────────────────────────────────────────────────────────────────

printf '%s\n' "${C_BOLD}medha status${C_RESET}"

VAULT=""
if [ ! -r "$CONFIG" ]; then
  echo ""
  problem "no readable config at ${CONFIG} (run /medha-init or write 'vault: <path>')"
  echo ""
  echo "${C_RED}${PROBLEMS} problem(s) found${C_RESET}"
  exit 1
fi
while IFS= read -r line; do
  case "$line" in
    vault:*)
      VAULT="$(trim "${line#vault:}")"
      break
      ;;
  esac
done < "$CONFIG"

case "$VAULT" in
  \"*\") VAULT="${VAULT:1:${#VAULT}-2}" ;;
  \'*\') VAULT="${VAULT:1:${#VAULT}-2}" ;;
esac
case "$VAULT" in
  '~')   VAULT="$HOME" ;;
  '~/'*) VAULT="${HOME}/${VAULT#\~/}" ;;
esac

if [ -z "$VAULT" ]; then
  echo ""
  problem "no 'vault:' value in ${CONFIG}"
  echo ""
  echo "${C_RED}${PROBLEMS} problem(s) found${C_RESET}"
  exit 1
fi
if [ ! -d "$VAULT" ]; then
  echo ""
  problem "vault not found: ${VAULT}"
  echo ""
  echo "${C_RED}${PROBLEMS} problem(s) found${C_RESET}"
  exit 1
fi
VAULT="${VAULT%/}"

printf '  vault  %s\n' "$VAULT"
printf '  config %s\n' "$CONFIG"

MEDHA_DIR="${VAULT}/medha"
NOW_DAY="$(date +%Y-%m-%d)"
NOW_D="$(days_since_epoch "$NOW_DAY")"

# ── Projects and tasks ───────────────────────────────────────────────────────

projects=()
for d in "$MEDHA_DIR"/*/; do
  [ -d "$d" ] || continue
  projects[${#projects[@]}]="$(basename "$d")"
done

TOTAL_B=0; TOTAL_I=0; TOTAL_R=0; TOTAL_D=0; TOTAL_K=0; TOTAL_X=0

echo ""
if [ "${#projects[@]}" -eq 0 ]; then
  if [ ! -d "$MEDHA_DIR" ]; then
    warn "no medha/ folder in the vault: ${MEDHA_DIR}"
  else
    warn "no projects in ${MEDHA_DIR}"
  fi
else
  # Longest slug, for aligned output (capped so a long name does not swamp the line).
  width=4
  for slug in "${projects[@]}"; do
    [ "${#slug}" -gt "$width" ] && width="${#slug}"
  done
  [ "$width" -gt 24 ] && width=24

  printf '%sProjects (%s)%s\n' "$C_BOLD" "${#projects[@]}" "$C_RESET"
  for slug in "${projects[@]}"; do
    pdir="${MEDHA_DIR}/${slug}"
    pm="${pdir}/project.md"
    if [ ! -e "$pm" ]; then
      problem "${slug}: missing project.md"
      continue
    fi
    if [ ! -f "$pm" ] || [ ! -r "$pm" ]; then
      problem "${slug}: project.md is not a readable file"
      continue
    fi
    pstatus="$(frontmatter_get "$pm" status)"
    [ -z "$pstatus" ] && pstatus="-"
    read -r cb ci cr cd ck cx <<< "$(task_counts "$pm")"
    TOTAL_B=$((TOTAL_B + cb)); TOTAL_I=$((TOTAL_I + ci)); TOTAL_R=$((TOTAL_R + cr))
    TOTAL_D=$((TOTAL_D + cd)); TOTAL_K=$((TOTAL_K + ck)); TOTAL_X=$((TOTAL_X + cx))

    if [ "$pstatus" = "active" ]; then
      stat_color="$C_GREEN"
    else
      stat_color="$C_DIM"
    fi
    printf '  %-*s  %s%-8s%s  backlog %d · in-progress %d · review %d · done %d · blocked %d\n' \
      "$width" "$slug" "$stat_color" "$pstatus" "$C_RESET" "$cb" "$ci" "$cr" "$cd" "$ck"
    if [ "$cx" -gt 0 ]; then
      warn "${slug}: ${cx} task(s) without a valid status::"
    fi
  done
fi

echo ""
printf '%sTasks%s\n' "$C_BOLD" "$C_RESET"
printf '  backlog     %d\n' "$TOTAL_B"
printf '  in-progress %d\n' "$TOTAL_I"
printf '  review      %d\n' "$TOTAL_R"
printf '  done        %d\n' "$TOTAL_D"
printf '  blocked     %d\n' "$TOTAL_K"
printf '  %stotal       %d%s\n' "$C_BOLD" "$((TOTAL_B + TOTAL_I + TOTAL_R + TOTAL_D + TOTAL_K + TOTAL_X))" "$C_RESET"

# ── Idle logs ────────────────────────────────────────────────────────────────

idle_found=0
idle_out=""
for slug in ${projects[@]+"${projects[@]}"}; do
  pdir="${MEDHA_DIR}/${slug}"
  pm="${pdir}/project.md"
  [ -f "$pm" ] && [ -r "$pm" ] || continue
  [ -d "${pdir}/logs" ] || continue
  for f in "${pdir}/logs"/*.md; do
    [ -f "$f" ] || continue
    last=""
    while IFS= read -r line || [ -n "$line" ]; do
      if [[ "$line" =~ ^(-\ |##\ )([0-9]{4}-[0-9]{2}-[0-9]{2})([[:space:]]|$) ]]; then
        last="${BASH_REMATCH[2]}"
      fi
    done < "$f"
    rel="${f#"${VAULT}/"}"
    if [ -z "$last" ]; then
      idle_out="${idle_out}  ${rel}  no dated entries${C_DIM}(empty log)${C_RESET}"$'\n'
      idle_found=$((idle_found + 1))
      continue
    fi
    ld="$(days_since_epoch "$last")"
    age=$((NOW_D - ld))
    if [ "$age" -gt 31 ]; then
      idle_out="${idle_out}  ${rel}  last entry ${last} (${age} days)"$'\n'
      idle_found=$((idle_found + 1))
    fi
  done
done

echo ""
printf '%sLogs with no entry for more than 31 days%s\n' "$C_BOLD" "$C_RESET"
if [ "$idle_found" -eq 0 ]; then
  printf '  %snone%s\n' "$C_GREEN" "$C_RESET"
else
  printf '%s' "$idle_out"
fi

# ── Projects without notes/ ──────────────────────────────────────────────────

echo ""
printf '%sProjects without notes/%s\n' "$C_BOLD" "$C_RESET"
missing_notes=0
for slug in ${projects[@]+"${projects[@]}"}; do
  pdir="${MEDHA_DIR}/${slug}"
  [ -f "${pdir}/project.md" ] || continue
  if [ ! -d "${pdir}/notes" ]; then
    printf '  %-*s  %sno notes/ folder%s\n' "$width" "$slug" "$C_DIM" "$C_RESET"
    missing_notes=$((missing_notes + 1))
  fi
done
if [ "$missing_notes" -eq 0 ]; then
  printf '  %snone%s\n' "$C_GREEN" "$C_RESET"
fi

# ── Plugin ───────────────────────────────────────────────────────────────────

echo ""
printf '%sObsidian plugin%s\n' "$C_BOLD" "$C_RESET"
MANIFEST="${VAULT}/.obsidian/plugins/medha/manifest.json"
if [ ! -e "$MANIFEST" ]; then
  printf '  not installed\n'
elif [ ! -f "$MANIFEST" ] || [ ! -r "$MANIFEST" ]; then
  problem "plugin manifest is not a readable file: ${MANIFEST}"
else
  if ! json_valid "$MANIFEST"; then
    problem "invalid JSON in plugin manifest: ${MANIFEST}"
  else
    pver="$(json_get_string "$MANIFEST" version)"
    if [ -n "$pver" ]; then
      printf '  version %s\n' "$pver"
    else
      printf '  version %sunknown (no "version" key)%s\n' "$C_YELLOW" "$C_RESET"
    fi
  fi
fi

# ── Verdict ──────────────────────────────────────────────────────────────────

echo ""
if [ "$PROBLEMS" -gt 0 ]; then
  printf '%s%d problem(s) found%s' "$C_RED" "$PROBLEMS" "$C_RESET"
  [ "$WARNINGS" -gt 0 ] && printf ', %d warning(s)' "$WARNINGS"
  printf '\n'
  exit 1
fi
printf '%sok:%s ledger coherent' "$C_GREEN" "$C_RESET"
[ "$WARNINGS" -gt 0 ] && printf ' (%d warning(s) to review)' "$WARNINGS"
printf '\n'
exit 0
