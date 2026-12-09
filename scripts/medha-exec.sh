#!/usr/bin/env bash
# medha-exec.sh - run a command inside the budget and the model tier its task declares.
#
# Usage: medha-exec.sh <project.md> <slug> [--tier <tier>] [--escalate "<reason>"] -- <command...>
#
# The tier: a task may carry `model::haiku|sonnet|opus|top` (cheapest to dearest) and a
# project a default `model:` in the frontmatter of loop.md. The tier the run is on is named by
# --tier or MEDHA_TIER. A run on a dearer tier than the task allows is refused with exit 9
# unless --escalate "<one-line reason>" is passed. Either way a **Tier:** line is written:
#   **Tier:** requested sonnet · actual top · escalated: <reason> · <date>
# The rule behind --escalate: only after two failed fixes on the tier below. The runner counts
# the attempts it can see (`· back:` and **Rejected:**) and writes `before two failed fixes`
# into the line when fewer than two are on record. A run with no tier named is `unknown`.
#
# The caps come from `budget::` on the task line (`budget::80k,25m,3a,120c`, grammar in
# medha-budget.sh), written by a person. A missing dimension is unenforced. The stop is
# enforced here, outside the model: a budget written in a prompt is a request.
#
#   attempts  spent = every `· back:` in **Run:** plus every **Rejected:** line. When the
#             next one would exceed the cap nothing is launched.
#   wall      `timeout -k 5` around the command.
#   tokens    usage.input_tokens + usage.output_tokens of every JSON line of the output
#             (also message.usage and result.usage). Lines repeating one message.id are one
#             usage, and a `"type":"result"` event is the total of the run, not a new turn.
#   calls     every `"type":"tool_use"` node of those lines.
#
# One argument after `--` is a shell line (`bash -c`); several are run as they are. The
# command runs in the current directory, in its own session and process group, with stdout
# and stderr appended to `.verify/<slug>.runs.log` beside the project note. Its stdin is
# /dev/null: pass the brief as an argument, a piped one is not forwarded. Whatever is left
# of that group when the run ends is killed; nothing outside it ever is.
#
# The vault lock is held only to write the **Budget:** line, never while the command runs.
# A stop sets `status::blocked`, never `review`. Finishing inside budget does not touch the
# status: scripts/medha-verify.sh decides that. A task with no `budget::` is run and logged,
# and its note is not written at all.
#
# Once the project has a loop round (.medha/loop-log.md), every launch also appends an
# **Attempt:** line there and every finished or stopped run a **Budget:** spent line, with
# or without `budget::`: the line in the note is replaced by the next run, and
# scripts/medha-loop.sh has to sum all of them.
#
# Exit status:
#   0  the command finished inside every budget (its own exit status is printed, not returned)
#   1  the task was not found
#   2  usage, or the run could not be set up
#   3  the task is not in-progress
#   4  the budget:: field cannot be read; nothing was written
#   9  the tier is dearer than the task allows and --escalate was not given
#   8  a budget stopped the run
#   130  the runner was interrupted; the command was killed
#
# Requires bash, awk, sed, coreutils (timeout) and setsid. python3 meters tokens and calls;
# without it they are `unknown` and their caps are not enforced.

set -u

usage() {
  echo "usage: ${0##*/} <project.md> <slug> [--tier <tier>] [--escalate \"<reason>\"] -- <command...>" >&2
  exit 2
}
die() { echo "${0##*/}: $*" >&2; exit 2; }

[ "$#" -ge 4 ] || usage
file="$1"
slug="$2"
shift 2
actual="${MEDHA_TIER:-}"
escalate=""
escalate_set=0
while [ "$#" -gt 0 ] && [ "$1" != "--" ]; do
  case "$1" in
    --tier) [ "$#" -ge 2 ] || usage; actual="$2"; shift 2 ;;
    --tier=*) actual="${1#--tier=}"; shift ;;
    --escalate) [ "$#" -ge 2 ] || usage; escalate="$2"; escalate_set=1; shift 2 ;;
    --escalate=*) escalate="${1#--escalate=}"; escalate_set=1; shift ;;
    *) usage ;;
  esac
done
[ "$#" -ge 2 ] && [ "$1" = "--" ] || usage
shift
escalate="$(printf '%s' "$escalate" | tr '\n\r\t' '   ' | sed 's/^[[:space:]]*//; s/[[:space:]]*$//')"
if [ "$escalate_set" = 1 ] && [ -z "$escalate" ]; then die "--escalate needs a one-line reason"; fi
tier_rank() {
  case "$1" in haiku) echo 1 ;; sonnet) echo 2 ;; opus) echo 3 ;; top) echo 4 ;; *) echo 0 ;; esac
}
if [ -n "$actual" ] && [ "$(tier_rank "$actual")" = 0 ]; then
  die "unknown tier: $actual (haiku, sonnet, opus or top)"
fi

[ -f "$file" ] || die "no such file: $file"
case "$slug" in
  ''|*[!a-z0-9-]*) die "slug must be kebab-case: $slug" ;;
esac
command -v setsid >/dev/null 2>&1 || die "setsid is not on PATH"
command -v timeout >/dev/null 2>&1 || die "timeout is not on PATH"

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=medha-lock.sh
. "$here/medha-lock.sh"
# shellcheck source=medha-budget.sh
. "$here/medha-budget.sh"
# shellcheck source=medha-acceptance.sh
. "$here/medha-acceptance.sh"

project_dir="$(cd "$(dirname "$file")" && pwd)"
pid=""
meter_pid=""
work=""

# The task line is matched on the whole slug: `x` must not select `x-neighbour`.
TASK_AWK='
  function is_task(line) { return line ~ /^- \[[ xX]\] #task([ \t\r]|$)/ }
  function is_ours(line) { return is_task(line) && line ~ ("[ \t]slug::" slug "([ \t\r]|$)") }
'

# Nine lines: status, budget error, attempts spent, then the caps and how they were written.
read_task() {
  awk -v slug="$slug" "$MEDHA_BUDGET_AWK$TASK_AWK"'
    !found && /^```/ { fence = !fence; next }
    fence { next }
    !found && is_ours($0) {
      found = 1
      if (match($0, /status::[a-z-]+/)) status = substr($0, RSTART + 8, RLENGTH - 8)
      error = budget_of_line($0, b)
      next
    }
    found && !/^  / { exit }
    found && /^[ \t]+\*\*Run:\*\*/ { spent += gsub(/· back:/, "&") }
    found && /^[ \t]+\*\*Rejected:\*\*/ { spent++ }
    END {
      if (!found) exit 1
      print status; print error; print spent + 0
      print b["tokens"]; print b["wall"]; print b["attempts"]; print b["calls"]
      print b["raw_tokens"]; print b["raw_wall"]
    }
  ' "$file"
}

# write_task <budget text> [status]: replace the task's **Budget:** line (or add one at the
# end of its block) and optionally move the status. A task a person closed stays closed.
write_task() {
  local tmp
  tmp="$(mktemp "${file}.XXXXXX")" || return 1
  awk -v slug="$slug" -v budget="  **Budget:** $1" -v status="${2:-}" "$TASK_AWK"'
    { rows[NR] = $0 }
    END {
      for (i = 1; i <= NR && !start; i++) {
        if (rows[i] ~ /^```/) fence = !fence
        else if (!fence && is_ours(rows[i])) start = i
      }
      if (!start) exit 1
      end = start
      for (i = start + 1; i <= NR && rows[i] ~ /^  /; i++) end = i
      if (status != "" && rows[start] !~ /status::done/) sub(/status::[a-z-]+/, "status::" status, rows[start])
      for (i = start + 1; i <= end; i++) if (rows[i] ~ /^[ \t]+\*\*Budget:\*\*/) { old = i; break }
      for (i = 1; i <= NR; i++) {
        if (i == old) print budget
        else if (i > start && i <= end && rows[i] ~ /^[ \t]+\*\*Budget:\*\*/) continue
        else print rows[i]
        if (i == end && !old) print budget
      }
    }
  ' "$file" >"$tmp" || { rm -f "$tmp"; return 1; }
  chmod --reference="$file" "$tmp" 2>/dev/null || chmod 0644 "$tmp"
  mv -f "$tmp" "$file"
}

# The tier a task allows: its own model:: field, else `model:` in the frontmatter of loop.md.
requested_tier() {
  local own
  own="$(awk -v slug="$slug" "$TASK_AWK"'
    !found && /^```/ { fence = !fence; next }
    fence { next }
    is_ours($0) {
      if (match($0, /[ \t]model::[^ \t\r]+/)) { v = substr($0, RSTART, RLENGTH); sub(/^[ \t]model::/, "", v); print v }
      exit
    }
  ' "$file")"
  if [ -n "$own" ]; then printf '%s\n' "$own"; return; fi
  [ -f "$project_dir/loop.md" ] || return 0
  awk '
    NR == 1 && $0 != "---" { exit }
    /^---[[:space:]]*$/ { n++; if (n == 2) exit; next }
    /^model[[:space:]]*:/ {
      sub(/^model[[:space:]]*:[[:space:]]*/, ""); sub(/[[:space:]]+#.*$/, ""); sub(/[[:space:]]+$/, "")
      print; exit
    }
  ' "$project_dir/loop.md"
}

# write_tier <text>: replace the task's **Tier:** line, or add one at the end of its block.
write_tier() {
  local tmp
  tmp="$(mktemp "${file}.XXXXXX")" || return 1
  awk -v slug="$slug" -v line="  **Tier:** $1" "$TASK_AWK"'
    { rows[NR] = $0 }
    END {
      for (i = 1; i <= NR && !start; i++) {
        if (rows[i] ~ /^```/) fence = !fence
        else if (!fence && is_ours(rows[i])) start = i
      }
      if (!start) exit 1
      end = start
      for (i = start + 1; i <= NR && rows[i] ~ /^  /; i++) end = i
      for (i = start + 1; i <= end; i++) if (rows[i] ~ /^[ \t]+\*\*Tier:\*\*/) { old = i; break }
      for (i = 1; i <= NR; i++) {
        if (i == old) print line
        else print rows[i]
        if (i == end && !old) print line
      }
    }
  ' "$file" >"$tmp" || { rm -f "$tmp"; return 1; }
  chmod --reference="$file" "$tmp" 2>/dev/null || chmod 0644 "$tmp"
  mv -f "$tmp" "$file"
}

lock() {
  medha_lock_acquire "$project_dir" || return 1
  trap on_exit EXIT
}

# Release only what this process took: under `medha-lock.sh run` the lock is the parent's.
unlock() {
  if [ "${MEDHA_LOCK_PID:-}" = "$$" ]; then medha_lock_release; fi
}

# The group exists only because this script started it with setsid.
kill_group() {
  local i
  [ -n "$pid" ] || return 0
  kill -TERM -- "-$pid" 2>/dev/null || return 0
  for i in $(seq 50); do
    kill -0 -- "-$pid" 2>/dev/null || return 0
    sleep 0.1
  done
  kill -KILL -- "-$pid" 2>/dev/null
  return 0
}

on_exit() {
  # An interrupt can land between the fork and setsid, when the group does not exist yet.
  if [ -n "$pid" ]; then kill_group; kill -KILL "$pid" 2>/dev/null; fi
  [ -z "$meter_pid" ] || kill "$meter_pid" 2>/dev/null
  [ -z "$work" ] || rm -rf "$work"
  unlock
}
trap on_exit EXIT
trap 'exit 130' INT TERM HUP

# ── before launch ────────────────────────────────────────────────────────────
lock || exit 2
info="$(read_task)" || { echo "${0##*/}: task $slug not found in $file" >&2; exit 1; }
mapfile -t field <<<"$info"
status="${field[0]:-}"
budget_error="${field[1]:-}"
spent_attempts="${field[2]:-0}"
cap_tokens="${field[3]:-}"
cap_wall="${field[4]:-}"
cap_attempts="${field[5]:-}"
cap_calls="${field[6]:-}"
raw_tokens="${field[7]:-}"
raw_wall="${field[8]:-}"

[ "$status" = "in-progress" ] || { echo "${0##*/}: $slug is ${status:-without status::}, not in-progress" >&2; exit 3; }
[ -z "$budget_error" ] || { echo "${0##*/}: $slug: $budget_error" >&2; exit 4; }

attempt=$((spent_attempts + 1))
if [ -n "$cap_attempts" ] && [ "$attempt" -gt "$cap_attempts" ]; then
  write_task "stop attempts · $attempt/$cap_attempts" || die "cannot write $file"
  echo "refused: attempt $attempt of $cap_attempts"
  exit 8
fi

requested="$(requested_tier)"
if [ -n "$requested" ] && [ "$(tier_rank "$requested")" = 0 ]; then
  echo "${0##*/}: $slug: model $requested is not a tier (haiku, sonnet, opus or top)" >&2
  exit 4
fi
if [ -n "$requested" ] || [ -n "$actual" ]; then
  tier_line="requested ${requested:-none} · actual ${actual:-unknown}"
  if [ -n "$requested" ] && [ -n "$actual" ] && [ "$(tier_rank "$actual")" -gt "$(tier_rank "$requested")" ]; then
    if [ "$escalate_set" != 1 ]; then
      {
        echo "${0##*/}: refusing to run $slug on $actual: the task allows $requested"
        echo "  escalate only after two failed fixes on the tier below, and say why: --escalate \"<reason>\""
      } >&2
      exit 9
    fi
    tier_line="$tier_line · escalated: $escalate"
    [ "$spent_attempts" -ge 2 ] || tier_line="$tier_line · before two failed fixes ($spent_attempts on record)"
  elif [ "$escalate_set" = 1 ]; then
    tier_line="$tier_line · escalated: $escalate"
  fi
  tier_line="$tier_line · ${MDN_NOW:-$(date '+%Y-%m-%d %H:%M')}"
  [ -n "$actual" ] || echo "${0##*/}: no tier named (--tier or MEDHA_TIER): actual is recorded as unknown" >&2
  write_tier "$tier_line" || die "cannot write $file"
fi

declared=0
[ -z "$cap_tokens$cap_wall$cap_attempts$cap_calls" ] || declared=1

mkdir -p "$project_dir/.verify" || die "cannot create $project_dir/.verify"
log="$project_dir/.verify/$slug.runs.log"
work="$(mktemp -d)" || die "cannot create a temp directory"

opened="opened ${MDN_NOW:-$(date '+%Y-%m-%d %H:%M')}"
[ -z "$cap_wall" ] || opened="$opened · wall $raw_wall"
[ -z "$cap_tokens" ] || opened="$opened · tokens $raw_tokens"
[ -z "$cap_attempts" ] || opened="$opened · attempts $attempt/$cap_attempts"
[ -z "$cap_calls" ] || opened="$opened · calls $cap_calls"
printf -- '--- %s\n' "$opened" >>"$log" || die "cannot write $log"
medha_loop_record "$project_dir" "**Attempt:** $slug · ${opened#opened }"
if [ "$declared" = 1 ]; then write_task "$opened" || die "cannot write $file"; fi
unlock

# ── run ──────────────────────────────────────────────────────────────────────
# Follows the log while the command runs and leaves `<tokens> <calls> <crossed>` in the
# state file, `-` standing for "never reported" and "nothing crossed".
METER='
import json, os, sys, time

log, offset, tcap, ccap, state, done = sys.argv[1:]
tcap = int(tcap) if tcap else None
ccap = int(ccap) if ccap else None
plain, by_id, total = 0, {}, 0
ids, anonymous, saw_usage, saw_json = set(), 0, False, False


def usage(node):
    block = node.get("usage") if isinstance(node, dict) else None
    if not isinstance(block, dict):
        return None
    found = [block.get(key) for key in ("input_tokens", "output_tokens")]
    found = [v for v in found if type(v) in (int, float)]
    return int(sum(found)) if found else None


def meter(line):
    global plain, total, anonymous, saw_usage, saw_json
    event = json.loads(line)
    if not isinstance(event, dict):
        return
    saw_json = True
    own = usage(event)
    if own is not None:
        saw_usage = True
        if event.get("type") == "result":
            total = max(total, own)
        else:
            plain += own
    message = event.get("message")
    value = usage(message)
    if value is not None:
        saw_usage = True
        if isinstance(message.get("id"), str):
            by_id[message["id"]] = max(value, by_id.get(message["id"], 0))
        else:
            plain += value
    value = usage(event.get("result"))
    if value is not None:
        saw_usage = True
        plain += value
    stack = [event]
    while stack:
        node = stack.pop()
        if isinstance(node, dict):
            if node.get("type") == "tool_use":
                if isinstance(node.get("id"), str):
                    ids.add(node["id"])
                else:
                    anonymous += 1
            stack.extend(node.values())
        elif isinstance(node, list):
            stack.extend(node)


def report(tokens, calls, crossed):
    with open(state + ".new", "w") as handle:
        handle.write("%s %s %s\n" % (tokens if saw_usage else "-", calls if saw_json else "-", crossed))
    os.replace(state + ".new", state)


with open(log, "rb") as stream:
    stream.seek(int(offset))
    pending = b""
    while True:
        finishing = os.path.exists(done)
        chunk = stream.read(1 << 20)
        lines = (pending + chunk).split(b"\n")
        pending = b"" if finishing and not chunk else lines.pop()
        for raw in lines:
            try:
                meter(raw.decode("utf-8", "replace"))
            except (ValueError, RecursionError, OverflowError):
                continue
            tokens = max(plain + sum(by_id.values()), total)
            calls = len(ids) + anonymous
            if tcap is not None and tokens > tcap:
                report(tokens, calls, "tokens")
                sys.exit(0)
            if ccap is not None and calls > ccap:
                report(tokens, calls, "calls")
                sys.exit(0)
        report(max(plain + sum(by_id.values()), total), len(ids) + anonymous, "-")
        if not chunk:
            if finishing:
                break
            time.sleep(0.1)
'

used_tokens="-"
used_calls="-"
crossed="-"
read_meter() {
  [ -s "$work/state" ] && read -r used_tokens used_calls crossed <"$work/state"
  return 0
}

if [ "$#" -eq 1 ]; then cmd=(bash -c "$1"); else cmd=(bash -c '"$@"' medha-exec "$@"); fi
[ -z "$cap_wall" ] || cmd=(timeout -k 5 "${cap_wall}s" "${cmd[@]}")

offset="$(wc -c <"$log")"
started="$(date +%s%N)"
setsid "${cmd[@]}" >>"$log" 2>&1 &
pid=$!

if command -v python3 >/dev/null 2>&1; then
  python3 -I -c "$METER" "$log" "$((offset))" "$cap_tokens" "$cap_calls" "$work/state" "$work/done" &
  meter_pid=$!
else
  echo "${0##*/}: python3 is not available: tokens unknown, token and call caps are not enforced" >&2
fi

reason=""
while kill -0 "$pid" 2>/dev/null; do
  read_meter
  if [ "$crossed" != "-" ]; then reason="$crossed"; kill_group; break; fi
  sleep 0.1
done
wait "$pid" 2>/dev/null
rc=$?
elapsed_ms=$(( ($(date +%s%N) - started) / 1000000 ))
seconds=$((elapsed_ms / 1000))
# 124 is timeout's own verdict and 137 its -k; the clock tells them from a command that
# merely exits with the same number.
if [ -z "$reason" ] && [ -n "$cap_wall" ] && [ "$elapsed_ms" -ge $((cap_wall * 1000)) ]; then
  case "$rc" in 124|137) reason="wall" ;; esac
fi
kill_group
pid=""

if [ -n "$meter_pid" ]; then
  : >"$work/done"
  wait "$meter_pid" || echo "${0##*/}: the meter failed: tokens unknown" >&2
  meter_pid=""
  read_meter
  [ -n "$reason" ] || [ "$crossed" = "-" ] || reason="$crossed"
fi
[ "$used_tokens" != "-" ] || used_tokens="unknown"
[ "$used_calls" != "-" ] || used_calls="unknown"
medha_loop_record "$project_dir" "**Budget:** spent $used_tokens tokens, $used_calls calls, ${seconds}s · $slug · ${MDN_NOW:-$(date '+%Y-%m-%d %H:%M')}"

# ── close ────────────────────────────────────────────────────────────────────
# The command is already over, so waiting longer for a busy vault costs nothing.
MEDHA_LOCK_TIMEOUT="${MEDHA_LOCK_TIMEOUT:-60}"
if [ -n "$reason" ]; then
  case "$reason" in
    tokens) over="$used_tokens/$cap_tokens" ;;
    calls)  over="$used_calls/$cap_calls" ;;
    wall)   over="${seconds}s/${cap_wall}s" ;;
  esac
  if ! { lock && write_task "$opened · stop $reason · $over" blocked; }; then
    echo "${0##*/}: could not record the stop in $file: set $slug to blocked by hand" >&2
  fi
  unlock
  echo "budget: $slug stopped on $reason at $over"
  exit 8
fi

if [ "$declared" = 1 ]; then
  if ! { lock && write_task "$opened · spent $used_tokens tokens, $used_calls calls, ${seconds}s"; }; then
    echo "${0##*/}: could not record what $slug spent in $file" >&2
  fi
  unlock
fi
echo "${0##*/}: $slug finished inside budget in ${seconds}s (command exited $rc, log ${log#"$project_dir"/})" >&2
exit 0
