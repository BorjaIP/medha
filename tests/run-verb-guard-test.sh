#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"

{ task backlog high t-hang ' budget::5m'; task backlog medium t-next ' budget::5m'; } | proj 5
rm -f "$HUNG"
(cd "$repo" && exec "$bin" run --project atlas --tasks 3 -- "${driver[@]}" > "$tmp/int.out" 2>&1) &
pid=$!
for _ in $(seq 100); do [ -e "$HUNG" ] && break; sleep 0.1; done
kill -INT "$pid"; wait "$pid"; rc=$?
[ "$rc" = 130 ]; check "an interrupt during the driver ends the run with exit 130" "$?"
grep -q "stop: interrupted" "${note%/*}"/notes/run-*.md; check "interruption writes a digest" "$?"
[ "$(status_of t-next)" = status::backlog ] && [ ! -e "$repo/.medha/wt/t-next" ] && [ "$(grep -c '^t-next|' "$LOG")" = 0 ]
check "an interrupt leaves every other task untouched" "$?"
case "$(status_of t-hang)" in
  status::blocked) grep -q 't-hang: .*blocked' "$tmp/int.out" && block t-hang | grep -q 'interrupted' ;;
  status::in-progress) grep -q 't-hang: .*still in-progress' "$tmp/int.out" && ! grep -q 't-hang: blocked' "$tmp/int.out" ;;
  *) false ;;
esac
check "the report names the real state of the interrupted task" "$?"
grep -Fq "$repo/.medha/wt/t-hang" "$tmp/int.out" && grep -Fq 'task/t-hang' "$tmp/int.out"
check "the interrupt report names the local worktree and branch left behind" "$?"

{ task backlog high t-race ' budget::5m'; } | proj 5
rm -f "$SHIM_HIT"
out="$(SHIM_START=t-race in_repo run --project atlas -- "${driver[@]}")"; rc=$?
[ -e "$SHIM_HIT" ] && [ "$(status_of t-race)" = status::in-progress ] && printf '%s\n' "$out" | grep -q 't-race: skipped'
check "a start that loses the race is a skip: the other writer's task is not blocked" "$?"
[ ! -e "$repo/.medha/wt/t-race" ] && ! git -C "$repo" rev-parse --verify -q refs/heads/task/t-race > /dev/null
check "a start that fails leaves no worktree and no branch of this run behind" "$?"
[ "$(grep -c '^t-race|' "$LOG")" = 0 ]; check "the driver never ran for a task another writer started" "$?"

{ task backlog high t-more ' budget::5m'; task backlog low t-held ''; } | proj 1
rm -f "$SHIM_HIT"
out="$(SHIM_FILL=t-held in_repo run --project atlas --tasks 2 -- "${driver[@]}")"; rc=$?
[ -e "$SHIM_HIT" ] && [ "$rc" = 22 ] && printf '%s\n' "$out" | grep -q 'stop: review-cap' && [ "$(status_of t-more)" = status::backlog ]
check "a review slot taken during the pick ends the run with review-cap, exit 22" "$?"
! grep -rqi 'override' "$note" "$MEDHA_VAULT"/medha/atlas/logs/ 2>/dev/null; check "the runner never passes --override-wip when no slot is free" "$?"
[ ! -e "$repo/.medha/wt/t-more" ] && ! git -C "$repo" rev-parse --verify -q refs/heads/task/t-more > /dev/null
check "no slot leaves no worktree and no branch behind" "$?"

for width in 1 2; do
  slug="paused-$width"
  task backlog high "$slug" ' budget::5m' | proj 5
  MEDHA_RUN="$slug" in_repo run --project atlas --parallel "$width" --quota limit --quota-total 1s -- 'echo limit; exit 1' > "$tmp/pause"
  [ "$?" = 24 ] && sed -i 's/ budget::5m//' "$note" &&
  in_repo run --project atlas --resume -- true > "$tmp/resumed"
  [ "$?" = 6 ] && [ "$(status_of "$slug")" = status::blocked ] && block "$slug" | grep -q 'no budget'
  check "resume blocks an in-progress task whose cap was removed (width $width)" "$?"
done

finish "all run guard checks passed"
