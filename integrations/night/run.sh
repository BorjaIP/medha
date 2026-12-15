#!/usr/bin/env bash
set -u

: "${MEDHA:=medha}"
: "${VAULT:?set VAULT to the vault root}"
: "${PROJECT:?set PROJECT to the project slug}"
: "${REPO:?set REPO to the git checkout of the code}"
: "${OUT:=$PWD/night}"
: "${MAX_TASKS:=5}"
: "${MAX_MINUTES:=240}"
: "${MAX_FAILS:=3}"
: "${MODEL:=sonnet}"
: "${WHY:=unattended board loop, no human awake}"

mkdir -p "$OUT"
OUT=$(cd "$OUT" && pwd)
LOG="$OUT/logs"
mkdir -p "$LOG"
LEASE="$OUT/night.lease"
: "${LEASE_SECONDS:=10800}"
BOARD="$VAULT/medha/$PROJECT/project.md"
SKIP="$OUT/skip"
DRIVER_USED=""

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
. "$here/lease.sh"
. "$here/work.sh"

say() { printf '%s %s\n' "$(date -Is)" "$*" | tee -a "$LOG/run.log"; }
have() { command -v "$1" >/dev/null 2>&1; }

preflight() {
  "$MEDHA" preflight --vault "$VAULT" || { say "medha preflight refused"; return 1; }
  [ -f "$BOARD" ] || { say "no board at $BOARD"; return 1; }
  gh auth status >/dev/null 2>&1 || { say "gh is not authenticated"; return 1; }
  if have codex && ! codex exec --help 2>/dev/null | grep -q -- '--dangerously-bypass-approvals-and-sandbox'; then
    say "this codex has no bypass flag; the fallback would die on its first call"
    return 1
  fi
  if [ -z "$(drivers)" ]; then
    say "no driver to run: install claude or codex, or set ORDER"
    return 1
  fi
  git -C "$REPO" diff --quiet --exit-code || { say "the code checkout is dirty"; return 1; }
  git -C "$REPO" fetch -q origin
}

drivers() {
  local names
  if [ -n "${ORDER:-}" ]; then
    names=${ORDER//,/ }
  else
    names=$("$MEDHA" harness --vault "$VAULT" 2>/dev/null \
      | awk '$3 == "true" { print $1 }' | sed 's/^claude-code$/claude/')
    have codex && ! printf '%s\n' "$names" | grep -qx codex && names="$names codex"
  fi
  printf '%s\n' $names | grep -xE 'claude|codex'
}

harness_name() {
  case "$1" in
    claude) printf '%s\n' claude-code ;;
    codex) printf '%s\n' codex ;;
  esac
}

base_of() {
  python3 - "$OUT/next.json" <<'PY' 2>>"$LOG/run.log"
import json, re, sys
row = json.load(open(sys.argv[1]))
text = "\n".join(row.get(key) or "" for key in ("description", "acceptance"))
found = re.findall(r"base::([^\s,;]+)", text)
print(found[-1] if found else "")
PY
}

pin() {
  local want=$1 sha
  if [ -z "$want" ]; then
    printf '%s\n' origin/main
    return 0
  fi
  sha=$(git -C "$REPO" rev-parse --verify -q "$want^{commit}" 2>>"$LOG/run.log") || return 1
  printf '%s\n' "$sha"
}

first_ready() {
  local rows slug
  rows=$("$MEDHA" ready --project "$PROJECT" --vault "$VAULT" --json 2>>"$LOG/run.log") \
    || { say "medha ready failed, ending the night" >&2; return 1; }
  slug=$(python3 -c '
import json, os, re, sys
skip = set(open(sys.argv[1]).read().split()) if os.path.exists(sys.argv[1]) else set()
row = next((r for r in json.load(sys.stdin) if r["slug"] not in skip), None)
if row:
    if not re.fullmatch("[a-z0-9-]+", row["slug"]):
        print(ascii(row["slug"]))
        sys.exit(2)
    json.dump(row, open(sys.argv[2], "w"))
    print(row["slug"])' "$SKIP" "$OUT/next.json" <<<"$rows" 2>>"$LOG/run.log")
  case $? in
    0) printf '%s\n' "$slug" ;;
    2) say "refusing slug $slug: only [a-z0-9-]+ may become a path" >&2; return 2 ;;
    *) say "medha ready did not answer with a task list, ending the night" >&2; return 1 ;;
  esac
}

brief_for() {
  python3 - "$OUT/next.json" "$1" "$BOARD" "$LOG" "$2" "$3" <<'PY'
import json, sys
rowfile, slug, board, log, brief, tree = sys.argv[1:7]
row = json.load(open(rowfile))
if not (row.get("description", "").strip() or row.get("acceptance", "").strip()):
    sys.exit(f"{slug}: no description and no acceptance, so there is no brief")
text = f"""# Task {slug}

You are one turn of an unattended loop. Nobody can answer a question, and a red suite is a result:
commit what you have and write why. Never run `gh pr merge`, never push to `main`, and never rewrite
a branch.

The worktree you own is `{tree}`. The block below was copied from the board at {board}; it is the
whole contract, and nothing it does not say is part of the task.

## Title
{row.get('title', '')}

## Description
{row.get('description', '')}

## Acceptance
{row.get('acceptance', '')}

When done: run `cargo test` and `bash tests/run.sh`, then commit and push your branch. Do **not**
open a pull request: the loop opens it after it re-runs both suites itself.

If `medha queue {row.get('project', '')}` already reports this task as landed with a sha, write that
sha in your status and stop: a brief can be stale, and re-implementing merged work produces a pull
request that conflicts with itself.

Write your status last, to `{log}/{slug}.status`: what you verified and with which command, what you
could not verify, the branch, and anything the owner must decide in the morning.
"""
open(brief, "w").write(text)
PY
}

drive() {
  local wt=$1 brief=$2 slug=$3 rc=1 drv
  for drv in $(drivers); do
    case "$drv" in
      claude)
        have claude || continue
        ( cd "$wt" && timeout 3600 claude -p "$(cat "$brief")" --model "$MODEL" \
            --permission-mode bypassPermissions --max-turns 70 ) >>"$LOG/$slug.log" 2>&1
        rc=$? ;;
      codex)
        have codex || continue
        ( cd "$wt" && timeout 3600 codex exec --dangerously-bypass-approvals-and-sandbox \
            "$(cat "$brief")" ) >>"$LOG/$slug.log" 2>&1
        rc=$? ;;
    esac
    DRIVER_USED=$drv
    [ "$rc" -eq 0 ] && break
    say "$slug: $drv exited $rc, next in ORDER"
  done
  return "$rc"
}

one() {
  local slug=$1 wt="$OUT/wt/$1" br="task/$1" brief="$LOG/$1.brief.md" started ended cargo_rc suite_rc
  local commits rc=1 pr="" verdict="" base drv body
  local start_args
  DRIVER_USED=""
  started=$(date +%s)
  if ! brief_for "$slug" "$brief" "$wt" 2>>"$LOG/$slug.log"; then
    printf 'task: %s\nverdict: no-brief\n' "$slug" >"$LOG/$slug.receipt"
    printf '%s\n' "$slug" >> "$SKIP"
    say "$slug: the brief is empty, skipped"
    return 0
  fi
  if ! token=$(base_of); then
    printf 'task: %s\nverdict: bad-base\n' "$slug" >"$LOG/$slug.receipt"
    printf '%s\n' "$slug" >> "$SKIP"
    say "$slug: its row could not be read, so its base is unknown; skipped"
    return 0
  fi
  if ! base=$(pin "$token"); then
    printf 'task: %s\nverdict: bad-base\n' "$slug" >"$LOG/$slug.receipt"
    printf '%s\n' "$slug" >> "$SKIP"
    say "$slug: its base:: is not a commit in $REPO, skipped"
    return 0
  fi
  if [ -e "$wt/.git" ] && holds_work "$wt" "$br" "$base"; then
    printf 'task: %s\nverdict: tree-kept\n' "$slug" >"$LOG/$slug.receipt"
    printf '%s\n' "$slug" >> "$SKIP"
    say "$slug: the old worktree holds work that is not on the remote, left alone"
    return 0
  fi
  drv=$(drivers | head -1)
  body="repo $REPO · branch $br · base $base · $WHY"
  start_args=(start --project "$PROJECT" "$slug" --vault "$VAULT" --run "$body"
    --no-baseline "$WHY" --worktree "$wt")
  [ -n "$drv" ] && start_args+=(--harness "$(harness_name "$drv")")
  "$MEDHA" "${start_args[@]}" >>"$LOG/$slug.log" 2>&1
  rc=$?
  if [ "$rc" -ne 0 ]; then
    printf 'task: %s\nverdict: refused-%s\n' "$slug" "$rc" >"$LOG/$slug.receipt"
    printf '%s\n' "$slug" >> "$SKIP"
    say "$slug: medha start refused with exit $rc, skipped"
    return 0
  fi

  rm -rf "$wt"
  git -C "$REPO" worktree prune 2>/dev/null || true
  if ! git -C "$REPO" worktree add -q -B "$br" "$wt" "$base" >>"$LOG/$slug.log" 2>&1; then
    say "$slug: no worktree"; return 1
  fi
  drive "$wt" "$brief" "$slug"
  rc=$?
  [ "$rc" -ne 0 ] && save_work "$wt" "$br" "$slug" "$rc"
  commits=$(git -C "$wt" log --oneline "$base"..HEAD 2>/dev/null | wc -l)

  if [ "$rc" -eq 0 ] && [ "$commits" -eq 0 ]; then
    verdict="no-commit"
    printf '%s\n' "$slug" >> "$SKIP"
  elif [ "$rc" -ne 0 ]; then
    verdict="driver-failed"
  fi

  ( cd "$wt" && cargo test ) >"$LOG/$slug.cargo" 2>&1; cargo_rc=$?
  ( cd "$wt" && env -u HERMES_HOME bash tests/run.sh ) >"$LOG/$slug.suite" 2>&1; suite_rc=$?
  ended=$(date +%s)

  if [ "$commits" -gt 0 ]; then
    push_branch "$wt" "$br" || say "$slug: the branch could not be pushed"
  fi
  if [ -z "$verdict" ] && [ "$cargo_rc" -eq 0 ] && [ "$suite_rc" -eq 0 ]; then
    printf 'Task `%s`, from the board.\n' "$slug" > "$LOG/$slug.what"
    printf 'The board chose it; the loop only ran it.\n' > "$LOG/$slug.why"
    {
      printf '`cargo test` rc=%s and `env -u HERMES_HOME bash tests/run.sh` rc=%s in `%s`.\n\n' \
        "$cargo_rc" "$suite_rc" "$wt"
      tail -3 "$LOG/$slug.suite"
    } > "$LOG/$slug.verified"
    ( cd "$wt" && "$MEDHA" pr --base main --title "$(git log -1 --pretty=%s | cut -c1-72)" \
      --what-file "$LOG/$slug.what" --why-file "$LOG/$slug.why" --verified-file "$LOG/$slug.verified" ) \
      >>"$LOG/$slug.log" 2>&1
    pr=$( cd "$wt" && gh pr view --head "$br" --json number --jq .number 2>/dev/null )
  fi
  if [ -z "$verdict" ]; then
    if [ -n "$pr" ]; then verdict="pull-request"; else verdict="red"; fi
  fi

  {
    printf 'task: %s\n' "$slug"
    printf 'verdict: %s\ndriver: %s\ncommits: %s\ncargo_rc: %s\nsuite_rc: %s\npr: %s\n' \
      "$verdict" "${DRIVER_USED:-none}" "$commits" "$cargo_rc" "$suite_rc" "$pr"
    printf 'seconds: %s\n' "$((ended - started))"
    tail -3 "$LOG/$slug.suite"
  } >"$LOG/$slug.receipt"
  say "$slug: $verdict commits=$commits cargo=$cargo_rc suite=$suite_rc pr=${pr:-none} $((ended - started))s"

  if [ "$verdict" != "driver-failed" ] && ! holds_work "$wt" "$br" "$base"; then
    git -C "$REPO" worktree remove --force "$wt" >>"$LOG/$slug.log" 2>&1 || true
  fi
  "$MEDHA" cleanup --project "$PROJECT" --vault "$VAULT" >>"$LOG/run.log" 2>&1 || true
  [ "$verdict" = "pull-request" ] || [ "$verdict" = "no-commit" ]
}

main() {
  lease || { [ $? -eq 9 ] && exit 0; say "the night lease could not be taken, nothing started"; exit 3; }
  trap lease_drop EXIT
  trap 'exit 143' INT TERM
  preflight || { say "preflight failed, nothing started"; exit 3; }
  rm -f "$SKIP"
  "$MEDHA" loop round-start --project "$PROJECT" --vault "$VAULT" >>"$LOG/run.log" 2>&1 \
    || { say "the round did not start, nothing started"; exit 3; }
  "$MEDHA" queue "$PROJECT" --vault "$VAULT" --accept-merged >>"$LOG/run.log" 2>&1 || true

  local deadline=$(( $(date +%s) + MAX_MINUTES * 60 )) taken=0 fails=0 slug
  while [ "$taken" -lt "$MAX_TASKS" ] && [ "$(date +%s)" -lt "$deadline" ]; do
    [ -f "$OUT/stop" ] && { say "stop file present, ending"; break; }
    lease || { say "the night lease was lost, ending"; break; }
    slug=$(first_ready) || exit
    say "next: ${slug:-none}"
    [ -z "$slug" ] && { say "the board is empty, ending"; break; }
    if one "$slug"; then
      fails=0
      "$MEDHA" loop check --project "$PROJECT" --vault "$VAULT" >>"$LOG/run.log" 2>&1 \
        || { say "the loop gate says stop"; break; }
      git -C "$REPO" worktree prune 2>/dev/null || true
    else
      fails=$((fails + 1))
      [ "$fails" -ge "$MAX_FAILS" ] && { say "$fails tasks in a row did not come out green, ending"; break; }
    fi
    taken=$((taken + 1))
  done
  say "loop ended: $taken task(s) attempted, drivers $(drivers | tr '\n' ' ')"
  local kpi
  kpi=$("$MEDHA" loop kpi --project "$PROJECT" --vault "$VAULT" 2>>"$LOG/run.log" | awk '{print $1}')
  [ -n "$kpi" ] && "$MEDHA" loop round-end --project "$PROJECT" --vault "$VAULT" --kpi "$kpi" \
    >>"$LOG/run.log" 2>&1 || true
}

main "$@"
