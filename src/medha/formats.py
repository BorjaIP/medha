"""Reading a harness store: one Session per conversation, evidence attached to every claim.

Every harness writes its own shape, and the differences are not cosmetic: one file per session or
one SQLite for all of them, ISO strings or epoch seconds, text in a string or in a list of typed
blocks. This module is the only place that knows those shapes; `harvest` writes, this reads.

Three rules, and the third is the one that keeps the repo honest:

1. **Read only.** SQLite opens `mode=ro`; nothing here has a write handle on a store.
2. **One Session per conversation**, with the conversation's identity, not the file's.
3. **A parser exists only where the format is verified in the harness's own source.** A store we
   can see but not decode is *reported* as `unparsed`, with the reason, and `medha probe` gives a
   person what they need to map it. No invented keys, no "best effort" that silently produces
   empty notes.
"""

from __future__ import annotations

import glob
import hashlib
import json
import os
import re
import sqlite3
import sys
from contextlib import contextmanager
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path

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


def _text_of(content) -> str:
    """The original name, kept: text out of a message body, string or list of blocks."""
    return _text_blocks(content)


def _text_blocks(value) -> str:
    """Text out of the shapes harnesses use: a string, `[{type, text}]`, or `{text}` blocks."""
    if isinstance(value, str):
        return value
    if isinstance(value, dict):
        for key in ("text", "content", "message"):
            if isinstance(value.get(key), str):
                return value[key]
        return ""
    if isinstance(value, list):
        parts = []
        for item in value:
            if isinstance(item, str):
                parts.append(item)
            elif isinstance(item, dict) and isinstance(item.get("text"), str):
                parts.append(item["text"])
        return "\n".join(parts)
    return ""


def _deep_text(value, depth: int = 0) -> str:
    """Last resort for a closed payload: the longest string inside it, and nothing invented."""
    if depth > 3:
        return ""
    if isinstance(value, str):
        return value
    best = ""
    if isinstance(value, dict):
        for key in ("text", "content", "message", "body", "prompt"):
            if isinstance(value.get(key), str) and len(value[key]) > len(best):
                best = value[key]
        for item in list(value.values())[:20]:
            candidate = _deep_text(item, depth + 1)
            if len(candidate) > len(best):
                best = candidate
    elif isinstance(value, list):
        for item in value[:20]:
            candidate = _deep_text(item, depth + 1)
            if len(candidate) > len(best):
                best = candidate
    return best


@contextmanager
def _sqlite_ro(path: Path):
    """A store is a source, never a workspace: read-only, always."""
    conn = sqlite3.connect(f"file:{path}?mode=ro", uri=True, timeout=10)
    try:
        yield conn
    finally:
        conn.close()


def _columns(db: Path, table: str) -> set[str]:
    """What a table actually has: harness schemas move between minor versions."""
    return {row[1] for row in _rows(db, f"PRAGMA table_info({table})")}


def _rows(db: Path, sql: str, args: tuple = ()) -> list[tuple]:
    with _sqlite_ro(db) as conn:
        try:
            return list(conn.execute(sql, args))
        except sqlite3.Error:
            return []


def _json_or_none(text):
    try:
        return json.loads(text)
    except (TypeError, ValueError):
        return None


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
    confidence: str = "verified"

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


# --------------------------------------------------------------------------- the harnesses

# A harness is a path plus a promise about what the file means, and where that promise comes from.
# `evidence` is not decoration: it is what lets a reader decide whether to trust a note.


@dataclass(frozen=True)
class Harness:
    name: str
    kind: str                 # jsonl | json-dir | sqlite | task-dirs | conv-dirs | markdown | cloud
    paths: dict[str, str]     # keyed by sys.platform family: linux, darwin, win32
    reader: str = ""          # key in READERS; empty means detected but not parsed
    pattern: str = "*.jsonl"  # what one session file looks like inside the store
    evidence: str = "verified"
    docs: str = ""
    why: str = ""             # when reader is empty: the reason, in the harness's own terms


# `%H%` home · `%D%` data home · `%C%` config home · `%S%` state home · `%A%` appdata · `%L%` local appdata
HARNESSES: tuple[Harness, ...] = (
    Harness(
        "claude-code", "jsonl",
        {"linux": "%H%/.claude/projects", "darwin": "%H%/.claude/projects",
         "win32": "%H%/.claude/projects"},
        reader="claude-code",
        docs="https://github.com/anthropics/claude-code",
    ),
    Harness(
        "codex", "jsonl",
        {"linux": "%CODEX_HOME%/sessions|%H%/.codex/sessions",
         "darwin": "%CODEX_HOME%/sessions|%H%/.codex/sessions",
         "win32": "%CODEX_HOME%/sessions|%H%/.codex/sessions"},
        reader="codex",
        docs="https://github.com/openai/codex/blob/main/codex-rs/rollout/src/recorder.rs",
    ),
    Harness(
        "hermes", "sqlite",
        {"linux": "%HERMES_HOME%/state.db|%H%/.hermes/state.db",
         "darwin": "%HERMES_HOME%/state.db|%H%/.hermes/state.db",
         "win32": "%HERMES_HOME%/state.db|%H%/.hermes/state.db"},
        reader="hermes",
        docs="https://github.com/NousResearch/hermes-agent",
    ),
    Harness(
        "gemini-cli", "jsonl",
        {"linux": "%H%/.gemini/tmp", "darwin": "%H%/.gemini/tmp", "win32": "%H%/.gemini/tmp"},
        reader="gemini", pattern="session-*.json*",
        docs="https://github.com/google-gemini/gemini-cli/blob/main/packages/core/src/services/chatRecordingService.ts",
    ),
    Harness(
        "qwen-code", "jsonl",
        {"linux": "%QWEN_RUNTIME_DIR%/projects|%H%/.qwen/projects",
         "darwin": "%QWEN_RUNTIME_DIR%/projects|%H%/.qwen/projects",
         "win32": "%QWEN_RUNTIME_DIR%/projects|%H%/.qwen/projects"},
        reader="qwen",
        docs="https://github.com/QwenLM/qwen-code/blob/main/packages/core/src/services/chatRecordingService.ts",
    ),
    Harness(
        "pi", "jsonl",
        {"linux": "%H%/.config/pi/*/sessions|%PI_HOME%/sessions",
         "darwin": "%H%/.config/pi/*/sessions|%PI_HOME%/sessions",
         "win32": "%H%/.config/pi/*/sessions|%PI_HOME%/sessions"},
        reader="pi",
        docs="https://github.com/earendil-works/pi-coding-agent",
        why="one JSONL per session under a profile folder (`gentle-agents/sessions`)",
    ),
    Harness(
        "opencode", "sqlite",
        {"linux": "%OPENCODE_DB%|%D%/opencode/opencode.db", "darwin": "%OPENCODE_DB%|%D%/opencode/opencode.db",
         "win32": "%D%/opencode/opencode.db"},
        reader="opencode",
        docs="https://github.com/anomalyco/opencode/blob/v1.15.0/packages/opencode/src/session/session.sql.ts",
    ),
    Harness(
        "kilo-code", "sqlite",
        {"linux": "%KILO_DB%|%D%/kilo/kilo.db", "darwin": "%KILO_DB%|%D%/kilo/kilo.db",
         "win32": "%D%/kilo/kilo.db"},
        reader="kilo",
        docs="https://github.com/Kilo-Org/kilocode/blob/main/packages/kilo-docs/pages/code-with-ai/agents/session-history.md",
    ),
    Harness(
        "goose", "sqlite",
        {"linux": "%D%/goose/sessions/sessions.db", "darwin": "%D%/goose/sessions/sessions.db",
         "win32": "%A%/Block/goose/data/sessions/sessions.db"},
        reader="goose",
        docs="https://github.com/aaif-goose/goose/blob/main/crates/goose/src/session/session_manager.rs",
    ),
    Harness(
        "zed", "sqlite",
        {"linux": "%D%/zed/threads/threads.db", "darwin": "%H%/Library/Application Support/Zed/threads/threads.db",
         "win32": "%L%/Zed/threads/threads.db"},
        reader="zed",
        docs="https://github.com/zed-industries/zed/blob/main/crates/agent/src/db.rs",
    ),
    Harness(
        "crush", "sqlite",
        {"linux": "%CRUSH_GLOBAL_DATA%|%D%/crush/crush.db", "darwin": "%D%/crush/crush.db",
         "win32": "%L%/crush/crush.db"},
        reader="crush",
        docs="https://github.com/charmbracelet/crush/blob/main/internal/db/migrations/20250424200609_initial.sql",
    ),
    Harness(
        "continue", "json-dir",
        {"linux": "%CONTINUE_GLOBAL_DIR%/sessions|%H%/.continue/sessions",
         "darwin": "%CONTINUE_GLOBAL_DIR%/sessions|%H%/.continue/sessions",
         "win32": "%CONTINUE_GLOBAL_DIR%/sessions|%H%/.continue/sessions"},
        reader="continue",
        docs="https://github.com/continuedev/continue/blob/main/core/util/history.ts",
    ),
    Harness(
        "cline", "task-dirs",
        {"linux": "%C%/Code/User/globalStorage/saoudrizwan.claude-dev/tasks",
         "darwin": "%H%/Library/Application Support/Code/User/globalStorage/saoudrizwan.claude-dev/tasks",
         "win32": "%A%/Code/User/globalStorage/saoudrizwan.claude-dev/tasks"},
        reader="cline",
        docs="https://github.com/cline/cline/blob/main/apps/vscode/src/core/storage/disk.ts",
    ),
    Harness(
        "roo-code", "task-dirs",
        {"linux": "%C%/Code/User/globalStorage/rooveterinaryinc.roo-cline/tasks",
         "darwin": "%H%/Library/Application Support/Code/User/globalStorage/rooveterinaryinc.roo-cline/tasks",
         "win32": "%A%/Code/User/globalStorage/rooveterinaryinc.roo-cline/tasks"},
        reader="cline",
        docs="https://github.com/RooCodeInc/Roo-Code",
    ),
    Harness(
        "openhands", "conv-dirs",
        {"linux": "%OPENHANDS_CONVERSATIONS_DIR%|%H%/.openhands/conversations",
         "darwin": "%H%/.openhands/conversations", "win32": "%H%/.openhands/conversations"},
        reader="openhands",
        docs="https://github.com/All-Hands-AI/OpenHands",
    ),
    Harness(
        "aider", "markdown",
        {"linux": "%AIDER_CHAT_HISTORY_FILE%|%CWD%/.aider.chat.history.md",
         "darwin": "%CWD%/.aider.chat.history.md", "win32": "%CWD%/.aider.chat.history.md"},
        reader="aider",
        docs="https://aider.chat/docs/config/options.html",
        why="one history file per repository, so it is found from the project, not from home",
    ),
    # Detected, listed, and left alone: the format is closed or locked.
    Harness(
        "copilot-cli", "conv-dirs",
        {"linux": "%COPILOT_HOME%|%H%/.copilot/session-state", "darwin": "%H%/.copilot/session-state",
         "win32": "%H%/.copilot/session-state"},
        evidence="inferred",
        docs="https://github.com/github/copilot-cli",
        why="event names are known but the payload keys are not published; `medha probe` first",
    ),
    Harness(
        "cursor", "sqlite",
        {"linux": "%C%/Cursor/User/globalStorage/state.vscdb",
         "darwin": "%H%/Library/Application Support/Cursor/User/globalStorage/state.vscdb",
         "win32": "%A%/Cursor/User/globalStorage/state.vscdb"},
        evidence="inferred",
        docs="https://cursor.com",
        why="composer bubbles live in an undocumented key/value table; the mapping changes between releases",
    ),
    Harness(
        "warp", "sqlite",
        {"linux": "%S%/warp-terminal/warp.sqlite", "darwin": "%H%/Library/Application Support/dev.warp.Warp-Stable/warp.sqlite",
         "win32": "%L%/warp/Warp/warp.sqlite"},
        evidence="inferred",
        docs="https://docs.warp.dev/terminal/sessions/session-restoration",
        why="conversations are a serialised closed payload inside `agent_conversations.conversation_data`",
    ),
    Harness(
        "antigravity", "conv-dirs",
        {"linux": "%H%/.gemini/antigravity/conversations", "darwin": "%H%/.gemini/antigravity/conversations",
         "win32": "%H%/.gemini/antigravity/conversations"},
        evidence="inferred",
        docs="https://antigravity.google",
        why="one protobuf per conversation with no published schema",
    ),
    Harness(
        "windsurf", "conv-dirs",
        {"linux": "%H%/.codeium/windsurf/cascade", "darwin": "%H%/.codeium/windsurf/cascade",
         "win32": "%H%/.codeium/windsurf/cascade"},
        evidence="inferred",
        docs="https://github.com/Exafunction/codeium/issues/127",
        why="each conversation is an encrypted protobuf keyed by its own UUID",
    ),
    Harness(
        "factory-droid", "jsonl",
        {"linux": "%H%/.factory/sessions", "darwin": "%H%/.factory/sessions",
         "win32": "%H%/.factory/sessions"},
        evidence="inferred",
        docs="https://github.com/Factory-AI/factory/blob/main/docs/reference/hooks-reference.mdx",
        why="JSONL confirmed, field names not: verify a live file before writing a parser",
    ),
    Harness(
        "amp", "cloud",
        {"linux": "", "darwin": "", "win32": ""},
        evidence="verified",
        docs="https://ampcode.com/docs/threads",
        why="cloud only: threads export as Markdown at ampcode.com/threads/<id>.md, there is nothing local",
    ),
)


def _platform() -> str:
    if sys.platform.startswith("win"):
        return "win32"
    if sys.platform == "darwin":
        return "darwin"
    return "linux"


def _home_defaults(home: Path | None = None) -> dict[str, str]:
    """XDG/APPDATA defaults. With an explicit home, the ambient env is ignored:
    a caller that names a home wants that home, not this machine's real dirs."""
    if home is None:
        home = Path.home()
        data = Path(os.environ.get("XDG_DATA_HOME") or home / ".local" / "share")
        config = Path(os.environ.get("XDG_CONFIG_HOME") or home / ".config")
        state = Path(os.environ.get("XDG_STATE_HOME") or home / ".local" / "state")
        appdata = Path(os.environ.get("APPDATA") or home / "AppData" / "Roaming")
        local = Path(os.environ.get("LOCALAPPDATA") or home / "AppData" / "Local")
    else:
        home = Path(home)
        data = home / ".local" / "share"
        config = home / ".config"
        state = home / ".local" / "state"
        appdata = home / "AppData" / "Roaming"
        local = home / "AppData" / "Local"
    return {"H": str(home), "D": str(data), "C": str(config), "S": str(state),
            "A": str(appdata), "L": str(local), "CWD": str(Path.cwd())}


def expand_paths(harness: Harness, home: Path | None = None) -> list[Path]:
    """Every existing path for a harness, `~` and XDG included, with env overrides respected."""
    values = _home_defaults(home)
    out: list[Path] = []
    for alternative in harness.paths.get(_platform(), "").split("|"):
        alternative = alternative.strip()
        if not alternative:
            continue
        text = alternative
        for key, value in values.items():
            text = text.replace(f"%{key}%", value)
        for var in set(re.findall(r"%([A-Za-z_][A-Za-z0-9_]*)%", text)):
            # With an explicit home the ambient environment is not an answer: a test that
            # names a temporary home must not read this machine's real stores through
            # XDG_STATE_HOME or the harness's own variable. That leak is why the suite
            # passed on one box and failed on another with 227 sessions.
            set_value = "" if home is not None else os.environ.get(var)
            if not set_value:
                text = ""
                break
            text = text.replace(f"%{var}%", set_value)
        text = os.path.expandvars(text)
        if not text or "%" in text:
            continue  # an env var that is not set: skip the alternative, do not guess
        if "*" in text:  # a profile folder: `~/.config/pi/<profile>/sessions`
            for match in sorted(glob.glob(text)):
                candidate = Path(match)
                if candidate.exists() and candidate not in out:
                    out.append(candidate)
            continue
        path = Path(text).expanduser()
        if path.exists() and path not in out:
            out.append(path)
    return out


# --------------------------------------------------------------------------- readers

READERS: dict[str, str] = {}  # filled at the bottom, after the functions exist


def _jsonl_rows(path: Path):
    try:
        text = path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return
    for line in text.splitlines():
        line = line.strip()
        if not line:
            continue
        row = _json_or_none(line)
        if isinstance(row, dict):
            yield row


def _finish(session: Session) -> Session:
    """Cap what a note carries: the archive is for grepping, not for replaying."""
    session.messages = session.messages[:MAX_MESSAGES_PER_NOTE]
    session.tools = sorted(set(session.tools))[:40]
    session.files = sorted(set(session.files))[:60]
    session.commands = sorted(set(session.commands))[:20]
    if not session.title and session.messages:
        session.title = _trim(session.messages[0][1], 80)
    return session


def read_codex(path: Path) -> Session:
    """Codex CLI rollout: `{timestamp, type, payload}`, messages under `response_item`."""
    session = Session(harness="codex", session_id=path.stem, source=str(path))
    for row in _jsonl_rows(path):
        stamp = _utc(row.get("timestamp"))
        if stamp:
            session.started = session.started or stamp
            session.ended = max(session.ended, stamp)
        payload = row.get("payload") if isinstance(row.get("payload"), dict) else {}
        if row.get("type") == "session_meta":
            session.session_id = payload.get("id") or session.session_id
            session.project = session.project or payload.get("cwd", "") or ""
            continue
        if row.get("type") == "turn_context":
            session.project = session.project or payload.get("cwd", "") or ""
            session.model = session.model or payload.get("model", "") or ""
            continue
        if row.get("type") != "response_item" or payload.get("type") != "message":
            continue
        role = payload.get("role") or ""
        text = _text_blocks(payload.get("content"))
        if role in ("user", "assistant") and text:
            session.messages.append((role, _trim(text)))
    return _finish(session)


def read_gemini(path: Path) -> Session:
    """Gemini CLI: a header line, then `{type: user|gemini, content, timestamp}` records."""
    session = Session(harness="gemini-cli", session_id=path.stem, source=str(path))
    if path.suffix == ".json":
        data = _json_or_none(path.read_text(encoding="utf-8", errors="replace")) or {}
        header = data.get("sessionId") and data or {}
        records = data.get("messages") or []
        session.session_id = data.get("sessionId") or session.session_id
        session.started = _utc(data.get("startTime")) or session.started
        session.project = data.get("workspaceDir") or data.get("cwd") or ""
    else:
        rows = list(_jsonl_rows(path))
        header = rows[0] if rows else {}
        records = rows[1:] if rows else []
        session.session_id = header.get("sessionId") or session.session_id
        session.started = _utc(header.get("startTime")) or session.started
    for record in records:
        if not isinstance(record, dict) or "$set" in record:
            continue
        kind = record.get("type") or ""
        role = {"user": "user", "gemini": "assistant"}.get(kind)
        if not role:
            continue
        stamp = _utc(record.get("timestamp"))
        session.ended = max(session.ended, stamp) if stamp else session.ended
        text = _text_blocks(record.get("content")) or record.get("displayContent") or ""
        if text:
            session.messages.append((role, _trim(text)))
    return _finish(session)


def read_qwen(path: Path) -> Session:
    """Qwen Code: Claude-shaped records whose text lives in `message.parts[].text`."""
    session = Session(harness="qwen-code", session_id=path.stem, source=str(path))
    for row in _jsonl_rows(path):
        if row.get("subtype") in ("ui_telemetry", "snapshot"):
            continue
        stamp = _utc(row.get("timestamp"))
        if stamp:
            session.started = session.started or stamp
            session.ended = max(session.ended, stamp)
        session.session_id = row.get("sessionId") or session.session_id
        session.project = session.project or row.get("cwd", "") or ""
        session.model = session.model or row.get("model", "") or ""
        kind = row.get("type") or ""
        if kind == "tool_result":
            name = (row.get("toolCallResult") or {}).get("name")
            if name:
                session.tools.append(str(name))
            continue
        if kind not in ("user", "assistant"):
            continue
        message = row.get("message") or {}
        parts = message.get("parts") if isinstance(message, dict) else None
        text = _text_blocks(parts)
        if text:
            session.messages.append((kind, _trim(text)))
    return _finish(session)


def read_continue(path: Path) -> Session:
    """Continue: one JSON per session, history in `history[].message`."""
    data = _json_or_none(path.read_text(encoding="utf-8", errors="replace")) or {}
    session = Session(harness="continue", session_id=data.get("sessionId") or path.stem,
                      source=str(path))
    session.title = data.get("title") or ""
    session.project = data.get("workspaceDirectory") or ""
    index = path.parent / "sessions.json"
    stamp = ""
    if index.exists():
        for item in _json_or_none(index.read_text(encoding="utf-8", errors="replace")) or []:
            if isinstance(item, dict) and item.get("sessionId") == session.session_id:
                created = item.get("dateCreated")
                stamp = _epoch(created) if created else ""
                break
    if not stamp:
        stamp = _utc(datetime.fromtimestamp(path.stat().st_mtime, timezone.utc)
                     .isoformat().replace("+00:00", "Z"))
    session.started = session.ended = stamp
    for item in data.get("history") or []:
        message = (item or {}).get("message") or {}
        role = {"user": "user", "assistant": "assistant"}.get(message.get("role"))
        if not role:
            continue
        text = _text_blocks(message.get("content"))
        if text:
            session.messages.append((role, _trim(text)))
    return _finish(session)


def read_cline(task_dir: Path) -> Session:
    """Cline / Roo / Kilo-v4: a task folder with the API history and the UI messages."""
    api = task_dir / "api_conversation_history.json"
    ui = task_dir / "ui_messages.json"
    roles = {"user": "user", "assistant": "assistant"}
    text_path = str(task_dir).lower()
    harness = ("roo-code" if "roo-cline" in text_path
               else "kilo-code" if "kilocode" in text_path else "cline")
    session = Session(harness=harness, session_id=task_dir.name, source=str(task_dir))
    for item in _json_or_none(api.read_text(encoding="utf-8", errors="replace")) or []:
        if not isinstance(item, dict):
            continue
        role = roles.get(item.get("role"))
        text = _text_blocks(item.get("content"))
        if role and text:
            session.messages.append((role, _trim(text)))
        if item.get("ts"):
            stamp = _epoch(item["ts"])
            session.started = session.started or stamp
            session.ended = max(session.ended, stamp)
    for item in _json_or_none(ui.read_text(encoding="utf-8", errors="replace")) or []:
        if not isinstance(item, dict):
            continue
        if item.get("ts"):
            stamp = _epoch(item["ts"])
            session.started = session.started or stamp
            session.ended = max(session.ended, stamp)
        if item.get("say") == "api_req_started" and not session.model:
            payload = _json_or_none(item.get("text") or "") or {}
            session.model = payload.get("modelId") or payload.get("model") or ""
        if item.get("type") == "ask" and item.get("ask") == "tool" and item.get("text"):
            session.tools.append(str(item.get("text"))[:40])
    if not session.started and task_dir.name.isdigit():
        session.started = session.ended = _epoch(int(task_dir.name))
    return _finish(session)


def read_openhands(conv_dir: Path) -> Session:
    """OpenHands: one JSON per event, messages are `MessageEvent` with an llm_message."""
    session = Session(harness="openhands", session_id=conv_dir.name, source=str(conv_dir))
    events = sorted((conv_dir / "events").glob("event-*.json"))
    for path in events:
        event = _json_or_none(path.read_text(encoding="utf-8", errors="replace")) or {}
        if not isinstance(event, dict):
            continue
        stamp = _utc(event.get("timestamp"))
        if stamp:
            session.started = session.started or stamp
            session.ended = max(session.ended, stamp)
        if event.get("kind") != "MessageEvent":
            continue
        message = event.get("llm_message") or {}
        role = {"user": "user", "assistant": "assistant"}.get(message.get("role"))
        if not role:
            role = {"user": "user", "agent": "assistant"}.get(event.get("source") or "")
        text = _text_blocks(message.get("content")) or _text_blocks(event.get("content"))
        if role and text:
            session.messages.append((role, _trim(text)))
    return _finish(session)


def read_aider(path: Path) -> list[Session]:
    """Aider: one append-only Markdown file per repository, sessions separated by a heading."""
    sessions: list[Session] = []
    current: Session | None = None
    buffer: list[str] = []

    def flush() -> None:
        nonlocal buffer
        if current is not None and buffer:
            text = "\n".join(buffer).strip()
            if text:
                current.messages.append(("assistant", _trim(text)))
        buffer = []

    for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
        if line.startswith("# aider chat started at"):
            flush()
            if current is not None:
                sessions.append(_finish(current))
            stamp = line.replace("# aider chat started at", "").strip()
            current = Session(harness="aider", session_id=stamp.replace(" ", "T") or path.stem,
                              source=f"{path}#{stamp}")
            # Aider writes local wall-clock time with no zone: keep it as written.
            current.started = stamp[:16]
            current.project = str(path.parent)
            continue
        if current is None:
            continue
        if line.startswith("#### "):
            flush()
            current.messages.append(("user", _trim(line[5:])))
        elif line.startswith("> "):
            continue  # tool output: an archive of it is not worth the bytes
        else:
            buffer.append(line)
    flush()
    if current is not None:
        sessions.append(_finish(current))
    return sessions


def _tool_residue(payload) -> tuple[list[str], list[str], list[str]]:
    """Tool calls, reduced to names, files and commands: most of the bytes, none of the meaning."""
    tools: list[str] = []
    files: list[str] = []
    commands: list[str] = []
    calls = payload if isinstance(payload, list) else _json_or_none(payload) or []
    for call in calls if isinstance(calls, list) else []:
        if not isinstance(call, dict):
            continue
        function = call.get("function") if isinstance(call.get("function"), dict) else call
        name = function.get("name") or call.get("name") or ""
        if name:
            tools.append(str(name))
        args = function.get("arguments") or function.get("input") or {}
        if isinstance(args, str):
            args = _json_or_none(args) or {}
        if not isinstance(args, dict):
            continue
        for key in ("file_path", "path", "target_file", "notebook_path"):
            value = args.get(key)
            if isinstance(value, str) and "/" in value:
                files.append(value)
        command = args.get("command") or args.get("cmd")
        if isinstance(command, str) and command.strip():
            commands.append(_trim(command.strip(), 200))
    return tools, files, commands


def read_hermes(db: Path) -> list[Session]:
    """Hermes: metadata in `sessions`, turns in `messages`, both in one read-only SQLite.

    Messages are ordered by `id`, not by timestamp: an id is the order the agent saw them, and two
    turns can share a second. The fingerprint of a session depends on that order, so changing it
    would silently re-import every conversation.
    """
    sessions: list[Session] = []
    rows = _rows(db, "SELECT id, coalesce(source,''), coalesce(title,''), coalesce(display_name,''), "
                     "coalesce(cwd,''), coalesce(git_repo_root,''), coalesce(model,''), "
                     "coalesce(tool_names,''), started_at, ended_at FROM sessions ORDER BY rowid")
    for row in rows:
        (session_id, source, title, display, cwd, repo, model, tool_names,
         started, ended) = (list(row) + [None] * 10)[:10]
        item = Session(harness="hermes", session_id=str(session_id),
                       source=f"{db.as_posix()}#{session_id}")
        item.project = repo or cwd or display or ""
        item.model = model or ""
        item.title = _trim(title or display, 80)
        item.started = _epoch(started)
        item.ended = _epoch(ended) or item.started
        if tool_names:
            item.tools = sorted({part.strip() for part in str(tool_names).split(",") if part.strip()})
        for role, content, tool_name, tool_calls, created in _rows(
                db, "SELECT role, content, coalesce(tool_name,''), coalesce(tool_calls,''), "
                    "timestamp FROM messages WHERE session_id = ? ORDER BY id", (session_id,)):
            stamp = _epoch(created)
            if stamp:
                item.started = item.started or stamp
                item.ended = max(item.ended, stamp)
            if tool_calls:
                names, touched, ran = _tool_residue(tool_calls)
                item.tools.extend(names)
                item.files.extend(touched)
                item.commands.extend(ran)
            if tool_name:
                item.tools.append(str(tool_name))
                continue
            text = _text_blocks(content)
            if text and role in ("user", "assistant") and not text.startswith("[tool"):
                item.messages.append((role, _trim(text)))
        sessions.append(_finish(item))
    return sessions


def hermes_counts(db: Path) -> dict:
    """Row counts, and whether the file is a database at all: a store we cannot read says so."""
    if not _readable_sqlite(db):
        return {"sessions": 0, "messages": 0, "session_model_usage": 0, "parseable": False}
    out = {"parseable": True}
    for table in ("sessions", "messages", "session_model_usage"):
        rows = _rows(db, f"SELECT COUNT(*) FROM {table}")
        out[table] = rows[0][0] if rows else 0
    return out


def _read_opencode_shape(db: Path, harness: str) -> list[Session]:
    """OpenCode and Kilo share a schema that moved: v2 (`session_v2`/`session_message`) and v1
    (`session`/`message`/`part`). Both are read, in that order, because a running install can have
    either and a silent zero is the one answer that is always wrong."""
    tables = {row[0] for row in _rows(db, "SELECT name FROM sqlite_master WHERE type='table'")}
    if "session_v2" in tables and "session_message" in tables:
        return _read_opencode_v2(db, harness)
    return _read_opencode_v1(db, harness)


def _read_opencode_v2(db: Path, harness: str) -> list[Session]:
    sessions: dict[str, Session] = {}
    columns = _columns(db, "session_v2")
    selected = [c for c in ("id", "title", "directory", "time_created", "time_updated", "model")
                if c in columns]
    for row in _rows(db, f"SELECT {', '.join(selected)} FROM session_v2 ORDER BY time_created"):
        row = dict(zip(selected, row))
        session_id = row.get("id")
        title = row.get("title")
        directory = row.get("directory")
        created = row.get("time_created")
        updated = row.get("time_updated") or created
        model = row.get("model")
        session = Session(harness=harness, session_id=str(session_id),
                          source=f"{db}#{session_id}", title=(title or "")[:120],
                          project=directory or "")
        session.started = _epoch(created) or ""
        session.ended = _epoch(updated) or session.started
        model_data = _json_or_none(model) if isinstance(model, str) else model
        if isinstance(model_data, dict):
            session.model = str(model_data.get("id") or "")
        sessions[str(session_id)] = session
    if not sessions:
        total = _rows(db, "SELECT COUNT(*) FROM session_v2")
        if total and total[0][0]:
            raise ValueError(f"{total[0][0]} sessions in session_v2 but none could be read "
                             f"(columns: {sorted(columns)})")
        return []
    for session_id, kind, seq, stamp, data in _rows(
            db, "SELECT session_id, type, seq, time_created, data FROM session_message "
                "ORDER BY session_id, seq"):
        session = sessions.get(str(session_id))
        if session is None:
            continue
        payload = _json_or_none(data) if isinstance(data, str) else data
        if stamp:
            session.started = session.started or _epoch(stamp)
            session.ended = max(session.ended, _epoch(stamp) or "")
        if kind in ("user", "assistant"):
            text = _text_blocks(payload) if not isinstance(payload, dict) else (
                _text_blocks(payload.get("text")) or _text_blocks(payload.get("content")) or
                _text_blocks(payload.get("parts")))
            if text:
                session.messages.append((kind, _trim(text)))
    return [_finish(s) for s in sessions.values()]


def _read_opencode_v1(db: Path, harness: str) -> list[Session]:
    """The pre-v2 schema: `session` / `message(data JSON)` / `part(data JSON)`."""
    sessions: dict[str, Session] = {}
    columns = _columns(db, "session")
    selected = [c for c in ("id", "title", "directory", "time_created") if c in columns]
    for row in _rows(db, f"SELECT {', '.join(selected)} FROM session ORDER BY time_created"):
        row = dict(zip(selected, row))
        session_id = row.get("id")
        session = Session(harness=harness, session_id=str(session_id),
                          source=f"{db}#{session_id}",
                          title=(row.get("title") or "")[:120], project=row.get("directory") or "")
        session.started = _epoch(row.get("time_created")) or ""
        sessions[str(session_id)] = session
    if not sessions:
        total = _rows(db, "SELECT COUNT(*) FROM session")
        if total and total[0][0]:
            raise ValueError(f"{total[0][0]} sessions in `session` but none could be read")
        return []
    for session_id, role, text, stamp in _rows(
            db, "SELECT m.session_id, json_extract(m.data,'$.role'), "
                "json_extract(p.data,'$.text'), m.time_created "
                "FROM message m LEFT JOIN part p ON p.message_id = m.id "
                "AND json_extract(p.data,'$.type') = 'text' ORDER BY m.time_created"):
        session = sessions.get(str(session_id))
        if session is None:
            continue
        if stamp:
            session.started = session.started or _epoch(stamp)
            session.ended = max(session.ended, _epoch(stamp) or "")
        if role in ("user", "assistant") and text:
            session.messages.append((role, _trim(str(text))))
    return [_finish(s) for s in sessions.values()]


def read_opencode(db: Path) -> list[Session]:
    return _read_opencode_shape(db, "opencode")


def read_kilo(db: Path) -> list[Session]:
    return _read_opencode_shape(db, "kilo-code")


def read_goose(db: Path) -> list[Session]:
    """Goose: `sessions` + `messages(content_json)` in one SQLite."""
    sessions: dict[str, Session] = {}
    for session_id, name, working_dir, created in _rows(
            db, "SELECT id, name, working_dir, created_at FROM sessions"):
        session = Session(harness="goose", session_id=str(session_id),
                          source=f"{db}#{session_id}", title=(name or "")[:120],
                          project=working_dir or "")
        session.started = _utc(str(created)) if created else ""
        sessions[str(session_id)] = session
    for session_id, role, content, stamp in _rows(
            db, "SELECT session_id, role, content_json, created_timestamp FROM messages "
                "ORDER BY created_timestamp"):
        session = sessions.get(str(session_id))
        if session is None:
            continue
        block = _json_or_none(content) if isinstance(content, str) else content
        text = _text_blocks(block)
        if role in ("user", "assistant") and text:
            session.messages.append((role, _trim(text)))
        if stamp:
            session.started = session.started or _epoch(stamp)
            session.ended = max(session.ended, _epoch(stamp) or "")
    return [_finish(s) for s in sessions.values()]


def read_crush(db: Path) -> list[Session]:
    """Crush: one SQLite per project, `messages.parts` holds a JSON array of blocks."""
    sessions: dict[str, Session] = {}
    for session_id, title, created in _rows(db, "SELECT id, title, created_at FROM sessions"):
        session = Session(harness="crush", session_id=str(session_id),
                          source=f"{db}#{session_id}", title=(title or "")[:120],
                          project=str(db.parent.parent))
        session.started = _epoch(created) or ""
        sessions[str(session_id)] = session
    for session_id, role, parts, stamp in _rows(
            db, "SELECT session_id, role, parts, created_at FROM messages ORDER BY created_at"):
        session = sessions.get(str(session_id))
        if session is None:
            continue
        text = _text_blocks(_json_or_none(parts) if isinstance(parts, str) else parts)
        if role in ("user", "assistant") and text:
            session.messages.append((role, _trim(text)))
        if stamp:
            session.started = session.started or _epoch(stamp)
            session.ended = max(session.ended, _epoch(stamp) or "")
    return [_finish(s) for s in sessions.values()]


def read_zed(db: Path) -> list[Session]:
    """Zed: threads as Zstd-compressed JSON blobs. Without zstd the store is reported, not faked."""
    try:  # Python 3.14 ships zstd in the standard library; earlier versions need the package
        from compression import zstd as _zstd  # type: ignore

        decompress = _zstd.decompress
    except Exception:
        try:
            import zstandard as _zstandard

            decompress = lambda blob: _zstandard.ZstdDecompressor().decompress(blob)
        except Exception:
            raise NotImplementedError(
                "Zed threads are zstd-compressed: install `zstandard` (or use Python 3.14) to read them")
    sessions: list[Session] = []
    for thread_id, summary, created, updated, data_type, blob in _rows(
            db, "SELECT id, summary, created_at, updated_at, data_type, data FROM threads"):
        payload = blob if data_type != "zstd" else decompress(blob)
        thread = _json_or_none(payload.decode("utf-8", "replace") if isinstance(payload, bytes) else payload) or {}
        session = Session(harness="zed", session_id=str(thread_id), source=f"{db}#{thread_id}",
                          title=(summary or thread.get("summary") or "")[:120],
                          project=", ".join(thread.get("folder_paths") or []))
        session.started = _utc(str(created)) if created else ""
        session.ended = _utc(str(updated)) if updated else session.started
        for message in thread.get("messages") or []:
            if not isinstance(message, dict):
                continue
            for kind, body in message.items():
                role = {"User": "user", "Agent": "assistant"}.get(kind)
                if role and isinstance(body, dict):
                    text = _text_blocks(body.get("content"))
                    if text:
                        session.messages.append((role, _trim(text)))
        sessions.append(_finish(session))
    return sessions


def read_copilot(path: Path) -> Session:
    """Copilot CLI: event names are documented, payload keys are not — say so in the note."""
    session = Session(harness="copilot-cli", session_id=path.parent.name, source=str(path),
                      confidence="inferred")
    for row in _jsonl_rows(path):
        kind = str(row.get("type") or row.get("event") or "")
        stamp = _utc(row.get("timestamp"))
        if stamp:
            session.started = session.started or stamp
            session.ended = max(session.ended, stamp)
        role = {"user.message": "user", "assistant.message": "assistant",
                "user": "user", "assistant": "assistant"}.get(kind)
        if not role:
            continue
        text = _deep_text(row.get("data") or row.get("payload") or row)
        if text:
            session.messages.append((role, _trim(text)))
    return _finish(session)


def _claude_files(root: Path) -> list[Path]:
    return sorted(root.rglob("*.jsonl"))

def _epoch(value) -> str:
    """Epoch to stamp: seconds or milliseconds, because harnesses disagree on the unit."""
    try:
        number = float(value)
    except (TypeError, ValueError):
        return ""
    if number > 1e11:  # milliseconds (Cline, VS Code tasks, Continue's dateCreated)
        number /= 1000
    try:
        return datetime.fromtimestamp(number, timezone.utc).strftime("%Y-%m-%d %H:%M")
    except (OSError, OverflowError, ValueError):
        return ""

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


def read_pi(path: Path) -> Session:
    """Pi v3: a header line and a tree of entries; only the active branch is the conversation."""
    rows = list(_jsonl_rows(path))
    if not rows:
        return _finish(Session(harness="pi", session_id=path.stem, source=str(path)))
    header = rows[0]
    session = Session(harness="pi", session_id=str(header.get("id") or path.stem),
                      source=str(path), project=str(header.get("cwd") or ""))
    session.started = _utc(header.get("timestamp")) or ""
    session.ended = session.started
    entries = [row for row in rows[1:] if row.get("id")]
    by_id = {str(row["id"]): row for row in entries}
    active: list[dict] = []
    cursor = entries[-1] if entries else None
    seen: set[str] = set()
    while isinstance(cursor, dict):
        entry_id = str(cursor.get("id"))
        if entry_id in seen:
            break
        seen.add(entry_id)
        active.append(cursor)
        parent = cursor.get("parentId")
        cursor = by_id.get(str(parent)) if parent else None
    for entry in reversed(active):  # root first
        kind = entry.get("type")
        stamp = _utc(entry.get("timestamp"))
        if stamp:
            session.started = session.started or stamp
            session.ended = max(session.ended, stamp)
        if kind == "session_info" and entry.get("name"):
            session.title = _trim(str(entry["name"]), 80)
        elif kind == "model_change":
            session.model = str(entry.get("modelId") or session.model)
        elif kind == "message" and isinstance(entry.get("message"), dict):
            message = entry["message"]
            role = message.get("role")
            session.model = str(message.get("model") or session.model)
            text = _text_blocks(message.get("content"))
            if role in ("user", "assistant") and text:
                session.messages.append((role, _trim(text)))
    return _finish(session)


READERS.update({
    "claude-code": read_claude_code,
    "codex": read_codex,
    "gemini": read_gemini,
    "qwen": read_qwen,
    "continue": read_continue,
    "cline": read_cline,
    "openhands": read_openhands,
    "aider": read_aider,
    "hermes": read_hermes,
    "opencode": read_opencode,
    "kilo": read_kilo,
    "goose": read_goose,
    "crush": read_crush,
    "zed": read_zed,
    "copilot-cli": read_copilot,
    "pi": read_pi,
})


# --------------------------------------------------------------------------- detection


def _count(harness: Harness, path: Path) -> int:
    if harness.kind == "jsonl":
        if path.is_file():
            return 1
        return sum(1 for p in path.rglob(harness.pattern))
    if harness.kind == "json-dir":
        return sum(1 for p in path.glob("*.json") if p.name != "sessions.json")
    if harness.kind == "task-dirs":
        return sum(1 for d in path.iterdir() if (d / "api_conversation_history.json").exists())
    if harness.kind == "conv-dirs":
        if path.is_dir() and (path / "events").is_dir():
            return 1
        return sum(1 for d in path.iterdir() if d.is_dir())
    if harness.kind == "markdown":
        return 1
    if harness.kind == "sqlite":
        known = {"hermes": ("sessions",), "opencode": ("session", "session_v2"),
                 "kilo": ("session", "session_v2"), "goose": ("sessions",),
                 "crush": ("sessions",), "zed": ("threads",)}.get(harness.name, ())
        tables = {row[0] for row in _rows(path, "SELECT name FROM sqlite_master WHERE type='table'")}
        for table in known:
            if table in tables:  # the schema moves; the first table that exists is the store
                rows = _rows(path, f"SELECT COUNT(*) FROM {table}")
                return rows[0][0] if rows else 0
        return 0
    return 0


def _readable_sqlite(path: Path) -> bool:
    try:
        with _sqlite_ro(path) as conn:
            conn.execute("SELECT name FROM sqlite_master LIMIT 1").fetchone()
        return True
    except (sqlite3.Error, OSError):
        return False


def _size(paths: list[Path]) -> int:
    total = 0
    for path in paths:
        if path.is_file():
            total += path.stat().st_size
        else:
            total += sum(p.stat().st_size for p in path.rglob("*") if p.is_file())
    return total


def detect(home: Path | None = None) -> list[dict]:
    """Every store this machine has, what it holds, and whether this build can read it."""
    found = []
    for harness in HARNESSES:
        if harness.kind == "cloud":
            # Nothing local to find: Amp lives on its own servers and exports Markdown by URL.
            continue
        for path in expand_paths(harness, home):
            if harness.kind == "sqlite" and not _readable_sqlite(path):
                found.append({"harness": harness.name, "path": str(path), "sessions": 0,
                              "bytes": path.stat().st_size if path.exists() else 0,
                              "parseable": False, "evidence": harness.evidence,
                              "why": "not a readable SQLite database", "docs": harness.docs})
                continue
            try:
                sessions = _count(harness, path)
                size = _size([path])
            except (OSError, sqlite3.Error):
                continue
            if sessions == 0 and size == 0:
                continue
            found.append({
                "harness": harness.name,
                "path": str(path),
                "sessions": sessions,
                "bytes": size,
                "parseable": bool(harness.reader),
                "evidence": harness.evidence,
                "why": harness.why,
                "docs": harness.docs,
            })
    return found


def collect(home: Path | None = None, only: tuple[str, ...] = ()) -> tuple[list[Session], list[dict]]:
    """Read every parseable store. Returns the sessions and the report of what was skipped."""
    sessions: list[Session] = []
    skipped: list[dict] = []
    if only:  # a typo in --only must not read nothing in silence
        unknown = sorted(set(only) - {h.name for h in HARNESSES})
        if unknown:
            raise ValueError(f"unknown harness(es): {', '.join(unknown)}. "
                             f"Known: {', '.join(h.name for h in HARNESSES)}")
    for item in detect(home):
        harness = next((h for h in HARNESSES if h.name == item["harness"]), None)
        if harness is None:
            continue
        if only and harness.name not in only:
            continue
        if not item["parseable"]:
            skipped.append({"harness": harness.name, "path": item["path"],
                            "reason": harness.why or "no reader yet", "sessions": item["sessions"]})
            continue
        path = Path(item["path"])
        try:
            if harness.kind == "jsonl":
                files = [path] if path.is_file() else sorted(path.rglob(harness.pattern))
                for file in files:
                    session = READERS[harness.reader](file)
                    sessions.extend(session if isinstance(session, list) else [session])
            elif harness.kind == "json-dir":
                for file in sorted(path.glob("*.json")):
                    if file.name == "sessions.json":
                        continue
                    session = READERS[harness.reader](file)
                    sessions.extend(session if isinstance(session, list) else [session])
            elif harness.kind == "task-dirs":
                for folder in sorted(path.iterdir()):
                    if (folder / "api_conversation_history.json").exists():
                        session = READERS[harness.reader](folder)
                        sessions.extend(session if isinstance(session, list) else [session])
            elif harness.kind == "conv-dirs":
                if (path / "events").is_dir():
                    sessions.extend(READERS[harness.reader](path))
                else:
                    for folder in sorted(path.iterdir()):
                        if folder.is_dir():
                            sessions.extend(READERS[harness.reader](folder))
            elif harness.kind == "markdown":
                sessions.extend(READERS[harness.reader](path))
            elif harness.kind == "sqlite":
                sessions.extend(READERS[harness.reader](path))
        except NotImplementedError as exc:
            skipped.append({"harness": harness.name, "path": str(path), "reason": str(exc),
                            "sessions": item["sessions"]})
        except (OSError, sqlite3.Error, ValueError) as exc:
            skipped.append({"harness": harness.name, "path": str(path),
                            "reason": f"unreadable: {exc}", "sessions": item["sessions"]})
    return sessions, skipped
