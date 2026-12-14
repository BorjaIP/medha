#!/usr/bin/env bash
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
gate="$root/.github/scripts/owner-merge.sh"
flow="$root/.github/workflows/owner-merge.yml"
agent="$root/.github/workflows/pr-agent.yml"
fail=0

pass() { printf 'ok   %s\n' "$1"; }
bad()  { printf 'FAIL %s\n' "$1"; fail=$((fail + 1)); }

scope() {
  local lines="$1"; shift
  printf '%s\n' "$@" | CHANGED_LINES="$lines" MAX_CHANGED_LINES=2500 bash "$gate" 2>&1
}

holds() {
  local name="$1" want="$2" lines="$3"; shift 3
  local out rc
  out="$(scope "$lines" "$@")"; rc=$?
  if [ "$rc" = 1 ] && [[ $out == *"$want"* ]]; then pass "$name"; else bad "$name: rc=$rc out=$out"; fi
}

lets_go() {
  local name="$1" lines="$2"; shift 2
  local out rc
  out="$(scope "$lines" "$@")"; rc=$?
  if [ "$rc" = 0 ] && [ -z "$out" ]; then pass "$name"; else bad "$name: rc=$rc out=$out"; fi
}

holds "a workflow is the owner's" "sensitive path: .github/workflows/tests.yml" 10 \
  src/verbs/pr.rs .github/workflows/tests.yml
holds "the reviewer's settings are the owner's" "sensitive path: .pr_agent.toml" 3 .pr_agent.toml
holds "the reviewer's contract is the owner's" "sensitive path: docs/review-contract.md" 3 docs/review-contract.md
holds "the gate's own script is the owner's" "sensitive path: .github/scripts/owner-merge.sh" 3 \
  .github/scripts/owner-merge.sh
holds "CODEOWNERS is the owner's" "sensitive path: .github/CODEOWNERS" 1 .github/CODEOWNERS
holds "a manifest is the owner's" "sensitive path: Cargo.toml" 2 Cargo.toml
holds "a lock file is the owner's" "sensitive path: Cargo.lock" 2 Cargo.lock
holds "a nested manifest is matched by its name" "sensitive path: plugin/package.json" 2 plugin/package.json
holds "IaC is the owner's" "sensitive path: infra/main.tf" 2 infra/main.tf
holds "a migration is the owner's" "sensitive path: db/migrations/0001.sql" 2 db/migrations/0001.sql
holds "a Dockerfile is the owner's" "sensitive path: build/Dockerfile.ci" 2 build/Dockerfile.ci
holds "a diff over the reviewer's cap is the owner's" "2501 changed lines exceeds the cap 2500" 2501 src/lib.rs
lets_go "code, tests and docs merge unattended" 2500 src/verbs/pr.rs tests/run.sh docs/ci.md README.md
lets_go "a verb named migrate is not a migration" 40 src/verbs/migrate.rs tests/migrate-test.sh
lets_go "no files and no lines hold nothing" 0

out="$(printf 'src/lib.rs\n' | CHANGED_LINES=many MAX_CHANGED_LINES=2500 bash "$gate" 2>&1)"; rc=$?
[ "$rc" = 2 ] && pass "an unreadable line count is an error, not a pass" || bad "CHANGED_LINES=many gave rc=$rc out=$out"
out="$(printf 'src/lib.rs\n' | env -u MAX_CHANGED_LINES CHANGED_LINES=3 bash "$gate" 2>&1)"; rc=$?
[ "$rc" = 2 ] && pass "a missing cap is an error, not a pass" || bad "no MAX_CHANGED_LINES gave rc=$rc out=$out"

if [ -f "$flow" ]; then
  grep -qE '^  pull_request:' "$flow" \
    && pass "the gate starts on a public repository" || bad "owner-merge.yml is not on pull_request"
  grep -q 'pull_request_target' "$flow" && bad "owner-merge.yml uses pull_request_target, which a public repository blocks" \
    || pass "no trigger a public repository blocks by default"
  grep -qx '          owner=true' "$flow" && ! grep -qF 'exit "$rc"' "$flow" \
    && pass "a scope that cannot be read holds the merge instead of turning red" || bad "merge_scope can end red"
  others="$(grep -lE '^  owner_merge:' "$root"/.github/workflows/*.yml | grep -vxF "$flow")"
  [ -z "$others" ] && pass "only owner-merge.yml reports owner_merge" || bad "another workflow reports owner_merge: $others"
  grep -q 'ref: ${{ github.event.pull_request.base.sha }}' "$flow" \
    && pass "it checks out the base, never the pull request's code" || bad "owner-merge.yml checks out something other than the base sha"
  grep -qE 'head\.(sha|ref)' "$flow" && bad "owner-merge.yml names the pull request head" \
    || pass "the head is never fetched"
  grep -qE '^    environment: owner-merge$' "$flow" \
    && pass "owner_merge waits on the owner-merge environment" || bad "owner_merge has no environment: owner-merge"
  grep -qF "if: \${{ !cancelled() && (needs.merge_scope.result != 'success' || needs.merge_scope.outputs.owner == 'true') }}" "$flow" \
    && pass "a scope that fails holds the merge too" || bad "owner_merge does not run when merge_scope fails"
  cap="$(sed -nE 's/^ *MAX_CHANGED_LINES: "([0-9]+)"$/\1/p' "$flow")"
  reviewer="$(sed -nE 's/^ *PR_REVIEWER__MAX_CHANGED_LINES: "([0-9]+)"$/\1/p' "$agent")"
  [ -n "$cap" ] && [ "$cap" = "$reviewer" ] \
    && pass "the size cap is the reviewer's ($cap)" || bad "owner-merge cap '$cap' is not the reviewer's '$reviewer'"
else
  bad "$flow does not exist"
fi

grep -q 'select((.name | test("PR Agent|pr_agent") | not) and .status != "completed" and .status != "waiting")' "$agent" \
  && pass "the reviewer does not wait for a check only a person releases" || bad "pr-agent.yml waits for a waiting check"

if [ "$fail" -gt 0 ]; then echo "$fail check(s) failed"; exit 1; fi
echo "owner-merge-test.sh passes"
