#!/usr/bin/env bash
# integrations/night/run.sh — the board loop: take the next task the board allows, run one agent in
# its own worktree, keep the receipt, repeat until the board is empty or a cap stops us.
#
# Medha owns what the board allows and what the receipt says; this script owns the loop, because a
# loop belongs to the harness. Nothing here merges.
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

LOG="$OUT/logs"
mkdir -p "$LOG"
BOARD="$VAULT/medha/$PROJECT/project.md"
SKIP="$OUT/skip"
DRIVER_USED=""

say() { printf '%s %s\n' "$(date -Is)" "$*" | tee -a "$LOG/run.log"; }
have() { command -v "$1" >/dev/null 2>&1; }

# Preflight: prove each driver can do what the loop will ask, without spending a token.
preflight() {
  "$MEDHA" preflight --vault "$VAULT" || { say "medha preflight refused"; return 1; }
  [ -f "$BOARD" ] || { say "no board at $BOARD"; return 1; }
  gh auth status >/dev/null 2>&1 || { say "gh is not authenticated"; return 1; }
  # The one check medha cannot make: a codex whose flag moved dies on its first call.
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

# The order is configuration, not an env var: `medha harness` prints name, rank, enabled. ORDER
# overrides it for one run, and a name this loop cannot drive is dropped rather than attempted.
drivers() {
  local names
  if [ -n "${ORDER:-}" ]; then
    names=${ORDER//,/ }
  else
    names=$("$MEDHA" harness --vault "$VAULT" 2>/dev/null \
      | awk '$3 == "true" { print $1 }' | sed 's/^claude-code$/claude/')
    # A fallback is a fallback even when nobody configured it.
    have codex && ! printf '%s\n' "$names" | grep -qx codex && names="$names codex"
  fi
  printf '%s\n' $names | grep -xE 'claude|codex'
}

# The next task the board allows, with its whole block in $OUT/next.json. Slugs this run already
# found delivered are skipped, so a no-commit verdict does not spin on the same task for ever.
# The slug becomes a path that gets `rm -rf`, so anything but [a-z0-9-]+ ends the night with exit 2.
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

# The brief is the task block itself: the board is the only copy that gets edited. It lives in $LOG,
# outside the worktree, so an agent's `git add -A` cannot commit it.
brief_for() {
  python3 - "$OUT/next.json" "$1" "$BOARD" "$LOG" "$2" "$REPO" <<'PY'
import json, sys
rowfile, slug, board, log, brief, repo = sys.argv[1:7]
row = json.load(open(rowfile))
if not (row.get("description", "").strip() or row.get("acceptance", "").strip()):
    sys.exit(f"{slug}: no description and no acceptance, so there is no brief")
text = f"""# Task {slug}

You are one turn of an unattended loop. Nobody can answer a question, and a red suite is a result:
commit what you have and write why. Never run `gh pr merge`, never push to `main`, and never rewrite
a branch.

The worktree you own is `{repo}`. The block below was copied from the board at {board}; it is the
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

# First zero wins, and only a non-zero exit moves to the next driver: ending with no commits is a
# legitimate outcome, not a reason to run a second harness over finished work.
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

# A reused task/<slug> branch rejects the push. Deleting the stale ref is the only form that
# survives an approval guard, and only when no open pull request owns that branch.
push_branch() {
  local wt=$1 br=$2
  git -C "$wt" push -q origin "HEAD:$br" 2>>"$LOG/$slug.log" && return 0
  [ -n "$( cd "$wt" && gh pr list --head "$br" --state open --json number --jq '.[].number' 2>/dev/null )" ] && return 1
  git -C "$wt" push -q origin ":$br" 2>>"$LOG/$slug.log" || return 1
  git -C "$wt" push -q origin "HEAD:$br" 2>>"$LOG/$slug.log"
}

one() {
  local slug=$1 wt="$OUT/wt/$1" br="task/$1" brief="$LOG/$1.brief.md" started ended cargo_rc suite_rc
  local commits rc=1 pr="" verdict=""
  started=$(date +%s)
  if ! brief_for "$slug" "$brief" 2>>"$LOG/$slug.log"; then
    printf 'task: %s\nverdict: no-brief\n' "$slug" >"$LOG/$slug.receipt"
    printf '%s\n' "$slug" >> "$SKIP"
    say "$slug: the brief is empty, skipped"
    return 0
  fi
  "$MEDHA" start --project "$PROJECT" "$slug" --vault "$VAULT" --no-baseline \
    --worktree "$wt" "unattended board loop, no human awake" >>"$LOG/$slug.log" 2>&1 || true

  rm -rf "$wt"
  # A tree a killed night left behind is still registered, and `worktree add` then refuses the path.
  git -C "$REPO" worktree prune 2>/dev/null || true
  if ! git -C "$REPO" worktree add -q -B "$br" "$wt" origin/main >>"$LOG/$slug.log" 2>&1; then
    say "$slug: no worktree"; return 1
  fi
  drive "$wt" "$brief" "$slug"
  rc=$?
  commits=$(git -C "$wt" log --oneline origin/main..HEAD 2>/dev/null | wc -l)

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
    # `medha pr` refuses a promise: the verified section carries the suite's own last lines.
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

  # The receipt is written before anything is deleted, and deleting is this loop's job alone.
  {
    printf 'task: %s\n' "$slug"
    printf 'verdict: %s\ndriver: %s\ncommits: %s\ncargo_rc: %s\nsuite_rc: %s\npr: %s\n' \
      "$verdict" "${DRIVER_USED:-none}" "$commits" "$cargo_rc" "$suite_rc" "$pr"
    printf 'seconds: %s\n' "$((ended - started))"
    tail -3 "$LOG/$slug.suite"
  } >"$LOG/$slug.receipt"
  say "$slug: $verdict commits=$commits cargo=$cargo_rc suite=$suite_rc pr=${pr:-none} $((ended - started))s"

  if [ "$verdict" != "driver-failed" ] && [ -z "$( git -C "$wt" status --porcelain )" ]; then
    git -C "$REPO" worktree remove --force "$wt" >>"$LOG/$slug.log" 2>&1 || true
  fi
  # The trees the board recorded (a task finished and reviewed elsewhere) are the binary's to reap.
  "$MEDHA" cleanup --project "$PROJECT" --vault "$VAULT" >>"$LOG/run.log" 2>&1 || true
  [ "$verdict" = "pull-request" ] || [ "$verdict" = "no-commit" ]
}

main() {
  preflight || { say "preflight failed, nothing started"; exit 3; }
  rm -f "$SKIP"
  # Somebody else may have merged a pull request while we slept: absorb it before choosing work.
  "$MEDHA" queue "$PROJECT" --vault "$VAULT" --accept-merged >>"$LOG/run.log" 2>&1 || true

  local deadline=$(( $(date +%s) + MAX_MINUTES * 60 )) taken=0 fails=0 slug
  while [ "$taken" -lt "$MAX_TASKS" ] && [ "$(date +%s)" -lt "$deadline" ]; do
    [ -f "$OUT/stop" ] && { say "stop file present, ending"; break; }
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
}

main "$@"
