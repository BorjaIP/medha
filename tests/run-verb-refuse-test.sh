#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"

lease="$MEDHA_VAULT/medha/atlas/.medha/run.lock"
{ task backlog high t-preflight ' budget::5m'; } | proj 5
cp "$note" "$tmp/before"
out="$(MEDHA_BASELINE=false in_repo run --project atlas -- "${driver[@]}")"; rc=$?
[ "$rc" = 8 ] && printf '%s\n' "$out" | grep -Fxq "fail baseline green: 'false' exited 1"
check "run returns the preflight refusal and exit code" "$?"
cmp -s "$note" "$tmp/before" && [ ! -s "$LOG" ] && [ ! -e "$repo/.medha" ] && [ ! -e "$lease" ]
check "failed preflight leaves the ledger untouched and launches no task" "$?"

{ task backlog high t-hang ' budget::5m'; } | proj 5
rm -f "$HUNG"
(cd "$repo" && exec "$bin" run --project atlas -- "${driver[@]}" > "$tmp/a.out" 2>&1) &
pid=$!
for _ in $(seq 100); do [ -e "$HUNG" ] && break; sleep 0.1; done
out="$(in_repo run --project atlas -- "${driver[@]}")"; rc=$?
[ "$rc" = 6 ] && printf '%s\n' "$out" | grep -q "pid $pid"
check "a second run on the same project is refused with exit 6, naming the holder" "$?"
[ "$(status_of t-hang)" = status::in-progress ]; check "the refused run touched nothing" "$?"
kill -INT "$pid"; wait "$pid"
[ ! -e "$lease" ]; check "the lease is released when the run ends" "$?"

mkdir -p "$(dirname "$lease")"
printf 'pid 2147483646 · since 2026-01-01 00:00\n' > "$lease"
{ task backlog high t-lease ' budget::5m'; } | proj 5
out="$(in_repo run --project atlas -- "${driver[@]}")"; rc=$?
[ "$rc" = 0 ] && [ "$(status_of t-lease)" = status::review ] && [ ! -e "$lease" ]
check "a lease whose process is gone is stale and is taken over" "$?"

cp "$MEDHA_VAULT/medha/atlas/verify.md" "$tmp/verify.ok"
printf 'written-by: agent\ncommand: test -f done.txt\n' > "$MEDHA_VAULT/medha/atlas/verify.md"
{ task backlog high t-trust ' budget::5m'; task backlog high t-trust2 ' budget::5m'; } | proj 5
out="$(in_repo run --project atlas --tasks 2 -- "${driver[@]}")"; rc=$?
[ "$rc" = 6 ] && [ "$(status_of t-trust)" = status::backlog ] && [ ! -e "$repo/.medha/wt/t-trust" ] && [ "$(grep -c '^t-trust' "$LOG")" = 0 ]
check "an unapproved verify.md refuses the whole run before any task starts" "$?"
rm -f "$MEDHA_VAULT/medha/atlas/verify.md"
out="$(in_repo run --project atlas -- "${driver[@]}")"; rc=$?
[ "$rc" = 6 ] && [ "$(status_of t-trust)" = status::backlog ]; check "a missing verify.md refuses the run" "$?"
printf 'written-by: me\ncommand: sleep 3; test -f done.txt\n' > "$MEDHA_VAULT/medha/atlas/verify.md"
{ task backlog high t-slowbase ' budget::5m'; } | proj 5
: > "$GHLOG"
out="$(MEDHA_BASELINE_TIMEOUT=1 in_repo run --project atlas -- "${driver[@]}")"; rc=$?
[ "$(status_of t-slowbase)" = status::blocked ] && block t-slowbase | grep -qi 'baseline' && [ "$(grep -c '^t-slowbase|' "$LOG")" = 0 ] && ! grep -q '^pr create' "$GHLOG"
check "a skipped baseline blocks the task before the driver and opens no pull request" "$?"
cp "$tmp/verify.ok" "$MEDHA_VAULT/medha/atlas/verify.md"

{ task backlog high '../../evil' ' budget::5m'; } | proj 5
out="$(in_repo run --project atlas -- "${driver[@]}")"; rc=$?
[ ! -e "$repo/evil.md" ] && [ "$(grep -c 'evil' "$LOG")" = 0 ]
check "a slug that is not a task slug writes no brief and launches nothing" "$?"
printf '%s\n' "$out" | grep -q 'skipped'; check "a slug that is not a task slug is reported skipped" "$?"

{ task backlog high t-att ' budget::3a'; task backlog high t-calls ' budget::9c'; task backlog low t-plain ''; } | proj 5
out="$(in_repo run --project atlas --tasks 5 -- "${driver[@]}")"; rc=$?
printf '%s\n' "$out" | grep -q 't-att: skipped: no budget' && printf '%s\n' "$out" | grep -q 't-calls: skipped: no budget' && [ "$(grep -c '^t-att|\|^t-calls|' "$LOG")" = 0 ]
check "an attempts-only or calls-only budget is not a cap" "$?"
out="$(in_repo run --project atlas --tasks 5 --budget 3a -- "${driver[@]}")"; rc=$?
printf '%s\n' "$out" | grep -q 't-plain: skipped: no budget' && [ "$(grep -c '^t-plain|' "$LOG")" = 0 ]
check "a --budget with no wall or token cap does not cap a task" "$?"

finish "all run refusal checks passed"
