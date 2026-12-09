#!/usr/bin/env bash
# Runs medha-lint.sh against the fixtures, medha-init.sh against a temp folder
# and asserts the expected outcome.
# Usage: bash tests/run.sh
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# One switch decides which implementation every test runs against. `legacy` (the default)
# is today's bash scripts; `rust` is the `medha` binary reached through tests/shims/, which
# forward each verb with the argument order the scripts took. The tests never know which.
case "${MEDHA_IMPL:-legacy}" in
  legacy)
    MEDHA_SCRIPTS="$root/scripts"
    ;;
  rust)
    if [ -z "${MEDHA_BIN:-}" ]; then
      echo "MEDHA_IMPL=rust needs MEDHA_BIN set to the medha binary" >&2; exit 1
    elif [ ! -f "$MEDHA_BIN" ] || [ ! -x "$MEDHA_BIN" ]; then
      echo "MEDHA_IMPL=rust: MEDHA_BIN is missing or not executable: $MEDHA_BIN" >&2; exit 1
    fi
    MEDHA_SCRIPTS="$root/tests/shims"
    export MEDHA_BIN
    ;;
  *)
    echo "MEDHA_IMPL must be legacy or rust, got: ${MEDHA_IMPL}" >&2; exit 1
    ;;
esac
export MEDHA_SCRIPTS

lint="$MEDHA_SCRIPTS/medha-lint.sh"
fx="$root/tests/fixtures"
fail=0

pass() { printf 'ok   %s\n' "$1"; }
bad()  { printf 'FAIL %s\n' "$1"; fail=$((fail + 1)); }

# A failing suite must say why in CI, where nothing else can be inspected:
# stdout is captured and the tail is printed on failure.
suite() {
  local name="$1"; shift
  local out
  if out="$("$@" 2>&1)"; then
    pass "$name passes"
  else
    bad "$name failed"
    # A failing suite must be readable in CI, where the log is all anyone has. `tail -20`
    # cut the four FAIL lines of lock-test.sh and left a count with nothing above it: a bug
    # report that says "it failed" and hides why.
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

# The valid fixture must exit 0 with no output.
if out="$(bash "$lint" "$fx/valid.md" 2>&1)" && [ -z "$out" ]; then
  pass "valid.md passes"
else
  bad "valid.md should pass; got: $out"
fi

# Each invalid fixture must exit non-zero and print its expected message,
# prefixed with a file:line: location.
# Format: fixture|expected message fragment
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

# The skill-style run fixture must also pass.
if out="$(bash "$lint" "$fx/valid-run.md" 2>&1)" && [ -z "$out" ]; then
  pass "valid-run.md passes"
else
  bad "valid-run.md should pass; got: $out"
fi

# Long descriptions only warn: exit 0, file:line: warning: message.
out="$(bash "$lint" "$fx/warn-long-description.md" 2>&1)"; rc=$?
if [ "$rc" -eq 0 ] \
  && printf '%s\n' "$out" | grep -qE '^[^:]+:[0-9]+: warning: description is [0-9]+ chars \(over 600\)' \
  && [ "$(printf '%s\n' "$out" | grep -c 'warning:')" -eq 2 ]; then
  pass "warn-long-description.md warns and exits 0"
else
  bad "warn-long-description.md: expected 2 warnings and exit 0; rc=$rc out=$out"
fi

# notes/: defined by the protocol (section 9), created by init, checked by lint
# as a warning so vaults created before the folder existed keep working.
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

# Text safety: a bare tag-like token in the body is an error (Obsidian reads it
# as an unclosed HTML tag); inline code, fenced blocks, frontmatter and
# autolinks are fine.
out="$(bash "$lint" "$fx/invalid-angle.md" 2>&1)"; rc=$?
if [ "$rc" -ne 0 ] \
  && printf '%s\n' "$out" | grep -qE '^[^:]+:13: bare <tag> outside backticks .*wrap it in backticks'; then
  pass "invalid-angle.md -> bare <tag> outside backticks"
else
  bad "invalid-angle.md: expected a line-13 'bare <tag>' error and non-zero exit; rc=$rc out=$out"
fi
if out="$(bash "$lint" "$fx/valid-angle.md" 2>&1)" && [ -z "$out" ]; then
  pass "valid-angle.md passes (backticks, fence, frontmatter, autolinks)"
else
  bad "valid-angle.md should pass; got: $out"
fi

# The README embeds the flow diagram. A missing, malformed or oversized SVG breaks
# the page quietly, so it is checked here: file, XML, size and the embed in the README.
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

# The integrations map is the page a new harness reads first: a missing row is worse
# than a short one, so the file, its four agent rows and the README link are checked.
integ="$root/docs/integrations.md"
if [ ! -f "$integ" ]; then
  bad "docs/integrations.md is missing"
else
  absent=""
  for agent in "Claude Code" Codex Hermes OpenClaw; do
    grep -qE "^\| \*\*$agent\*\*" "$integ" || absent="$absent $agent"
  done
  rows=$(grep -cE '^\| \*\*' "$integ")
  if [ -n "$absent" ]; then
    bad "docs/integrations.md has no agent row for:$absent"
  elif [ "$rows" -ne 4 ]; then
    bad "docs/integrations.md has $rows agent rows, expected 4"
  elif ! grep -q 'docs/integrations.md' "$root/README.md"; then
    bad "README.md does not link docs/integrations.md"
  else
    pass "docs/integrations.md has the four agent rows and is linked from README.md"
  fi
fi

# Trace collector tests.
suite "trace-test.sh" bash "$root/tests/trace-test.sh"

# Digest tests.
suite "index-test.sh" bash "$root/tests/index-test.sh"

# Log writer tests.
suite "log-test.sh" bash "$root/tests/log-test.sh"

# Vault write lock tests.
suite "vault-scope-test.sh" bash "$root/tests/vault-scope-test.sh"
suite "lock-cross-test.sh" bash "$root/tests/lock-cross-test.sh"
suite "start-test.sh" bash "$root/tests/start-test.sh"
suite "lock-test.sh" bash "$root/tests/lock-test.sh"
suite "verify-test.sh" bash "$root/tests/verify-test.sh"
suite "budget-test.sh" bash "$root/tests/budget-test.sh"
suite "baseline-test.sh" bash "$root/tests/baseline-test.sh"
suite "review-test.sh" bash "$root/tests/review-test.sh"
suite "audit-test.sh" bash "$root/tests/audit-test.sh"
suite "nightly-test.sh" bash "$root/tests/nightly-test.sh"

# Migration converter tests.
suite "migrate-test.sh" bash "$root/tests/migrate-test.sh"
suite "dependencies-test.sh" bash "$root/tests/dependencies-test.sh"
suite "lint-acceptance-test.sh" bash "$root/tests/lint-acceptance-test.sh"

# The loop contract. Its cases are listed one by one: each stop condition is a check.
loop_out="$(bash "$root/tests/loop-test.sh" 2>&1)"; rc=$?
printf '%s\n' "$loop_out" | grep '^ok   '
if [ "$rc" -ne 0 ]; then
  bad "loop-test.sh failed"
  printf '%s\n' "$loop_out" | grep -v '^ok   ' | sed 's/^/     | /'
fi

# Skill structure tests (structure only, not model behavior).
suite "skills-test.sh" bash "$root/tests/skills-test.sh"
suite "skill-desc-test.sh" bash "$root/tests/skill-desc-test.sh"
suite "gate-test.sh" bash "$root/tests/gate-test.sh"

# The PR template: the renderer fills it and the CI check rejects a body that skips it.
suite "pr-template-test.sh" bash "$root/tests/pr-template-test.sh"

# Installer tests (temp HOME, local source).
suite "install-test.sh" bash "$root/tests/install-test.sh"

# End to end: install, read a project, uninstall, in a sandbox HOME.
suite "install-e2e.sh" bash "$root/tests/install-e2e.sh"

# Obsidian plugin: pure parsing and filtering functions.
suite "plugin-test.js" node "$root/tests/plugin-test.js"
suite "vault-e2e.js" node "$root/tests/vault-e2e.js"
# The pip package is the second surface of the same ledger: it must not drift.
suite "pypi-test.py" python3 "$root/tests/pypi-test.py"
suite "formats-test.py" python3 "$root/tests/formats-test.py"
suite "harvest-test.py" python3 "$root/tests/harvest-test.py"
suite "blind-spot-test.sh" bash "$root/tests/blind-spot-test.sh"
suite "pins-test.sh" bash "$root/tests/pins-test.sh"
# Every refusal is named in docs/guardrails.md and every row still points at one.
suite "guardrail-map-test.sh" bash "$root/tests/guardrail-map-test.sh"
# CODEOWNERS routes every root path and docs/delegation.md keeps its four writers.
suite "delegation-test.sh" bash "$root/tests/delegation-test.sh"
suite "lesson-test.sh" bash "$root/tests/lesson-test.sh"

# Byte stability only means something against the binary: it skips itself without
# MEDHA_BIN, and a skip must not show up as a pass, so legacy mode does not list it.
if [ "${MEDHA_IMPL:-legacy}" = "rust" ]; then
  suite "byte-stability-test.sh" bash "$root/tests/byte-stability-test.sh"
fi

suite "preflight-test.sh" bash "$root/tests/preflight-test.sh"
suite "layout-test.py" python3 "$root/tests/layout-test.py"
suite "status-test.py" python3 "$root/tests/status-test.py"
suite "brief-test.py" python3 "$root/tests/brief-test.py"
suite "probe-test.py" python3 "$root/tests/probe-test.py"

# The harness manifests are three JSON files nobody parses until a harness loads them, and a
# harness that loads nothing says nothing.
suite "plugin-manifest-test.sh" bash "$root/tests/plugin-manifest-test.sh"

# The Hermes plugin manifest and the app manifest are read by two different
# installers; when they drift, one of them ships a version number that is a lie.
het_version="$(sed -n 's/^version: *//p' hermes/plugin.yaml)"
app_version="$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' manifest.json)"
plug_version="$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' plugin/manifest.json)"
# Two more installers now read this repository as a plugin: Claude Code reads
# .claude-plugin/plugin.json and Codex reads the root plugin.json.
plug_claude="$(python3 -c 'import json;print(json.load(open("'"$root"'/.claude-plugin/plugin.json"))["version"])')"
plug_codex="$(python3 -c 'import json;print(json.load(open("'"$root"'/plugin.json"))["version"])')"
# Two installers read two different manifests and the release ships the third; a version
# that drifts on one of them is a lie told to whichever installer was not checked.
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

# The Hermes plugin has its own Python suite; nothing else runs it, so a handler that
# stops registering a tool would ship with every other test green.
suite "hermes/tests/test_tools.py" python3 "$root/hermes/tests/test_tools.py"

if [ "$fail" -eq 0 ]; then echo "all tests passed"; else echo "$fail test(s) failed"; exit 1; fi