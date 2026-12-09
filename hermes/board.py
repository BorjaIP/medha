"""Read and write the Medha board: one Markdown note per project in the vault.

The format is the one in ``docs/protocol.md``: ``<vault>/medha/<project>/project.md``,
one ``- [ ] #task key::value`` line per task and an indented block under it. Only the
standard library is used and only paths under the configured vault are touched, so the
plugin needs no service, database or network.
"""

from __future__ import annotations

import inspect
import os
import random
import re
import stat
import subprocess
import tempfile
import time
from contextlib import contextmanager
from datetime import date, datetime
from functools import wraps
from pathlib import Path

STATUSES = ("backlog", "in-progress", "review", "done", "blocked")
PRIORITIES = ("high", "medium", "low")
TYPES = ("feature", "fix", "research", "review", "chore")

# A log whose last dated entry is older than this is reported by status_report(), the same
# threshold scripts/medha-status.sh uses.
STALE_LOG_DAYS = 31

# How many tasks a project may hold in review before an agent's next task is refused,
# unless the note says otherwise with `review_wip_cap:` in its frontmatter.
REVIEW_WIP_CAP = 5

_SLUG_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")
_TASK_LINE_RE = re.compile(r"^- \[[ xX]\] #task(?:\s|$)")
_CHECKBOX_RE = re.compile(r"^- \[[ xX]\]")
_CHECKED_RE = re.compile(r"^- \[[xX]\]")
_FIELD_RE = re.compile(r"\b(\w+)::(\S+)")
_STATUS_FIELD_RE = re.compile(r"\bstatus::\S+")
# Written by the verification runner, never by the model: "outcome passed".
_OUTCOME_RE = re.compile(r"\boutcome\s+(passed|failed|budget-stop|aborted)\b")
# Written beside the outcome by scripts/medha-verify.sh: the commit that was judged.
_SHA_TOKEN_RE = re.compile(r"(?:^|\s)sha:([0-9a-f]+)")
# Anything in a **Trace:** that could be a commit: 7 to 40 hex digits standing alone.
_HEX_RE = re.compile(r"(?<![A-Za-z0-9])[0-9a-f]{7,40}(?![A-Za-z0-9])")
# Verdicts that are not a pass: closing on one of them takes a person saying so.
RED_OUTCOMES = ("failed", "budget-stop", "aborted")
_TASK_HEADING_RE = re.compile(r"^##\s+Tasks\s*$")
_BLOCK_LINE_RE = re.compile(r"^  \*\*(Title|Description|Acceptance|Run|Baseline|Trace|Note|Budget|Plan):\*\*\s?(.*)$")
# The grammar of `budget::`, the same as scripts/medha-budget.sh.
_BUDGET_FIELD_RE = re.compile(r"(?<!\S)budget::(\S*)")
_BUDGET_DIMENSION_RES = (
    ("calls", re.compile(r"([0-9]+)c")),
    ("attempts", re.compile(r"([0-9]+)a")),
    ("wall", re.compile(r"([0-9]+)([smh])")),
    ("tokens", re.compile(r"([0-9]+(?:\.[0-9]+)?)(k)|([0-9]+\.[0-9]+)(m)|([0-9]+)")),
)
_WALL_UNITS = {"s": 1, "m": 60, "h": 3600}
_TOKEN_UNITS = {"": 1, "k": 1000, "m": 1000000}
_DATED_ENTRY_RE = re.compile(r"^(?:- |## )(\d{4}-\d{2}-\d{2})(?:\s|$)")
# Wrapped in backticks on write: Obsidian reads a bare <tag> as an unclosed HTML tag and
# stops rendering the rest of the note (protocol.md section 10).
_TAG_LIKE_RE = re.compile(r"</?[A-Za-z][A-Za-z0-9._:-]*(?:[ \t][^<>`]*)?/?>")
# A whole element (`<b>x</b>`) is wrapped once: wrapping each tag on its own leaves the
# pair split across two code spans, which reads as garbage in the note.
_TAG_RUN_RE = re.compile(r"</?[A-Za-z][^<>`]*?>[^<>`]+?</[A-Za-z][^<>`]*?>")


class MedhaError(Exception):
    """A problem the caller can fix: bad slug, missing project, missing config."""


class WipCapError(MedhaError):
    """The review queue of the project is at its cap; scripts/medha-start.sh exits 7 on it."""

    code = 7


class BudgetError(MedhaError):
    """The task's ``budget::`` forbids the start; ``code`` is what scripts/medha-exec.sh exits."""

    def __init__(self, message: str, code: int = 8):
        super().__init__(message)
        self.code = code


# ─── Configuration ───────────────────────────────────────────────────────────


# ── the write lock ────────────────────────────────────────────────────────────
# Two agents appending to project.md at once interleave their blocks and one of
# them silently wins. scripts/medha-lock.sh serialises the shell scripts with a
# mkdir lock named after the cksum of the vault path; this is the same lock, in
# Python, so a Hermes tool call and a shell script exclude each other. The Obsidian
# plugin writes through Obsidian's own file API and does not take it: an external
# write landing between its read and its write can still be lost. The name must
# stay byte-identical to the shell one: a second namespace would mean a second
# lock.
# A lock is stale as soon as its owner is provably gone, but not before a short
# grace: a writer holds the directory from mkdir until its pid file lands, and
# stealing it inside that window is what made two writers both lose the lock on
# a slow runner. The old 300s name is kept for configs that still export it.
MEDHA_LOCK_GRACE_SECONDS = float(os.environ.get("MEDHA_LOCK_GRACE_SECONDS", "2"))
MEDHA_LOCK_STALE_SECONDS = 300

_CKSUM_TABLE = []
for _i in range(256):
    _c = _i << 24
    for _ in range(8):
        _c = ((_c << 1) ^ 0x04C11DB7) & 0xFFFFFFFF if _c & 0x80000000 else (_c << 1) & 0xFFFFFFFF
    _CKSUM_TABLE.append(_c)


def cksum(data: bytes) -> int:
    """POSIX cksum: the CRC the shell lock uses in the lock directory name."""
    crc = 0
    for byte in data:
        crc = ((crc << 8) & 0xFFFFFFFF) ^ _CKSUM_TABLE[((crc >> 24) ^ byte) & 0xFF]
    length = len(data)
    while length:
        crc = ((crc << 8) & 0xFFFFFFFF) ^ _CKSUM_TABLE[((crc >> 24) ^ (length & 0xFF)) & 0xFF]
        length >>= 8
    return ~crc & 0xFFFFFFFF


def lock_dir() -> Path:
    explicit = os.environ.get("MEDHA_LOCK_DIR")
    if explicit:
        return Path(explicit)
    state = os.environ.get("XDG_STATE_HOME") or str(Path.home() / ".local" / "state")
    return Path(state) / "medha" / "locks"


def lock_path(vault: Path) -> Path:
    return lock_dir() / f"{cksum(str(Path(vault).resolve()).encode())}.lock"


_held: dict[str, str] = {}


def _stale(lock: Path) -> bool:
    """Old enough and its owner is gone: nobody live can still be holding it."""
    try:
        pid = (lock / "pid").read_text().strip()
        started = int((lock / "started").read_text().strip())
    except (OSError, ValueError):
        try:
            started = int(lock.stat().st_mtime)
        except OSError:
            return False
        pid = ""
    if not pid.isdigit():
        pid = ""
    if pid:
        try:
            os.kill(int(pid), 0)
        except ProcessLookupError:
            pass
        except PermissionError:
            return False
        else:
            return False  # alive: slow, not dead
    # Ownerless: give the writer that just mkdir'd time to write its pid.
    return time.time() - started >= MEDHA_LOCK_GRACE_SECONDS


def _reclaim(lock: Path, seen_pid: str) -> bool:
    """Move aside only the lock that was inspected: a live one may have replaced it."""
    try:
        if lock.is_symlink():
            return False
        if (lock / "pid").read_text().strip() != seen_pid:
            return False
        aside = lock.with_name(f"{lock.name}.stale.{os.getpid()}.{random.randrange(100000)}")
        lock.rename(aside)
        try:
            # Another waiter may have reclaimed and re-created it in the window above:
            # only delete the directory this call actually inspected.
            if (aside / "pid").read_text().strip() != seen_pid:
                if not lock.exists():
                    aside.rename(lock)
                return False
        except OSError:
            pass
        for child in aside.iterdir():
            if child.is_symlink() or child.is_file():
                child.unlink()
        aside.rmdir()
        return True
    except OSError:
        return False


@contextmanager
def vault_lock(vault: Path | None = None, timeout: float | None = None):
    """Hold the vault write lock for the duration of the block."""
    vault = Path(vault or vault_root()).resolve()
    lock = lock_path(vault)
    key = str(lock)
    if key in _held:  # this process already holds it: nesting must not deadlock
        yield
        return
    limit = timeout if timeout is not None else float(os.environ.get("MEDHA_LOCK_TIMEOUT", "10"))
    token = f"{os.getpid()}.{random.randrange(100000)}.{int(time.time())}"
    deadline = time.monotonic() + limit
    lock.parent.mkdir(parents=True, exist_ok=True)
    while True:
        try:
            lock.mkdir()
        except FileExistsError:
            try:
                pid = (lock / "pid").read_text().strip()
            except OSError:
                pid = ""
            if _stale(lock):
                _reclaim(lock, pid)
                continue
            if time.monotonic() >= deadline:
                raise MedhaError(
                    f"lock timed out after {int(limit)}s: {lock} "
                    f"(held by pid {pid or 'unknown'}); remove the directory if that process is gone, "
                    f"or raise MEDHA_LOCK_TIMEOUT")
            time.sleep(0.1)
            continue
        (lock / "pid").write_text(f"{os.getpid()}\n")
        (lock / "started").write_text(f"{int(time.time())}\n")
        (lock / "owner").write_text(token + "\n")
        (lock / "vault").write_text(str(vault) + "\n")
        try:
            owned = (lock / "owner").read_text().strip() == token
        except OSError:
            owned = False
        if owned:
            break
        time.sleep(0.1)
    _held[key] = token
    try:
        yield
    finally:
        _held.pop(key, None)
        try:
            if (lock / "pid").read_text().strip() == str(os.getpid()):
                aside = lock.with_name(f"{lock.name}.released.{os.getpid()}")
                lock.rename(aside)
                for child in aside.iterdir():
                    child.unlink()
                aside.rmdir()
        except OSError:
            pass


def _locked(function):
    """Run a mutating board function under the vault write lock."""
    signature = inspect.signature(function)

    @wraps(function)
    def wrapper(*args, **kwargs):
        bound = signature.bind_partial(*args, **kwargs)
        root = vault_root(bound.arguments.get("vault"))
        with vault_lock(root):
            return function(*args, **kwargs)
    return wrapper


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


def config_vaults(path: Path) -> tuple[Path | None, list[Path]]:
    """``(default, allowed)`` from the config: ``vault:`` and the extra ``vaults:`` list.

    ``vault:`` is the vault the tools use when the call names none. ``vaults:`` is the
    owner-set allowlist: a call may name any path in it, and nothing else. Both accept an
    inline list (``[a, b]`` or ``a, b``) and ``vaults:`` also accepts one ``- path`` per line.
    """
    default: str = ""
    extra: list[str] = []
    in_list = False
    for raw in path.read_text(encoding="utf-8-sig").splitlines():
        line = raw.split(" #", 1)[0].rstrip()
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        indented = line[:1] in (" ", "\t")
        item = line.lstrip()

        if not indented and item.startswith("vaults:"):
            in_list = True
            inline = _clean_value(item[len("vaults:"):])
            if inline.startswith("[") and inline.endswith("]"):
                inline = inline[1:-1]
            for part in inline.split(","):
                value = _clean_value(part)
                if value:
                    extra.append(value)
            continue

        if in_list and item.startswith("- "):
            value = _clean_value(item[2:])
            if value:
                extra.append(value)
            continue

        in_list = False
        if not indented and item.startswith("vault:"):
            default = _clean_value(item[len("vault:"):])

    def as_path(value: str) -> Path:
        return Path(os.path.expanduser(value))

    return (as_path(default) if default else None), [as_path(v) for v in extra]


def _resolved(path: Path) -> Path | None:
    """``path`` with symlinks resolved, or None when it does not exist."""
    try:
        return path.resolve(strict=True)
    except (OSError, ValueError):  # ValueError: NUL byte in the path
        return None


def vault_root(explicit: str | Path | None = None) -> Path:
    """The vault: ``explicit`` when given, otherwise ``vault:`` from the config file.

    An explicit path wins over the config so one session can touch two vaults, but only
    when the owner allowed it: it has to be the configured vault or a path listed under
    ``vaults:`` in that same file. A tool the model can drive must not be able to name an
    arbitrary folder and have ``medha/*/project.md`` notes written there.
    """
    path = config_path()
    if not path.is_file():
        if explicit is None:
            raise MedhaError(
                f"no Medha config at {path}: add 'vault: <path>' to it (or run /medha-init)")
        default, allowed = None, []
    else:
        default, allowed = config_vaults(path)

    if explicit is None:
        if default is None:
            raise MedhaError(f"no 'vault:' value in {path}")
        if not default.is_dir():
            raise MedhaError(f"vault not found: {default} (from {path})")
        return default

    wanted = _resolved(Path(os.path.expanduser(str(explicit))))
    if wanted is None:
        raise MedhaError(f"vault not found: {explicit} (from the vault argument)")
    permitted = [p for p in (_resolved(c) for c in ([default] if default else []) + allowed)
                 if p is not None]
    if wanted not in permitted:
        listed = ", ".join(sorted(str(p) for p in permitted)) or "none"
        raise MedhaError(
            f"vault not allowed: {wanted}. Medha writes only inside the vault named in {path} "
            f"and the paths listed under 'vaults:' there (allowed: {listed}). "
            "Add it to that list if you own the machine.")
    return wanted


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


def parse_budget(value: str) -> dict[str, int]:
    """``80k,25m,3a,120c`` as a dict of caps, wall in seconds; a missing key is unenforced.

    ``m`` is both minutes and millions, so the decimal point decides: ``25m`` is minutes and
    ``1.5m`` is tokens. Anything unreadable raises: a cap is never replaced by a default.
    """
    if not value:
        raise BudgetError("budget:: is empty", 4)
    caps: dict[str, int] = {}
    for item in value.split(","):
        for name, pattern in _BUDGET_DIMENSION_RES:
            match = pattern.fullmatch(item)
            if match:
                break
        else:
            raise BudgetError(f'budget:: cannot read "{item}"', 4)
        if name in caps:
            raise BudgetError(f"budget:: declares {name} twice", 4)
        number, unit = ([group for group in match.groups() if group] + [""])[:2]
        factor = {"wall": _WALL_UNITS, "tokens": _TOKEN_UNITS}.get(name, {}).get(unit, 1)
        cap = int(float(number) * factor)
        if len(item) > 15 or cap < 1:
            raise BudgetError(f'budget:: "{item}" is out of range', 4)
        caps[name] = cap
    return caps


def _budget_of_line(line: str) -> tuple[dict[str, int], str]:
    """The caps of a task line and why they could not be read; one bad task never hides a board."""
    values = _BUDGET_FIELD_RE.findall(line)
    if not values:
        return {}, ""
    if len(values) > 1:
        return {}, "budget:: is declared twice on one task"
    try:
        return parse_budget(values[0]), ""
    except BudgetError as error:
        return {}, str(error)


def _spent_attempts(block: list[str]) -> int:
    """Every ``· back:`` in **Run:** plus every **Rejected:** line, as the runner counts them."""
    spent = 0
    for line in block:
        text = line.lstrip()
        if text.startswith("**Run:**"):
            spent += text.count("· back:")
        elif text.startswith("**Rejected:**"):
            spent += 1
    return spent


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
        blocked_by = [slug for slug in fields.get("blocked_by", "").split(",") if slug]
        outcome = ""
        for candidate in (values.get("run", ""), values.get("note", "")):
            found = _OUTCOME_RE.search(candidate)
            if found:
                outcome = found.group(1)
                break
        budget, budget_error = _budget_of_line(line)
        tasks.append({
            "slug": fields.get("slug", ""),
            "owner": fields.get("owner", ""),
            "status": fields.get("status", ""),
            "priority": fields.get("priority", ""),
            "type": fields.get("type", ""),
            "milestone": fields.get("milestone", ""),
            "blocked_by": blocked_by,
            "outcome": outcome,
            "budget": budget,
            "budget_error": budget_error,
            "attempts_spent": _spent_attempts(block),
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
    """``(path, frontmatter, text)`` for every ``medha/*/project.md``.

    A symlink under the vault is not the vault: ``medha/`` or ``medha/<project>`` pointing
    somewhere else would turn a board read or write into a write outside it, so each entry
    is resolved and dropped unless it lands inside the resolved root.
    """
    folder = root / "medha"
    if not folder.is_dir():
        return []
    base = root.resolve()
    entries: list[tuple[Path, dict[str, str], str]] = []
    for path in sorted(folder.glob("*/project.md")):
        try:
            path.resolve().relative_to(base)
        except (OSError, ValueError):
            continue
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


def project_for_repo(repo: str, vault: str | Path | None = None) -> str | None:
    """The project whose frontmatter ``repo:`` matches ``owner/name``, if any.

    The slug travels between machines, an absolute path does not: the same board
    is read from Arch (``/home/borja/projects/medha``) and from Lilith
    (``/home/bis/work/medha``), so a path cannot be the key.
    """
    root = vault_root(vault)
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


# A blocker that is not a task: a fact about the world that only the owner can change.
# `blocked_by::external:pypi-trusted-publisher` reads as "this cannot start until that is
# true", so the board can say why a high-priority task is not running instead of leaving it
# looking ready for ever.
EXTERNAL = "external:"


def split_blockers(task: dict) -> tuple[list[str], list[str]]:
    """The task slugs and the external blockers named in ``blocked_by``, kept apart."""
    slugs: list[str] = []
    outside: list[str] = []
    for entry in task.get("blocked_by", []):
        if entry.startswith(EXTERNAL):
            name = entry[len(EXTERNAL):].strip()
            if name:
                outside.append(name)
        else:
            slugs.append(entry)
    return slugs, outside


def blocker_satisfied(task: dict) -> bool:
    """A dependency is met when the blocker is done, or reviewed with a passing receipt.

    Requiring ``done`` alone deadlocks every graph that runs unattended: nothing is closed
    overnight, so wave one runs and the rest waits for ever. Requiring only ``review`` would
    let unverified work unblock its children, so the receipt is the difference.
    """
    if task.get("status") == "done":
        return True
    return task.get("status") == "review" and task.get("outcome") == "passed"


def _unmet(task: dict, by_slug: dict[str, dict]) -> list[str]:
    slugs, _outside = split_blockers(task)
    return [slug for slug in slugs if not blocker_satisfied(by_slug.get(slug, {"status": ""}))]


def ready_tasks(project: str | None = None, vault: str | Path | None = None) -> list[dict]:
    """Tasks an agent may start now: backlog, unclaimed, every blocker satisfied.

    Ordered by priority and then by position in the file, which is the only ordering the
    format has. A task whose ``blocked_by`` names a slug that does not exist is reported by
    lint, not silently treated as ready.
    """
    root = vault_root(vault)
    results: list[dict] = []
    for path, frontmatter, text in _project_entries(root):
        slug = _project_slug(path, frontmatter)
        if project and slug != project:
            continue
        tasks = parse_tasks(text)
        by_slug = {task["slug"]: task for task in tasks}
        for task in tasks:
            if task["status"] != "backlog" or task.get("owner") != "agent":
                continue
            if _unmet(task, by_slug):
                continue
            if split_blockers(task)[1]:
                # Waiting on the world is not waiting on this agent: it never becomes ready
                # on its own, and an overnight loop that picked it would burn a budget.
                continue
            results.append({"project": slug, **task})
    order = {name: index for index, name in enumerate(("high", "medium", "low"))}
    results.sort(key=lambda task: (order.get(task.get("priority", ""), 9), task["project"], task["line"]))
    return results


def list_tasks(project: str | None = None, status: str | None = None,
               repo: str | None = None,
               vault: str | Path | None = None,
               waiting_on: str | None = None) -> list[dict]:
    """Tasks of one project or of the whole vault, optionally filtered by status.

    ``repo`` narrows to the project whose frontmatter links that repository, so
    an agent can ask "what am I working on" with its own cwd.

    ``waiting_on="me"`` answers "what is waiting on the person": every task in
    ``review``, whoever owns it. An agent's task in review is the agent's work and the
    human's move, and ``owner::`` cannot say that. It is a projection: nothing is
    written, and ``owner::`` stays what it was.
    """
    root = vault_root(vault)
    if status is not None and status not in STATUSES:
        raise MedhaError(f"unknown status '{status}' (expected one of: {', '.join(STATUSES)})")
    if waiting_on is not None and waiting_on != "me":
        raise MedhaError(f"unknown waiting_on '{waiting_on}' (expected: me)")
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
            if waiting_on == "me" and task["status"] != "review":
                continue
            entry = {
                "project": slug,
                "slug": task["slug"],
                "status": task["status"] or "unknown",
                "priority": task["priority"],
                "title": task["title"],
            }
            if waiting_on:
                entry["owner"] = task["owner"]
                entry["waiting_on"] = waiting_on
            out.append(entry)
    return out


# ─── Review: what is waiting on a person, and what closing it would cost ─────


def _git(repo: Path, *args: str) -> tuple[int, str]:
    """Exit status and stdout of one git command; a missing git is a failure, not a crash."""
    try:
        done = subprocess.run(["git", "-C", str(repo), *args],
                              capture_output=True, text=True, timeout=10)
    except (OSError, subprocess.SubprocessError):
        return 1, ""
    return done.returncode, done.stdout.strip()


def repo_dir(path: Path, frontmatter: dict[str, str]) -> Path | None:
    """The git repository the note's ``repo:`` names on this machine, or None.

    A path is used as written (a relative one is tried beside the note first); a URL or an
    ``owner/name`` is mapped by its last segment to ``$MEDHA_REPOS/<name>``, default
    ``~/projects``. None means "cannot tell" and is never read as drift: the same board is
    opened on machines that do not hold the clone.
    """
    raw = (frontmatter.get("repo") or "").strip()
    if not raw:
        return None
    if raw.startswith("/"):
        candidate = Path(raw)
    elif raw.startswith("~/"):
        candidate = Path(os.path.expanduser(raw))
    else:
        candidate = path.parent / raw
        if not candidate.is_dir():
            name = raw.rstrip("/")
            if name.endswith(".git"):
                name = name[:-4]
            name = name.rsplit("/", 1)[-1].rsplit(":", 1)[-1]
            if not name:
                return None
            base = os.environ.get("MEDHA_REPOS") or os.path.join(os.path.expanduser("~"), "projects")
            candidate = Path(base) / name
    return candidate if _git(candidate, "rev-parse", "--git-dir")[0] == 0 else None


def stamped_sha(task: dict) -> str:
    """The ``sha:`` the verification runner wrote in the **Run:** line, or ''."""
    found = _SHA_TOKEN_RE.search(task.get("run", ""))
    return found.group(1) if found else ""


def _is_stale(repo: Path | None, sha: str) -> bool:
    """The verdict was given on a commit that is no longer the head.

    A commit that already reached origin/main is exempt: the head moving on is then main
    moving on, not work changing under its verdict.
    """
    if repo is None or not sha:
        return False
    status, head = _git(repo, "rev-parse", "HEAD")
    if status != 0:
        return False
    status, full = _git(repo, "rev-parse", "--verify", "-q", f"{sha}^{{commit}}")
    if status != 0:
        full = ""
    if full == head:
        return False
    if full and _git(repo, "merge-base", "--is-ancestor", full, "origin/main")[0] == 0:
        return False
    return True


def _reversible_path(name: str) -> bool:
    """Documentation and tests: a change that can be undone without anyone noticing."""
    return (name.startswith(("docs/", "tests/", "CHANGELOG")) or name.endswith(".md"))


def classify(repo: Path | None, task: dict) -> tuple[str, bool]:
    """``(class, stale)`` of a task in review, derived now and never written.

    ``merged``: the stamped sha, or a sha named in the Trace, is an ancestor of origin/main.
    ``reversible``: not merged, a pass on the current head, and every file changed against
    origin/main is documentation or a test. ``inspect``: everything else, and anything
    stale or failed. The class is '' when the repository is not on this machine. This is
    the same rule as scripts/medha-review.sh, so the two surfaces cannot disagree.
    """
    if repo is None:
        return "", False
    outcome = task.get("outcome", "")
    if outcome in RED_OUTCOMES:
        return "inspect", False
    sha = stamped_sha(task)
    for candidate in ([sha] if sha else []) + _HEX_RE.findall(task.get("trace", "")):
        if _git(repo, "merge-base", "--is-ancestor", f"{candidate}^{{commit}}", "origin/main")[0] == 0:
            return "merged", False
    if outcome != "passed":
        return "inspect", False
    if _is_stale(repo, sha):
        return "inspect", True
    if not sha:  # a pass with no commit beside it cannot be tied to the head
        return "inspect", False
    status, names = _git(repo, "diff", "--name-only", "origin/main...HEAD")
    changed = [name for name in names.splitlines() if name]
    if status != 0 or not changed:
        return "inspect", False
    return ("reversible" if all(_reversible_path(name) for name in changed) else "inspect"), False


def review_tasks(project: str | None = None, vault: str | Path | None = None) -> list[dict]:
    """Every task in ``review`` with its verdict, its evidence, its class and whether the
    verdict went stale. Read-only; the order is the one scripts/medha-review.sh prints:
    failed or stale first, then no verdict, then the passes, and inside each of those
    merged, reversible, inspect.
    """
    root = vault_root(vault)
    entries = [_find_project(root, project)] if project is not None else _project_entries(root)
    out: list[dict] = []
    for path, frontmatter, text in entries:
        slug = _project_slug(path, frontmatter)
        repo = repo_dir(path, frontmatter)
        for task in parse_tasks(text):
            if task["status"] != "review":
                continue
            kind, stale = classify(repo, task)
            out.append({
                "project": slug,
                "slug": task["slug"],
                "title": task["title"],
                "owner": task["owner"],
                "priority": task["priority"],
                "outcome": task["outcome"],
                "sha": stamped_sha(task),
                "trace": task["trace"],
                "class": kind,
                "stale": stale,
            })

    def urgency(entry: dict) -> int:
        if entry["stale"] or entry["outcome"] in RED_OUTCOMES:
            return 0
        return 1 if not entry["outcome"] else 2

    order = {"merged": 0, "reversible": 1, "inspect": 2}
    out.sort(key=lambda e: (urgency(e), order.get(e["class"], 3), e["project"], e["slug"]))
    return out


@_locked
def accept(project: str, slugs: str | list[str], force: bool = False,
           vault: str | Path | None = None, only_merged: bool = False,
           lesson: str = "") -> dict:
    """Close one or more tasks that are in review: the human's decision, written once.

    This is the one Python writer of ``done`` and it follows ``medha-review.sh --accept``
    rule for rule: the task must be in review with a Trace and a verdict that matches the
    head, and the close costs a lesson (exit code 9), appended to ``notes/lessons.md`` and
    linked from the Trace. A task of ``owner::me`` is the person's own: it closes from any
    open status, with no Trace and no verdict, and still with a lesson.

    Every slug is judged on its own, under one lock, and the note is rewritten once. A
    slug that is already done is reported and left alone, so calling this twice changes
    nothing and logs nothing twice. A slug that cannot be closed does not hold the others
    back: it comes back under ``refused`` with the reason and the exit code the shell
    script uses (3 not found, 4 not in review, 5 no Trace, 6 the verdict does not match
    the head). ``force`` closes a stale or failed verdict; ``only_merged`` refuses
    anything that cannot be proven an ancestor of origin/main.
    """
    lesson = _one_line(lesson)
    wanted: list[str] = []
    for slug in ([slugs] if isinstance(slugs, str) else list(slugs or [])):
        slug = str(slug).strip()
        if slug and slug not in wanted:
            wanted.append(slug)
    if not wanted:
        raise MedhaError("at least one slug is required")

    root = vault_root(vault)
    path, frontmatter, text = _find_project(root, project)
    project_slug = _project_slug(path, frontmatter)
    repo = repo_dir(path, frontmatter)
    by_slug = {task["slug"]: task for task in parse_tasks(text)}
    lines = text.splitlines()

    closed: list[str] = []
    pending: list[str] = []
    already: list[str] = []
    refused: list[dict] = []

    def refuse(slug: str, code: int, reason: str) -> None:
        refused.append({"slug": slug, "code": code, "reason": reason})

    for slug in wanted:
        task = by_slug.get(slug)
        if task is None:
            refuse(slug, 3, f"task '{slug}' not found in project '{project_slug}'")
            continue
        if task["status"] == "done":
            already.append(slug)
            continue
        if task["owner"] == "me":
            if task["status"] not in ("backlog", "in-progress", "review", "blocked"):
                refuse(slug, 4, f"task '{slug}' is {task['status']}, which cannot be closed")
                continue
            if lesson and _normalize(lesson) == _normalize(task["title"]):
                refuse(slug, 9, f"the lesson restates the title of '{slug}': say what you "
                                "would want to know next time")
                continue
            pending.append(slug)
            continue
        if task["status"] != "review":
            refuse(slug, 4, f"task '{slug}' is not in review")
            continue
        if not task["trace"]:
            refuse(slug, 5, f"task '{slug}' has no **Trace:**, so there is nothing to close on")
            continue
        kind, stale = classify(repo, task)
        if only_merged and kind != "merged":
            refuse(slug, 6, f"refusing: '{slug}' cannot be proven an ancestor of origin/main")
            continue
        if not force and task["outcome"] in RED_OUTCOMES:
            refuse(slug, 6, f"refusing: the verdict does not match the head "
                            f"('{slug}' is [{task['outcome']}]; force closes it anyway)")
            continue
        if not force and stale:
            refuse(slug, 6, f"refusing: the verdict does not match the head ('{slug}' is "
                            f"[stale]: verified at {stamped_sha(task)}; verify again, or force)")
            continue
        if lesson and _normalize(lesson) == _normalize(task["title"]):
            refuse(slug, 9, f"the lesson restates the title of '{slug}': say what you "
                            "would want to know next time")
            continue
        pending.append(slug)

    # Asked only when something is about to close: a refusal or an `already done` needs none.
    if pending and not _normalize(lesson).strip():
        for slug in pending:
            refuse(slug, 9, "closing a task needs a lesson: say what you would want to know "
                            "next time")
        pending = []

    for slug in pending:
        task = by_slug[slug]
        head = _CHECKBOX_RE.sub("- [x]", lines[task["line"]], count=1)
        lines[task["line"]] = _STATUS_FIELD_RE.sub("status::done", head, count=1)
        for index in range(task["line"] + 1, task["block_end"] + 1):
            if lines[index].startswith("  **Trace:**"):
                link = f"[[notes/lessons#{slug}]]"
                if link not in lines[index]:
                    lines[index] = f"{lines[index]} · lesson: {link}"
                break
        closed.append(slug)

    if closed:
        # The lesson lands before the note moves: a task must not read as done with a link
        # to a lesson that could not be written.
        _append_lessons(path.parent, closed, lesson)
        _write_note(path, lines, text.endswith("\n") or not text)
        for slug in closed:
            _log_event(path.parent, "done", slug)

    return {
        "project": project_slug,
        "closed": closed,
        "already_done": already,
        "refused": refused,
        "code": max((entry["code"] for entry in refused), default=0),
        "path": str(path),
    }


def accept_merged(project: str, yes: bool = False, vault: str | Path | None = None,
                  lesson: str = "") -> dict:
    """Close the tasks in review that are already on origin/main, and only those.

    Without ``yes`` this is the plan: what would be closed, nothing written. The close
    goes through ``accept(only_merged=True)``, which proves each task again under the lock.
    """
    root = vault_root(vault)
    path, frontmatter, text = _find_project(root, project)
    project_slug = _project_slug(path, frontmatter)
    repo = repo_dir(path, frontmatter)
    if repo is None:
        raise MedhaError(
            f"the repository of project '{project_slug}' is not on this machine, "
            "so nothing can be proven merged")
    merged = [task["slug"] for task in parse_tasks(text)
              if task["status"] == "review" and classify(repo, task)[0] == "merged"]
    report = {"project": project_slug, "merged": merged, "closed": [], "refused": [],
              "written": False}
    if yes and merged:
        result = accept(project, merged, vault=vault, only_merged=True, lesson=lesson)
        report.update(closed=result["closed"], refused=result["refused"], written=True)
    return report


@_locked
def back_task(project: str, slug: str, reason: str,
              vault: str | Path | None = None) -> dict:
    """Send a task in review back to ``in-progress`` and write down why."""
    reason = _safe_text(reason)
    if not reason:
        raise MedhaError("a reason is required: the next session reads it to know why it came back")
    root = vault_root(vault)
    path, frontmatter, text = _find_project(root, project)
    project_slug = _project_slug(path, frontmatter)
    task = next((t for t in parse_tasks(text) if t["slug"] == slug), None)
    if task is None or task["status"] != "review":
        raise MedhaError(f"task '{slug}' is not in review")
    lines = text.splitlines()
    first, last = task["line"] + 1, task["block_end"]
    # Attempt N was refused: the dead end is written down so attempt N+1 does not propose the
    # same idea again, as `medha-review.sh --back` does.
    attempt = max(1, sum(1 for line in lines[first:last + 1] if line.startswith("  **Run:**")))
    proposed = "no trace yet"
    if task["trace"]:
        proposed = task["trace"].split(" · ")[0].strip() or proposed
        if "!" in proposed:
            proposed = "no trace yet"
    entry = f"  **Rejected:** {attempt} · {proposed} · {reason}"
    if entry in lines[first:last + 1]:
        return {"project": project_slug, "slug": slug, "status": "in-progress",
                "reason": reason, "path": str(path), "changed": False}
    lines[task["line"]] = _STATUS_FIELD_RE.sub("status::in-progress", lines[task["line"]], count=1)
    at = last + 1
    for index in range(first, last + 1):
        if lines[index].startswith("  **Trace:**"):
            at = index + 1
            break
    lines.insert(at, entry)
    for index in range(first, last + 2):
        if lines[index].startswith("  **Run:**"):
            lines[index] = f"{lines[index]} · back: {reason}"
            break
    _write_note(path, lines, text.endswith("\n") or not text)
    _log_event(path.parent, "reopened", slug, reason)
    return {"project": project_slug, "slug": slug, "status": "in-progress",
            "reason": reason, "path": str(path), "changed": True}


@_locked
def add_task(
    project: str,
    title: str,
    slug: str | None = None,
    priority: str = "medium",
    type: str = "chore",
    description: str = "",
    acceptance: str = "",
    vault: str | Path | None = None,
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

    root = vault_root(vault)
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


@_locked
def done_task(project: str, slug: str, trace: str, run: str = "", lesson: str = "",
              vault: str | Path | None = None) -> dict:
    """Close a task through ``accept()``, with the receipt the caller brings.

    There is one rule set for ``done`` and it lives in ``accept()``: the task must be in
    review (a person's own task may close from any open status), the verdict must match the
    head and the close costs a lesson. What this adds is the **Trace:** (and **Run:**) of the
    caller, written first; when ``accept()`` refuses, the note is put back as it was.
    """
    trace = _safe_text(trace)
    if not trace:
        raise MedhaError("trace is required: point at the evidence (a commit, a diffstat, a test run)")
    run = _safe_text(run)

    root = vault_root(vault)
    path, frontmatter, text = _find_project(root, project)
    project_slug = _project_slug(path, frontmatter)
    tasks = parse_tasks(text)
    task = next((t for t in tasks if t["slug"] == slug), None)
    if task is None:
        known = ", ".join(t["slug"] for t in tasks) or "none"
        raise MedhaError(f"task '{slug}' not found in project '{project_slug}' (tasks: {known})")
    if task["status"] == "done":
        return {"project": project_slug, "slug": slug, "status": "done", "title": task["title"],
                "path": str(path), "changed": False}
    if task["owner"] != "me" and task["status"] != "review":
        raise MedhaError(
            f"task '{slug}' is {task['status']}, not in review: only a task in review is closed "
            "(medha-review.sh --review moves it there)")

    lines = text.splitlines()
    start, end = task["line"], task["block_end"]
    block = lines[start + 1:end + 1]
    if run:
        block = _set_block_line(block, "Run", run)
    block = _set_block_line(block, "Trace", trace)
    lines[start + 1:end + 1] = block
    _write_note(path, lines, text.endswith("\n") or not text)

    result = accept(project, slug, vault=vault, lesson=lesson)
    if result["refused"]:
        _write_note(path, text.splitlines(), text.endswith("\n") or not text)
        raise MedhaError("; ".join(entry["reason"] for entry in result["refused"]))
    return {
        "project": project_slug,
        "slug": slug,
        "status": "done",
        "title": task["title"],
        "path": str(path),
        "changed": True,
    }


@_locked
def start_task(project: str, slug: str, run: str = "",
               vault: str | Path | None = None, override_wip: str = "") -> dict:
    """Move a task to ``in-progress`` and stamp when the work started.

    A task that is being worked on and still says ``backlog`` makes the board lie
    for as long as the work lasts, and a stale ``in-progress`` is only detectable
    if the start was written down.

    The review queue has a cap and this is where it holds: an ``owner::agent`` task is
    refused with ``WipCapError`` while the project has ``review_wip_cap`` tasks in review
    (frontmatter of the note, 5 when unset). ``override_wip`` is the reason that starts
    it anyway, appended to the month log as ``override-wip: <slug> · <reason> · <date>``.
    A person's task is never capped.

    A task whose ``budget::`` attempts are spent is refused with ``BudgetError``, as
    scripts/medha-exec.sh refuses it, so skipping the runner does not skip the cap.
    """
    run = _safe_text(run)
    override_wip = _safe_text(override_wip)

    root = vault_root(vault)
    path, frontmatter, text = _find_project(root, project)
    project_slug = _project_slug(path, frontmatter)
    tasks = parse_tasks(text)
    task = next((t for t in tasks if t["slug"] == slug), None)
    if task is None:
        known = ", ".join(t["slug"] for t in tasks) or "none"
        raise MedhaError(f"task '{slug}' not found in project '{project_slug}' (tasks: {known})")
    if task["status"] == "done":
        raise MedhaError(f"task '{slug}' is already done; reopen it before starting it again")

    if task["budget_error"]:
        raise BudgetError(f"task '{slug}': {task['budget_error']}", 4)
    cap, attempt = task["budget"].get("attempts"), task["attempts_spent"] + 1
    if cap and attempt > cap:
        raise BudgetError(f"refused: attempt {attempt} of {cap}")

    by_slug = {other["slug"]: other for other in tasks}
    # A task already running is not started again, so a blocker that moved after the start
    # does not refuse the resume (medha-start.sh does the same).
    unmet = [] if task["status"] == "in-progress" else _unmet(task, by_slug)
    if unmet:
        raise MedhaError(
            f"task '{slug}' is waiting on: {', '.join(unmet)} (blocked_by). "
            "Start or close them first, or remove them from blocked_by if the dependency is gone."
        )
    _slugs, outside = split_blockers(task)
    if outside and task["status"] != "in-progress":
        raise MedhaError(
            f"task '{slug}' is waiting on the world: {', '.join(outside)}. "
            "No run can make that true; remove it from blocked_by once it is."
        )

    # Only an agent's task that is not already running is held back; a task that is
    # itself in review is leaving the queue, not adding to it.
    overridden = False
    if task["owner"] == "agent" and task["status"] not in ("in-progress", "review"):
        in_review = [other["slug"] for other in tasks if other["status"] == "review"]
        cap = _review_wip_cap(frontmatter)
        if len(in_review) >= cap:
            if not override_wip:
                raise WipCapError(
                    f"task '{slug}' cannot start: {len(in_review)} task(s) of project "
                    f"'{project_slug}' are in review (review_wip_cap {cap}): "
                    f"{', '.join(in_review)}. Review them first (medha-review.sh "
                    f"{path.parent.name}); a person can start it anyway with "
                    "--override-wip \"<reason>\".")
            overridden = True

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
    if overridden:
        _append_log(path.parent, f"- override-wip: {slug} · {override_wip} · {_now()[:10]}")

    return {
        "project": project_slug,
        "slug": slug,
        "status": "in-progress",
        "title": task["title"],
        "path": str(path),
        "changed": "\n".join(region) != before,
    }


def status_report(vault: str | Path | None = None) -> dict:
    """Counts per status, projects without ``notes/``, logs idle for more than a month."""
    root = vault_root(vault)
    counts = {status: 0 for status in STATUSES}
    projects: list[dict] = []
    problems: list[str] = []
    waiting_on_world: list[dict] = []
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
        for task in parse_tasks(text):
            _slugs, outside = split_blockers(task)
            if outside and task["status"] not in ("done",):
                waiting_on_world.append({
                    "project": slug,
                    "slug": task["slug"],
                    "status": task["status"],
                    "blockers": outside,
                })

    # A folder is a project only when it holds a project.md. `medha harvest` writes
    # `sessions/` next to the boards, and calling that a broken project made `medha status`
    # fail on a healthy vault: a health command that always fails is one nobody reads.
    folder = root / "medha"
    known = {slug["project"] for slug in projects}
    not_a_project: list[str] = []
    if folder.is_dir():
        for child in sorted(folder.iterdir()):
            if not child.is_dir() or child.name in known or (child / "project.md").is_file():
                continue
            if (child / "notes").is_dir() or (child / "logs").is_dir():
                problems.append(f"{child.name}: has notes/ or logs/ but no project.md")
            else:
                not_a_project.append(child.name)

    missing_notes = [_project_slug(p, f) for p, f, _t in _project_entries(root)
                     if not (p.parent / "notes").is_dir()]

    return {
        "vault": str(root),
        "projects": projects,
        "counts": counts,
        "total": sum(counts.values()),
        "projects_without_notes": missing_notes,
        "stale_logs": _stale_logs(root),
        "not_a_project": not_a_project,
        "waiting_on_world": waiting_on_world,
        "problems": problems,
        # The exit status follows the problems, not the presence of folders: a caller that
        # sees 0 can act on the report, and a vault with a real inconsistency still fails.
        "ok": not problems,
    }


# ─── Helpers ─────────────────────────────────────────────────────────────────


def _slugify(title: str) -> str:
    """A readable slug: at most 48 characters, cut at a word, never mid-word."""
    slug = re.sub(r"[^a-z0-9]+", "-", title.lower()).strip("-")
    if len(slug) <= 48:
        return slug
    cut = slug[:48].rsplit("-", 1)[0].strip("-")
    return cut or slug[:48].strip("-")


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


def _review_wip_cap(frontmatter: dict[str, str]) -> int:
    """``review_wip_cap:`` of the note when it is a number, else the default."""
    value = (frontmatter.get("review_wip_cap") or "").strip()
    return int(value) if value.isdigit() else REVIEW_WIP_CAP


def _now() -> str:
    """``YYYY-MM-DD HH:MM``; ``MDN_NOW`` overrides the clock, as it does for medha-log.sh."""
    override = os.environ.get("MDN_NOW", "")
    if re.fullmatch(r"\d{4}-\d{2}-\d{2} \d{2}:\d{2}", override):
        return override
    return datetime.now().strftime("%Y-%m-%d %H:%M")


def _append_log(project_dir: Path, entry: str) -> None:
    """One line in ``logs/<YYYY-MM>.md``, the file scripts/medha-log.sh appends to.

    Called under the vault lock. A log that cannot be written never undoes the change it
    records: the board is the ledger, the log is its history.
    """
    month = _now()[:7]
    try:
        logs = project_dir / "logs"
        logs.mkdir(exist_ok=True)
        target = logs / f"{month}.md"
        fresh = not target.exists()
        with open(target, "a", encoding="utf-8", newline="\n") as fh:
            if fresh:
                fh.write(f"# Log {month}\n\n")
            fh.write(entry + "\n")
    except OSError:
        pass


def _one_line(value: str) -> str:
    """A lesson is one line: a newline would start a block of its own in an append-only file."""
    return _safe_text(" ".join(str(value or "").split()))


def _normalize(value: str) -> str:
    """Lower case, punctuation as spaces, runs collapsed: how a lesson is compared to a title."""
    return " " + re.sub(r"[\W_]+", " ", str(value).lower()).strip() + " "


def _append_lessons(project_dir: Path, slugs: list[str], lesson: str) -> None:
    """One line per task at the end of ``notes/lessons.md``; only ever appends."""
    target = project_dir / "notes" / "lessons.md"
    try:
        target.parent.mkdir(exist_ok=True)
        fresh = not target.exists() or target.stat().st_size == 0
        needs_break = False
        if not fresh:
            with open(target, "rb") as fh:
                fh.seek(-1, os.SEEK_END)
                needs_break = fh.read(1) != b"\n"
        with open(target, "a", encoding="utf-8", newline="\n") as fh:
            if fresh:
                fh.write("# Lessons\n\n")
            elif needs_break:
                fh.write("\n")
            for slug in slugs:
                fh.write(f"- {_now()[:10]} · `{slug}` · {lesson}\n")
    except OSError as exc:
        raise MedhaError(f"cannot write {target}: {exc}") from exc


def _scripts_dir() -> Path | None:
    """The scripts/ that sit beside this package in a checkout or a plugin install."""
    candidates = [Path(os.environ["MEDHA_SCRIPTS"])] if os.environ.get("MEDHA_SCRIPTS") else []
    here = Path(__file__).resolve()
    candidates += [here.parents[1] / "scripts", here.parents[2] / "scripts"]
    return next((c for c in candidates if (c / "medha-log.sh").is_file()), None)


def _log_event(project_dir: Path, event: str, slug: str, text: str = "") -> None:
    """One ``<event>`` line in the month log, through ``scripts/medha-log.sh`` when it is here.

    medha-log.sh is the one place where a secret is stopped before it reaches a log, so it
    is asked first. The lock this process holds is handed over, so the script does not wait
    for it. Without the scripts (a pip install) the same line is written directly. Logging
    never undoes the change it records.
    """
    scripts = _scripts_dir()
    if scripts is not None:
        env = dict(os.environ)
        lock = lock_path(project_dir.parent.parent)
        if str(lock) in _held:
            env.update(MEDHA_LOCK_HELD=str(lock), MEDHA_LOCK_PID=str(os.getpid()))
        try:
            done = subprocess.run(
                ["bash", str(scripts / "medha-log.sh"), "event", str(project_dir), event, slug,
                 *([text] if text else [])],
                capture_output=True, text=True, timeout=30, env=env)
            if done.returncode == 0:
                return
        except (OSError, subprocess.SubprocessError):
            pass
    _append_log(project_dir, f"- {_now()} · {event} · {slug}" + (f" · {_safe_text(text)}" if text else ""))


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
        try:
            age = (today - date.fromisoformat(last)).days
        except ValueError:
            continue  # a hand-written or injected date is not a reason to fail the report
        if age > STALE_LOG_DAYS:
            out.append({"project": path.parent.parent.name, "log": str(path),
                        "last_entry": last, "days": age})
    return out


def _write_note(path: Path, lines: list[str], trailing_newline: bool) -> None:
    """Write through a Syncthing-ignored sibling file: the vault may be replicating."""
    content = "\n".join(lines) + ("\n" if trailing_newline else "")
    try:
        mode = stat.S_IMODE(path.stat().st_mode)
    except OSError:
        mode = None
    handle, tmp = tempfile.mkstemp(dir=str(path.parent), prefix="~syncthing~medha-", suffix=".tmp")
    try:
        with os.fdopen(handle, "w", encoding="utf-8", newline="\n") as fh:
            fh.write(content)
            fh.flush()
            os.fsync(fh.fileno())
        if mode is not None:
            os.chmod(tmp, mode)  # mkstemp is 0600; a shared vault keeps its own mode
        os.replace(tmp, path)
    except BaseException:
        Path(tmp).unlink(missing_ok=True)
        raise
