"""`medha mcp`: the ledger as a Model Context Protocol server, standard library only.

Every harness Medha wants to be visible in speaks MCP — Claude Code, Codex, Hermes — so the
ledger is exposed once, here, and each harness only carries a manifest that points at it. The
alternative, one adapter per harness, means three implementations of "what is on my board" that
drift apart, which is the exact failure the ledger exists to prevent.

The protocol is JSON-RPC 2.0 over stdin/stdout, one object per line. It is small enough that a
dependency would cost more than it saves: medha ships with no runtime dependencies, and a server
that needs `pip install mcp` before it can say "nothing is in review" is not worth the trade.

Read tools never write. Write tools go through `board.py`, so the lock, the receipts and the WIP
cap apply exactly as they do from the scripts and the Hermes plugin. Nothing here decides a
policy of its own.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

if __package__ in (None, ""):  # `python3 src/medha/mcp.py`, which is how the plugin runs it
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
    from medha import board  # noqa: E402
else:
    from . import board

PROTOCOL_VERSION = "2025-06-18"


def _vault(arguments: dict) -> str | None:
    value = arguments.get("vault")
    return value if isinstance(value, str) and value else None


def _tool(name: str, description: str, properties: dict, required: list[str] | None = None) -> dict:
    schema: dict = {"type": "object", "properties": properties}
    if required:
        schema["required"] = required
    return {"name": name, "description": description, "inputSchema": schema}


_VAULT = {"type": "string", "description": "a vault listed in ~/.config/medha/config.md"}
_PROJECT = {"type": "string", "description": "project slug; omitted means every project"}

TOOLS = [
    _tool("medha_status", "How many tasks sit in each state, per project, plus what is "
          "in flight and what is waiting on the person.", {"vault": _VAULT}),
    _tool("medha_list", "Every task, or the ones in one state. The first thing to read before "
          "claiming a task exists.", {"project": _PROJECT, "status": {
              "type": "string", "enum": list(board.STATUSES)}, "vault": _VAULT}),
    _tool("medha_ready", "Tasks whose blockers are settled. Use it instead of guessing what to "
          "start next.", {"project": _PROJECT, "vault": _VAULT}),
    _tool("medha_review", "The queue waiting for a verdict, with the shape and the evidence of "
          "each task. Review is where tasks go to be judged, not buried.", {"project": _PROJECT,
                                                                          "vault": _VAULT}),
    _tool("medha_add", "Append a backlog task", {
        "project": _PROJECT, "title": {"type": "string"},
        "priority": {"type": "string", "enum": list(board.PRIORITIES)},
        "type": {"type": "string", "enum": list(board.TYPES)},
        "description": {"type": "string"}, "acceptance": {"type": "string"}, "vault": _VAULT},
          ["project", "title"]),
    _tool("medha_start", "Move a task to in-progress and record the run", {
        "project": _PROJECT, "slug": {"type": "string"},
        "run": {"type": "string", "description": "what is starting: model, worktree, branch"},
        "override_wip": {"type": "string", "description": "reason to start over the review cap"},
        "vault": _VAULT}, ["project", "slug"]),
    _tool("medha_done", "Close a task with the receipt that proves it", {
        "project": _PROJECT, "slug": {"type": "string"},
        "trace": {"type": "string", "description": "commit, PR or run that proves the work"},
        "run": {"type": "string"}, "vault": _VAULT}, ["project", "slug", "trace"]),
]

WRITE_TOOLS = {"medha_add", "medha_start", "medha_done"}


def call(name: str, arguments: dict) -> object:
    """Run one tool. Raises board.MedhaError, which the caller turns into isError."""
    vault = _vault(arguments)
    project = arguments.get("project") or None
    if name == "medha_status":
        return digest(vault=vault)
    if name == "medha_list":
        return board.list_tasks(project, arguments.get("status"), vault=vault)
    if name == "medha_ready":
        return board.ready_tasks(project, vault=vault)
    if name == "medha_review":
        return board.review_tasks(project, vault=vault)
    if name == "medha_add":
        return board.add_task(project, arguments["title"], None,
                              arguments.get("priority", "medium"),
                              arguments.get("type", "chore"),
                              arguments.get("description", ""),
                              arguments.get("acceptance", ""), vault)
    if name == "medha_start":
        return board.start_task(project, arguments["slug"], arguments.get("run", ""), vault,
                                arguments.get("override_wip", ""))
    if name == "medha_done":
        return board.done_task(project, arguments["slug"], arguments["trace"],
                               arguments.get("run", ""), vault)
    raise board.MedhaError(f"no such tool: {name}", 2)


def digest(vault: str | None = None, limit: int = 6) -> dict:
    """The state of the board in one object: what a session needs to open with."""
    tasks = board.list_tasks(None, None, vault=vault)
    counts: dict[str, int] = {state: 0 for state in board.STATUSES}
    for task in tasks:
        counts[task["status"]] = counts.get(task["status"], 0) + 1
    flight = [t for t in tasks if t["status"] == "in-progress"]
    waiting = [t for t in tasks if t["status"] == "review"]
    ready = board.ready_tasks(None, vault=vault)
    return {
        "counts": counts,
        "total": len(tasks),
        "in_flight": [{"slug": t["slug"], "project": t.get("project", ""),
                       "since": t.get("run", "")} for t in flight],
        "waiting_on_person": [{"slug": t["slug"], "project": t.get("project", "")}
                              for t in waiting],
        "ready": [t["slug"] for t in ready][:limit],
        "ready_total": len(ready),
    }


def _names(items: list[str], limit: int = 5) -> str:
    """Five names and a count: a session opener that dumps ten slugs gets skimmed, not read."""
    shown = items[:limit]
    rest = len(items) - len(shown)
    return ", ".join(shown) + (f" +{rest} more" if rest > 0 else "")


def digest_text(vault: str | None = None) -> str:
    """The digest as the few lines a session opener should see. Empty board says so."""
    state = digest(vault=vault)
    if not state["total"]:
        return "medha: no vault board yet (run `medha init <project>`)"
    counts = ", ".join(f"{n} {name}" for name, n in state["counts"].items() if n)
    lines = [f"medha: {state['total']} tasks · {counts}"]
    if state["in_flight"]:
        lines.append("in flight: " + _names([t["slug"] for t in state["in_flight"]]))
    if state["waiting_on_person"]:
        lines.append("waiting on you: "
                     + _names([t["slug"] for t in state["waiting_on_person"]]))
    if state["ready"]:
        lines.append(f"ready ({state['ready_total']}): " + _names(state["ready"]))
    lines.append("A task closes on evidence, not on an agent's word: `medha_done` needs a trace.")
    return "\n".join(lines)


def _reply(request_id, result: dict) -> dict:
    return {"jsonrpc": "2.0", "id": request_id, "result": result}


def _error(request_id, code: int, message: str) -> dict:
    return {"jsonrpc": "2.0", "id": request_id, "error": {"code": code, "message": message}}


def handle(request: dict) -> dict | None:
    """One request in, one response out. Notifications (no id) get None."""
    method = request.get("method", "")
    request_id = request.get("id")
    params = request.get("params") or {}
    if request_id is None and method.startswith("notifications/"):
        return None
    if method == "initialize":
        # Always our version, never the client's: echoing an unsupported protocolVersion is the
        # server claiming it can speak a protocol it has never implemented.
        return _reply(request_id, {
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {"tools": {"listChanged": False}},
            "serverInfo": {"name": "medha", "version": _version()},
            "instructions": "The ledger where a task closes on a receipt. Read before claiming.",
        })
    if method == "ping":
        return _reply(request_id, {})
    if method == "tools/list":
        return _reply(request_id, {"tools": TOOLS})
    if method == "tools/call":
        name = params.get("name", "")
        arguments = params.get("arguments") or {}
        if name not in {tool["name"] for tool in TOOLS}:
            return _error(request_id, -32602, f"unknown tool: {name}")
        try:
            result = call(name, arguments)
        except board.MedhaError as error:
            return _reply(request_id, {"content": [{"type": "text", "text": str(error)}],
                                       "isError": True})
        except (KeyError, TypeError) as error:
            return _reply(request_id, {"content": [{"type": "text",
                                                    "text": f"bad arguments: {error}"}],
                                       "isError": True})
        if isinstance(result, str):
            text = result
        else:
            text = json.dumps(result, indent=2, ensure_ascii=False, default=str)
        return _reply(request_id, {"content": [{"type": "text", "text": text}], "isError": False})
    return _error(request_id, -32601, f"unknown method: {method}")


def _version() -> str:
    try:
        from medha import __version__ as version
        return version
    except Exception:  # pragma: no cover - the version is a label, not a dependency
        return "0"


def serve() -> int:
    """Read line-delimited JSON-RPC until stdin closes."""
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            request = json.loads(line)
        except json.JSONDecodeError:
            print(json.dumps(_error(None, -32700, "parse error")), flush=True)
            continue
        if not isinstance(request, dict):
            # `null`, `[1]` and `"x"` are valid JSON and not a request. Answer once and keep
            # going: a server that dies on one line is a server the harness cannot trust.
            print(json.dumps(_error(None, -32600, "not a JSON-RPC request object")), flush=True)
            continue
        try:
            response = handle(request)
        except Exception as error:  # a server that dies on one bad call is unusable
            response = _error(request.get("id"), -32603, f"internal error: {error}")
        if response is not None:
            print(json.dumps(response, ensure_ascii=False), flush=True)
    return 0


if __name__ == "__main__":  # pragma: no cover
    raise SystemExit(serve())
