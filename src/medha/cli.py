"""The `medha` command: the same ledger the scripts write, installable with uvx.

Every command goes through ``board.py``, so the pip package, the shell scripts and the
Obsidian plugin share one implementation of the format, the lock and the receipts.
"""

from __future__ import annotations

import argparse
import json
import sys
from datetime import date
from pathlib import Path
import os

from . import __version__, board, brief, formats, harvest, layout, probe

try:  # `distill` lives on its own branch until it merges; the CLI must import without it
    from . import distill
except ImportError:  # pragma: no cover - the import guard is the point
    distill = None


def _vault(args) -> str | None:
    return getattr(args, "vault", None)


def _project(args) -> str:
    return getattr(args, "project", None)


def _print_tasks(tasks: list[dict], as_json: bool) -> None:
    if as_json:
        print(json.dumps(tasks, indent=2, ensure_ascii=False))
        return
    if not tasks:
        print("nothing")
        return
    width = max(len(t["slug"]) for t in tasks)
    for t in tasks:
        print(f"{t['status']:<11} {t['slug']:<{width}}  {t.get('title', '')}")


def cmd_init(args) -> int:
    # First run: there is no config to allow the path yet, and `board.vault_root` is
    # strict on purpose (a model must not be able to name any folder). The owner's
    # own first command writes the config that allows it, once.
    config = board.config_path()
    if not config.is_file() and _vault(args):
        root = Path(os.path.expanduser(str(_vault(args)))).resolve()
        if not root.is_dir():
            print(f"medha: no such directory: {root}", file=sys.stderr)
            return 2
        config.parent.mkdir(parents=True, exist_ok=True)
        config.write_text(f"vault: {root}\n", encoding="utf-8")
        print(f"config written: {config}")
    root = board.vault_root(_vault(args))
    slug = board._slugify(args.name)
    project_dir = root / "medha" / slug
    note = project_dir / "project.md"
    if note.exists():
        print(f"already there: {note}", file=sys.stderr)
        return 1
    project_dir.mkdir(parents=True, exist_ok=True)
    note.write_text(
        "---\n"
        f"title: {args.name}\n"
        f"project: {slug}\n"
        "status: active\n"
        f"created: {date.today().isoformat()}\n"
        "---\n"
        f"# {args.name}\n\n"
        "## Tasks\n",
        encoding="utf-8",
    )
    print(note)
    return 0


def cmd_list(args) -> int:
    _print_tasks(
        board.list_tasks(project=_project(args), status=args.status, vault=_vault(args)),
        args.json,
    )
    return 0


def cmd_ready(args) -> int:
    _print_tasks(board.ready_tasks(_project(args), _vault(args)), args.json)
    return 0


def cmd_add(args) -> int:
    task = board.add_task(
        _project(args), args.title, args.slug, args.priority, args.type,
        args.description, args.acceptance, _vault(args),
    )
    print(json.dumps(task, ensure_ascii=False) if args.json else task["slug"])
    return 0


def cmd_start(args) -> int:
    task = board.start_task(_project(args), args.slug, args.run or "", _vault(args),
                            args.override_wip or "")
    print(task["status"])
    return 0


def cmd_done(args) -> int:
    task = board.done_task(_project(args), args.slug, args.trace, args.run or "", _vault(args))
    print(task["status"])
    return 0


def cmd_brief(args) -> int:
    """Write the one file a worker needs, next to the working tree."""
    root = board.vault_root(_vault(args))
    projects = [args.project] if args.project else [
        project["project"] for project in board.status_report(_vault(args))["projects"]]
    for project in projects:
        try:
            _path, _frontmatter, text = board._find_project(root, project)
        except board.MedhaError:
            continue
        # `list_tasks` returns a summary; the brief needs the block, so it parses the note.
        for task in board.parse_tasks(text):
            if task["slug"] != args.slug:
                continue
            try:
                path = brief.write(task, project, root)
            except FileNotFoundError as err:
                print(f"medha: {err}", file=sys.stderr)
                return 2
            print(str(path))
            return 0
    print(f"medha: no task '{args.slug}'", file=sys.stderr)
    return 1


def cmd_mcp(args) -> int:
    """Serve the ledger over MCP: the same seven tools Hermes already has as a plugin."""
    from . import mcp
    return mcp.serve()


def cmd_digest(args) -> int:
    """The board in a few lines, shaped for the harness's session-start hook."""
    from . import mcp
    # A hook that exits non-zero puts an error banner in front of every session, so an
    # unconfigured vault is a sentence here, not a failure: the harness opens anyway.
    try:
        text = mcp.digest_text(_vault(args))
    except board.MedhaError:
        text = "medha: no vault configured (run `medha init <project>`)"
    if args.hook == "codex":
        print(json.dumps({"additionalContext": text}, ensure_ascii=False))
    else:
        print(text)
    return 0


def cmd_status(args) -> int:
    report = board.status_report(_vault(args))
    if args.json:
        print(json.dumps(report, indent=2, ensure_ascii=False))
        return 0 if report.get("ok", True) else 1
    print(f"vault {report['vault']}")
    for project in report["projects"]:
        counts = project["counts"]
        summary = " ".join(f"{k}={v}" for k, v in counts.items() if v)
        print(f"  {project['project']:<20} {summary}")
    for wait in report.get("waiting_on_world", []):
        print(f"waiting on the world: {', '.join(wait['blockers'])} holds "
              f"{wait['project']}/{wait['slug']} at {wait['status']}")
    if report.get("not_a_project"):
        print(f"not a project: {', '.join(report['not_a_project'])}")
    for problem in report.get("problems", []):
        print(f"problem: {problem}", file=sys.stderr)
    return 0 if report.get("ok", True) else 1


def cmd_layout(args) -> int:
    report = layout.audit(board.vault_root(_vault(args)))
    if args.json:
        print(json.dumps(report, indent=2, ensure_ascii=False))
    else:
        print(layout.render(report))
    return 1 if report["counts"].get("errors") else 0


def cmd_distill(args) -> int:
    """Forward to the distill layer, which owns its own flags and its own report."""
    argv = ["--vault", str(board.vault_root(_vault(args)))]
    for flag, value in (("--signals", args.signals), ("--project", args.project),
                        ("--accept", args.accept), ("--drop", args.drop)):
        if value:
            argv += [flag, value]
    if args.limit:
        argv += ["--limit", str(args.limit)]
    for flag, given in (("--write", args.write), ("--list", args.list), ("--json", args.json)):
        if given:
            argv.append(flag)
    return distill.main(argv)


def cmd_probe(args) -> int:
    """An unknown store, described: what files, what keys, what a record looks like."""
    report = probe.probe(Path(args.path))
    if args.json:
        print(json.dumps(report, indent=2, ensure_ascii=False, default=str))
    else:
        print(probe.render(report))
    return 1 if "error" in report else 0


def cmd_harvest(args) -> int:
    """`detect` prints stores; `import` reads them, and writes nothing unless --write."""
    found = harvest.detect(Path(args.root).expanduser() if args.root else None)
    if args.action == "detect":
        if args.json:
            print(json.dumps(found, indent=2, ensure_ascii=False))
            return 0
        print(f"{'harness':14} {'sessions':>9} {'size':>10}  path")
        for item in found:
            flag = "" if item.get("parseable", True) else "  (not parsed yet)"
            print(f"{item['harness']:14} {item['sessions']:9} "
                  f"{item.get('bytes', 0) / 1e6:9.1f}M  {item['path']}{flag}")
        if not found:
            print("nothing found: no harness store on this machine")
        return 0

    out = Path(args.out).expanduser() if args.out else board.vault_root(_vault(args)) / layout.ROOT / "sessions"
    if args.action == "index":
        rebuilt = harvest.rebuild_indexes(out)
        if not rebuilt:
            print(f"nothing to index under {out}")
            return 0
        for name, count in sorted(rebuilt.items()):
            print(f"{name:14} {count} transcripts")
        return 0
    # One reader layer: whatever `formats.collect` can read is what the archive gets. The old
    # three-way branch here is how Pi, OpenCode and Gemini were detected but silently never imported.
    sessions, skipped = formats.collect(
        home=Path(args.root).expanduser() if args.root else None,
        only=tuple(args.only.split(",")) if getattr(args, "only", None) else ())
    report = harvest.import_sessions(sessions, out, write=args.write,
                                     refresh=getattr(args, "refresh", False))
    if args.json:
        print(json.dumps({**report, "out": str(out)}, indent=2, ensure_ascii=False))
        return 0
    print(f"{len(sessions)} sessions read · {report['new']} new · {report['known']} already known")
    for item in skipped:
        print(f"  skipped {item['harness']:12} {item['reason'][:60]}")
    for name, count in sorted(report["harnesses"].items()):
        print(f"  {name:14} {count} to write")
    print(f"written to {out}" if args.write else f"dry run: nothing written (would go to {out})")
    return 0


def build_parser() -> argparse.ArgumentParser:
    # `--vault` belongs to every command, not to the program: `medha list --vault X`
    # is what people type, and argparse only accepts an option after the command it
    # was declared under.
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument(
        "--vault",
        help="vault path (default: the one in ~/.config/medha/config.md)",
    )
    parser = argparse.ArgumentParser(prog="medha", description="A task ledger in your vault.")
    parser.add_argument("--version", action="version", version=f"medha {__version__}")
    sub = parser.add_subparsers(dest="command", required=True)

    p = sub.add_parser("init", help="create a project note", parents=[common])
    p.add_argument("name")
    p.set_defaults(func=cmd_init)

    for name, func, text in (("list", cmd_list, "every task"), ("ready", cmd_ready, "tasks nothing blocks")):
        p = sub.add_parser(name, help=text, parents=[common])
        p.add_argument("--project")
        p.add_argument("--json", action="store_true")
        if name == "list":
            p.add_argument("--status", choices=board.STATUSES)
        p.set_defaults(func=func)

    p = sub.add_parser("add", help="append a backlog task", parents=[common])
    p.add_argument("title")
    p.add_argument("--project", required=True)
    p.add_argument("--slug")
    p.add_argument("--priority", default="medium", choices=board.PRIORITIES)
    p.add_argument("--type", default="chore", choices=board.TYPES)
    p.add_argument("--description", default="")
    p.add_argument("--acceptance", default="")
    p.add_argument("--json", action="store_true")
    p.set_defaults(func=cmd_add)

    p = sub.add_parser("start", help="move a task to in-progress", parents=[common])
    p.add_argument("slug")
    p.add_argument("--project", required=True)
    p.add_argument("--run", default="")
    p.add_argument("--override-wip", default="", metavar="REASON",
                   help="start an agent task although the review queue is at its cap; "
                        "the reason is logged")
    p.set_defaults(func=cmd_start)

    p = sub.add_parser("done", help="close a task with its receipt", parents=[common])
    p.add_argument("slug")
    p.add_argument("--project", required=True)
    p.add_argument("--trace", required=True, help="what proves it: commit, PR, run")
    p.add_argument("--run", default="")
    p.set_defaults(func=cmd_done)

    p = sub.add_parser("brief", help="write the one file a worker needs", parents=[common])
    p.add_argument("slug")
    p.add_argument("--project")
    p.set_defaults(func=cmd_brief)

    p = sub.add_parser("status", help="is the ledger coherent?", parents=[common])
    p.add_argument("--json", action="store_true")
    p.set_defaults(func=cmd_status)

    # Two verbs that answer "where does this go?": one audits the layout, the other fills
    # the session folder. Neither decides the vault; both read it from the config.
    p = sub.add_parser("layout", help="does the vault match the Medha layout?", parents=[common])
    p.add_argument("--json", action="store_true")
    p.set_defaults(func=cmd_layout)

    if distill is not None:  # a branch without the second layer gets no verb, not a traceback
        p = sub.add_parser("distill", help="propose what is worth keeping from the archive",
                           parents=[common])
        p.add_argument("--write", action="store_true", help="write the queue; default is a dry run")
        p.add_argument("--signals", default="", help="echo,loose-end,decision,command")
        p.add_argument("--limit", type=int, default=0)
        p.add_argument("--list", action="store_true", help="what is pending")
        p.add_argument("--accept", default="", help="accept a proposal id")
        p.add_argument("--drop", default="", help="drop a proposal id")
        p.add_argument("--project", default="")
        p.add_argument("--json", action="store_true")
        p.set_defaults(func=cmd_distill)

    p = sub.add_parser("probe", help="describe a store nobody has mapped yet", parents=[common])
    p.add_argument("path")
    p.add_argument("--json", action="store_true")
    p.set_defaults(func=cmd_probe)

    p = sub.add_parser("harvest", help="import harness sessions into the vault", parents=[common])
    p.add_argument("action", nargs="?", default="detect", choices=["detect", "import", "index"])
    p.add_argument("--out", default="", help=f"default: <vault>/{layout.ROOT}/sessions")
    p.add_argument("--root", default="", help="home to scan (default: $HOME)")
    p.add_argument("--write", action="store_true", help="actually write; default is a dry run")
    p.add_argument("--only", default="", help="comma-separated harnesses, e.g. pi,opencode")
    p.add_argument("--refresh", action="store_true", help="rewrite notes that already exist")
    p.add_argument("--json", action="store_true")
    p.set_defaults(func=cmd_harvest)
    # Two verbs that make the ledger visible where the work happens. Neither decides
    # anything: `mcp` exposes the tools a harness calls, `digest` prints what to open with.
    p = sub.add_parser("mcp", help="serve the ledger over the Model Context Protocol",
                       parents=[common])
    p.set_defaults(func=cmd_mcp)

    p = sub.add_parser("digest", help="what a session should open with", parents=[common])
    p.add_argument("--hook", choices=["claude", "codex"], default="claude")
    p.set_defaults(func=cmd_digest)

    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    try:
        return args.func(args)
    except board.MedhaError as error:
        print(f"medha: {error}", file=sys.stderr)
        # A full review queue has its own status (7), the one scripts/medha-start.sh uses.
        return getattr(error, "code", 2)


if __name__ == "__main__":  # pragma: no cover
    raise SystemExit(main())
