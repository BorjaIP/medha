"""Read and write the Medha board: one Markdown note per project in the vault.

The format is the one in ``docs/protocol.md``: ``<vault>/medha/<project>/project.md``,
one ``- [ ] #task key::value`` line per task and an indented block under it. Only the
standard library is used and only paths under the configured vault are touched, so the
plugin needs no service, database or network.
"""

from __future__ import annotations

import os
import re
import tempfile
from datetime import date
from pathlib import Path

STATUSES = ("backlog", "in-progress", "review", "done", "blocked")
PRIORITIES = ("high", "medium", "low")
TYPES = ("feature", "fix", "research", "review", "chore")

# A log whose last dated entry is older than this is reported by status_report(), the same
# threshold scripts/medha-status.sh uses.
STALE_LOG_DAYS = 31

_SLUG_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")
_TASK_LINE_RE = re.compile(r"^- \[[ xX]\] #task(?:\s|$)")
_CHECKBOX_RE = re.compile(r"^- \[[ xX]\]")
_CHECKED_RE = re.compile(r"^- \[[xX]\]")
_FIELD_RE = re.compile(r"\b(\w+)::(\S+)")
_STATUS_FIELD_RE = re.compile(r"\bstatus::\S+")
_TASK_HEADING_RE = re.compile(r"^##\s+Tasks\s*$")
_BLOCK_LINE_RE = re.compile(r"^  \*\*(Title|Description|Acceptance|Run|Trace|Note):\*\*\s?(.*)$")
_DATED_ENTRY_RE = re.compile(r"^(?:- |## )(\d{4}-\d{2}-\d{2})(?:\s|$)")
# Wrapped in backticks on write: Obsidian reads a bare <tag> as an unclosed HTML tag and
# stops rendering the rest of the note (protocol.md section 10).
_TAG_LIKE_RE = re.compile(r"</?[A-Za-z][A-Za-z0-9._:-]*(?:[ \t][^<>`]*)?/?>")
# A whole element (`<b>x</b>`) is wrapped once: wrapping each tag on its own leaves the
# pair split across two code spans, which reads as garbage in the note.
_TAG_RUN_RE = re.compile(r"</?[A-Za-z][^<>`]*?>[^<>`]+?</[A-Za-z][^<>`]*?>")


class MedhaError(Exception):
    """A problem the caller can fix: bad slug, missing project, missing config."""


# ─── Configuration ───────────────────────────────────────────────────────────


def config_path() -> Path:
    """``${XDG_CONFIG_HOME:-~/.config}/medha/config.md`` (protocol.md section 1)."""
    base = os.environ.get("XDG_CONFIG_HOME") or os.path.join(os.path.expanduser("~"), ".config")
    return Path(base) / "medha" / "config.md"


def _clean_value(raw: str) -> str:
    """Strip spaces, a trailing `` # comment`` and one pair of quotes from a YAML scalar."""
    value = raw.strip()
    comment = value.find(" #")
    if comment != -1:
        value = value[:comment].rstrip()
    if len(value) >= 2 and value[0] == value[-1] and value[0] in "\"'":
        value = value[1:-1]
    return value.strip()


def vault_root() -> Path:
    """The vault read from ``vault:`` in the config file; raises MedhaError when unusable."""
    path = config_path()
    if not path.is_file():
        raise MedhaError(
            f"no Medha config at {path}: add 'vault: <path>' to it (or run /medha-init)")
    vault = ""
    for line in path.read_text(encoding="utf-8-sig").splitlines():
        if line.startswith("vault:"):
            vault = _clean_value(line[len("vault:"):])
            break
    if not vault:
        raise MedhaError(f"no 'vault:' value in {path}")
    root = Path(os.path.expanduser(vault))
    if not root.is_dir():
        raise MedhaError(f"vault not found: {root} (from {path})")
    return root


# ─── Parsing ─────────────────────────────────────────────────────────────────


def read_frontmatter(text: str) -> dict[str, str]:
    """The ``key: value`` scalars of a YAML frontmatter block; nested lists are ignored."""
    lines = text.splitlines()
    if not lines or lines[0].strip() != "---":
        return {}
    out: dict[str, str] = {}
    for line in lines[1:]:
        if line.strip() == "---":
            break
        key, sep, value = line.partition(":")
        if sep and key and not key.startswith((" ", "\t")):
            out[key.strip()] = _clean_value(value)
    return out


def _tasks_start(lines: list[str]) -> int:
    """Line after the ``## Tasks`` heading, or after the frontmatter when it is absent."""
    start = 0
    if lines and lines[0].strip() == "---":
        for i in range(1, len(lines)):
            if lines[i].strip() == "---":
                start = i + 1
                break
    for i in range(start, len(lines)):
        if _TASK_HEADING_RE.match(lines[i]):
            return i + 1
    return start


def _block_fields(block: list[str]) -> dict[str, str]:
    """``**Field:**`` values; an indented line below one continues it."""
    out: dict[str, str] = {}
    current = ""
    for line in block:
        match = _BLOCK_LINE_RE.match(line)
        if match:
            current = match.group(1).lower()
            out[current] = match.group(2).strip()
        elif current and line.strip():
            out[current] = (out[current] + " " + line.strip()).strip()
    return out


def parse_tasks(text: str) -> list[dict]:
    """Every task below ``## Tasks``, with the line indexes needed to edit it in place."""
    lines = text.splitlines()
    tasks: list[dict] = []
    fence = False
    i = _tasks_start(lines)
    while i < len(lines):
        line = lines[i]
        if line.startswith("```"):
            fence = not fence
            i += 1
            continue
        if fence or not _TASK_LINE_RE.match(line):
            i += 1
            continue
        fields = {key: value for key, value in _FIELD_RE.findall(line)}
        block: list[str] = []
        j = i + 1
        while j < len(lines) and lines[j].startswith("  "):
            block.append(lines[j])
            j += 1
        values = _block_fields(block)
        tasks.append({
            "slug": fields.get("slug", ""),
            "owner": fields.get("owner", ""),
            "status": fields.get("status", ""),
            "priority": fields.get("priority", ""),
            "type": fields.get("type", ""),
            "title": values.get("title", ""),
            "description": values.get("description", ""),
            "acceptance": values.get("acceptance", ""),
            "run": values.get("run", ""),
            "trace": values.get("trace", ""),
            "note": values.get("note", ""),
            "checked": bool(_CHECKED_RE.match(line)),
            "line": i,
            "block_end": j - 1,
        })
        i = j
    return tasks


# ─── Projects ────────────────────────────────────────────────────────────────


def _project_entries(root: Path) -> list[tuple[Path, dict[str, str], str]]:
    """``(path, frontmatter, text)`` for every ``medha/*/project.md``."""
    folder = root / "medha"
    if not folder.is_dir():
        return []
    entries: list[tuple[Path, dict[str, str], str]] = []
    for path in sorted(folder.glob("*/project.md")):
        if path.is_file():
            text = path.read_text(encoding="utf-8-sig")
            entries.append((path, read_frontmatter(text), text))
    return entries


def _project_slug(path: Path, frontmatter: dict[str, str]) -> str:
    """The ``project:`` field is canonical; the folder name is the fallback."""
    return frontmatter.get("project") or path.parent.name


def _find_project(root: Path, project: str) -> tuple[Path, dict[str, str], str]:
    entries = _project_entries(root)
    for path, frontmatter, text in entries:
        if _project_slug(path, frontmatter) == project or path.parent.name == project:
            return path, frontmatter, text
    available = ", ".join(sorted({_project_slug(p, f) for p, f, _ in entries})) or "none"
    raise MedhaError(
        f"project '{project}' not found in {root / 'medha'} (available: {available})")


# ─── Public operations ───────────────────────────────────────────────────────


def project_for_repo(repo: str) -> str | None:
    """The project whose frontmatter ``repo:`` matches ``owner/name``, if any.

    The slug travels between machines, an absolute path does not: the same board
    is read from Arch (``/home/borja/projects/medha``) and from Lilith
    (``/home/bis/work/medha``), so a path cannot be the key.
    """
    root = vault_root()
    want = repo.strip().lower().rstrip("/")
    if want.endswith(".git"):
        want = want[:-4]
    for path, frontmatter, _ in _project_entries(root):
        declared = (frontmatter.get("repo") or "").strip().lower().rstrip("/")
        if declared.endswith(".git"):
            declared = declared[:-4]
        if not declared:
            continue
        if declared == want:
            return _project_slug(path, frontmatter)
        # A board written before the slug rule may carry an absolute path.
        if want.endswith("/" + "/".join(declared.split("/")[-2:])):
            return _project_slug(path, frontmatter)
        if declared.endswith("/" + "/".join(want.split("/")[-2:])):
            return _project_slug(path, frontmatter)
    return None


def repo_of(path: str) -> str:
    """``owner/name`` of the git repository at ``path``, read from its remote.

    Accepts a file path (its own repository) and returns '' when there is none,
    so a caller can pass its working directory and get the project for free.
    """
    import subprocess
    target = Path(path)
    if target.is_file():
        target = target.parent
    if not target.is_dir():
        return ""
    try:
        url = subprocess.run(
            ["git", "-C", str(target), "remote", "get-url", "origin"],
            capture_output=True, text=True, timeout=5).stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return ""
    if not url:
        return ""
    url = url.rstrip("/")
    if url.endswith(".git"):
        url = url[:-4]
    for sep in ("://", ":"):
        if sep in url:
            tail = url.split(sep, 1)[1]
            parts = [x for x in tail.split("/") if x]
            if len(parts) >= 3:  # host/owner/name
                return f"{parts[-2]}/{parts[-1]}"
            if sep == ":" and len(parts) >= 2:  # user@host:owner/name
                return f"{parts[-2]}/{parts[-1]}"
    parts = [x for x in url.split("/") if x]
    return f"{parts[-2]}/{parts[-1]}" if len(parts) >= 2 else ""


def list_tasks(project: str | None = None, status: str | None = None,
               repo: str | None = None) -> list[dict]:
    """Tasks of one project or of the whole vault, optionally filtered by status.

    ``repo`` narrows to the project whose frontmatter links that repository, so
    an agent can ask "what am I working on" with its own cwd.
    """
    root = vault_root()
    if status is not None and status not in STATUSES:
        raise MedhaError(f"unknown status '{status}' (expected one of: {', '.join(STATUSES)})")
    if repo and project is None:
        project = project_for_repo(repo)
        if project is None:
            raise MedhaError(
                f"no project in {root / 'medha'} declares repo: {repo} "
                f"(add 'repo: {repo}' to its project.md frontmatter)")
    entries = [_find_project(root, project)] if project is not None else _project_entries(root)
    out: list[dict] = []
    for path, frontmatter, text in entries:
        slug = _project_slug(path, frontmatter)
        for task in parse_tasks(text):
            if status is not None and task["status"] != status:
                continue
            out.append({
                "project": slug,
                "slug": task["slug"],
                "status": task["status"] or "unknown",
                "priority": task["priority"],
                "title": task["title"],
            })
    return out


def add_task(
    project: str,
    title: str,
    slug: str | None = None,
    priority: str = "medium",
    type: str = "chore",
    description: str = "",
    acceptance: str = "",
) -> dict:
    """Append a backlog task owned by the agent to the project note."""
    raw_title = " ".join(str(title).split())
    title = _safe_text(raw_title)
    if not title:
        raise MedhaError("title is required")
    if priority not in PRIORITIES:
        raise MedhaError(f"unknown priority '{priority}' (expected one of: {', '.join(PRIORITIES)})")
    if type not in TYPES:
        raise MedhaError(f"unknown type '{type}' (expected one of: {', '.join(TYPES)})")
    # The slug comes from the title before the backticks are added, so it stays readable.
    slug = (slug or _slugify(raw_title)).strip()
    if not _SLUG_RE.match(slug):
        raise MedhaError(
            f"slug '{slug}' is not kebab-case (pattern: ^[a-z0-9]+(-[a-z0-9]+)*$)")

    root = vault_root()
    path, frontmatter, text = _find_project(root, project)
    project_slug = _project_slug(path, frontmatter)
    tasks = parse_tasks(text)
    if any(task["slug"] == slug for task in tasks):
        raise MedhaError(f"slug '{slug}' already exists in project '{project_slug}'")

    lines = text.splitlines()
    block = _render_task(slug, title, priority, type, description, acceptance)
    heading = next((i for i, line in enumerate(lines) if _TASK_HEADING_RE.match(line)), None)
    if tasks:
        at = tasks[-1]["block_end"] + 1
    elif heading is not None:
        at = heading + 1
        while at < len(lines) and not lines[at].strip():
            at += 1
    else:
        while lines and not lines[-1].strip():
            lines.pop()
        lines.extend(["", "## Tasks", ""])
        at = len(lines)
    insert = list(block)
    if at > 0 and lines[at - 1].strip():
        insert.insert(0, "")
    if at < len(lines) and lines[at].strip():
        insert.append("")
    lines[at:at] = insert
    _write_note(path, lines, text.endswith("\n") or not text)

    return {
        "project": project_slug,
        "slug": slug,
        "status": "backlog",
        "priority": priority,
        "title": title,
        "path": str(path),
    }


def done_task(project: str, slug: str, trace: str, run: str = "") -> dict:
    """Close a task: checkbox, ``status::done``, and the Run/Trace receipt."""
    trace = _safe_text(trace)
    if not trace:
        raise MedhaError("trace is required: point at the evidence (a commit, a diffstat, a test run)")
    run = _safe_text(run)

    root = vault_root()
    path, frontmatter, text = _find_project(root, project)
    project_slug = _project_slug(path, frontmatter)
    tasks = parse_tasks(text)
    task = next((t for t in tasks if t["slug"] == slug), None)
    if task is None:
        known = ", ".join(t["slug"] for t in tasks) or "none"
        raise MedhaError(f"task '{slug}' not found in project '{project_slug}' (tasks: {known})")

    lines = text.splitlines()
    start, end = task["line"], task["block_end"]
    already_done = task["status"] == "done" and task["checked"]
    before = "\n".join(lines[start:end + 1])

    head = _CHECKBOX_RE.sub("- [x]", lines[start], count=1)
    if "status::" not in head:
        raise MedhaError(f"task '{slug}' has no status:: field, so it cannot be closed")
    head = _STATUS_FIELD_RE.sub("status::done", head, count=1)

    block = lines[start + 1:end + 1]
    if run:
        block = _set_block_line(block, "Run", run)
    block = _set_block_line(block, "Trace", trace)
    region = [head, *block]
    lines[start:end + 1] = region
    _write_note(path, lines, text.endswith("\n") or not text)

    return {
        "project": project_slug,
        "slug": slug,
        "status": "done",
        "title": task["title"],
        "path": str(path),
        "changed": not already_done or "\n".join(region) != before,
    }


def start_task(project: str, slug: str, run: str = "") -> dict:
    """Move a task to ``in-progress`` and stamp when the work started.

    A task that is being worked on and still says ``backlog`` makes the board lie
    for as long as the work lasts, and a stale ``in-progress`` is only detectable
    if the start was written down.
    """
    run = _safe_text(run)

    root = vault_root()
    path, frontmatter, text = _find_project(root, project)
    project_slug = _project_slug(path, frontmatter)
    tasks = parse_tasks(text)
    task = next((t for t in tasks if t["slug"] == slug), None)
    if task is None:
        known = ", ".join(t["slug"] for t in tasks) or "none"
        raise MedhaError(f"task '{slug}' not found in project '{project_slug}' (tasks: {known})")
    if task["status"] == "done":
        raise MedhaError(f"task '{slug}' is already done; reopen it before starting it again")

    lines = text.splitlines()
    start, end = task["line"], task["block_end"]
    before = "\n".join(lines[start:end + 1])
    head = lines[start]
    if "status::" not in head:
        raise MedhaError(f"task '{slug}' has no status:: field, so it cannot be started")
    head = _STATUS_FIELD_RE.sub("status::in-progress", head, count=1)

    block = lines[start + 1:end + 1]
    existing = "\n".join(block)
    if "**Run:**" not in existing and run:
        block = _set_block_line(block, "Run", run)
    region = [head, *block]
    lines[start:end + 1] = region
    if "\n".join(region) != before:
        _write_note(path, lines, text.endswith("\n") or not text)

    return {
        "project": project_slug,
        "slug": slug,
        "status": "in-progress",
        "title": task["title"],
        "path": str(path),
        "changed": "\n".join(region) != before,
    }


def status_report() -> dict:
    """Counts per status, projects without ``notes/``, logs idle for more than a month."""
    root = vault_root()
    counts = {status: 0 for status in STATUSES}
    projects: list[dict] = []
    problems: list[str] = []
    for path, frontmatter, text in _project_entries(root):
        slug = _project_slug(path, frontmatter)
        per = {status: 0 for status in STATUSES}
        for task in parse_tasks(text):
            if task["status"] in per:
                per[task["status"]] += 1
                counts[task["status"]] += 1
            else:
                problems.append(f"{slug}: task '{task['slug']}' has no valid status::")
        projects.append({
            "project": slug,
            "status": frontmatter.get("status") or "-",
            "counts": per,
            "total": sum(per.values()),
        })

    folder = root / "medha"
    known = {slug["project"] for slug in projects}
    if folder.is_dir():
        for child in sorted(folder.iterdir()):
            if child.is_dir() and child.name not in known and not (child / "project.md").is_file():
                problems.append(f"{child.name}: project folder without project.md")

    missing_notes = [_project_slug(p, f) for p, f, _t in _project_entries(root)
                     if not (p.parent / "notes").is_dir()]

    return {
        "vault": str(root),
        "projects": projects,
        "counts": counts,
        "total": sum(counts.values()),
        "projects_without_notes": missing_notes,
        "stale_logs": _stale_logs(root),
        "problems": problems,
    }


# ─── Helpers ─────────────────────────────────────────────────────────────────


def _slugify(title: str) -> str:
    return re.sub(r"[^a-z0-9]+", "-", title.lower()).strip("-")[:48].strip("-")


def _safe_text(value: str) -> str:
    """One line, with tag-like tokens in backticks so Obsidian keeps rendering (section 10)."""
    def wrap(segment: str) -> str:
        return _TAG_LIKE_RE.sub(lambda m: f"`{m.group(0)}`", segment)

    text = _TAG_RUN_RE.sub(lambda m: f"`{m.group(0)}`", " ".join(str(value).split()))
    parts = text.split("`")
    for i in range(0, len(parts), 2):  # odd indexes are already inside inline code
        parts[i] = wrap(parts[i])
    return "`".join(parts)


def _render_task(slug, title, priority, type, description, acceptance) -> list[str]:
    block = [
        f"- [ ] #task owner::agent status::backlog priority::{priority} type::{type} slug::{slug}",
        f"  **Title:** {title}",
    ]
    if description:
        block.append(f"  **Description:** {_safe_text(description)}")
    if acceptance:
        block.append(f"  **Acceptance:** {_safe_text(acceptance)}")
    return block


def _set_block_line(block: list[str], name: str, value: str) -> list[str]:
    """Replace ``**Name:**`` in place, or add it in the documented block order."""
    line = f"  **{name}:** {value}"
    for i, existing in enumerate(block):
        if existing.startswith(f"  **{name}:**"):
            block[i] = line
            return block
    if name == "Run":
        # Run comes before Trace; anything else already present stays where it is.
        for i, existing in enumerate(block):
            if existing.startswith("  **Trace:**"):
                block.insert(i, line)
                return block
    block.append(line)
    return block


def _stale_logs(root: Path) -> list[dict]:
    out: list[dict] = []
    today = date.today()
    for path in sorted((root / "medha").glob("*/logs/*.md")):
        last = ""
        for line in path.read_text(encoding="utf-8-sig").splitlines():
            match = _DATED_ENTRY_RE.match(line)
            if match:
                last = match.group(1)
        if not last:
            out.append({"project": path.parent.parent.name, "log": str(path),
                        "last_entry": "", "days": None})
            continue
        age = (today - date.fromisoformat(last)).days
        if age > STALE_LOG_DAYS:
            out.append({"project": path.parent.parent.name, "log": str(path),
                        "last_entry": last, "days": age})
    return out


def _write_note(path: Path, lines: list[str], trailing_newline: bool) -> None:
    """Write through a Syncthing-ignored sibling file: the vault may be replicating."""
    content = "\n".join(lines) + ("\n" if trailing_newline else "")
    handle, tmp = tempfile.mkstemp(dir=str(path.parent), prefix="~syncthing~medha-", suffix=".tmp")
    try:
        with os.fdopen(handle, "w", encoding="utf-8", newline="\n") as fh:
            fh.write(content)
            fh.flush()
            os.fsync(fh.fileno())
        os.replace(tmp, path)
    except BaseException:
        Path(tmp).unlink(missing_ok=True)
        raise
