#!/usr/bin/env bash
# medha-loop.sh - the contract of a round, and the eight ways it must stop.
#
# Usage: medha-loop.sh [--project <name|dir>] <command>
#   kpi                  print `<value> <direction> <delta-vs-previous-round>`
#   round-start          count a new round: KPI, baseline, one **Round:** line
#   round-end --kpi <v>  record the KPI, delta and failing count (--failing <n> gives it)
#   status               one line per round; `incomplete` when it never ended
#   plan-stamp <slug>    hash the `## Proposal` of .medha/plans/<slug>.md into the task
#   plan-verify <slug>   exit 6 when that text is no longer the stamped one
#   check                print `go`, or `stop <condition> · <detail>`
#   stop <condition>     write the **Stop:** line into loop.md
#
# The project is --project (or $MEDHA_PROJECT), else the current folder when it holds
# project.md and loop.md, else the one whose `repo:` is the current git repository. The
# vault is $MEDHA_VAULT, else `vault:` in config.md.
#
# The contract is the frontmatter of loop.md beside project.md; the body is never parsed.
# Every command validates it first and nothing is defaulted. The trailing
# `--direction up|down|none` of `kpi:` is read here and is not passed to the command,
# which runs in the project's `repo:` and must exit 0 and print one number.
#
# Rounds are recorded in .medha/loop-log.md beside loop.md. `round` in loop.md is written
# by round-start and by nothing else. No command here writes a status:: field, so the loop
# cannot close a task: that is medha-review.sh, run by a person.
#
# `check` reads what was recorded and evaluates, in this order:
#   10 budget-tokens    the sum of the **Budget:** spent lines of the round
#   11 budget-wall      seconds from round-start to now, or to round-end
#   12 budget-calls     like the tokens
#   13 budget-attempts  runs medha-exec.sh launched in the round
#   14 stall            of the last three recorded failing counts, the newest is not below
#                       the oldest; a count of 0 is never a stall
#   15 regression       the KPI moved against its direction
#   16 red-baseline     `bash tests/run.sh` failed at round-start
#   17 gate             medha-review.sh refused a close (5, 6) or medha-start.sh hit the
#                       review WIP cap (7) during the round
# medha-exec.sh writes the spend and the launches into the log, so only runs through it
# count; one that reported `unknown`, or that was interrupted, adds no spend.
#
# Exit status: 0 ok or go, 1 task not found, 2 usage or nothing to act on, 3 lock timeout,
#              4 loop.md or the KPI cannot be read, 6 the plan gate, 10-17 a stop.
# The failing count is what round-end was given with --failing, else the lines of
# `bash tests/run.sh` that start with FAIL or `not ok` (at least 1 when it exits non-zero),
# kept in .medha/loop-suite-<round>.log.
# MDN_NOW="YYYY-MM-DD HH:MM" overrides the clock (tests).
# Requires bash, awk, GNU date, git when the repository has it, sha256sum or shasum.

set -u

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=medha-lock.sh
. "$here/medha-lock.sh"
# shellcheck source=medha-acceptance.sh
. "$here/medha-acceptance.sh"
# shellcheck source=medha-budget.sh
. "$here/medha-budget.sh"

CONDITIONS="budget-tokens budget-wall budget-calls budget-attempts stall regression red-baseline gate"

usage() {
  sed -n '4,12p' "$here/medha-loop.sh" | sed 's/^# \{0,1\}//' >&2
  exit 2
}
die() { echo "medha-loop.sh: $2" >&2; exit "$1"; }
now() { printf '%s' "${MDN_NOW:-$(date '+%Y-%m-%d %H:%M')}"; }

# ── arguments and project ────────────────────────────────────────────────────
selected="${MEDHA_PROJECT:-}"
kpi_given=""
kpi_set=0
failing_given=""
failing_set=0
args=()
while [ "$#" -gt 0 ]; do
  case "$1" in
    --project) [ "$#" -ge 2 ] || usage; selected="$2"; shift 2 ;;
    --kpi) [ "$#" -ge 2 ] || usage; kpi_given="$2"; kpi_set=1; shift 2 ;;
    --failing) [ "$#" -ge 2 ] || usage; failing_given="$2"; failing_set=1; shift 2 ;;
    -*) usage ;;
    *) args+=("$1"); shift ;;
  esac
done
[ "${#args[@]}" -ge 1 ] || usage
command="${args[0]}"
operand="${args[1]:-}"
case "$command" in
  kpi|round-start|round-end|status|check) [ "${#args[@]}" -eq 1 ] || usage ;;
  plan-stamp|plan-verify|stop) [ "${#args[@]}" -eq 2 ] || usage ;;
  *) usage ;;
esac
[ "$kpi_set$failing_set" = 00 ] || [ "$command" = "round-end" ] || usage

vault_root() {
  local v="${MEDHA_VAULT:-}" config="${XDG_CONFIG_HOME:-$HOME/.config}/medha/config.md"
  [ -n "$v" ] || v="$(awk '/^vault[[:space:]]*:/ { sub(/^vault[[:space:]]*:[[:space:]]*/, ""); gsub(/^["'"'"']|["'"'"']$/, ""); print; exit }' "$config" 2>/dev/null)"
  [ -n "$v" ] || die 2 "no vault: set MEDHA_VAULT or 'vault:' in $config"
  printf '%s' "$v"
}

find_project() {
  local vault top note dir name found=""
  if [ -n "$selected" ]; then
    if [ -f "$selected/project.md" ]; then printf '%s' "$selected"; return 0; fi
    vault="$(vault_root)" || exit 2
    printf '%s' "$vault/medha/$selected"
    return 0
  fi
  if [ -f project.md ] && [ -f loop.md ]; then pwd; return 0; fi
  top="$(git rev-parse --show-toplevel 2>/dev/null)" || die 2 "not in a repository: pass --project <name|dir>"
  vault="$(vault_root)" || exit 2
  for note in "$vault"/medha/*/project.md; do
    [ -f "$note" ] || continue
    dir="$(medha_run_dir "$note")"
    if [ -d "$dir" ]; then
      [ "$(git -C "$dir" rev-parse --show-toplevel 2>/dev/null)" = "$top" ] || continue
    else
      name="${dir%/}"; name="${name%.git}"; name="${name##*/}"; name="${name##*:}"
      [ "$name" = "${top##*/}" ] || continue
    fi
    [ -z "$found" ] || die 2 "several projects claim $top: pass --project"
    found="$(dirname "$note")"
  done
  [ -n "$found" ] || found="$vault/medha/${top##*/}"
  printf '%s' "$found"
}

project_dir="$(find_project)" || exit 2
[ -f "$project_dir/project.md" ] || die 2 "no project.md in $project_dir"
project_dir="$(cd "$project_dir" && pwd)"
note="$project_dir/project.md"
loop_md="$project_dir/loop.md"
log="$project_dir/.medha/loop-log.md"

# ── the contract ─────────────────────────────────────────────────────────────
# Prints `name<TAB>value` for what the script uses, or says why on stderr and exits 4.
read -r -d '' CONTRACT_AWK <<'AWK'
  function die(msg) { printf "%s:%d: %s\n", FILENAME, NR, msg > "/dev/stderr"; bad = 1; exit 4 }
  function scalar(v,    quote, rest) {
    sub(/^[ \t]+/, "", v)
    quote = substr(v, 1, 1)
    if (quote == "\"" || quote == "\047") {
      if (quote == "\"") { if (!match(v, /^"([^"\\]|\\.)*"/)) die("unterminated quote") }
      else if (!match(v, "^\047([^\047]|\047\047)*\047")) die("unterminated quote")
      rest = substr(v, RLENGTH + 1)
      v = substr(v, 2, RLENGTH - 2)
      if (quote == "\"") { gsub(/\\"/, "\"", v); gsub(/\\\\/, "\\", v) }
      else gsub("\047\047", "\047", v)
      if (rest !~ /^[ \t]*(#.*)?$/) die("text after the closing quote")
      return v
    }
    sub(/(^|[ \t])#.*$/, "", v)
    sub(/[ \t]+$/, "", v)
    return v
  }
  function cap(key, dim, v, suffix,    out, why) {
    split("", out)
    if (v !~ /,/ && (suffix == "" || v ~ /^[0-9]+$/)) why = budget_parse(v suffix, out)
    if (why != "" || !(dim in out)) die(key ": cannot read \"" v "\"")
    return out[dim]
  }
  function kpi(v,    direction) {
    if (!match(v, /[ \t]+--direction[ \t]+[^ \t]+$/)) die("kpi: must end in --direction up|down|none")
    direction = substr(v, RSTART)
    sub(/^[ \t]+--direction[ \t]+/, "", direction)
    if (direction !~ /^(up|down|none)$/) die("kpi: --direction " direction " is not up|down|none")
    emit["direction"] = direction
    emit["kpi"] = substr(v, 1, RSTART - 1)
    if (emit["kpi"] == "") die("kpi: no command before --direction")
  }
  function stage(name, v,    n, item, i, key, value, model) {
    if (v !~ /^\{.*\}$/) die("stages." name ": expected {model: <name>, tokens: <cap>}")
    n = split(substr(v, 2, length(v) - 2), item, ",")
    for (i = 1; i <= n; i++) {
      if (item[i] !~ /^[ \t]*[a-z_]+[ \t]*:/) die("stages." name ": cannot read \"" item[i] "\"")
      key = item[i]; sub(/:.*$/, "", key); gsub(/[ \t]/, "", key)
      value = item[i]; sub(/^[^:]*:/, "", value); sub(/[ \t]+$/, "", value)
      value = scalar(value)
      if ((name, key) in staged) die("stages." name "." key " is declared twice")
      staged[name, key] = 1
      if (key == "model") model = value
      else if (key == "tokens") cap("stages." name ".tokens", "tokens", value, "")
      else die("unknown key stages." name "." key)
    }
    if (model == "") die("stages." name ": a stage needs a model")
  }
  { sub(/\r$/, "") }
  NR == 1 { if ($0 != "---") die("no frontmatter: loop.md must start with ---"); next }
  /^---[ \t]*$/ { closed = 1; exit }
  /^[ \t]*(#.*)?$/ { next }
  /^[A-Za-z_][A-Za-z0-9_-]*:/ {
    key = $0; sub(/:.*$/, "", key)
    value = $0; sub(/^[^:]*:/, "", value)
    if (key !~ /^(project|milestone|round|kpi|gates|budget|stages)$/) die("unknown key " key)
    if (key in seen) die(key " is declared twice")
    seen[key] = 1
    value = scalar(value)
    section = ""
    if (key == "budget" || key == "stages") {
      if (value != "") die(key ": its entries go on the indented lines below")
      section = key
    } else if (value == "") die(key " is empty")
    else if (key == "round") {
      if (value !~ /^[0-9]+$/ || length(value) > 9) die("round: \"" value "\" is not a number")
      emit["round"] = value + 0
    } else if (key == "kpi") kpi(value)
    else if (key == "gates") {
      if (value !~ /^\[.*\]$/) die("gates: expected a list like [plan, review]")
      n = split(substr(value, 2, length(value) - 2), item, ",")
      for (i = 1; i <= n; i++) {
        gsub(/[ \t]/, "", item[i])
        if (item[i] !~ /^(plan|review)$/) die("gates: unknown gate \"" item[i] "\"")
      }
    }
    next
  }
  /^[ \t]+[A-Za-z_][A-Za-z0-9_-]*:/ && section != "" {
    key = $0; sub(/:.*$/, "", key); gsub(/[ \t]/, "", key)
    value = $0; sub(/^[^:]*:/, "", value)
    value = scalar(value)
    if ((section, key) in seen) die(section "." key " is declared twice")
    seen[section, key] = 1
    if (section == "budget") {
      if (key == "tokens" || key == "wall") emit[key] = cap("budget." key, key, value, "")
      else if (key == "calls") emit[key] = cap("budget.calls", key, value, "c")
      else if (key == "attempts") emit[key] = cap("budget.attempts", key, value, "a")
      else die("unknown key budget." key)
    } else {
      if (key !~ /^(plan|apply|verify)$/) die("unknown key stages." key)
      stage(key, value)
      stages++
    }
    next
  }
  { die("cannot read \"" $0 "\"") }
  END {
    if (bad) exit 4
    if (!closed) die("the frontmatter is not closed")
    n = split("project milestone round kpi gates budget stages", need, " ")
    for (i = 1; i <= n; i++) if (!(need[i] in seen)) die("missing key " need[i])
    n = split("tokens wall calls attempts", need, " ")
    for (i = 1; i <= n; i++) if (!(need[i] in emit)) die("missing key budget." need[i])
    if (!stages) die("stages is empty")
    for (key in emit) printf "%s\t%s\n", key, emit[key]
  }
AWK

[ -f "$loop_md" ] || die 4 "no $loop_md (scripts/medha-init.sh scaffolds one)"
contract="$(awk "$MEDHA_BUDGET_AWK$CONTRACT_AWK" "$loop_md")" || exit 4
declare -A c
while IFS=$'\t' read -r name value; do c[$name]="$value"; done <<<"$contract"

# ── facts ────────────────────────────────────────────────────────────────────
run_dir="$(medha_run_dir "$note")"

is_number() { [[ "$1" =~ ^[+-]?([0-9]+(\.[0-9]+)?|\.[0-9]+)([eE][+-]?[0-9]+)?$ ]]; }

run_kpi() {
  local out rc
  [ -d "$run_dir" ] || die 4 "the KPI would run in $run_dir, which does not exist"
  out="$(cd "$run_dir" && bash -c "${c[kpi]}" </dev/null)"
  rc=$?
  [ "$rc" = 0 ] || die 4 "the KPI command exited $rc: ${c[kpi]}"
  out="${out#"${out%%[![:space:]]*}"}"
  out="${out%"${out##*[![:space:]]}"}"
  is_number "$out" || die 4 "the KPI command did not print one number: ${c[kpi]}"
  printf '%s' "$out"
}

delta_of() { # delta_of <value> <previous>
  [ -n "$2" ] || { printf 'unknown'; return 0; }
  awk -v a="$1" -v b="$2" 'BEGIN { d = a - b; printf (d > 0 ? "+%.10g" : "%.10g"), d }'
}

head_sha() { git -C "$run_dir" rev-parse --short=7 HEAD 2>/dev/null || printf 'no-git'; }

# suite_failing <round>: runs the suite, keeps its log and prints how many criteria failed.
suite_failing() {
  local suite_log="${log%/*}/loop-suite-$1.log" rc count
  [ -d "$run_dir" ] || die 4 "the suite would run in $run_dir, which does not exist"
  mkdir -p "${log%/*}" || die 2 "cannot create ${log%/*}"
  echo "medha-loop.sh: running the suite in $run_dir: bash tests/run.sh" >&2
  (cd "$run_dir" && bash tests/run.sh) </dev/null >"$suite_log" 2>&1
  rc=$?
  count="$(grep -acE '^(FAIL|FAILED|not ok)([[:space:]:]|$)' "$suite_log")"
  [ -n "$count" ] || die 2 "cannot read $suite_log"
  # A suite that died without naming a failure is still not green.
  [ "$rc" = 0 ] || [ "$count" -gt 0 ] || count=1
  printf '%s' "$count"
}

# read_log <round>: sets r_* for that round, p_kpi (what the one before it ended at, else
# started at) and r_counts, the last three failing counts recorded up to it, oldest first:
# a round that never ended recorded none and does not reset the stall. Spend and launches
# stop counting at round-end.
read_log() {
  local name value
  r_start="" r_start_kpi="" r_baseline="" r_gates=0 r_end="" r_end_kpi="" p_kpi=""
  r_tokens=0 r_calls=0 r_attempts=0 r_counts=""
  [ -f "$log" ] || return 0
  while IFS=$'\t' read -r name value; do
    printf -v "$name" '%s' "$value"
  done < <(awk -F' · ' -v want="$1" '
    function after(s, word) { return substr(s, length(word) + 2) }
    { sub(/\r$/, ""); split($1, head, " ") }
    head[1] == "**Round:**" && $2 ~ /^failing / { failing[head[2] + 0] = after($2, "failing"); next }
    head[1] == "**Round:**" {
      cur = head[2] + 0
      delete failing[cur]
      started[cur] = after($2, "started"); value[cur] = after($3, "kpi")
      baseline[cur] = ""; gates[cur] = 0; ended[cur] = ""; closing[cur] = ""
      tokens[cur] = calls[cur] = attempts[cur] = 0
      next
    }
    head[1] == "**Round-baseline:**" { baseline[head[2] + 0] = after($2, "exit") }
    head[1] == "**Gate:**" { gates[cur]++ }
    head[1] == "**Attempt:**" && ended[cur] == "" { attempts[cur]++ }
    head[1] == "**Budget:**" && head[2] == "spent" && ended[cur] == "" {
      tokens[cur] += head[3]
      if (match($1, /, [0-9]+ calls/)) calls[cur] += substr($1, RSTART + 2) + 0
    }
    head[1] == "**Round-end:**" {
      n = head[2] + 0
      ended[n] = after($2, "ended"); closing[n] = after($3, "kpi")
    }
    END {
      if (!(want in started)) exit
      print "r_start\t" started[want]
      print "r_start_kpi\t" value[want]
      print "r_baseline\t" baseline[want]
      print "r_gates\t" gates[want] + 0
      printf "r_tokens\t%.0f\nr_calls\t%.0f\nr_attempts\t%d\n", tokens[want], calls[want], attempts[want]
      print "r_end\t" ended[want]
      print "r_end_kpi\t" closing[want]
      p = want - 1
      if (p in started) print "p_kpi\t" (closing[p] != "" ? closing[p] : value[p])
      for (n = want; n >= 1 && found < 3; n--)
        if (n in failing) counts = failing[n] (found++ ? "," : "") counts
      print "r_counts\t" counts
    }
  ' "$log")
}

current_round() {
  [ "${c[round]}" -ge 1 ] || die 2 "no round has been started"
  read_log "${c[round]}"
  [ -n "$r_start" ] || die 2 "$log has no **Round:** line for round ${c[round]}"
}

# Seconds the round has run: to now, or to its end.
round_wall() { echo $(( $(date -d "${r_end:-$(now)}" +%s) - $(date -d "$r_start" +%s) )); }

# measure <condition>: sets detail to `<spent>/<cap>` and is true when the stop applies.
measure() {
  local value previous
  case "$1" in
    budget-tokens) detail="$r_tokens/${c[tokens]}"; [ "$r_tokens" -ge "${c[tokens]}" ] ;;
    budget-wall) detail="${wall}s/${c[wall]}s"; [ "$wall" -ge "${c[wall]}" ] ;;
    budget-calls) detail="$r_calls/${c[calls]}"; [ "$r_calls" -ge "${c[calls]}" ] ;;
    budget-attempts) detail="$r_attempts/${c[attempts]}"; [ "$r_attempts" -ge "${c[attempts]}" ] ;;
    stall)
      detail="${r_counts:-unknown}"
      [[ "$r_counts" =~ ^([0-9]+),[0-9]+,([0-9]+)$ ]] || return 1
      # With nothing failing there is nothing left to shrink.
      [ "${BASH_REMATCH[2]}" -gt 0 ] && [ "${BASH_REMATCH[2]}" -ge "${BASH_REMATCH[1]}" ] ;;
    regression)
      value="${r_end_kpi:-$r_start_kpi}"
      previous="${p_kpi:-$r_start_kpi}"
      detail="$value/$previous"
      awk -v a="$value" -v b="$previous" -v d="${c[direction]}" \
        'BEGIN { exit !((d == "up" && a + 0 < b + 0) || (d == "down" && a + 0 > b + 0)) }' ;;
    # A round with no recorded baseline was not shown to be green.
    red-baseline) detail="${r_baseline:-unknown}/0"; [ "$r_baseline" != 0 ] ;;
    gate) detail="$r_gates/0"; [ "$r_gates" -gt 0 ] ;;
  esac
}

lock() { medha_lock_acquire "$project_dir" || exit $?; }

# ── rounds ───────────────────────────────────────────────────────────────────
round_start() {
  local value rc round tmp
  value="$(run_kpi)" || exit 4
  echo "medha-loop.sh: running the baseline in $run_dir: bash tests/run.sh" >&2
  (cd "$run_dir" && bash tests/run.sh) </dev/null >/dev/null 2>&1
  rc=$?
  lock
  # Read again under the lock: another round-start may have counted meanwhile.
  round="$(awk "$MEDHA_BUDGET_AWK$CONTRACT_AWK" "$loop_md" | awk -F'\t' '$1 == "round" { print $2 }')"
  [ -n "$round" ] || exit 4
  round=$((round + 1))
  mkdir -p "${log%/*}" || die 2 "cannot create ${log%/*}"
  tmp="$(mktemp "$loop_md.XXXXXX")" || die 2 "cannot write $loop_md"
  awk -v n="$round" '
    NR > 1 && /^---[ \t\r]*$/ { closed = 1 }
    !closed && /^round:/ { sub(/[0-9]+/, n) }
    { print }
  ' "$loop_md" >"$tmp" || { rm -f "$tmp"; die 2 "cannot write $loop_md"; }
  chmod --reference="$loop_md" "$tmp" 2>/dev/null || chmod 0644 "$tmp"
  mv -f "$tmp" "$loop_md" || die 2 "cannot write $loop_md"
  printf '**Round:** %s · started %s · kpi %s\n**Round-baseline:** %s · exit %s\n' \
    "$round" "$(now)" "$value" "$round" "$rc" >>"$log" || die 2 "cannot write $log"
  echo "round $round started · kpi $value · baseline exit $rc"
}

round_end() {
  local delta count="" sha
  [ -n "$kpi_given" ] || usage
  is_number "$kpi_given" || die 2 "--kpi takes one number, got \"$kpi_given\""
  if [ "$failing_set" = 1 ]; then
    [[ "$failing_given" =~ ^[0-9]{1,9}$ ]] || die 2 "--failing takes a count, got \"$failing_given\""
    count=$((10#$failing_given))
  fi
  current_round
  [ -z "$r_end" ] || die 2 "round ${c[round]} already ended"
  # The suite runs outside the lock, so the round is read again under it.
  [ -n "$count" ] || count="$(suite_failing "${c[round]}")" || exit $?
  lock
  current_round
  [ -z "$r_end" ] || die 2 "round ${c[round]} already ended"
  delta="$(delta_of "$kpi_given" "${p_kpi:-$r_start_kpi}")"
  sha="$(head_sha)"
  printf '**Round:** %s · failing %s · sha %s\n**Round-end:** %s · ended %s · kpi %s · delta %s\n' \
    "${c[round]}" "$count" "$sha" "${c[round]}" "$(now)" "$kpi_given" "$delta" >>"$log" || die 2 "cannot write $log"
  echo "round ${c[round]} ended · kpi $kpi_given · delta $delta"
}

status() {
  if [ ! -f "$log" ]; then echo "no round has been started"; return 0; fi
  awk -F' · ' '
    { sub(/\r$/, ""); split($1, head, " ") }
    head[1] == "**Round:**" && $2 ~ /^started / { n = head[2] + 0; if (!(n in line)) order[++count] = n; line[n] = "incomplete · " $3 }
    head[1] == "**Round-end:**" { line[head[2] + 0] = $2 " · " $3 " · " $4 }
    END { for (i = 1; i <= count; i++) printf "round %d · %s\n", order[i], line[order[i]] }
  ' "$log"
}

kpi() {
  local value previous=""
  value="$(run_kpi)" || exit 4
  if [ "${c[round]}" -ge 1 ]; then
    read_log "${c[round]}"
    # Between rounds the last one is the previous one; inside a round it is the one before.
    previous="${r_end_kpi:-${p_kpi:-$r_start_kpi}}"
  fi
  printf '%s %s %s\n' "$value" "${c[direction]}" "$(delta_of "$value" "$previous")"
}

check() {
  local code=10 condition
  current_round
  wall="$(round_wall)"
  for condition in $CONDITIONS; do
    if measure "$condition"; then
      [ "$condition" != stall ] || detail="$detail · 2 rounds without shrinking"
      echo "stop $condition · $detail"
      exit "$code"
    fi
    code=$((code + 1))
  done
  echo "go"
}

stop() {
  case " $CONDITIONS " in
    *" $operand "*) ;;
    *) die 2 "unknown condition \"$operand\" (one of: $CONDITIONS)" ;;
  esac
  lock
  current_round
  wall="$(round_wall)"
  measure "$operand"
  [ -z "$(tail -c 1 "$loop_md")" ] || printf '\n' >>"$loop_md"
  printf '\n**Stop:** %s · %s · %s\n' "$operand" "$(now)" "$detail" >>"$loop_md" || die 2 "cannot write $loop_md"
  echo "stopped: $operand · $detail"
}

# ── the plan gate ────────────────────────────────────────────────────────────
# proposal_bytes <file>: the exact bytes between the `## Proposal` line and the
# next level 1 or 2 heading outside a code fence. Fails unless there is exactly one such
# heading: a second one would be text the stamp never saw.
proposal_bytes() {
  local range from to
  range="$(LC_ALL=C awk '
    {
      text = $0
      sub(/\r$/, "", text)
      sub(/^ ? ? ?/, "", text)
      run = 0
      if (match(text, /^(```+|~~~+)/)) { run = RLENGTH; mark = substr(text, 1, 1); rest = substr(text, run + 1) }
      if (fence != "") {
        if (run >= size && mark == fence && rest ~ /^[ \t]*$/) fence = ""
      } else if (run && !(mark == "`" && index(rest, "`"))) {
        fence = mark; size = run
      } else if ($0 ~ /^## Proposal[ \t\r]*$/) {
        count++; from = offset + length($0) + 1; inside = 1
      } else if (inside && $0 ~ /^##?([ \t\r]|$)/) {
        to = offset; inside = 0
      }
      offset += length($0) + 1
    }
    END { if (count != 1) exit 1; print from, to }
  ' "$1")" || return 1
  read -r from to <<<"$range"
  if [ -n "$to" ]; then
    tail -c "+$((from + 1))" "$1" | head -c "$((to - from))"
  else
    tail -c "+$((from + 1))" "$1"
  fi
}

proposal_hash() {
  local sum=(sha256sum)
  command -v sha256sum >/dev/null 2>&1 || sum=(shasum -a 256)
  proposal_bytes "$1" >/dev/null || return 1
  proposal_bytes "$1" | "${sum[@]}" | cut -d' ' -f1
}

check_slug() {
  case "$operand" in ''|*[!a-z0-9-]*) die 2 "slug must be kebab-case: $operand" ;; esac
  awk -v slug="$operand" '
    /^- \[[ xX]\] #task/ && $0 ~ ("slug::" slug "([ \t\r]|$)") { found = 1 }
    END { exit !found }' "$note" || die 1 "task $operand not found in $note"
  plan="$project_dir/.medha/plans/$operand.md"
}

plan_stamp() {
  local hash tmp
  check_slug
  [ -f "$plan" ] || die 6 "no plan to stamp: $plan"
  lock
  hash="$(proposal_hash "$plan")" || die 6 "$plan needs exactly one '## Proposal' heading"
  # Text under a later `##` is not hashed, so an empty section would approve anything.
  proposal_bytes "$plan" | grep -q '[^[:space:]]' || die 6 "$plan has nothing under '## Proposal' (use ### for its parts)"
  tmp="$(mktemp "$note.XXXXXX")" || die 2 "cannot write $note"
  MDN_ENTRY="  **Plan:** sha256:$hash · $(now)" awk -v slug="$operand" '
    { rows[NR] = $0 }
    !start && /^- \[[ xX]\] #task/ && $0 ~ ("slug::" slug "([ \t\r]|$)") { start = NR }
    END {
      end = start
      for (i = start + 1; i <= NR && rows[i] ~ /^  /; i++) end = i
      after = end
      while (after > start && rows[after] ~ /^[ \t]+\*\*Plan:\*\*/) after--
      for (i = 1; i <= NR; i++) {
        if (i > start && i <= end && rows[i] ~ /^[ \t]+\*\*Plan:\*\*/) continue
        print rows[i]
        if (i == after) print ENVIRON["MDN_ENTRY"]
      }
    }
  ' "$note" >"$tmp" || { rm -f "$tmp"; die 2 "cannot write $note"; }
  chmod --reference="$note" "$tmp" 2>/dev/null || chmod 0644 "$tmp"
  mv -f "$tmp" "$note" || die 2 "cannot write $note"
  echo "$hash"
}

plan_verify() {
  local stamped hash
  check_slug
  stamped="$(awk -v slug="$operand" '
    /^- \[[ xX]\] #task/ { inside = ($0 ~ ("slug::" slug "([ \t\r]|$)")); next }
    !/^  / { inside = 0 }
    inside && /^[ \t]+\*\*Plan:\*\*/ && match($0, /sha256:[0-9a-f]+/) { print substr($0, RSTART + 7, RLENGTH - 7); exit }
  ' "$note")"
  [ "${#stamped}" = 64 ] || die 6 "$operand has no plan stamp: nothing was approved"
  [ -f "$plan" ] || die 6 "plan changed after the stamp: ${stamped:0:7} -> missing ($plan)"
  hash="$(proposal_hash "$plan")" || die 6 "plan changed after the stamp: ${stamped:0:7} -> unreadable (not exactly one '## Proposal')"
  [ "$hash" = "$stamped" ] || die 6 "plan changed after the stamp: ${stamped:0:7} -> ${hash:0:7}"
  echo "$hash"
}

case "$command" in
  kpi) kpi ;;
  round-start) round_start ;;
  round-end) round_end ;;
  status) status ;;
  check) check ;;
  stop) stop ;;
  plan-stamp) plan_stamp ;;
  plan-verify) plan_verify ;;
esac
