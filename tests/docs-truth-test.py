#!/usr/bin/env python3
"""The docs must describe the tree that is checked out, not the one somebody remembers.

Everything here is computed: the version from its single source, the skills, tools and scripts
from the directories and manifests, the project a fresh init builds from the three initialisers.
"""

import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
failures = []


def check(name, ok, detail=""):
    if ok:
        print(f"ok   {name}")
    else:
        failures.append(name)
        print(f"FAIL {name}{': ' + detail if detail else ''}")


# One source for the version: plugin/manifest.json. Everything else is a copy of it.
source = json.loads((ROOT / "plugin/manifest.json").read_text())["version"]
copies = {
    "manifest.json": json.loads((ROOT / "manifest.json").read_text())["version"],
    "plugin.json": json.loads((ROOT / "plugin.json").read_text())["version"],
    ".claude-plugin/plugin.json": json.loads((ROOT / ".claude-plugin/plugin.json").read_text())["version"],
    "hermes/plugin.yaml": re.search(r"^version:\s*(\S+)", (ROOT / "hermes/plugin.yaml").read_text(), re.M).group(1),
    "pyproject.toml": re.search(r'^version\s*=\s*"([^"]+)"', (ROOT / "pyproject.toml").read_text(), re.M).group(1),
    "src/medha/__init__.py": re.search(r'__version__\s*=\s*"([^"]+)"', (ROOT / "src/medha/__init__.py").read_text()).group(1),
}
for name, value in copies.items():
    check(f"{name} carries the version of plugin/manifest.json ({source})", value == source,
          f"{name} says {value}")
check("versions.json has an entry for the version", source in json.loads((ROOT / "versions.json").read_text()))

# The docs name no literal version: a number typed into prose is the ninth copy.
literal = re.compile(r"(?<![\w.])\d+\.\d+\.\d+(?![\w.])")
prose = [ROOT / "README.md", ROOT / "CONTRIBUTING.md", *sorted((ROOT / "docs").glob("*.md")),
         *sorted((ROOT / "skills").glob("*/SKILL.md")), ROOT / "hermes/README.md"]
for path in prose:
    for number, line in enumerate(path.read_text().splitlines(), 1):
        if literal.search(line) and "obsidian" not in line.lower() and "min" not in line.lower():
            check(f"{path.relative_to(ROOT)}:{number} names no version", False, line.strip()[:100])
check("RELEASING.md names plugin/manifest.json as the source", "plugin/manifest.json" in (ROOT / "RELEASING.md").read_text())
releasing = (ROOT / "RELEASING.md").read_text()
for name in list(copies) + ["versions.json"]:
    check(f"RELEASING.md lists {name} in the bump", name in releasing)

# Counts: any "<number> skills|tools|scripts" left in the docs must be the true one.
words = {w: i for i, w in enumerate("zero one two three four five six seven eight nine ten eleven twelve".split())}
skills = len(list((ROOT / "skills").glob("*/SKILL.md")))
scripts = len(list((ROOT / "scripts").glob("medha-*.sh")))
yaml = (ROOT / "hermes/plugin.yaml").read_text()
provided = re.findall(r"^  - (medha_\w+)$", yaml.split("provides_tools:")[1], re.M)
init_src = (ROOT / "hermes/__init__.py").read_text()
registered = sorted(set(re.findall(r'^    "(medha_\w+)": handle_', init_src, re.M)))
check("hermes provides_tools is what register() wires", sorted(provided) == registered, f"{provided} vs {registered}")
readme_rows = sorted(re.findall(r"^\| `(medha_\w+)` \|", (ROOT / "hermes/README.md").read_text(), re.M))
check("hermes/README.md documents every tool, once", readme_rows == sorted(provided), f"{readme_rows} vs {sorted(provided)}")
integ = (ROOT / "docs/integrations.md").read_text()
check("docs/integrations.md names every Hermes tool", all(f"`{t}`" in integ for t in provided))
truth = {"skills": skills, "tools": len(provided), "scripts": scripts}
pattern = re.compile(r"\b(\d+|" + "|".join(words) + r") (?:medha-\*? ?)?(skills|tools|scripts)\b", re.I)
sources = prose + [ROOT / "docs/integrations.md", ROOT / "hermes/plugin.yaml", ROOT / "plugin.json",
                   ROOT / ".claude-plugin/plugin.json", ROOT / ".claude-plugin/marketplace.json"]
for path in sources:
    for number, line in enumerate(path.read_text().splitlines(), 1):
        for count, kind in pattern.findall(line):
            value = int(count) if count.isdigit() else words[count.lower()]
            check(f"{path.relative_to(ROOT)}:{number} '{count} {kind}' is true", value == truth[kind.lower()],
                  f"the tree has {truth[kind.lower()]}")

# Every script the docs name exists, and every documented signature matches the usage line.
named = set()
for path in prose + [ROOT / "RELEASING.md", ROOT / "docs/integrations.md"]:
    named |= set(re.findall(r"\b(medha-[a-z]+\.sh)\b", path.read_text()))
# medha-kpi.sh is the project's own script, which loop.md names and nobody ships.
for script in sorted(named - {"medha-kpi.sh"}):
    check(f"documented script {script} exists", (ROOT / "scripts" / script).is_file())
for script, forms in {"medha-trace.sh": ["start <repo>", "finish <repo> <base-sha> <start-output-file>"],
                      "medha-verify.sh": ["<project.md> <slug>"], "medha-start.sh": ["<project.md> <slug>"]}.items():
    usage = (ROOT / "scripts" / script).read_text()
    for form in forms:
        check(f"{script} usage still has '{form}'", form in usage)
        check(f"docs/integrations.md documents '{script.replace('.sh','')}' as '{form}'",
              form.split(" <")[0] in integ or script not in integ)
check("no doc gives a project path to medha-trace.sh or medha-verify.sh",
      not re.search(r"medha-(trace|verify)\.sh <project>", "".join(p.read_text() for p in prose)))

# A bare `medha-status` is not on PATH: a code block may not run it as a command.
for path in prose:
    text = path.read_text()
    for block in re.findall(r"```[a-z]*\n(.*?)```", text, re.S):
        for line in block.splitlines():
            if re.match(r"\s*medha-status\b", line):
                check(f"{path.relative_to(ROOT)} runs no bare medha-status", False, line)

# One home for transcripts.
for path in prose:
    text = path.read_text()
    check(f"{path.relative_to(ROOT)} does not send transcripts to private/sessions", "private/sessions" not in text)

# Three initialisers, one project.
with tempfile.TemporaryDirectory() as tmp:
    tmp = Path(tmp)
    (tmp / "vault").mkdir()
    (tmp / "cfg").mkdir()
    env = dict(os.environ, PYTHONPATH=str(ROOT / "src"), XDG_CONFIG_HOME=str(tmp / "cfg"))
    subprocess.run([sys.executable, "-m", "medha.cli", "init", "Atlas App", "--vault", str(tmp / "vault")],
                   env=env, check=True, capture_output=True)
    subprocess.run(["bash", str(ROOT / "scripts/medha-init.sh"), str(tmp / "script/atlas-app")],
                   check=True, capture_output=True)
    cli, script = tmp / "vault/medha/atlas-app", tmp / "script/atlas-app"
    check("medha init and medha-init.sh make the same folders",
          sorted(p.name for p in cli.iterdir() if p.name != "project.md") == sorted(p.name for p in script.iterdir()))
    for name in ("verify.md", "loop.md"):
        check(f"{name} is identical from the CLI and the script", (cli / name).read_text() == (script / name).read_text())
    template = (ROOT / "templates/Project.md").read_text()
    template = template.replace("<% tp.file.title %>", "Atlas App").replace("project:\n", "project: atlas-app\n", 1)
    check("medha init writes the project.md the template (and so /medha-init) writes",
          (cli / "project.md").read_text() == template)

if failures:
    print(f"{len(failures)} docs-truth check(s) failed")
    raise SystemExit(1)
print("docs-truth-test.py passes")
