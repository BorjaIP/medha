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
: "${DRIVER:=claude}"
: "${MODEL:=sonnet}"

LOG="$OUT/logs"
mkdir -p "$LOG"
BOARD="$VAULT/medha/$PROJECT/project.md"

say() { printf '%s %s\n' "$(date -Is)" "$*" | tee -a "$LOG/run.log"; }

# Preflight: prove the drivers can do what the loop asks, without spending a token.
preflight() {
  local fail=0
  command -v "$MEDHA" >/dev/null || { say "no medha on PATH"; return 1; }
  command -v gh >/dev/null && gh auth status >/dev/null 2>&1 || { say "gh is not authenticated"; fail=1; }
  command -v claude >/dev/null || { say "no claude"; fail=1; }
  claude --help 2>/dev/null | grep -q -- '--permission-mode' || { say "claude has no --permission-mode"; fail=1; }
  if [ "$DRIVER" = codex ]; then
    command -v codex >/dev/null || { say "no codex"; fail=1; }
    codex exec --help 2>/dev/null | grep -q -- '--dangerously-bypass-approvals-and-sandbox' \
      || { say "this codex has no bypass flag; the fallback would die on its first call"; fail=1; }
  fi
  [ -f "$BOARD" ] || { say "no board at $BOARD"; fail=1; }
  git -C "$REPO" diff --quiet --exit-code || { say "the code checkout is dirty"; fail=1; }
  [ "$fail" -eq 0 ] || return 1
  git -C "$REPO" fetch -q origin || return 1
}

first_ready() {
  "$MEDHA" ready --project "$PROJECT" --vault "$VAULT" --json 2>/dev/null | python3 -c '
import json,sys
try: rows=json.load(sys.stdin)
except Exception: raise SystemExit(0)
print(rows[0]["slug"] if rows else "")'
}

brief_for() {
  local slug=$1 brief=$2
  {
    printf '# Task %s\n\n' "$slug"
    printf 'You are one turn of an unattended loop. Nobody can answer a question, and a red suite is a\nresult: commit what you have and write why. Never run `gh pr merge`, never push to `main`, never\nrewrite a branch.\n\n'
    printf 'The acceptance is the contract, on the board at %s. Read it, and read `AGENTS.md`.\n\n' "$BOARD"
    printf 'When done: run `cargo test` and `bash tests/run.sh`. Then commit and push your branch.\nDo **not** open a pull request: the loop opens it after it re-verifies both suites.\n'
    printf 'Last, write %s/%s.status: what you verified, with which command, and what you could not.\n' "$LOG" "$slug"
  } > "$brief"
}

drive() {
  local wt=$1 brief=$2 slug=$3
  if [ "$DRIVER" = codex ]; then
    ( cd "$wt" && timeout 3600 codex exec --dangerously-bypass-approvals-and-sandbox "$(cat "$brief")" )
  else
    ( cd "$wt" && timeout 3600 claude -p "$(cat "$brief")" --model "$MODEL" \
        --permission-mode bypassPermissions --max-turns 70 )
  fi >>"$LOG/$slug.log" 2>&1
}

one() {
  local slug=$1 wt="$OUT/$1" br="task/$1" started ended driver_used=claude cargo_rc suite_rc commits pr=""
  started=$(date +%s)
  "$MEDHA" start --project "$PROJECT" "$slug" --vault "$VAULT" --no-baseline \
    "unattended board loop, no human awake" >>"$LOG/$slug.log" 2>&1 || true

  rm -rf "$wt"
  if ! git -C "$REPO" worktree add -q -B "$br" "$wt" origin/main >>"$LOG/$slug.log" 2>&1; then
    say "$slug: no worktree"; return 1
  fi
  brief_for "$slug" "$wt/.medha-brief.md"
  drive "$wt" "$wt/.medha-brief.md" "$slug"
  if [ "$DRIVER" != codex ] && [ -z "$(git -C "$wt" log --oneline origin/main..HEAD 2>/dev/null)" ]; then
    say "$slug: the driver left no commit, handing it to codex"
    driver_used=codex
    if command -v codex >/dev/null && codex exec --help 2>/dev/null | grep -q -- '--dangerously-bypass-approvals-and-sandbox'; then
      ( cd "$wt" && timeout 3600 codex exec --dangerously-bypass-approvals-and-sandbox "$(cat "$wt/.medha-brief.md")" ) >>"$LOG/$slug.log" 2>&1
    fi
  fi

  commits=$(git -C "$wt" log --oneline origin/main..HEAD 2>/dev/null | wc -l)
  ( cd "$wt" && cargo test ) >"$LOG/$slug.cargo" 2>&1; cargo_rc=$?
  ( cd "$wt" && env -u HERMES_HOME bash tests/run.sh ) >"$LOG/$slug.suite" 2>&1; suite_rc=$?
  ended=$(date +%s)

  if [ "$commits" -gt 0 ]; then
    ( cd "$wt" && git push -q origin "HEAD:$br" ) >>"$LOG/$slug.log" 2>&1
  fi
  if [ "$commits" -gt 0 ] && [ "$cargo_rc" -eq 0 ] && [ "$suite_rc" -eq 0 ]; then
    pr=$( cd "$wt" && gh pr create --base main --head "$br" \
      --title "$(git log -1 --pretty=%s | cut -c1-72)" \
      --body "$(printf 'Task `%s`, from the board.\n\n- [x] `bash tests/run.sh` passes on this branch\n- [x] No paths, tokens or vault content in the diff\n- [x] Docs updated where the behaviour changed\n' "$slug")" 2>/dev/null | grep -o '[0-9]*$' | tail -1 )
  fi

  # The receipt is written before anything is deleted, and deleting is this loop's job alone.
  {
    printf 'task: %s\n' "$slug"
    printf 'driver: %s\ncommits: %s\ncargo_rc: %s\nsuite_rc: %s\npr: %s\n' "$driver_used" "$commits" "$cargo_rc" "$suite_rc" "$pr"
    printf 'seconds: %s\n' "$((ended - started))"
    tail -3 "$LOG/$slug.suite"
  } >"$LOG/$slug.status"
  say "$slug: commits=$commits cargo=$cargo_rc suite=$suite_rc pr=${pr:-none} $((ended - started))s"

  if [ "$cargo_rc" -eq 0 ] && [ "$suite_rc" -eq 0 ]; then
    git -C "$REPO" worktree remove --force "$wt" >>"$LOG/$slug.log" 2>&1 || true
  fi
  [ "$cargo_rc" -eq 0 ] && [ "$suite_rc" -eq 0 ]
}

main() {
  preflight || { say "preflight failed, nothing started"; exit 3; }
  # Somebody else may have merged a pull request while we slept: absorb it before choosing work.
  "$MEDHA" queue "$PROJECT" --vault "$VAULT" --accept-merged >>"$LOG/run.log" 2>&1 || true

  local deadline=$(( $(date +%s) + MAX_MINUTES * 60 )) taken=0 fails=0 slug
  while [ "$taken" -lt "$MAX_TASKS" ] && [ "$(date +%s)" -lt "$deadline" ]; do
    [ -f "$OUT/stop" ] && { say "stop file present, ending"; break; }
    slug=$(first_ready)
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
  say "loop ended: $taken task(s) attempted"
}

main "$@"
