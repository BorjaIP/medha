#!/usr/bin/env bash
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
prose = [root / "README.md", root / "AGENTS.md", root / "hermes/README.md",
          root / "CONTRIBUTING.md"]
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

protocol = " ".join((root / "docs" / "protocol.md").read_text().split())
loop = " ".join((root / "docs" / "loop.md").read_text().split())
github = " ".join((root / "docs" / "github.md").read_text().split())
concepts = " ".join((root / "docs" / "concepts.md").read_text().split())
nightly = " ".join((root / "docs" / "nightly.md").read_text().split())
required = (
    (protocol, "docs/protocol.md", "**D14** No daemon, no resident scheduler, no self-grading"),
    (protocol, "docs/protocol.md", "Scheduling stays in systemd. Only `me` moves a task to `done`"),
    (protocol, "docs/protocol.md", "**D15** N worktrees, one ledger writer at a time"),
    (protocol, "docs/protocol.md", "a budget is reserved before a launch, never after it"),
    (protocol, "docs/protocol.md", "**D16** A native runner launches only what the owner declared"),
    (protocol, "docs/protocol.md", "discovered work enters the backlog with an `**Origin:**` and never starts itself"),
    (protocol, "docs/protocol.md", "no harness name is compiled into the binary because drivers are declared in `config.md`"),
    (loop, "docs/loop.md", "`medha run` launches the command the owner declared; what happens inside a launch is the harness's business."),
    (loop, "docs/loop.md", "`medha run` is the native runner. It takes the ready tasks one at a time"),
    (github, "docs/github.md", "`medha queue <project> --accept-merged` previews"),
    (github, "docs/github.md", '`medha queue <project> --accept-merged --yes --lesson "<lesson>"`'),
    (github, "docs/github.md", '`medha done <slug> --merged <n> --lesson "<lesson>"`'),
    (concepts, "docs/concepts.md", "Only the owner runs `medha queue --land`"),
    (loop, "docs/loop.md", "only when the requested and actual bases match the repository default"),
    (loop, "docs/loop.md", "it closes all proven merges through the queue and saves each PR title as a one-line lesson"),
    (loop, "docs/loop.md", "Otherwise it only reports what would close"),
    (protocol, "docs/protocol.md", "the loop may close a review on merge evidence when project `loop.md` declares `close: merged`"),
    (nightly, "docs/nightly.md", "Day and night runs share the project lock at `.medha/run.lock`"),
    (nightly, "docs/nightly.md", "Without `close: merged`, the runner only previews which rows would close"),
    (nightly, "docs/nightly.md", "`ExecStart=` is `medha run --project <slug> --preset night`"),
    (protocol, "docs/protocol.md", "The owner runs `--land` on a terminal; the night never passes `--yes` or `--land`"),
)
for text, name, sentence in required:
    if sentence not in text:
        bad(f"{name} lost the sentence {sentence!r}")
for page, name in ((loop, "loop"), (github, "github"), (concepts, "concepts")):
    for term in ("`close: merged`",):
        if term not in page:
            bad(f"docs/{name}.md lost {term!r}")

denial = re.compile(r"\b(?:loop|run|runner) (?:never|does not|cannot|can't) (?:auto-)?(?:merges?|closes?)\b", re.I)
for path in (root / "docs").glob("*.md"):
    plain = re.sub(r"[`*_]", "", " ".join(path.read_text().split()))
    match = denial.search(plain)
    if match:
        bad(f"{path.relative_to(root)} contradicts the loop policy: {match.group()!r}")

if "there is no night lease" in nightly:
    bad("docs/nightly.md says there is no night lease")
digest = (root / "src" / "verbs" / "run" / "digest.rs").read_text()
for heading in ("## Attempts", "## Needs you"):
    if heading not in digest or heading not in nightly:
        bad(f"native run digest and docs/nightly.md must both name {heading!r}")
if "## Rows closed" in digest:
    bad("the run digest claims to report closed rows")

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
