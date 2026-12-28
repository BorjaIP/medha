export MEDHA_QUOTA_SCALE=0.001
cat > "$tmp/meter-recovery" <<'DRIVER'
#!/usr/bin/env bash
if [[ "$1" == *-pause ]] && [ ! -e "$LOG.$1" ]; then
  touch "$LOG.$1"
  echo backoff
  exit 7
fi
echo '{"type":"assistant","message":{"id":"m1","usage":{"input_tokens":11},"content":[{"type":"tool_use","id":"t1","name":"Read"}]}}'
exec "${LOG%/*}/driver.sh" "$1"
DRIVER
chmod +x "$tmp/meter-recovery"
recover=(run --project atlas --resume -- "$tmp/meter-recovery" '{slug}')
pause=(run --project atlas --no-pr --quota backoff --quota-total 1s)
meter=(-- "$tmp/meter-recovery" '{slug}')
{
  for slug in r-one r-two r-three r-pause; do task backlog high "$slug" ' budget::5m'; done
} | proj 6
MEDHA_RUN=recovered in_repo "${pause[@]}" --tasks 4 "${meter[@]}" > "$tmp/paused"
[ "$?" = 24 ] && [ "$(grep -c 'status::review' "$note")" = 3 ]
check "three reviews precede the quota interruption" "$?"
digest="$dir/notes/run-recovered.md"
in_repo "${recover[@]}" && [ "$(grep -c '^| r-.* | review |' "$digest")" = 4 ] &&
  [ "$(grep -c '^- Review r-' "$digest")" = 4 ]
check "resume retains prior reviews in attempts and Needs you" "$?"
grep -Eq '^Spend: 44 tokens, [0-9]+s wall, 4 calls$' "$digest"
check "resume sums prior and current driver spend" "$?"

{
  task backlog high old-pause ' budget::5m'
  task backlog low new-pause ' budget::5m'
} | proj 6
for id in old new; do
  MEDHA_RUN="$id" in_repo "${pause[@]}" "${meter[@]}" > "$tmp/$id"
  [ "$?" = 24 ]
  check "$id journal paused" "$?"
done
mv "$repo/.medha/wt/new-pause" "$tmp/missing"
runs="$dir/.medha/runs"
cp "$runs/new.md" "$tmp/new.md"
in_repo "${recover[@]}" && [ "$(status_of old-pause)" = status::review ] &&
  cmp "$runs/new.md" "$tmp/new.md"
check "resume skips a newer dead journal with a missing worktree without claiming it" "$?"
cp "$note" "$tmp/project.md"
in_repo run --project atlas --abandon new && cmp "$note" "$tmp/project.md" &&
  grep -q '^\*\*Stop:\*\* .*abandoned' "$runs/new.md" &&
  in_repo run --project atlas --list-runs | grep -q '^new finished '
check "abandon finishes only the selected journal without editing tasks" "$?"
! in_repo run --project atlas --abandon new && ! in_repo run --project atlas --abandon missing
check "abandon refuses finished or unknown runs" "$?"
