"""Harvest: every harness leaves a transcript; this turns them into vault notes.

The rule is the same one the rest of Medha follows: the tool reads, the human accepts. Harvest
never writes into a harness store and never writes outside the folder it is given.

    medha harvest detect                 # what is on this machine
    medha harvest import --dry-run       # what it would write, nothing written
    medha harvest import --out ~/pkm/pkm/private/sessions

Two artefacts, on purpose. The transcript note is complete, automatic and ugly: it is the
archive of record. The curated note — what was asked, what was done, what is still open — is a
summary a person or an agent writes afterwards, and lives where the existing ones live.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import sqlite3
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path

VERSION = "0.1.0"
STATE_FILE = ".harvest-state.json"

# Where each harness keeps its sessions. Detection reports what it finds; a store it knows
# but cannot parse is reported as such instead of guessed at.
STORE_CANDIDATES: dict[str, tuple[str, ...]] = {
    "claude-code": ("~/.claude/projects",),
    "codex": ("~/.codex/sessions", "~/.codex/rollouts"),
    "hermes": ("~/.hermes/state.db",),
    "opencode": ("~/.local/share/opencode/storage",),
    "cursor": ("~/.cursor/chats", "~/.cursor/projects"),
    "antigravity": ("~/.antigravity", "~/.config/Antigravity", "~/.gemini/antigravity"),
}

# Fields we keep from a transcript. Tool output is most of the bytes and none of the meaning.
MAX_MESSAGE_CHARS = 600
MAX_MESSAGES_PER_NOTE = 120


def _utc(stamp: str | None) -> str:
    """An ISO stamp in the vault's shape: date and time, seconds, no microseconds."""
    if not stamp:
        return ""
    try:
        parsed = datetime.fromisoformat(stamp.replace("Z", "+00:00"))
    except ValueError:
        return stamp
    return parsed.astimezone(timezone.utc).strftime("%Y-%m-%d %H:%M")


def _slug(text: str, limit: int = 60) -> str:
    text = re.sub(r"[^\w\s-]", "", (text or "").lower(), flags=re.UNICODE)
    text = re.sub(r"[\s_]+", "-", text.strip())
    return re.sub(r"-{2,}", "-", text).strip("-")[:limit].rstrip("-") or "session"


def _trim(text: str, limit: int = MAX_MESSAGE_CHARS) -> str:
    text = " ".join((text or "").split())
    return text if len(text) <= limit else text[: limit - 1].rstrip() + "…"


@dataclass
class Session:
    harness: str
    session_id: str
    source: str
    project: str = ""
    title: str = ""
    started: str = ""
    ended: str = ""
    model: str = ""
    messages: list[tuple[str, str]] = field(default_factory=list)
    tools: list[str] = field(default_factory=list)
    files: list[str] = field(default_factory=list)
    commands: list[str] = field(default_factory=list)

    @property
    def date(self) -> str:
        return (self.started or "1970-01-01")[:10]

    @property
    def fingerprint(self) -> str:
        """Identity of the conversation, not of the file: a resumed session keeps its start."""
        head = "\n".join(f"{role}:{_trim(text, 120)}" for role, text in self.messages[:10])
        return hashlib.sha256(f"{self.harness}:{head}".encode("utf-8")).hexdigest()[:16]

    @property
    def note_name(self) -> str:
        return f"{self.date}-{_slug(self.title or self.project or self.session_id[:8])}.md"


# --------------------------------------------------------------------------- detection

def _tree_size(paths: list[Path]) -> tuple[int, int]:
    files = size = 0
    for path in paths:
        try:
            stat = path.stat()
        except OSError:
            continue
        files += 1
        size += stat.st_size
    return files, size


def _claude_files(root: Path) -> list[Path]:
    return sorted(root.rglob("*.jsonl"))


def detect(home: Path | None = None) -> list[dict]:
    """Every store found on this machine, with what it holds and whether we can read it."""
    home = Path(home or Path.home()).expanduser()
    found: list[dict] = []
    for harness, candidates in STORE_CANDIDATES.items():
        for pattern in candidates:
            path = Path(os.path.expanduser(pattern.replace("~", str(home), 1)))
            if not path.exists():
                continue
            if harness == "claude-code":
                sessions = _claude_files(path)
                _, size = _tree_size(sessions)
                found.append({"harness": harness, "path": str(path), "kind": "jsonl",
                              "sessions": len(sessions), "bytes": size, "parseable": True})
            elif harness == "hermes" and path.suffix == ".db":
                found.append({"harness": harness, "path": str(path), "kind": "sqlite",
                              **hermes_counts(path), "parseable": True})
            elif harness == "codex":
                sessions = sorted(path.rglob("*.jsonl"))
                _, size = _tree_size(sessions)
                found.append({"harness": harness, "path": str(path), "kind": "jsonl",
                              "sessions": len(sessions), "bytes": size, "parseable": True})
            else:
                files, size = _tree_size([p for p in path.rglob("*") if p.is_file()])
                found.append({"harness": harness, "path": str(path), "kind": "unknown",
                              "sessions": 0, "bytes": size, "parseable": False,
                              "note": f"{files} files, format not mapped yet"})
            break  # first existing candidate per harness is the canonical one
    return found


def hermes_counts(db: Path) -> dict:
    """Rows, not bytes: the database holds far more than sessions."""
    try:
        con = sqlite3.connect(f"file:{db}?mode=ro", uri=True)
        try:
            sessions = con.execute("select count(*) from sessions").fetchone()[0]
            messages = con.execute("select count(*) from messages").fetchone()[0]
        finally:
            con.close()
        return {"sessions": sessions, "messages": messages, "bytes": db.stat().st_size}
    except sqlite3.Error:
        return {"sessions": 0, "bytes": db.stat().st_size if db.exists() else 0,
                "parseable": False, "note": "could not read the database"}


# --------------------------------------------------------------------------- readers

def _text_of(content) -> str:
    """A message body, whether it arrives as a string or as a list of parts."""
    if isinstance(content, str):
        return content
    parts = []
    for item in content or []:
        if isinstance(item, dict):
            if item.get("type") == "text":
                parts.append(item.get("text", ""))
            elif item.get("type") == "tool_use":
                parts.append(f"[tool {item.get('name', '?')}]")
        elif isinstance(item, str):
            parts.append(item)
    return "\n".join(p for p in parts if p)


def read_claude_code(path: Path) -> Session:
    """One `*.jsonl` from `~/.claude/projects`: user and assistant turns, tools, cwd."""
    session = Session(harness="claude-code", session_id=path.stem, source=str(path))
    for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
        try:
            row = json.loads(line)
        except json.JSONDecodeError:
            continue
        stamp = _utc(row.get("timestamp"))
        if stamp:
            session.started = session.started or stamp
            session.ended = max(session.ended, stamp)
        session.project = session.project or row.get("cwd", "") or ""
        if row.get("type") not in ("user", "assistant"):
            continue
        message = row.get("message") or {}
        if not isinstance(message, dict):
            continue
        session.model = session.model or message.get("model", "") or ""
        text = _text_of(message.get("content"))
        role = message.get("role") or row.get("type")
        for block in message.get("content") or [] if isinstance(message.get("content"), list) else []:
            if isinstance(block, dict) and block.get("type") == "tool_use":
                name = block.get("name", "")
                session.tools.append(name)
                payload = block.get("input") or {}
                if name in ("Edit", "Write", "Read", "MultiEdit", "NotebookEdit"):
                    target = payload.get("file_path") or payload.get("path")
                    if target:
                        session.files.append(str(target))
                if name == "Bash" and payload.get("command"):
                    session.commands.append(_trim(str(payload["command"]), 200))
        if text and not text.startswith("[tool"):
            session.messages.append((role, _trim(text)))
        if not session.title and role == "user" and text:
            session.title = _trim(text, 80)
    session.messages = session.messages[:MAX_MESSAGES_PER_NOTE]
    session.tools = sorted(set(session.tools))
    session.files = sorted(set(session.files))
    return session


def read_codex(path: Path) -> Session:
    """Codex rollouts: JSONL with `{"type":"message","role":…,"content":[…]}` per line."""
    session = Session(harness="codex", session_id=path.stem, source=str(path))
    for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
        try:
            row = json.loads(line)
        except json.JSONDecodeError:
            continue
        stamp = _utc(row.get("timestamp") or (row.get("payload") or {}).get("timestamp"))
        if stamp:
            session.started = session.started or stamp
            session.ended = max(session.ended, stamp)
        payload = row.get("payload") if isinstance(row.get("payload"), dict) else row
        role = payload.get("role") or row.get("type")
        text = _text_of(payload.get("content"))
        if role in ("user", "assistant") and text:
            session.messages.append((role, _trim(text)))
            if not session.title and role == "user":
                session.title = _trim(text, 80)
    session.messages = session.messages[:MAX_MESSAGES_PER_NOTE]
    return session


def _epoch(value) -> str:
    """Hermes stores time as a float epoch; the vault wants a stamp."""
    try:
        return datetime.fromtimestamp(float(value), timezone.utc).strftime("%Y-%m-%d %H:%M")
    except (TypeError, ValueError, OSError):
        return ""


def read_hermes(db: Path) -> list[Session]:
    """Hermes keeps everything in one database: sessions, messages, tools, cost."""
    sessions: list[Session] = []
    con = sqlite3.connect(f"file:{db}?mode=ro", uri=True)
    try:
        rows = con.execute(
            "select id, coalesce(source,''), coalesce(title,''), coalesce(display_name,''), "
            "coalesce(cwd,''), coalesce(git_repo_root,''), coalesce(model,''), "
            "coalesce(tool_names,''), started_at, ended_at, coalesce(message_count,0) "
            "from sessions order by rowid"
        ).fetchall()
        for (session_id, source, title, display, cwd, repo, model, tool_names,
             started, ended, count) in rows:
            item = Session(harness="hermes", session_id=str(session_id),
                           source=f"{db.as_posix()}#{session_id}")
            item.project = repo or cwd or display or ""
            item.model = model or ""
            item.title = _trim(title or display, 80)
            item.started = _epoch(started)
            item.ended = _epoch(ended) or item.started
            if tool_names:
                item.tools = sorted({t.strip() for t in str(tool_names).split(",") if t.strip()})
            for role, content, tool_name, created in con.execute(
                "select role, content, coalesce(tool_name,''), timestamp "
                "from messages where session_id = ? order by id", (session_id,)
            ):
                stamp = _epoch(created)
                if stamp:
                    item.started = item.started or stamp
                    item.ended = max(item.ended, stamp)
                if tool_name:
                    item.tools.append(tool_name)
                text = _trim(str(content or ""))
                if role in ("user", "assistant") and text:
                    item.messages.append((role, text))
                    if not item.title and role == "user":
                        item.title = _trim(text, 80)
            item.messages = item.messages[:MAX_MESSAGES_PER_NOTE]
            item.tools = sorted(set(item.tools))
            sessions.append(item)
    finally:
        con.close()
    return sessions


# --------------------------------------------------------------------------- notes

def render_note(session: Session) -> str:
    """The transcript note: complete, automatic, and never mistaken for the curated one."""
    project = Path(session.project).name if session.project else ""
    head = [
        "---",
        f"date: {session.date}",
        f"harness: {session.harness}",
        f"project: {project or 'unknown'}",
        f"session: {session.session_id}",
        "kind: transcript",
        f"source: {session.source}",
        f"messages: {len(session.messages)}",
    ]
    if session.model:
        head.append(f"model: {session.model}")
    head += ["---", "", f"# {session.title or session.project or session.session_id}", ""]
    head += ["## What was asked", "", (session.messages[0][1] if session.messages else ""), ""]
    if session.files:
        head += ["## Files touched", ""] + [f"- `{f}`" for f in session.files] + [""]
    if session.commands:
        head += ["## Commands run", "", "```bash"] + session.commands + ["```", ""]
    if session.tools:
        head += ["## Tools", "", ", ".join(f"`{t}`" for t in session.tools), ""]
    head += ["## Turns", ""]
    for role, text in session.messages[1:]:
        head.append(f"- **{role}**: {text}")
    head.append("")
    return "\n".join(head)


def render_index(harness: str, sessions: list[Session]) -> str:
    lines = [f"# {harness} sessions", "",
             f"{len(sessions)} transcripts, newest first. Generated by `medha harvest`; "
             "do not edit by hand.", ""]
    for session in sorted(sessions, key=lambda s: s.started, reverse=True):
        name = session.note_name[:-3]
        lines.append(f"- [[{name}]] · {session.project or 'unknown'} · {len(session.messages)} turns")
    lines.append("")
    return "\n".join(lines)


def load_state(out: Path) -> dict:
    try:
        return json.loads((out / STATE_FILE).read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return {"seen": {}}


def save_state(out: Path, state: dict) -> None:
    out.mkdir(parents=True, exist_ok=True)
    (out / STATE_FILE).write_text(json.dumps(state, indent=1, sort_keys=True), encoding="utf-8")


def import_sessions(sessions: list[Session], out: Path, write: bool = False) -> dict:
    """Write one note per unseen session, plus an index per harness. Idempotent by hash."""
    state = load_state(out)
    seen = state.setdefault("seen", {})
    new, known = [], 0
    for session in sessions:
        if session.fingerprint in seen:
            known += 1
            continue
        new.append(session)

    by_harness: dict[str, list[Session]] = {}
    for session in new:
        by_harness.setdefault(session.harness, []).append(session)
    for group in by_harness.values():
        for session in group:
            known_in_folder = out / session.harness
            if (known_in_folder / session.note_name).exists():
                pass  # same name, different conversation: the hash decides, the name repeats

    if write:
        for harness, group in by_harness.items():
            folder = out / harness
            folder.mkdir(parents=True, exist_ok=True)
            for session in group:
                target = folder / session.note_name
                if target.exists():
                    target = folder / f"{session.note_name[:-3]}-{session.fingerprint[:6]}.md"
                target.write_text(render_note(session), encoding="utf-8")
                seen[session.fingerprint] = {"note": str(target.relative_to(out)),
                                             "source": session.source}
            everything = [s for s in sessions if s.harness == harness]
            (folder / "index.md").write_text(render_index(harness, everything), encoding="utf-8")
        save_state(out, state)
    return {"new": len(new), "known": known, "harnesses": {h: len(g) for h, g in by_harness.items()}}


def curated_notes(sessions_root: Path) -> int:
    """The notes a person already wrote. They carry no `source:`, so they cannot be matched."""
    return len(list(sessions_root.rglob("*.md"))) if sessions_root.exists() else 0


# --------------------------------------------------------------------------- cli

def main(argv: list[str] | None = None) -> int:
    import argparse

    parser = argparse.ArgumentParser(prog="medha harvest",
                                     description="Import harness sessions into the vault.")
    parser.add_argument("action", choices=["detect", "import"])
    parser.add_argument("--out", default="", help="folder to write transcript notes into")
    parser.add_argument("--root", default="", help="home to scan (default: $HOME)")
    parser.add_argument("--write", action="store_true", help="actually write; default is a dry run")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args(argv)

    home = Path(args.root).expanduser() if args.root else Path.home()
    found = detect(home)
    if args.action == "detect":
        if args.json:
            print(json.dumps(found, indent=2))
            return 0
        print(f"{'harness':14} {'sessions':>9} {'size':>10}  path")
        for item in found:
            size = item.get("bytes", 0) / 1e6
            flag = "" if item.get("parseable", True) else "  (not parsed yet)"
            print(f"{item['harness']:14} {item['sessions']:9} {size:9.1f}M  {item['path']}{flag}")
        if not found:
            print("nothing found: no harness store on this machine")
        return 0

    if not args.out:
        print("harvest: --out is required (a folder under pkm/private/sessions/)")
        return 1
    out = Path(args.out).expanduser()

    sessions: list[Session] = []
    for item in found:
        if not item.get("parseable", True):
            continue
        if item["harness"] == "claude-code":
            sessions += [read_claude_code(p) for p in _claude_files(Path(item["path"]))]
        elif item["harness"] == "codex":
            sessions += [read_codex(p) for p in sorted(Path(item["path"]).rglob("*.jsonl"))]
        elif item["harness"] == "hermes":
            sessions += read_hermes(Path(item["path"]))

    report = import_sessions(sessions, out, write=args.write)
    if args.json:
        print(json.dumps(report, indent=2))
        return 0
    print(f"{len(sessions)} sessions read · {report['new']} new · {report['known']} already known")
    for harness, count in sorted(report["harnesses"].items()):
        print(f"  {harness:14} {count} to write")
    existing = curated_notes(out.parent / "claude-code" / "sessions")
    if existing:
        print(f"note: {existing} curated notes live in private/claude-code/sessions/ and carry "
              "no `source:`; they cannot be matched to a transcript until they do")
    print("dry run: nothing written" if not args.write else f"written to {out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
