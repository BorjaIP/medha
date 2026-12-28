#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"
unset MEDHA_HARNESS
dir="$(dirname "$note")"
printf 'written-by: me\ncommand: true\n' > "$dir/verify.md"
{
  task backlog high t-paused ' budget::5m mode::goal'
  echo '  **Acceptance:** Check the result'
  task backlog low t-ok ' budget::5m'
  task backlog high decide ' budget::5m' | sed 's/owner::agent/owner::me/'
} | proj 5
personal="$(block decide)"
before="$(done_rows)"

cat > "$dir/loop.md" <<'CONTRACT'
---
project: atlas
milestone: m2
round: 0
kpi: "echo 1 --direction up"
gates: [plan, review]
stop: grep -qx 2 done.txt
discovered: 1/1
budget:
  tokens: 400k
  wall: 3h
  calls: 400
  attempts: 99
stages:
  apply: {model: sonnet, tokens: 300k}
---
CONTRACT
cat > "$tmp/goal.sh" <<'DRIVER'
set -eu
n="$(sed -n 's/^Iteration: \([0-9]*\).*/\1/p' "$1")"
echo "$n" >> "$LOG"
echo '{"type":"result","usage":{"input_tokens":10},"total_cost_usd":2}'
if [ "$n" = 2 ] && [ "$(grep -cx 2 "$LOG")" = 1 ]; then
  echo 'rate limit' >&2
  exit 7
fi
echo "$n" > done.txt
git add done.txt && git commit -qm "feat: iteration $n"
DRIVER
cat >> "$XDG_CONFIG_HOME/medha/config.md" <<CONFIG
drivers:
  hermes:
    command: bash "$tmp/goal.sh" {brief}
    quota: rate limit
  codex:
    command: "$tmp/driver.sh" {slug}
CONFIG
cat > "$tmp/bin/gh" <<'GH'
#!/usr/bin/env bash
printf '%s\n' "$*" >> "$GHLOG"
case "$*" in
  "auth status --hostname github.com") exit 0 ;;
  "pr create "*"--head task/t-paused"*) echo https://github.com/o/r/pull/7 ;;
  "pr create "*"--head task/t-ok"*) echo https://github.com/o/r/pull/8 ;;
  "pr view 7 "*) cat "$GHLOG.7" ;;
  "pr view 8 "*) echo '{"state":"OPEN","mergeCommit":null}' ;;
  *) exit 1 ;;
esac
GH
echo '{"state":"OPEN","mergeCommit":null}' > "$GHLOG.7"

out="$(MEDHA_RUN=goal-one in_repo run --project atlas --goal t-paused --harness hermes --iterations 2 \
  --quota-wait 1m --quota-max-wait 2m --quota-total 1s)"; rc=$?
[ "$rc" = 24 ] && [[ "$out" == *'stop: quota'* ]] && [ "$(status_of t-paused)" = status::in-progress ] &&
  [ -d "$repo/.medha/wt/t-paused" ] && ! grep -q '^pr create' "$GHLOG"
check "goal quota pauses the checkout before publication (24)" "$?"
in_repo status --agents --json | python3 -c '
import json, sys
rows = json.load(sys.stdin)["agents"]
assert sorted((r["harness"], r["state"], r.get("stop")) for r in rows if r["project"] == "atlas") == [
    ("codex", "idle", None),
    ("hermes", "paused", "quota"),
]
'
check "agent status distinguishes the paused goal from the idle queue driver" "$?"

out="$(in_repo run --project atlas --resume)"; rc=$?
[ "$rc" = 19 ] && [ "$(paste -sd, "$LOG")" = 1,2,2 ] && [ "$(status_of t-paused)" = status::review ] &&
  block t-paused | grep -F '**Trace:**' | grep -Fq 'PR https://github.com/o/r/pull/7'
check "resume retries only the paused iteration and reaches the goal with PR 7 (19)" "$?"

out="$(MEDHA_RUN=queue-one in_repo run --project atlas --harness codex --tasks 1)"; rc=$?
[ "$rc" = 0 ] && [ "$(status_of t-ok)" = status::review ] &&
  block t-ok | grep -F '**Trace:**' | grep -Fq 'PR https://github.com/o/r/pull/8'
check "the queue publishes PR 8 for the lower priority agent task (0)" "$?"
[ "$(grep -c '^pr create' "$GHLOG")" = 2 ] && ! grep -Eq '^pr merge|^pr create .*--draft' "$GHLOG" &&
  [ "$(done_rows)" = "$before" ] && [[ "$personal" == *"owner::me status::backlog"* ]] &&
  [ "$(block decide)" = "$personal" ]
check "two non-draft PRs open without merging, closing tasks or changing personal work" "$?"

in_repo status --agents --json | python3 -c '
import json, sys
rows = [r for r in json.load(sys.stdin)["agents"] if r["project"] == "atlas"]
assert all(r["outcome"] == "review" for r in rows)
assert sorted((r["harness"], r["id"], r["mode"], r["slug"], r["state"]) for r in rows) == [
    ("codex", "queue-one", "tasks", "t-ok", "last"),
    ("hermes", "goal-one", "goal", "t-paused", "last"),
]
'
check "agent status pairs each harness with its completed run, loop and task" "$?"

git -C "$repo" merge -q --squash origin/task/t-paused &&
  git -C "$repo" commit -qm "feat: integrate goal" && git -C "$repo" push -q origin main
check "only the goal lands on the fixture origin" "$?"
printf '{"state":"MERGED","headRefOid":"%s","mergeCommit":{"oid":"%s"}}\n' \
  "$(git -C "$repo" rev-parse origin/task/t-paused)" "$(git -C "$repo" rev-parse origin/main)" > "$GHLOG.7"
out="$(in_repo queue atlas --accept-merged --dry-run)"; rc=$?
[ "$rc" = 0 ] && grep -Fq 't-paused · PR #7' <<< "$out" && ! grep -q t-ok <<< "$out" &&
  [ "$(done_rows)" = "$before" ]
check "preview offers only the merged goal without accepting it" "$?"
out="$(in_repo queue atlas --accept-merged --yes --lesson 'Verify the goal against the squash commit.')"; rc=$?
[ "$rc" = 0 ] && block t-paused | grep -q '^- \[x\].*status::done' &&
  [ "$(status_of t-ok)" = status::review ] && [ "$(block decide)" = "$personal" ]
check "only the goal is accepted, the queue task stays in review and personal work is untouched" "$?"
finish "all factory scenario checks passed"
