# Concepts

## What Medha is

Medha is a **human traceability ledger** over agent work. It answers three questions about every task: what was asked, when did it run and where is the evidence.

It deliberately does not plan, schedule or execute. Those jobs belong to other tools:

| Concern | Owner |
|---|---|
| Planning, task breakdown, TDD, commits, the loop a task runs in | whatever flow the harness runs: ODD, TDD, `/goal`, a subagent, or none |
| Agent memory | Engram |
| Human record: request, run, evidence, review | **Medha** (a Markdown note in your vault) |

There are no workflow commands of Medha's to learn. You describe the work; your harness decides how it happens; Medha records it. What each side produces is in the README section [How Medha uses gentle-ai](../README.md#how-medha-uses-gentle-ai) and the flow is drawn in [workflow.md](workflow.md).

## The vault and the repository

- The **vault** holds one note per project: `<vault>/medha/<slug>/project.md`, with inline `#task` lines.
- The **repository** holds the work, including ODD's task documents under `odd/tasks/`. They always stay in the repository.
- The `**Trace:**` block of a task links the two: a Markdown link to the `odd/` document (a Windows UNC path, for WSL), plus branch, commits and pull request as text.

## Metadata comes from git

Dates, branch, commits, diff stat, pull request and the changed `odd/tasks/*.md` files are collected by `medha trace` from `git` and `gh`. They are not taken from the model's own summary.

## Task states

```
backlog -> in-progress -> review -> done        (+ blocked)
```

| State | Meaning |
|---|---|
| `backlog` | Recorded, not started. |
| `in-progress` | A run started; the task has a `**Run:**` block. |
| `review` | The run ended; the human should look at the result. |
| `done` | The human accepted it (`/medha-done`). |
| `blocked` | Cannot continue; a `**Note:**` says why. |

There is no approval gate before execution. The checkpoint is `review`, after the work, and who
moves a task past it is a **policy the project declares**, not a law of the tool:

| Policy | Who closes | How |
|---|---|---|
| **review first** (default) | you | `/medha-done`, after reading the trace |
| **threshold** | the score | `medha queue --land` when `confidence` reaches `land.threshold`, over `land.transport` |

The second one is not trust: the score is a weighted checklist of files and exit codes
([review-contract](review-contract.md)), so a task lands on evidence that can be re-read
tomorrow, not on an agent's word. The full transition table is in [protocol.md](protocol.md).

## Owners

`owner::agent` tasks are run with `/medha-run`. `owner::me` tasks are yours; `/medha-daily` lists them and `/medha-done` closes them.

## Agent-agnostic scope

The note format and its state machine are plain Markdown and can be read or written by any tool; [protocol.md](protocol.md) is the contract. The skills and installers are not agent-agnostic: they exist for Claude Code and Codex, `/medha-run` assumes the gentle-ai ODD workflow and skills are instructions whose behavior depends on the model that follows them.

## Why "Medha"

The Prime Medha is a shared reference line. The vault note plays that role for humans: a fixed place where the request, the run and the evidence can be found, whichever agent did the work.
