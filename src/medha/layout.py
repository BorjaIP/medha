"""The layout: where Medha keeps things, and whether a vault actually matches it.

One root, one contract, no dependence on a folder called `private`. A user's vault may keep its
unpublished material in `private/`, in `wiki/`, in an iCloud folder or nowhere at all; Medha
does not guess, it asks for the vault and then owns exactly one folder inside it:

    <vault>/medha/
    ├── <project>/project.md      the board: one file per project   (protocol §2)
    ├── <project>/logs/           receipts by date                  (protocol §8)
    ├── <project>/notes/          knowledge by subject              (protocol §9)
    ├── sessions/<harness>/       transcripts, written by `harvest`
    ├── journal/                  the curated note, one per session worth keeping
    └── inbox/                    proposals waiting for a person

`medha layout` audits a vault against that and reports; it never moves anything. Moving is a
decision with a diff, and this repository does not make it on someone's behalf.
"""

from __future__ import annotations

import json
import subprocess
from pathlib import Path

from . import board

ROOT = "medha"
RESERVED = ("sessions", "journal", "inbox", "templates")
SKIP_TOP = {".git", ".obsidian", ".trash", ".venv", "node_modules", "__pycache__", "templates"}


def _folder(vault: Path) -> Path:
    return Path(vault) / ROOT


def _md_files(vault: Path) -> list[Path]:
    out = []
    for path in Path(vault).rglob("*.md"):
        parts = set(path.relative_to(vault).parts[:-1])
        if parts & SKIP_TOP:
            continue
        out.append(path)
    return out


def _kind(path: Path) -> str:
    try:
        head = path.read_text(encoding="utf-8-sig", errors="replace")[:600]
    except OSError:
        return ""
    if not head.startswith("---"):
        return ""
    return board.read_frontmatter(head).get("kind", "")


def _is_board(path: Path) -> bool:
    try:
        head = path.read_text(encoding="utf-8-sig", errors="replace")[:800]
    except OSError:
        return False
    fields = board.read_frontmatter(head) if head.startswith("---") else {}
    return bool(fields.get("project") and fields.get("status"))


def _ignored_by_git(vault: Path, target: Path) -> bool | None:
    """Whether git ignores the root, when the vault lives inside a repository at all."""
    try:
        inside = subprocess.run(["git", "-C", str(vault), "rev-parse", "--show-toplevel"],
                                capture_output=True, text=True, timeout=10)
    except (OSError, subprocess.SubprocessError):
        return None
    if inside.returncode != 0:
        return None
    check = subprocess.run(["git", "-C", str(vault), "check-ignore", "-q", str(target)],
                           capture_output=True, text=True)
    return check.returncode == 0


def audit(vault: Path) -> dict:
    """Every deviation from the layout, as data, with the fix named."""
    vault = Path(vault)
    root = _folder(vault)
    findings: list[dict] = []

    def note(level: str, code: str, message: str, fix: str = "") -> None:
        findings.append({"level": level, "code": code, "message": message, "fix": fix})

    if not vault.is_dir():
        note("error", "vault-missing", f"vault not found: {vault}", "pass --vault or set it in the config")
        return {"vault": str(vault), "findings": findings, "counts": {}}
    if not root.is_dir():
        note("warn", "root-missing", f"no {ROOT}/ folder in the vault",
             f"run `medha init` (it creates {ROOT}/<project>/project.md) or `medha harvest`")
        return {"vault": str(vault), "findings": findings, "counts": {"projects": 0}}

    boards = sorted(p for p in root.glob("*/project.md") if _is_board(p))
    projects = {p.parent.name for p in boards}

    # A folder in the root that is neither a board nor a reserved name is an accident in
    # waiting: someone will expect it to be tracked and it will not be.
    for folder in sorted(p for p in root.iterdir() if p.is_dir()):
        if folder.name in RESERVED or folder.name in projects:
            continue
        if not folder.glob("*.md"):
            continue
        note("warn", "folder-without-board",
             f"{ROOT}/{folder.name}/ holds notes but has no project.md",
             f"add {ROOT}/{folder.name}/project.md, or move the notes under an existing project")

    for name in RESERVED:
        if name in projects:
            note("error", "reserved-name",
                 f"a project is called {name!r}, which is a reserved folder in {ROOT}/",
                 "rename the project slug")

    # Boards anywhere else: the old convention. Reported, never deleted.
    legacy = [p for p in _md_files(vault)
              if p.name == "project.md" and root not in p.parents and _is_board(p)]
    if legacy:
        where = ", ".join(str(p.parent.relative_to(vault)) for p in legacy[:3])
        note("warn", "boards-outside-root",
             f"{len(legacy)} project.md outside {ROOT}/ ({where}{', …' if len(legacy) > 3 else ''})",
             "one board per project: move it under medha/<slug>/ or leave it and accept two registries")

    # A `project_id:` record is the older private-project format: a document about a project,
    # not a board. Naming them stops the count above from looking like an omission.
    records = [p for p in _md_files(vault)
               if p.name == "project.md" and root not in p.parents and not _is_board(p)
               and "project_id:" in p.read_text(encoding="utf-8-sig", errors="replace")[:800]]
    if records:
        note("info", "legacy-project-records",
             f"{len(records)} older project records use `project_id:` and are not boards",
             "leave them as documents; Medha's board is medha/<slug>/project.md")

    transcripts = [p for p in _md_files(vault) if _kind(p) == "transcript"]
    stray = [p for p in transcripts if (root / "sessions") not in p.parents]
    if stray:
        note("error", "transcript-outside-sessions",
             f"{len(stray)} transcript note(s) outside {ROOT}/sessions/",
             "transcripts belong in one place; `harvest` writes them there by default")

    curated = [p for p in _md_files(vault) if _kind(p) == "session"]
    misplaced = [p for p in curated if (root / "journal") not in p.parents]
    if misplaced:
        note("warn", "journal-outside-root",
             f"{len(misplaced)} curated session note(s) outside {ROOT}/journal/",
             "keep the summary next to the transcripts it summarises")

    sessions = root / "sessions"
    if sessions.is_dir():
        for harness in sorted(p for p in sessions.iterdir() if p.is_dir()):
            if not (harness / "index.md").exists():
                note("warn", "harness-without-index",
                     f"{ROOT}/sessions/{harness.name}/ has no index.md",
                     "re-run `medha harvest --write` to regenerate it")

    ignored = _ignored_by_git(vault, root)
    if ignored is False:
        note("error", "root-published",
             f"{ROOT}/ is not ignored by git, so transcripts would be committed",
             f"add {ROOT}/ to .gitignore, or move the Medha root into a folder that is")

    errors = sum(1 for f in findings if f["level"] == "error")
    warnings = sum(1 for f in findings if f["level"] == "warn")
    return {
        "vault": str(vault),
        "root": str(root),
        "findings": findings,
        "counts": {
            "projects": len(projects),
            "transcripts": len(transcripts),
            "curated": len(curated),
            "boards_outside": len(legacy),
            "errors": errors,
            "warnings": warnings,
        },
    }


def render(report: dict) -> str:
    counts = report.get("counts", {})
    lines = [f"vault {report['vault']}"]
    if counts:
        lines.append(f"{counts.get('projects', 0)} projects · "
                     f"{counts.get('transcripts', 0)} transcripts · "
                     f"{counts.get('curated', 0)} curated")
    if not report["findings"]:
        lines.append("ok   the layout matches the standard")
        return "\n".join(lines)
    for item in report["findings"]:
        lines.append(f"{item['level']:5} {item['code']:26} {item['message']}")
        if item["fix"]:
            lines.append(f"      → {item['fix']}")
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    import argparse

    parser = argparse.ArgumentParser(prog="medha layout",
                                     description="Check a vault against the Medha layout.")
    parser.add_argument("--vault", default="", help="vault path (default: the configured one)")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args(argv)

    try:
        vault = board.vault_root(args.vault or None)
    except board.MedhaError as exc:
        print(f"layout: {exc}")
        return 1
    report = audit(vault)
    if args.json:
        print(json.dumps(report, ensure_ascii=False, indent=2))
    else:
        print(render(report))
    return 1 if report["counts"].get("errors") else 0


if __name__ == "__main__":
    raise SystemExit(main())
