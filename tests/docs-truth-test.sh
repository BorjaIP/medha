#!/usr/bin/env bash
# The docs say what the tree is: one version, a skill count that is the folder's, and no
# command that the binary does not have. Usage: bash tests/docs-truth-test.sh
set -u
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MEDHA_BIN="${MEDHA_BIN:-$root/target/release/medha}"

python3 - "$root" "$MEDHA_BIN" <<'PY'
import json, re, subprocess, sys
from pathlib import Path

root, binary = Path(sys.argv[1]), sys.argv[2]
failures = 0


def bad(message):
    global failures
    failures += 1
    print(f"FAIL {message}")


source = json.loads((root / "plugin/manifest.json").read_text())["version"]
for name in ("manifest.json", "plugin.json", "hermes/plugin.json", ".claude-plugin/plugin.json"):
    found = json.loads((root / name).read_text())["version"]
    if found != source:
        bad(f"{name} is {found}, plugin/manifest.json is {source}")
cargo = re.search(r'^version = "([^"]+)"', (root / "Cargo.toml").read_text(), re.M).group(1)
if cargo != source:
    bad(f"Cargo.toml is {cargo}, plugin/manifest.json is {source}")
if source not in json.loads((root / "versions.json").read_text()):
    bad(f"versions.json has no entry for {source}")

skills = len(list((root / "skills").glob("*/SKILL.md")))
words = {"five": 5, "six": 6, "seven": 7, "eight": 8, "nine": 9, "ten": 10, "eleven": 11}
prose = [root / "README.md", root / "hermes/README.md", root / "CONTRIBUTING.md"]
prose += sorted((root / "docs").glob("*.md"))
prose += [root / n for n in ("plugin.json", "hermes/plugin.json", ".claude-plugin/plugin.json",
                             ".claude-plugin/marketplace.json")]
for path in prose:
    for match in re.finditer(r"\b(%s)\b(?: `?medha-\*`?)? skills" % "|".join(words),
                             path.read_text(), re.I):
        if words[match.group(1).lower()] != skills:
            bad(f"{path.relative_to(root)} says {match.group(0)!r}; skills/ holds {skills}")

help_text = subprocess.run([binary, "--help"], capture_output=True, text=True).stdout
verbs = set(re.findall(r"^  ([a-z-]+)\s", help_text.split("Commands:")[1], re.M))
fence = re.compile(r"^\s*(?:\$ )?(medha(?:-[a-z]+)?)\s+([a-z][a-z-]*)", re.M)
span = re.compile(r"`(?:\$ )?(medha) ([a-z][a-z-]*)")
for path in prose[:-4] + sorted((root / "skills").glob("*/SKILL.md")):
    text = path.read_text()
    for pattern in (fence, span):
        for match in pattern.finditer(text):
            program, verb = match.groups()
            if program != "medha" or verb not in verbs:
                bad(f"{path.relative_to(root)}: `{program} {verb}` is not a medha command")

ci = root / "docs" / "ci.md"
jobs = 0
if not ci.exists():
    bad("docs/ci.md is missing")
else:
    page = ci.read_text()

    def named(name):
        return f"`{name}`" in page

    for workflow in sorted((root / ".github" / "workflows").glob("*.y*ml")):
        if not named(workflow.name):
            bad(f"{workflow.relative_to(root)} is not named in docs/ci.md")
        in_jobs = False
        for line in workflow.read_text().splitlines():
            if line.rstrip() == "jobs:":
                in_jobs = True
                continue
            if in_jobs and line[:1] not in ("", " "):
                in_jobs = False
            if not in_jobs:
                continue
            job = re.match(r"^  ([A-Za-z0-9_-]+):\s*$", line)
            if job is None:
                continue
            jobs += 1
            if not named(job.group(1)):
                bad(f"{workflow.name}: job {job.group(1)} is not named in docs/ci.md")

agent = (root / ".github" / "workflows" / "pr-agent.yml").read_text()
if not re.search(r'^\s*PR_REVIEWER__MAX_CHANGED_LINES:\s*"2500"\s*$', agent, re.M):
    bad('pr-agent.yml does not assign PR_REVIEWER__MAX_CHANGED_LINES: "2500"; no repository file can')
if re.search(r"^\s*max_changed_lines\s*=", (root / ".pr_agent.toml").read_text(), re.M):
    bad(".pr_agent.toml sets max_changed_lines, which PR-Agent drops from a repository file")

if not failures:
    print(f"ok   version {source} everywhere, {skills} skills in every count, "
          f"every command and all {jobs} workflow jobs documented")
sys.exit(1 if failures else 0)
PY
