"""`medha brief`: one file a worker can start from without the vault.

A small model handed "do task X" opens the board, finds the line, then takes a wrong turn into
the rest of the note. The brief is the same information arranged for exactly one reader: what
done means, how it will be judged, and where the board is. It is generated, never edited, and it
carries no timestamp so regenerating it is a no-op.
"""

from __future__ import annotations

import re
from pathlib import Path

# The command that decides a task is the first inline-code span in its acceptance that looks
# like a command. Quoting it is the point of a brief; running it is not, so its internals (the
# script body, the output) never travel with it.
_COMMAND_RE = re.compile(r"`([^`]+)`")
_COMMAND_WORDS = {
    "medha", "bash", "sh", "python", "python3", "node", "npm", "npx", "uv", "uvx",
    "gh", "git", "curl", "docker", "make", "pytest", "jq", "grep", "awk",
}


def _first_command(acceptance: str) -> str:
    for candidate in _COMMAND_RE.findall(acceptance):
        words = candidate.strip().split()
        if not words:
            continue
        program = words[0].rsplit("/", 1)[-1]
        if program in _COMMAND_WORDS:
            return candidate.strip()
        # A path only counts when it is one: `project.md` is a noun somebody mentioned in
        # backticks, `./scripts/x.sh` is something a shell can run.
        if candidate.startswith(("./", "/")) or (
            "/" in candidate and candidate.endswith((".sh", ".py", ".js", ".ts"))
        ):
            return candidate.strip()
    return ""


def brief_path(vault: Path, slug: str) -> Path:
    """`<repo>/odd/tasks/<slug>.md`: the vault's parent, which is the working tree."""
    return Path(vault).parent / "odd" / "tasks" / f"{slug}.md"


def render(task: dict, project: str, vault: Path) -> str:
    """The brief as text: stable bytes for the same task, no dates and no absolute noise."""
    acceptance = (task.get("acceptance") or "").strip()
    command = _first_command(acceptance)
    board_note = Path(vault) / "medha" / project / "project.md"
    lines = [
        f"# {task.get('title') or task['slug']}",
        "",
        f"project: {project} · slug: {task['slug']} · priority: {task.get('priority') or '-'}"
        f" · type: {task.get('type') or '-'} · status: {task.get('status') or '-'}",
        "",
        "## What done means",
        "",
        acceptance or "-",
        "",
    ]
    if command:
        lines += [
            "## How it will be judged",
            "",
            f"The command that decides this is `{command}`. It decides: do not read it as",
            "a suggestion and do not edit it to make it pass.",
            "",
        ]
    description = (task.get("description") or "").strip()
    if description:
        lines += ["## Context", "", description, ""]
    blockers = [b for b in task.get("blocked_by", []) if b]
    if blockers:
        lines += ["## Waiting on", ""]
        for blocker in blockers:
            if blocker.startswith("external:"):
                lines.append(f"- the world: {blocker.split(':', 1)[1]} (only the owner can clear it)")
            else:
                lines.append(f"- the task `{blocker}`")
        lines.append("")
    if task.get("trace"):
        lines += ["## Receipts so far", "", task["trace"].strip(), ""]
    lines += [
        "## Where the board is",
        "",
        f"- task line: `{board_note}`",
        f"- notes for this project: `{Path(vault) / 'medha' / project / 'notes'}`",
        "",
        "Close it with `medha done <slug> --project " + project + " --trace <what proves it>`.",
        "A claim is not a receipt.",
        "",
    ]
    return "\n".join(lines)


def write(task: dict, project: str, vault: Path) -> Path:
    """Write the brief next to the working tree. Refuses to invent the folder."""
    path = brief_path(vault, task["slug"])
    if not path.parent.is_dir():
        raise FileNotFoundError(
            f"{path.parent} does not exist: odd/ is a working area, the brief does not create it")
    path.write_text(render(task, project, vault), encoding="utf-8")
    return path
