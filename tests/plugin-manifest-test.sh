#!/usr/bin/env bash
# The plugin is four JSON files and a folder of skills. A typo in any of them means the harness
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
hermes = load(root / "hermes" / "plugin.json")

for label, data in (("claude", claude), ("hermes", hermes), ("codex", codex)):
    if data is None:
        continue
    if data.get("name") != "medha":
        bad(f"the {label} manifest names {data.get('name')!r}")
    if not data.get("version"):
        bad(f"the {label} manifest has no version")

if claude and codex and hermes and len({claude.get("version"), codex.get("version"),
                                        hermes.get("version")}) != 1:
    bad(f"the three plugin manifests disagree: claude {claude.get('version')}, "
        f"hermes {hermes.get('version')}, codex {codex.get('version')}")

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

# The Hermes plugin is the nine skills and a manifest, and nothing else. This replaces what the
# Python suite used to assert about tool names: every provided tool had a handler and a schema.
# There are no tools now, so a tool declared here is a second implementation of the ledger — the
# thing the binary replaced — and the check has to fail before one ships.
OLD_TOOLS = ("medha_list", "medha_ready", "medha_add", "medha_start", "medha_done",
             "medha_status", "medha_review")
if hermes is not None:
    if hermes.get("tools"):
        bad(f"hermes/plugin.json declares tools: {hermes['tools']!r}")
    if "provides_tools" in hermes:
        bad("hermes/plugin.json declares provides_tools; the plugin ships no tools")
    text = (root / "hermes" / "plugin.json").read_text()
    revived = [name for name in OLD_TOOLS if name in text]
    if revived:
        bad(f"hermes/plugin.json names the retired tools again: {', '.join(revived)}")

    declared = hermes.get("skills")
    if not isinstance(declared, list) or len(declared) != 9:
        bad(f"hermes/plugin.json must declare nine skills, got {declared!r}")
        declared = []
    listed = []
    for entry in declared:
        if not isinstance(entry, str):
            bad(f"hermes/plugin.json skill entry is not a string: {entry!r}")
            continue
        path = (root / entry).resolve()
        skill_md = path / "SKILL.md"
        if not path.is_relative_to(root.resolve()) or not skill_md.is_file():
            bad(f"hermes/plugin.json names {entry!r}, which has no SKILL.md")
            continue
        listed.append(path.name)
        frontmatter = re.search(r"^name:\s*(\S+)\s*$", skill_md.read_text(), re.M)
        if frontmatter is None or frontmatter.group(1) != path.name:
            bad(f"{entry}: SKILL.md name does not match its directory")
    if sorted(listed) != skills:
        bad(f"hermes/plugin.json declares {sorted(listed)}, the repository ships {skills}")

# No Python file left in the plugin directory: the old surface started as one file and a board.
leftover = sorted(p.relative_to(root).as_posix() for p in (root / "hermes").rglob("*.py"))
if leftover:
    bad(f"Python is back in the plugin directory: {leftover}")

# A skill that names the old search path and never looks at the plugin root cannot find its
# scripts once it is installed from the marketplace instead of run from a checkout. Checked per
# line: the same file carrying the token somewhere else is how the logging rule stayed broken.
# `config.md` is exempt — it is the person's file, never something the plugin ships.
for path in sorted((root / "skills").glob("*/SKILL.md")):
    for number, line in enumerate(path.read_text().splitlines(), 1):
        ships = "~/.config/medha/scripts" in line or "~/.config/medha/templates" in line
        if ships and "${CLAUDE_PLUGIN_ROOT" not in line:
            bad(f"{path.parent.name}:{number} searches the old path without checking the plugin root")

if not (root / "docs" / "harnesses.md").is_file():
    bad("docs/harnesses.md is missing")

if not failures:
    print("ok   the three plugin manifests agree, the Hermes plugin ships nine skills and no "
          "tools, and the skills resolve their scripts")
sys.exit(1 if failures else 0)
PY

rc=$?
if [ "$rc" -eq 0 ]; then
  echo "all tests passed"
else
  echo "plugin manifest test failed"
  exit 1
fi
