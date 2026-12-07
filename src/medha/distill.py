"""The distill pass: from a finished archive to proposals a person can close.

The harvest writes what every agent said. This reads that archive and proposes the handful of
things worth keeping — a decision, a loose end, a problem solved twice in two harnesses — always
with the note and the line it came from, never written into a note on its own authority.

Four rules decide it, and none of them calls a model:

| Signal | Rule | Proposes |
|---|---|---|
| echo | the same file or command in two different harnesses | link |
| loose end | `TODO` / `pendiente` with no later session touching that file | task |
| decision | `we chose` / `descartamos` / `instead of` next to a path, package or command | note |
| command | the same command line in two or more sessions | snippet |

Contradictions are deliberately absent: deciding that two sessions disagree needs a judgement, and
a rule that guesses at it produces exactly the confident nonsense this layer exists to prevent.
"""

from __future__ import annotations

import hashlib
import json
import re
from dataclasses import dataclass, field
from pathlib import Path

from . import board

PROPOSAL_DIR = "inbox/distill"
DECISIONS = ".decisions.json"

# Strong: the sentence is a choice. Weak: a reason, which only counts next to a choice.
DECISION_STRONG = re.compile(
    r"\b(we chose|we picked|i chose|decidimos|elegimos|optamos por|nos quedamos con|"
    r"descartamos|instead of|en vez de|rather than)\b", re.I)
DECISION_WEAK = re.compile(r"\b(porque|because|since|ya que)\b", re.I)
# `todo` is the most common word in Spanish: only the shouty English marker counts.
LOOSE_MARKERS = re.compile(r"(?-i:\bTODO\b|\bFIXME\b)|"
                           r"\b(pendiente|lo dejo|lo dejamos|dejarlo para|sin terminar|"
                           r"a medias|falta por)\b", re.I)
PENDING_ACTION = re.compile(r"\b(falta|queda|qued[oó]|hay que|habr[ií]a que|tengo que|"
                            r"revisar|revisa|arreglar|arregla|pendiente)\b", re.I)
# A reusable command is a tool invocation, not a shell line that happens to repeat.
COMMAND_TOOLS = ("docker", "kubectl", "git", "python", "python3", "pip", "pip3", "npm", "npx",
                 "pnpm", "yarn", "systemctl", "journalctl", "curl", "wget", "gh", "bash", "sh",
                 "node", "ssh", "rsync", "rclone", "terraform", "ansible", "brew", "apt", "make",
                 "cargo", "go", "uv", "syncthing", "sqlite3", "jq", "ffmpeg")
ARTIFACT = re.compile(r"(`[^`]{2,60}`|[\w./-]+/[\w./-]+|[\w-]+==[\d.]+|[\w-]+@[\d.]+)")
PATHLIKE = re.compile(r"(?:^|[\s`'\"(])([\w.-]+/[\w./-]*\.[a-z]{1,6})(?=[\s`'\"):,.]|$)", re.M)
TURN_LINE = re.compile(r"^- \*\*(user|assistant)\*\*: (.*)$")
SENTENCE_SPLIT = re.compile(r"(?<=[.!?])\s+|\n")


@dataclass
class Note:
    path: Path
    harness: str
    date: str
    project: str
    session: str
    title: str
    turns: list[tuple[str, str, int]] = field(default_factory=list)  # role, text, line
    files: list[str] = field(default_factory=list)
    commands: list[str] = field(default_factory=list)

    @property
    def rel(self) -> str:
        return self.path.name


@dataclass
class Proposal:
    signal: str
    subject: str
    title: str
    proposes: str
    evidence: list[str]
    confidence: str = "medium"
    detail: str = ""

    @property
    def id(self) -> str:
        return hashlib.sha256(f"{self.signal}:{self.subject}".encode("utf-8")).hexdigest()[:10]


def parse_note(path: Path) -> Note | None:
    """A transcript note, read back. The harvester wrote it, so its shape is known."""
    try:
        lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    except OSError:
        return None
    if not lines or lines[0].strip() != "---":
        return None
    end = next((i for i in range(1, len(lines)) if lines[i].strip() == "---"), -1)
    if end < 0:
        return None
    fields = board.read_frontmatter("\n".join(lines[: end + 1]))
    if fields.get("kind") != "transcript":
        return None
    note = Note(path=path, harness=fields.get("harness", ""), date=fields.get("date", ""),
                project=fields.get("project", ""), session=fields.get("session", ""),
                title=fields.get("title", path.stem))
    section = ""
    in_code = False
    for number, line in enumerate(lines[end + 1:], start=end + 2):
        if line.startswith("## "):
            section = line[3:].strip().lower()
            in_code = False
            continue
        if line.strip().startswith("```"):
            in_code = not in_code
            continue
        if section == "turns":
            match = TURN_LINE.match(line)
            if match:
                note.turns.append((match.group(1), match.group(2), number))
        elif section == "files touched":
            match = re.match(r"^- `(.+)`$", line.strip())
            if match:
                note.files.append(match.group(1))
        elif section == "commands run" and in_code and line.strip():
            note.commands.append(line.strip())
    return note


def load_notes(sessions_root: Path) -> list[Note]:
    notes = []
    for path in sorted(sessions_root.rglob("*.md")):
        if path.name == "index.md":
            continue
        note = parse_note(path)
        if note is not None:
            notes.append(note)
    return sorted(notes, key=lambda n: (n.date, n.harness, n.rel))


def _evidence(note: Note, line: int) -> str:
    return f"{note.harness}/{note.rel}#L{line}"


def _clean(fragment: str) -> str:
    """Markdown noise out of an evidence quote: the finding is the sentence, not the styling."""
    text = re.sub(r"^[#>*\-\s]+", "", fragment)
    text = text.replace("**", "").replace("__", "")
    return " ".join(text.split())


def _sentence_around(text: str, match: re.Match) -> str:
    start = max(0, match.start() - 220)
    window = text[start:match.end() + 220]
    for piece in SENTENCE_SPLIT.split(window):
        if match.group(0).lower() in piece.lower() and len(piece) > 25:
            return _clean(piece)[:280]
    return _clean(window)[:280]


TRIVIAL_COMMANDS = ("cd", "ls", "cat", "echo", "pwd", "head", "tail", "wc", "which", "clear",
                    "cd ", "ls ", "cat ", "echo ", "pwd ", "mkdir", "rm ", "cp ", "mv ")


def _command_key(command: str) -> str:
    """A command's identity: the tool and its first argument, with paths reduced to their name."""
    words = []
    for part in command.split():
        if part in ("&&", "||", "|", ";", "&", ">", ">>"):
            break  # a pipeline is two commands; the key is the first
        if part.startswith("-") or part in ('"', "'"):
            continue
        if "/" in part:
            part = part.rstrip("/").split("/")[-1]
        if part:
            words.append(part.strip("\"'"))
        if len(words) == 3:
            break
    return " ".join(words)[:80]


def find_echoes(notes: list[Note]) -> list[Proposal]:
    """The same problem handled in two harnesses: the finding a person wants first."""
    seen: dict[str, list[tuple[str, str, str]]] = {}
    for note in notes:
        for artifact in note.files:
            seen.setdefault(artifact, []).append((note.harness, note.date, note.rel))
    proposals = []
    for artifact, hits in seen.items():
        harnesses = {h for h, _, _ in hits}
        if len(harnesses) < 2:
            continue
        ordered = sorted(hits, key=lambda h: h[1])
        subject = artifact
        proposals.append(Proposal(
            signal="echo", subject=subject,
            title=f"Two harnesses, one file: {subject}",
            proposes="link", confidence="high",
            evidence=[f"{h}/{r} ({d})" for h, d, r in ordered[:6]],
            detail=("Solved in " + ordered[0][0] + " on " + ordered[0][1] +
                    " and picked up again in " + ordered[-1][0] + " on " + ordered[-1][1] +
                    ". Either the first answer was not findable, or it did not survive the second "
                    "attempt; both are worth a note.")))
    return proposals


def find_loose_ends(notes: list[Note]) -> list[Proposal]:
    proposals = []
    for index, note in enumerate(notes):
        touched_later: set[str] = set()
        for later in notes[index + 1:]:
            touched_later.update(later.files)
        found = 0
        for role, text, line in note.turns:
            if found >= 2:
                break
            for match in LOOSE_MARKERS.finditer(text):
                sentence = _sentence_around(text, match)
                subject = next((f for f in note.files
                                if f in sentence or f.split("/")[-1] in sentence), "")
                rest = sentence.replace(match.group(0), " ", 1)
                if not subject and not PENDING_ACTION.search(rest):
                    continue  # the marker alone is not an obligation: no file, no pending action
                if subject and subject in touched_later:
                    continue  # somebody came back to it: not a loose end any more
                found += 1
                proposals.append(Proposal(
                    signal="loose-end", subject=f"{note.rel}:{line}:{match.group(0).lower()}",
                    title=(f"Unfinished: {sentence[:90]}" if sentence else
                           f"Unfinished: {match.group(0)} in {note.rel}"),
                    proposes="task", confidence="high" if subject else "medium",
                    evidence=[_evidence(note, line)],
                    detail=sentence))
    return proposals


def find_decisions(notes: list[Note]) -> list[Proposal]:
    proposals = []
    for note in notes:
        recorded = 0
        for role, text, line in note.turns:
            if recorded >= 2:
                break
            for match in DECISION_STRONG.finditer(text):
                sentence = _sentence_around(text, match)
                artifact = ARTIFACT.search(sentence)
                if not artifact:
                    continue  # a decision with no artifact is a feeling, not a record
                recorded += 1
                proposals.append(Proposal(
                    signal="decision", subject=f"{note.rel}:{line}:{sentence[:60]}",
                    title=f"Decision: {sentence[:90]}",
                    proposes="note",
                    confidence="high" if role == "user" else "medium",
                    evidence=[_evidence(note, line)],
                    detail=sentence))
    return proposals


def find_commands(notes: list[Note]) -> list[Proposal]:
    where: dict[str, list[tuple[str, str, str]]] = {}
    text_of: dict[str, str] = {}
    for note in notes:
        for command in note.commands:
            key = _command_key(command)
            first = key.split()[0] if key.split() else ""
            if len(key) < 8 or first not in COMMAND_TOOLS:
                continue  # `cd pkm`, a comment or a shell variable is not a reusable command
            where.setdefault(key, []).append((note.harness, note.date, note.rel))
            text_of.setdefault(key, command)
    proposals = []
    for key, hits in where.items():
        if len(hits) < 2:
            continue
        proposals.append(Proposal(
            signal="command", subject=key, title=f"Reused command: {key}",
            proposes="snippet", confidence="medium",
            evidence=[f"{h}/{r} ({d})" for h, d, r in sorted(hits, key=lambda h: h[1])[:6]],
            detail=f"`{text_of[key]}`"))
    return proposals


SIGNALS = {"echo": find_echoes, "loose-end": find_loose_ends,
           "decision": find_decisions, "command": find_commands}
ORDER = {"echo": 0, "loose-end": 1, "decision": 2, "command": 3}


def render(proposal: Proposal) -> str:
    head = ["---", "kind: proposal", f"signal: {proposal.signal}", f"proposes: {proposal.proposes}",
            f"confidence: {proposal.confidence}", f"id: {proposal.id}"]
    head += [f"source: {item}" for item in proposal.evidence]
    head += ["---", "", f"# {proposal.title}", ""]
    if proposal.detail:
        head += [proposal.detail, ""]
    head += ["## Evidence", ""] + [f"- `{item}`" for item in proposal.evidence]
    head += ["", f"Close it with `medha distill --accept {proposal.id}` or "
                 f"`--drop {proposal.id}`. Nothing is written to a project until you do.", ""]
    return "\n".join(head)


def _decisions_path(inbox: Path) -> Path:
    return inbox / DECISIONS


def load_decisions(inbox: Path) -> dict:
    path = _decisions_path(inbox)
    if not path.exists():
        return {}
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return {}


def save_decisions(inbox: Path, decisions: dict) -> None:
    inbox.mkdir(parents=True, exist_ok=True)
    _decisions_path(inbox).write_text(json.dumps(decisions, indent=2, ensure_ascii=False) + "\n",
                                      encoding="utf-8")


def distill(vault: Path, write: bool = False, signals: tuple[str, ...] = (),
            limit: int = 0) -> dict:
    """Run every rule, drop what was already answered, and (optionally) write the queue."""
    root = Path(vault) / "medha"
    notes = load_notes(root / "sessions")
    inbox = root / PROPOSAL_DIR
    decisions = load_decisions(inbox)
    chosen = signals or tuple(SIGNALS)
    proposals: list[Proposal] = []
    for name in chosen:
        rule = SIGNALS.get(name)
        if rule is not None:
            proposals += rule(notes)
    queued = {item["id"] for item in _pending(inbox)}
    seen_ids = set(queued)
    seen_titles = set()
    fresh: list[Proposal] = []
    for proposal in sorted(proposals, key=lambda p: (ORDER.get(p.signal, 9), p.subject)):
        if proposal.id in seen_ids or proposal.id in decisions:
            continue
        key = (proposal.signal, " ".join(proposal.title.lower().split()))
        if key in seen_titles:
            continue  # the same sentence in two sessions is one finding, not two
        seen_titles.add(key)
        seen_ids.add(proposal.id)
        fresh.append(proposal)
    if limit:
        fresh = fresh[:limit]
    written = []
    if write:
        inbox.mkdir(parents=True, exist_ok=True)
        for proposal in fresh:
            stem = re.sub(r"[^a-z0-9]+", "-", proposal.subject.lower()).strip("-")[:50]
            path = inbox / f"{proposal.signal}-{stem}-{proposal.id}.md"
            path.write_text(render(proposal), encoding="utf-8")
            written.append(str(path.relative_to(root)))
    return {
        "notes": len(notes),
        "proposals": len(fresh),
        "by_signal": {name: sum(1 for p in fresh if p.signal == name) for name in chosen},
        "written": written,
        "items": [{"id": p.id, "signal": p.signal, "proposes": p.proposes,
                   "confidence": p.confidence, "title": p.title,
                   "evidence": p.evidence[:3]} for p in fresh],
    }


def _pending(inbox: Path) -> list[dict]:
    items = []
    for path in sorted(inbox.glob("*.md")):
        text = path.read_text(encoding="utf-8", errors="replace")
        if not text.startswith("---"):
            continue
        fields = board.read_frontmatter(text)
        if fields.get("kind") != "proposal":
            continue
        items.append({"id": fields.get("id", ""), "path": path,
                      "signal": fields.get("signal", ""), "proposes": fields.get("proposes", ""),
                      "title": text.split("\n# ", 1)[-1].splitlines()[0] if "\n# " in text else path.stem,
                      "source": [v for k, v in fields.items() if k == "source"]})
    return items


def close(vault: Path, proposal_id: str, action: str, project: str = "") -> dict:
    """Accept or drop one proposal, and remember the decision so the next run stays quiet."""
    root = Path(vault) / "medha"
    inbox = root / PROPOSAL_DIR
    match = next((item for item in _pending(inbox) if item["id"].startswith(proposal_id)), None)
    if match is None:
        raise board.MedhaError(f"no pending proposal with id {proposal_id}")
    decisions = load_decisions(inbox)
    result = {"id": match["id"], "action": action, "proposes": match["proposes"]}
    if action == "accept" and match["proposes"] == "task":
        target = project or "medha"
        title = match["title"].replace("Unfinished: ", "").strip() or match["title"]
        board.add_task(target, title=title, type="chore", priority="medium",
                       description=f"From `medha distill`. Evidence: {', '.join(match['source'])}",
                       vault=vault)
        result["target"] = f"medha/{target}/project.md"
    decisions[match["id"]] = {"action": action, "proposes": match["proposes"],
                              "title": match["title"], "target": result.get("target", "")}
    save_decisions(inbox, decisions)
    match["path"].unlink(missing_ok=True)
    return result


def main(argv: list[str] | None = None) -> int:
    import argparse

    parser = argparse.ArgumentParser(prog="medha distill",
                                     description="Propose what is worth keeping from the archive.")
    parser.add_argument("--vault", default="")
    parser.add_argument("--write", action="store_true", help="write the proposals; default is a dry run")
    parser.add_argument("--signals", default="", help="comma-separated: echo,loose-end,decision,command")
    parser.add_argument("--limit", type=int, default=0)
    parser.add_argument("--list", action="store_true", help="what is pending in the queue")
    parser.add_argument("--accept", default="")
    parser.add_argument("--drop", default="")
    parser.add_argument("--project", default="")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args(argv)

    vault = board.vault_root(args.vault or None)
    if args.list:
        pending = _pending(vault / "medha" / PROPOSAL_DIR)
        if args.json:
            print(json.dumps([{k: (str(v) if k == "path" else v) for k, v in item.items()}
                              for item in pending], indent=2, ensure_ascii=False))
        else:
            for item in pending:
                print(f"{item['id']}  {item['signal']:10} {item['proposes']:8} {item['title'][:70]}")
            if not pending:
                print("queue empty")
        return 0
    if args.accept or args.drop:
        result = close(vault, args.accept or args.drop, "accept" if args.accept else "drop",
                       project=args.project)
        print(json.dumps(result, indent=2, ensure_ascii=False) if args.json else
              f"{result['action']}: {result['id']} ({result['proposes']})")
        return 0

    signals = tuple(s.strip() for s in args.signals.split(",") if s.strip())
    report = distill(vault, write=args.write, signals=signals, limit=args.limit)
    if args.json:
        print(json.dumps(report, indent=2, ensure_ascii=False))
        return 0
    print(f"{report['notes']} transcript notes · {report['proposals']} proposals "
          f"({', '.join(f'{k}={v}' for k, v in report['by_signal'].items() if v)})")
    for item in report["items"][:25]:
        print(f"  {item['id']}  {item['signal']:10} {item['confidence']:6} {item['title'][:70]}")
    if report["proposals"] > 25:
        print(f"  … {report['proposals'] - 25} more")
    print(f"written {len(report['written'])} to medha/{PROPOSAL_DIR}/" if args.write
          else "dry run: nothing written (use --write)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
