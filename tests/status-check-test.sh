#!/usr/bin/env bash
# `medha status --check` writes what the board cannot read: stale claims and the PR of a review.
# Usage: bash tests/status-check-test.sh
set -u
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
medha="${MEDHA_BIN:-$root/target/release/medha}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

export HOME="$tmp" XDG_CONFIG_HOME="$tmp/config" MDN_NOW="2026-12-11 04:10" TZ=UTC
vault="$tmp/vault"; cache="$vault/medha/.board.json"
mkdir -p "$XDG_CONFIG_HOME/medha" "$vault/medha/demo/notes" "$vault/medha/local/notes" "$tmp/bin" "$tmp/empty" "$tmp/checkout"
git init -q "$tmp/checkout"
echo "vault: $vault" > "$XDG_CONFIG_HOME/medha/config.md"

cat > "$vault/medha/demo/project.md" <<'MD'
---
project: demo
status: active
repo: acme/demo
---
# Demo

## Tasks

- [ ] #task owner::agent status::in-progress priority::high type::feature slug::dead-claim
  **Title:** Dead claim
  **Run:** started 2026-12-10 01:46 · repo /r · branch main

- [ ] #task owner::agent status::in-progress priority::high type::feature slug::fresh-claim
  **Title:** Fresh claim
  **Run:** started 2026-12-10 16:10 · repo /r · branch main

- [ ] #task owner::agent status::review priority::high type::feature slug::in-review
  **Title:** In review
  **Run:** started 2026-12-10 01:00 · ended 2026-12-10 02:00 · outcome passed
  **Trace:** commits a1b2c3d · PR #12

- [ ] #task owner::agent status::review priority::high type::feature slug::merged-review
  **Title:** Merged
  **Trace:** #13 docs

- [ ] #task owner::agent status::review priority::high type::feature slug::split-trace
  **Title:** A blank line above the Trace

  **Trace:** #12 feat/split
- [ ] #task owner::agent status::review priority::high type::feature slug::lost-pr
  **Title:** Lost PR
  **Trace:** PR #99

- [ ] #task owner::agent status::review priority::high type::feature slug::no-pr
  **Title:** No PR
  **Trace:** commits a1b2c3d

- [x] #task owner::agent status::done priority::high type::feature slug::closed
  **Title:** Closed with an open Run
  **Run:** started 2026-12-01 01:00 · outcome passed
  **Trace:** PR #12
MD
sed -e 's/project: demo/project: local/' -e "s|repo: acme/demo|repo: $tmp/checkout|" "$vault/medha/demo/project.md" > "$vault/medha/local/project.md"

# The reply is padded past the 64 KB pipe buffer, as a repository with 150 PRs is.
cat > "$tmp/bin/gh" <<SH
#!/usr/bin/env bash
echo "\$PWD \$*" >> "$tmp/calls"
printf '%100000s' ''
cat <<'JSON'
[{"number":12,"state":"OPEN","isDraft":true,"mergeable":"MERGEABLE","statusCheckRollup":[
  {"workflowName":"w","name":"suite","startedAt":"2026-12-10T02:00:00Z","conclusion":"FAILURE"},
  {"workflowName":"w","name":"template","startedAt":"2026-12-10T02:00:00Z","conclusion":"FAILURE"},
  {"workflowName":"w","name":"template","startedAt":"2026-12-10T03:00:00Z","conclusion":"SUCCESS"}]},
 {"number":13,"state":"MERGED","isDraft":false,"mergeable":"UNKNOWN","statusCheckRollup":[]}]
JSON
SH
chmod +x "$tmp/bin/gh"
export PATH="$tmp/bin:$PATH"

# entry <project> <slug>: the cached facts of one task, keys sorted.
entry() {
  python3 -c 'import json,sys
print(json.dumps(json.load(open(sys.argv[1]))["projects"][sys.argv[2]]["tasks"].get(sys.argv[3]), sort_keys=True))' "$cache" "$1" "$2"
}
expect() { # expect <label> <project> <slug> <json>
  local got; got="$(entry "$2" "$3")"
  [ "$got" = "$4" ] && ok "$1" || bad "$1: got $got"
}

"$medha" status > /dev/null; rc=$?
[ "$rc" = 0 ] && [ ! -e "$cache" ] && [ ! -e "$tmp/calls" ] \
  && ok "without --check nothing is written and gh is not called" || bad "a plain status wrote or called gh (rc=$rc)"
"$medha" status --stale-after 5 > /dev/null 2>&1; rc=$?
[ "$rc" = 2 ] && ok "--stale-after without --check is a usage error" || bad "--stale-after alone gave $rc"

cp "$vault/medha/demo/project.md" "$tmp/before.md"
"$medha" status --check > /dev/null; rc=$?
[ "$rc" = 0 ] || bad "status --check gave $rc"
expect "a run open for 26h is stale" demo dead-claim '{"claim_hours": 26.4, "pr": null, "stale": true}'
expect "a run open for exactly the threshold is not" demo fresh-claim '{"claim_hours": 12.0, "pr": null, "stale": false}'
expect "a review carries its PR, counting only the latest run of a check" demo in-review \
  '{"claim_hours": null, "pr": {"draft": true, "failing": 1, "number": 12, "state": "OPEN"}, "stale": false}'
expect "a merged PR says so" demo merged-review \
  '{"claim_hours": null, "pr": {"draft": false, "failing": 0, "number": 13, "state": "MERGED"}, "stale": false}'
expect "a Trace after a blank line is still the task's" demo split-trace \
  '{"claim_hours": null, "pr": {"draft": true, "failing": 1, "number": 12, "state": "OPEN"}, "stale": false}'
expect "a PR gh does not list has a reason" demo lost-pr '{"claim_hours": null, "pr": null, "reason": "PR #99 not found", "stale": false}'
expect "a review without a PR has a reason" demo no-pr '{"claim_hours": null, "pr": null, "reason": "no PR in trace", "stale": false}'
expect "a done task claims nothing" demo closed null
expect "a project whose repo: is a path asks from that checkout" local merged-review \
  '{"claim_hours": null, "pr": {"draft": false, "failing": 0, "number": 13, "state": "MERGED"}, "stale": false}'
grep -q '"generated": "2026-12-11T04:10:00.000Z"' "$cache" && ok "generated is the clock in UTC" || bad "generated: $(grep generated "$cache")"
list="pr list --state all --limit 1000 --json number,state,isDraft,mergeable,statusCheckRollup"
[ "$(cat "$tmp/calls")" = "$(printf '%s\n' "$PWD $list --repo acme/demo" "$tmp/checkout $list")" ] \
  && ok "one gh call per project: --repo for owner/name, the checkout and no --repo for a path" || bad "gh calls: $(cat "$tmp/calls")"
cmp -s "$tmp/before.md" "$vault/medha/demo/project.md" && ok "project.md is untouched" || bad "project.md changed"
[ "$(cd "$vault/medha" && ls -A)" = "$(printf '.board.json\ndemo\nlocal')" ] && ok "one file is written" || bad "extra files: $(ls -A "$vault/medha")"

"$medha" status --check --stale-after 48 > /dev/null
expect "--stale-after moves the threshold" demo dead-claim '{"claim_hours": 26.4, "pr": null, "stale": false}'

down='{"claim_hours": null, "pr": null, "reason": "gh unavailable", "stale": false}'
printf '#!/bin/sh\nexit 1\n' > "$tmp/bin/gh"
"$medha" status --check > /dev/null; rc=$?
[ "$rc" = 0 ] && ok "a failing gh is not fatal" || bad "a failing gh gave $rc"
expect "a failing gh is a reason" demo in-review "$down"
(PATH="$tmp/empty"; "$medha" status --check > /dev/null); rc=$?
[ "$rc" = 0 ] && ok "a missing gh is not fatal" || bad "a missing gh gave $rc"
expect "a missing gh is a reason" demo in-review "$down"

if [ "$fails" -gt 0 ]; then echo "$fails check(s) failed"; exit 1; fi
echo "status-check-test.sh passes"
