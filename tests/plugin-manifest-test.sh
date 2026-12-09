#!/usr/bin/env bash
# The plugin is three JSON files and a folder of skills. A typo in any of them means the harness
# loads nothing and says nothing, so each one is parsed and the pieces are checked against each
# other. Usage: bash tests/plugin-manifest-test.sh
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

python3 - "$root" <<'PY'
import json
import re
import sys
from pathlib import Path

root = Path(sys.argv[1])
failures = 0


def bad(message):
    global failures
    failures += 1
    print(f"FAIL {message}")


def load(path):
    try:
        return json.loads(path.read_text())
    except FileNotFoundError:
        bad(f"{path.relative_to(root)} is missing")
    except json.JSONDecodeError as error:
        bad(f"{path.relative_to(root)} is not JSON: {error}")
    return None


claude = load(root / ".claude-plugin" / "plugin.json")
market = load(root / ".claude-plugin" / "marketplace.json")
codex = load(root / "plugin.json")

for label, data in (("claude", claude), ("codex", codex)):
    if data is None:
        continue
    if data.get("name") != "medha":
        bad(f"the {label} manifest names {data.get('name')!r}")
    if not data.get("version"):
        bad(f"the {label} manifest has no version")

if claude and codex and claude.get("version") != codex.get("version"):
    bad(f"the two plugin manifests disagree: {claude.get('version')} vs {codex.get('version')}")

if market is not None:
    listed = {p.get("name"): p for p in market.get("plugins", [])}
    if "medha" not in listed:
        bad("the marketplace does not list medha")
    else:
        if listed["medha"].get("source") != "./":
            bad(f"the marketplace source is {listed['medha'].get('source')!r}, not './'")
        if not listed["medha"].get("description", "").strip():
            bad("the marketplace entry has no description")

skills = sorted(p.parent.name for p in (root / "skills").glob("*/SKILL.md"))
if len(skills) != 9:
    bad(f"expected 9 skills, found {len(skills)}: {skills}")

# A skill that names the old search path and never looks at the plugin root cannot find its
# scripts once it is installed from the marketplace instead of run from a checkout. Checked per
# line: the same file carrying the token somewhere else is how the logging rule stayed broken.
# `config.md` is exempt — it is the person's file, never something the plugin ships.
for path in sorted((root / "skills").glob("*/SKILL.md")):
    for number, line in enumerate(path.read_text().splitlines(), 1):
        ships = "~/.config/medha/scripts" in line or "~/.config/medha/templates" in line
        if ships and "${CLAUDE_PLUGIN_ROOT" not in line:
            bad(f"{path.parent.name}:{number} searches the old path without checking the plugin root")

# Claude Code substitutes ${CLAUDE_PLUGIN_ROOT} and only that exact shape: the shell default form
# and the unbraced form reach Bash literally, where the variable is unset and the path collapses to
# /scripts/<name>. Measured on 2.1.316, so every other shape is a broken lookup.
for path in sorted((root / "skills").glob("*/SKILL.md")):
    text = path.read_text()
    for match in re.finditer("CLAUDE_PLUGIN_ROOT", text):
        before = text[max(0, match.start() - 2):match.start()]
        after = text[match.end():match.end() + 1]
        if before != "${" or after != "}":
            bad(f"{path.parent.name}: {text[max(0, match.start() - 6):match.end() + 4]!r} is not the braced ${{CLAUDE_PLUGIN_ROOT}} form")

if not (root / "docs" / "harnesses.md").is_file():
    bad("docs/harnesses.md is missing")

if not failures:
    print("ok   the three manifests agree and the skills resolve their scripts")
sys.exit(1 if failures else 0)
PY

rc=$?
if [ "$rc" -eq 0 ]; then
  echo "all tests passed"
else
  echo "plugin manifest test failed"
  exit 1
fi
