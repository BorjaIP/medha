"""Medha for Hermes: the board's tools over the vault's ``project.md`` notes.

The board is for the human; these tools are the agent's side of the same ledger. They read
``vault:`` from ``~/.config/medha/config.md`` and touch nothing outside it: no network, no
database, no telemetry. The Markdown format and its rules live in ``../docs/protocol.md``.
"""

from __future__ import annotations

import json
import os

from . import board

TOOLSET = "medha"

_PROJECT = {"type": "string", "description": "Project slug, as in the project: field of project.md."}
_STATUS = {"type": "string", "enum": list(board.STATUSES), "description": "Filter by task status."}
_SLUG = {"type": "string", "description": "Kebab-case task slug, unique within the project."}
_PRIORITY = {"type": "string", "enum": list(board.PRIORITIES)}
_TYPE = {"type": "string", "enum": list(board.TYPES)}
# The config names the default vault; a call may name another one, so a session that
# touches two vaults does not have to rewrite the config under the other one's feet.
_VAULT = {"type": "string",
          "description": ("Vault path, when it is not the one in ~/.config/medha/config.md. "
                          "It must be that vault or one listed under 'vaults:' in the same file: "
                          "any other path is refused and the write lock follows the one used.")}

_LIST_SCHEMA = {
    "name": "medha_list",
    "description": ("List tasks of the Medha board: project, slug, status, priority and title. "
                    "Reads every medha/*/project.md in the vault unless a project is given."),
    "parameters": {
        "type": "object",
        "properties": {
            "project": _PROJECT,
            "vault": _VAULT,
            "status": _STATUS,
            "repo": {
                "type": "string",
                "description": (
                    "owner/name of the repository you are working in, e.g. "
                    "BorjaIP/medha, or a path inside it. Answers \"what should I do "
                    "in this repo\" without naming the project."),
            },
        },
    },
}

_ADD_SCHEMA = {
    "name": "medha_add",
    "description": ("Add a task to a Medha project note as owner::agent, status::backlog. "
                    "The slug defaults to a kebab-case form of the title and must be unique."),
    "parameters": {
        "type": "object",
        "properties": {
            "project": _PROJECT,
            "vault": _VAULT,
            "title": {"type": "string", "description": "Imperative one-line title."},
            "slug": _SLUG,
            "priority": _PRIORITY,
            "type": _TYPE,
            "description": {"type": "string", "description": "What the task is, in one or two sentences."},
            "acceptance": {"type": "string", "description": "Definition of done."},
        },
        "required": ["project", "title"],
    },
}

_START_SCHEMA = {
    "name": "medha_start",
    "description": ("Mark a Medha task as in-progress before working on it, so the board "
                    "reflects what is happening while it happens instead of only afterwards."),
    "parameters": {
        "type": "object",
        "properties": {
            "project": _PROJECT,
            "vault": _VAULT,
            "slug": _SLUG,
            "run": {"type": "string",
                    "description": ("**Run:** body to stamp, e.g. 'started 2026-12-01 10:00 · "
                                    "repo BorjaIP/medha'. Ignored when the task already has one.")},
        },
        "required": ["project", "slug"],
    },
}

_DONE_SCHEMA = {
    "name": "medha_done",
    "description": ("Close a Medha task that is in review, through the same rules as "
                    "medha-review.sh --accept: it needs a **Trace:**, a verdict that matches "
                    "the head and a lesson. A task in any other status is refused."),
    "parameters": {
        "type": "object",
        "properties": {
            "project": _PROJECT,
            "vault": _VAULT,
            "slug": _SLUG,
            "trace": {"type": "string",
                      "description": "Evidence: commit, diffstat, test run or task document."},
            "run": {"type": "string",
                    "description": ("**Run:** body, e.g. 'started 2026-12-01 10:00 · ended "
                                    "2026-12-01 10:40 · repo /path · branch feat/x'. Kept as is "
                                    "when omitted and the task already has one.")},
            "lesson": {"type": "string",
                       "description": ("One line: what you would want to know next time. "
                                       "Closing costs one, and it must not restate the title.")},
        },
        "required": ["project", "slug", "trace", "lesson"],
    },
}

_STATUS_SCHEMA = {
    "name": "medha_status",
    "description": ("Health of the Medha vault: tasks per status, projects without a notes/ "
                    "folder, logs with no entry for more than 31 days."),
    "parameters": {"type": "object", "properties": {}},
}

_READY_SCHEMA = {
    "name": "medha_ready",
    "description": ("The tasks an agent may pick up now: backlog, unblocked, owner agent. "
                    "Use it before asking which task to do; asking the board is cheaper than "
                    "asking the person."),
    "parameters": {
        "type": "object",
        "properties": {
            "project": _PROJECT,
            "vault": _VAULT,
        },
    },
}

_REVIEW_SCHEMA = {
    "name": "medha_review",
    "description": ("The review queue: what is waiting on the person, with the verdict, the "
                    "evidence and what closing would cost (class merged, reversible or inspect; "
                    "stale when the verdict is about an older commit). action=list reads it. "
                    "accept closes the given slugs, accept_merged closes what is already on "
                    "origin/main (a plan unless yes is true), back returns one slug to "
                    "in-progress with a reason. Closing is the person's decision: call accept, "
                    "accept_merged or back only when they asked for it. A task with no "
                    "**Trace:** is refused, and so is a stale or failed verdict unless force "
                    "is true."),
    "parameters": {
        "type": "object",
        "properties": {
            "action": {"type": "string", "enum": ["list", "accept", "accept_merged", "back"],
                       "description": "What to do; list when omitted."},
            "project": _PROJECT,
            "slugs": {"type": "array", "items": {"type": "string"},
                      "description": "Task slugs: one or more for accept, exactly one for back."},
            "reason": {"type": "string", "description": "Why the task goes back (action=back)."},
            "yes": {"type": "boolean",
                    "description": "accept_merged writes only when true; otherwise it returns the plan."},
            "force": {"type": "boolean",
                      "description": "accept closes a stale or failed verdict only when true."},
            "lesson": {"type": "string",
                       "description": "accept and accept_merged need it: one line, not the title."},
            "vault": _VAULT,
        },
    },
}

_TOOLS = (
    ("medha_list", _LIST_SCHEMA),
    ("medha_ready", _READY_SCHEMA),
    ("medha_add", _ADD_SCHEMA),
    ("medha_start", _START_SCHEMA),
    ("medha_done", _DONE_SCHEMA),
    ("medha_status", _STATUS_SCHEMA),
    ("medha_review", _REVIEW_SCHEMA),
)


def _call(function, **kwargs):
    """Run one board function and answer as JSON: tools return text, never exceptions."""
    try:
        result = function(**kwargs)
    except board.MedhaError as exc:
        return json.dumps({"ok": False, "error": str(exc)}, ensure_ascii=False)
    return json.dumps({"ok": True, "result": result}, ensure_ascii=False)


def handle_list(args):
    repo = args.get("repo") or ""
    # A path is accepted too, so an agent can pass its own working directory.
    if repo and os.path.isdir(os.path.expanduser(repo)):
        repo = board.repo_of(repo) or ""
    return _call(board.list_tasks, project=args.get("project"),
                 status=args.get("status"), repo=repo or None,
                 vault=args.get("vault") or None)


def handle_ready(args):
    return _call(board.ready_tasks, project=args.get("project") or None,
                 vault=args.get("vault") or None)


def handle_add(args):
    return _call(board.add_task, project=args.get("project", ""), title=args.get("title", ""),
                 slug=args.get("slug") or None, priority=args.get("priority") or "medium",
                 type=args.get("type") or "chore", description=args.get("description") or "",
                 acceptance=args.get("acceptance") or "", vault=args.get("vault") or None)


def handle_start(args):
    return _call(board.start_task, project=args.get("project", ""), slug=args.get("slug", ""),
                 run=args.get("run", ""), vault=args.get("vault") or None)


def handle_done(args):
    return _call(board.done_task, project=args.get("project", ""), slug=args.get("slug", ""),
                 trace=args.get("trace", ""), run=args.get("run") or "",
                 lesson=args.get("lesson") or "", vault=args.get("vault") or None)


def handle_status(args):
    return _call(board.status_report, vault=args.get("vault") or None)


def handle_review(args):
    action = args.get("action") or "list"
    project = args.get("project") or ""
    vault = args.get("vault") or None
    slugs = args.get("slugs") or []
    if isinstance(slugs, str):
        slugs = [slugs]
    if action == "list":
        return _call(board.review_tasks, project=project or None, vault=vault)
    if action == "accept":
        try:
            result = board.accept(project, slugs, force=bool(args.get("force")), vault=vault,
                                 lesson=args.get("lesson") or "")
        except board.MedhaError as exc:
            return json.dumps({"ok": False, "error": str(exc)}, ensure_ascii=False)
        if result["refused"]:
            # The valid slugs are closed; the answer still says no, with every reason.
            error = "; ".join(entry["reason"] for entry in result["refused"])
            return json.dumps({"ok": False, "error": error, "result": result}, ensure_ascii=False)
        return json.dumps({"ok": True, "result": result}, ensure_ascii=False)
    if action == "accept_merged":
        return _call(board.accept_merged, project=project, yes=bool(args.get("yes")), vault=vault,
                     lesson=args.get("lesson") or "")
    if action == "back":
        if len(slugs) != 1:
            return json.dumps({"ok": False, "error": "back takes exactly one slug"})
        return _call(board.back_task, project=project, slug=slugs[0],
                     reason=args.get("reason") or "", vault=vault)
    return json.dumps({"ok": False, "error": f"unknown action '{action}' "
                                             "(expected: list, accept, accept_merged, back)"})


_HANDLERS = {
    "medha_list": handle_list,
    "medha_ready": handle_ready,
    "medha_add": handle_add,
    "medha_start": handle_start,
    "medha_done": handle_done,
    "medha_status": handle_status,
    "medha_review": handle_review,
}


def register(ctx) -> None:
    """Register the board tools (called once by the Hermes plugin loader)."""
    for name, schema in _TOOLS:
        ctx.register_tool(name=name, toolset=TOOLSET, schema=schema,
                          handler=_HANDLERS[name], description=schema["description"])


__all__ = ["register", "handle_add", "handle_done", "handle_list", "handle_ready",
           "handle_review", "handle_status"]
