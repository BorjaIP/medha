# The ledger inside your harness

Medha is one ledger and one set of tools. Every harness that can speak MCP sees the same seven
tools, reads the same `medha/<project>/project.md`, and applies the same rules — the lock, the
receipt, the WIP cap. Nothing here is a second implementation: the harness adapters are
manifests that point at `src/medha/mcp.py`.

| Harness | What it gets | Where it comes from |
|---|---|---|
| **Claude Code** | 7 MCP tools, the 9 `medha-*` skills, a session opener | this repo is a plugin with a marketplace entry |
| **Codex** | 7 MCP tools, a session opener | `.codex/config.toml` and `.codex/hooks.json` |
| **Hermes** | 7 tools as a native plugin | `hermes/plugin.yaml` |
| **Obsidian** | the notes card and the board view | `plugin/` |

The session opener is the point of the plugin. Without it an agent starts every session blind:
it does not know that three tasks are in review, that one is waiting on a person, or that two
are ready to start. `scripts/medha-session.sh` prints that in five lines — plain text for Claude
Code, JSON for Codex.

## Claude Code

From a session:

```
/plugin marketplace add BorjaIP/medha
/plugin install medha@medha
```

That installs it at user scope, so the tools are there in every project. To work on the plugin
itself, load the checkout instead of the marketplace copy:

```
claude --plugin-dir /path/to/medha
```

Check it before you trust it — the validator is the authority on the manifest:

```
claude plugin validate . --strict
```

## Codex

Codex reads project layers only when it trusts the project. In this repo:

```
.codex/config.toml   the MCP server (7 tools)
.codex/hooks.json    the session opener
```

If you want them in every project instead, copy both files to `~/.codex/`. Either way, review
and trust the hook once with `/hooks` — Codex records trust against the hook's hash, so an edit
asks again. Hooks are on by default; `[features] hooks = false` turns them off.

## What the tools are

| Tool | Writes? | What it answers |
|---|---|---|
| `medha_status` | no | how many tasks in each state, what is in flight, what waits on the person, what is ready |
| `medha_list` | no | every task, or the ones in one state |
| `medha_ready` | no | tasks whose blockers are settled — what to start next |
| `medha_review` | no | the queue waiting for a verdict, with each task's evidence |
| `medha_add` | yes | append a backlog task |
| `medha_start` | yes | move a task to in-progress and record the run |
| `medha_done` | yes | close a task **with** the trace that proves it |

`medha_done` without a trace is refused by the server, not by a reviewer's mood. That is the
whole product: a task does not close on the agent's word.

## See it working

```
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' \
  | bash scripts/medha-mcp.sh
```

One JSON object per line in, one per line out. `tests/mcp-test.py` does exactly that against a
temporary vault, because the thing the harnesses start is a process on a pipe.
