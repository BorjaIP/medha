#!/usr/bin/env bash
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

export MEDHA_BIN="${MEDHA_BIN:-$root/target/release/medha}"
if [ ! -f "$MEDHA_BIN" ] || [ ! -x "$MEDHA_BIN" ]; then
  echo "no medha binary at $MEDHA_BIN: run cargo build --release" >&2; exit 1
fi
export MEDHA_SCRIPTS="$root/tests/shims"

lint="$MEDHA_SCRIPTS/medha-lint.sh"
fx="$root/tests/fixtures"
fail=0

pass() { printf 'ok   %s\n' "$1"; }
bad()  { printf 'FAIL %s\n' "$1"; fail=$((fail + 1)); }

suite() {
  local name="$1"; shift
  local out
  if out="$("$@" 2>&1)"; then
    pass "$name passes"
  else
    bad "$name failed"
    local lines
    lines="$(printf '%s\n' "$out" | wc -l)"
    if [ "$lines" -le 40 ]; then
      printf '%s\n' "$out" | sed 's/^/     | /'
    else
      printf '%s\n' "$out" | head -10 | sed 's/^/     | /'
      printf '     | ... %d lines elided ...\n' "$((lines - 30))"
      printf '%s\n' "$out" | tail -20 | sed 's/^/     | /'
    fi
  fi
}

if out="$(MDN_NOW="2026-10-10 15:00" bash "$lint" "$fx/valid.md" 2>&1)" && [ -z "$out" ]; then
  pass "valid.md passes"
else
  bad "valid.md should pass; got: $out"
fi

cases=(
  'invalid-no-frontmatter.md|missing frontmatter'
  'invalid-old-state.md|retired state "planning"'
  'invalid-missing-field.md|missing field "slug"'
  'invalid-bad-slug.md|not kebab-case'
  'invalid-duplicate-slug.md|duplicate slug "same-slug"'
  'invalid-checkbox.md|checkbox must be [x]'
  'invalid-no-run.md|requires **Run:**'
  'invalid-no-trace.md|requires **Trace:**'
  'invalid-bad-value.md|invalid owner "robot"'
  'invalid-bad-value.md|invalid priority "urgent"'
  'invalid-bad-model.md|model:: cannot read "turbo"'
)
for c in "${cases[@]}"; do
  file="${c%%|*}"; msg="${c#*|}"
  if out="$(bash "$lint" "$fx/$file" 2>&1)"; then
    bad "$file should fail but exited 0"
  elif printf '%s\n' "$out" | grep -qE "^[^:]+:[0-9]+: .*$(printf '%s' "$msg" | sed 's/[][\*.^$]/\\&/g')"; then
    pass "$file -> $msg"
  else
    bad "$file: expected '$msg' with file:line prefix; got: $out"
  fi
done

if out="$(MDN_NOW="2026-10-10 16:00" bash "$lint" "$fx/valid-run.md" 2>&1)" && [ -z "$out" ]; then
  pass "valid-run.md passes"
else
  bad "valid-run.md should pass; got: $out"
fi

out="$(bash "$lint" "$fx/warn-long-description.md" 2>&1)"; rc=$?
if [ "$rc" -eq 0 ] \
  && printf '%s\n' "$out" | grep -qE '^[^:]+:[0-9]+: warning: description is [0-9]+ chars \(over 600\)' \
  && [ "$(printf '%s\n' "$out" | grep -c 'warning:')" -eq 2 ]; then
  pass "warn-long-description.md warns and exits 0"
else
  bad "warn-long-description.md: expected 2 warnings and exit 0; rc=$rc out=$out"
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

out="$(bash "$MEDHA_SCRIPTS/medha-init.sh" "$tmp/proj" 2>&1)"; rc=$?
if [ "$rc" -eq 0 ] && [ -d "$tmp/proj/notes" ]; then
  pass "medha-init.sh creates the project folder with notes/"
else
  bad "medha-init.sh: expected $tmp/proj/notes; rc=$rc out=$out"
fi
out="$(bash "$MEDHA_SCRIPTS/medha-init.sh" "$tmp/proj" 2>&1)"; rc=$?
if [ "$rc" -eq 0 ] && [ -d "$tmp/proj/notes" ]; then
  pass "medha-init.sh is idempotent"
else
  bad "medha-init.sh second run: rc=$rc out=$out"
fi

out="$(bash "$lint" "$fx/no-notes/project.md" 2>&1)"; rc=$?
if [ "$rc" -eq 0 ] \
  && printf '%s\n' "$out" | grep -qE '^[^:]+/project\.md:0: warning: project folder has no notes/ \(one note per subject' \
  && [ "$(printf '%s\n' "$out" | grep -c 'warning:')" -eq 1 ]; then
  pass "no-notes/project.md warns about notes/ and exits 0"
else
  bad "no-notes/project.md: expected one notes/ warning and exit 0; rc=$rc out=$out"
fi

out="$(bash "$lint" "$fx/with-notes/project.md" 2>&1)"; rc=$?
if [ "$rc" -eq 0 ] && [ -z "$out" ]; then
  pass "with-notes/project.md passes silently"
else
  bad "with-notes/project.md: expected exit 0 and no output; rc=$rc out=$out"
fi

out="$(bash "$lint" "$fx/invalid-angle.md" 2>&1)"; rc=$?
if [ "$rc" -ne 0 ] \
  && printf '%s\n' "$out" | grep -qE '^[^:]+:13: error: bare <tag> outside backticks .*wrap it in backticks'; then
  pass "invalid-angle.md -> bare <tag> outside backticks"
else
  bad "invalid-angle.md: expected a line-13 'bare <tag>' error and non-zero exit; rc=$rc out=$out"
fi
if out="$(bash "$lint" "$fx/valid-angle.md" 2>&1)" && [ -z "$out" ]; then
  pass "valid-angle.md passes (backticks, fence, frontmatter, autolinks)"
else
  bad "valid-angle.md should pass; got: $out"
fi

flow="$root/assets/flow.svg"
if [ ! -f "$flow" ]; then
  bad "assets/flow.svg is missing"
elif ! python3 -c 'import sys, xml.etree.ElementTree as ET; ET.parse(sys.argv[1])' "$flow" 2>/dev/null; then
  bad "assets/flow.svg is not valid XML"
else
  size=$(wc -c < "$flow")
  if [ "$size" -ge 20480 ]; then
    bad "assets/flow.svg is $size bytes, over the 20 KB limit"
  elif ! grep -q 'assets/flow.svg' "$root/README.md"; then
    bad "README.md does not embed assets/flow.svg"
  else
    pass "assets/flow.svg parses as XML, is $size bytes and is embedded in README.md"
  fi
fi

integ="$root/docs/harnesses.md"
if [ ! -f "$integ" ]; then
  bad "docs/harnesses.md is missing"
else
  absent=""
  for agent in "Claude Code" Codex Hermes OpenClaw; do
    grep -qE "^\| \*\*$agent\*\*" "$integ" || absent="$absent $agent"
  done
  if [ -n "$absent" ]; then
    bad "docs/harnesses.md has no agent row for:$absent"
  elif ! grep -q 'docs/harnesses.md' "$root/README.md"; then
    bad "README.md does not link docs/harnesses.md"
  else
    pass "docs/harnesses.md has the four agent rows and is linked from README.md"
  fi
fi

suite "trace-test.sh" bash "$root/tests/trace-test.sh"

suite "index-test.sh" bash "$root/tests/index-test.sh"

suite "log-test.sh" bash "$root/tests/log-test.sh"

suite "vault-scope-test.sh" bash "$root/tests/vault-scope-test.sh"
suite "start-test.sh" bash "$root/tests/start-test.sh"
suite "add-discovered-test.sh" bash "$root/tests/add-discovered-test.sh"
suite "discovered-limits-test.sh" bash "$root/tests/discovered-limits-test.sh"
suite "run-verb-test.sh" bash "$root/tests/run-verb-test.sh"
suite "run-driver-deadline-test.sh" bash "$root/tests/run-driver-deadline-test.sh"
suite "run-select-edges-test.sh" bash "$root/tests/run-select-edges-test.sh"
suite "run-commit-test.sh" bash "$root/tests/run-commit-test.sh"
suite "run-verb-ci-test.sh" bash "$root/tests/run-verb-ci-test.sh"
suite "run-round-test.sh" bash "$root/tests/run-round-test.sh"
suite "run-verb-merge-test.sh" bash "$root/tests/run-verb-merge-test.sh"
suite "run-verb-goal-test.sh" bash "$root/tests/run-verb-goal-test.sh"
suite "run-verb-parallel-test.sh" bash "$root/tests/run-verb-parallel-test.sh"
suite "run-verb-digest-test.sh" bash "$root/tests/run-verb-digest-test.sh"
suite "run-refusal-digest-test.sh" bash "$root/tests/run-refusal-digest-test.sh"
suite "run-verb-drivers-test.sh" bash "$root/tests/run-verb-drivers-test.sh"
suite "run-verb-fallback-test.sh" bash "$root/tests/run-verb-fallback-test.sh"
suite "run-verb-quota-test.sh" bash "$root/tests/run-verb-quota-test.sh"
suite "run-verb-preset-test.sh" bash "$root/tests/run-verb-preset-test.sh"
suite "run-verb-guard-test.sh" bash "$root/tests/run-verb-guard-test.sh"
suite "run-verb-refuse-test.sh" bash "$root/tests/run-verb-refuse-test.sh"
suite "run-preflight-gh-test.sh" bash "$root/tests/run-preflight-gh-test.sh"
suite "run-verb-ship-test.sh" bash "$root/tests/run-verb-ship-test.sh"
suite "run-verb-factory-test.sh" bash "$root/tests/run-verb-factory-test.sh"
suite "run-verb-resume-test.sh" bash "$root/tests/run-verb-resume-test.sh"
suite "lock-test.sh" bash "$root/tests/lock-test.sh"
suite "verify-test.sh" bash "$root/tests/verify-test.sh"
suite "verify-checks-test.sh" bash "$root/tests/verify-checks-test.sh"
suite "verify-receipt-test.sh" bash "$root/tests/verify-receipt-test.sh"
suite "budget-test.sh" bash "$root/tests/budget-test.sh"
suite "budget-usd-test.sh" bash "$root/tests/budget-usd-test.sh"
suite "baseline-test.sh" bash "$root/tests/baseline-test.sh"
suite "task-checks-test.sh" bash "$root/tests/task-checks-test.sh"
suite "approval-test.sh" bash "$root/tests/approval-test.sh"
suite "propose-test.sh" bash "$root/tests/propose-test.sh"
suite "review-test.sh" bash "$root/tests/review-test.sh"
suite "review-digest-test.sh" bash "$root/tests/review-digest-test.sh"
suite "audit-test.sh" bash "$root/tests/audit-test.sh"
suite "nightly-test.sh" bash "$root/tests/nightly-test.sh"
suite "smoke-gate-test.sh" bash "$root/tests/smoke-gate-test.sh"
suite "status-check-test.sh" bash "$root/tests/status-check-test.sh"

suite "migrate-test.sh" bash "$root/tests/migrate-test.sh"
suite "dependencies-test.sh" bash "$root/tests/dependencies-test.sh"
suite "lint-acceptance-test.sh" bash "$root/tests/lint-acceptance-test.sh"

loop_out="$(bash "$root/tests/loop-test.sh" 2>&1)"; rc=$?
printf '%s\n' "$loop_out" | grep '^ok   '
if [ "$rc" -ne 0 ]; then
  bad "loop-test.sh failed"
  printf '%s\n' "$loop_out" | grep -v '^ok   ' | sed 's/^/     | /'
fi

suite "loop-budget-test.sh" bash "$root/tests/loop-budget-test.sh"

suite "skills-test.sh" bash "$root/tests/skills-test.sh"
suite "skill-desc-test.sh" bash "$root/tests/skill-desc-test.sh"
suite "skills-check-test.sh" bash "$root/tests/skills-check-test.sh"
suite "gate-test.sh" bash "$root/tests/gate-test.sh"

suite "pr-template-test.sh" bash "$root/tests/pr-template-test.sh"
suite "owner-merge-test.sh" bash "$root/tests/owner-merge-test.sh"

suite "plugin-test.js" node "$root/tests/plugin-test.js"
suite "plugin-board-test.js" node "$root/tests/plugin-board-test.js"
suite "plugin-vault-test.js" node "$root/tests/plugin-vault-test.js"
for plugin_test in "$root"/plugin/tests/*.js; do
  [ "$(basename "$plugin_test")" = fake.js ] || suite "plugin $(basename "$plugin_test")" node "$plugin_test"
done
suite "plugin bundle" cargo run --quiet --manifest-path "$root/Cargo.toml" \
  --features xtask --bin xtask -- plugin bundle --check --root "$root"
suite "vault-e2e.js" node "$root/tests/vault-e2e.js"
suite "blind-spot-test.sh" bash "$root/tests/blind-spot-test.sh"
suite "loop-boundary-test.sh" bash "$root/tests/loop-boundary-test.sh"
suite "pins-test.sh" bash "$root/tests/pins-test.sh"
suite "xtask check-repo" cargo run --quiet --manifest-path "$root/Cargo.toml" \
  --features xtask --bin xtask -- check-repo --root "$root"
suite "guardrail-map-test.sh" bash "$root/tests/guardrail-map-test.sh"
suite "night-due-test.sh" bash "$root/tests/night-due-test.sh"
suite "lesson-test.sh" bash "$root/tests/lesson-test.sh"

suite "byte-stability-test.sh" bash "$root/tests/byte-stability-test.sh"
suite "preflight-test.sh" bash "$root/tests/preflight-test.sh"
suite "hidden-acceptance-test.sh" bash "$root/tests/hidden-acceptance-test.sh"
suite "install-bin-test.sh" bash "$root/tests/install-bin-test.sh"

suite "plugin-manifest-test.sh" bash "$root/tests/plugin-manifest-test.sh"
suite "docs-truth-test.sh" bash "$root/tests/docs-truth-test.sh"

het_version="$(python3 -c 'import json;print(json.load(open("'"$root"'/hermes/plugin.json"))["version"])')"
app_version="$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' manifest.json)"
plug_version="$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' plugin/manifest.json)"
plug_claude="$(python3 -c 'import json;print(json.load(open("'"$root"'/.claude-plugin/plugin.json"))["version"])')"
plug_codex="$(python3 -c 'import json;print(json.load(open("'"$root"'/plugin.json"))["version"])')"
if [ "$het_version" = "$app_version" ] && [ "$app_version" = "$plug_version" ] \
   && [ "$app_version" = "$plug_claude" ] && [ "$app_version" = "$plug_codex" ]; then
  pass "the five manifests agree on the version ($app_version)"
else
  bad "version drift: hermes=$het_version app=$app_version obsidian=$plug_version claude=$plug_claude codex=$plug_codex"
fi
if grep -q "\"$app_version\"" versions.json; then
  pass "versions.json has an entry for $app_version"
else
  bad "versions.json has no entry for $app_version (Obsidian cannot install it)"
fi


if [ "$fail" -eq 0 ]; then echo "all tests passed"; else echo "$fail test(s) failed"; exit 1; fi