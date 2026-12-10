# How Medha compares

Four tools get mentioned in the same breath, and they are not the same shape of thing. This page
says what each one is for, so you can stop reading as soon as one of them is obviously yours.

Short version: **Backlog.md and Task Master give an agent a list. Beads gives an agent a graph.
Medha gives you a file that proves the work happened.**

## Side by side

| | Medha | [Backlog.md](https://github.com/MrLesk/Backlog.md) | [Task Master](https://github.com/eyaltoledano/claude-task-master) | [Beads](https://github.com/steveyegge/beads) / Gas Town |
|---|---|---|---|---|
| Where the state lives | a folder in **your** vault | `backlog/` in the repo | `.taskmaster/` in the repo | a Dolt database |
| Reader | you, in Obsidian or any editor | you, in Obsidian or the CLI | the agent | `bd` and MCP |
| Who closes a task | **you**, or the loop once the receipt passes (agentic mode) | the agent | the agent | the agent |
| The receipt | commit, PR, run, files | notes | none | database rows |
| Needs a server or a binary | no | no | no | yes |
| Diffable in a pull request | yes, plain text | yes | yes | no |
| Scope | one project per note, no queries across projects | per repository | per repository | many units across machines |

## Two ways to close a task

The column above is not one rule, because Medha has two modes and they will both stay.

- **Human in the loop** — what ships today. The agent runs, writes the receipt and stops. Nothing
  reaches `done` on the agent's word; you close it or you do not.
- **Agentic loop** — the second mode, still being built. The loop closes a task whose verification
  receipt says `passed` and moves on to the next one. You read a report in the morning instead of
  watching it work.

What does not change between the two: a task still closes on a receipt, never on a claim. The
difference is who clicks, not what the click means. Because every closing carries its run, its
commit and its trace, an unattended night is auditable one task at a time afterwards — which is
the only reason letting the loop close anything is defensible at all.

## When the other tool is the right answer

- **Backlog.md** if you want the board and the backlog to live next to the code and you are happy
  for the agent to move cards. It is the closest thing to Medha and it is better if your team is
  already in a repository-shaped workflow.
- **Task Master** if your unit of work is a spec broken into subtasks by the model itself. It is a
  planner. Medha does not plan; it records.
- **Beads** if the hard part is the dependency graph: hundreds of units, blockers, work that other
  agents can claim. That is a scheduling problem and a Dolt database is a fair answer to it.
- **The built-in todo list** (Claude Code, Codex) if the work fits in one session. It costs
  nothing and it is gone when the session ends, which is exactly the trade you want for a small
  task.

## What Medha deliberately does not do

- No queries across projects. Markdown is a ledger, not a database.
- No scheduling of its own: it will not tell an agent what to do next beyond `medha_ready`, which
  only lists unblocked tasks.
- No hosted anything. There is no account, no sync and no dashboard to pay for.
- No enforcement of the human-only rule inside the Hermes plugin; there it is a convention,
  not a mechanism. See [integrations](integrations.md).

## Verified and how

The table was checked by hand against each project's README on 2026-12-06. Rows are meant to be
deleted, not softened, when they stop being true. Nothing here was verified by running the other
three tools against a live vault.
