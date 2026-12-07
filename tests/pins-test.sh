#!/usr/bin/env bash
# Every action is pinned to a commit SHA with its version in a comment.
set -u
cd "$(dirname "$0")/.." || exit 1

fail=0
bad() { echo "FAIL: $1"; fail=1; }

pinned='uses: .*@[0-9a-f]{40} # v[0-9]+\.[0-9]+\.[0-9]+'
seen=0
while IFS= read -r line; do
  seen=$((seen + 1))
  [[ $line =~ $pinned ]] || bad "not pinned: $line"
done < <(grep -E '^[[:space:]]*(- )?uses:' .github/workflows/*.yml)
[ "$seen" -gt 0 ] || bad "no uses: lines found"

workflow=.github/workflows/scorecard.yml
if [ -f "$workflow" ]; then
  grep -qE '^  schedule:' "$workflow" || bad "scorecard has no schedule trigger"
  grep -qE '^  pull_request:' "$workflow" || bad "scorecard has no pull_request trigger"
else
  bad "$workflow does not exist"
fi

[ "$fail" -eq 0 ] && echo "pins: $seen actions pinned"
exit "$fail"
