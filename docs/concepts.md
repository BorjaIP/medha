# Concepts

## What Medha is

Medha is a **human traceability ledger** over agent work. It answers three questions about every task: what was asked, when did it run and where is the evidence.

Medha records the work and runs the commands you declare. Your team chooses the method and the harness owns the flow. ODD, SDD, IDD and plain tickets all work. Here IDD means stating the outcome, limits and proof while leaving the steps to the agent.

| Concern | Owner |
|---|---|
| Planning, task breakdown, TDD, commits, the loop a task runs in | the harness |
| Agent memory | the team’s chosen tool, if any |
| Human record: request, run, evidence, review | **Medha** (a Markdown note in your vault) |

See [Intent, goal, acceptance, loop](../README.md#intent-goal-acceptance-loop) for an example and [workflow.md](workflow.md) for the diagram.

## Terms in the ledger

These are names for existing fields and settings, not new syntax.

| Term | In Medha | Where |
|---|---|---|
| Intent: why it matters and what must stay true | `**Description:**` | Task in `project.md` |
| Longer intent | A note linked from the task | Project `notes/` |
| Goal: the outcome | `**Title:**`; `mode::goal` for iteration | Task |
| Constraints | `touch::`, `**Scope:**`, `boundary:`, `notes/anti-vision.md` | Task, `loop.md`, project note |
| Acceptance | `**Acceptance:**`, each item naming its command | Task |
| Verification | Project `verify.md`, task `verify::<script>`, or `verify: ci` | Project, task, `loop.md` |
| Stops | `stop:`, `budget:`, `plateau:`, `--iterations` | `loop.md`, command line |

## The vault and the repository

- The **vault** holds one note per project: `<vault>/medha/<slug>/project.md`, with inline `#task` lines.
- The **repository** holds the work and any task documents the team keeps with the code.
- The task’s `**Trace:**` links to evidence such as a document, commits or a pull request.

## Metadata comes from git

`medha trace` timestamps the run, reads the branch, commits and diff stats from git, and can look up the pull request with `gh`. To include changed Markdown documents, set `trace.docs` in [config.md](configuration.md).

## Task states

```
backlog -> in-progress -> review -> done        (+ blocked)
```

| State | Meaning |
|---|---|
| `backlog` | Recorded, not started. |
| `in-progress` | A run started; the task has a `**Run:**` block. |
| `review` | The run ended; the result awaits acceptance or merge. |
| `done` | The task was accepted or its merge was proved and recorded. |
| `blocked` | Cannot continue; a `**Note:**` says why. |

Today you can accept a task after reading its trace (`/medha-done`) or
[close it after a verified merge](github.md#4-the-lifecycle-in-commands).
Only the owner runs `medha queue --land` from a terminal. The
[confidence score](review-contract.md) must reach `land.threshold`; it is a check, not an actor.

**Loop policy.** The [loop](loop.md) always arms squash auto-merge
for PRs targeting the default branch only. With `close: merged` in the project's `loop.md`, the
loop also closes the task itself once the merge is on `origin/main`, using the PR title as a
one-line lesson.

## Owners

`owner::agent` tasks are run with `/medha-run`. `owner::me` tasks are yours; `/medha-daily` lists them and `/medha-done` closes them.

## Agent-agnostic scope

The ledger is plain Markdown. [protocol.md](protocol.md) defines its format and state transitions. [Harnesses](harnesses.md) explains how to use the skills or call the CLI directly.

## Why "Medha"

The Prime Medha is a shared reference line. The vault note plays that role for humans: a fixed place where the request, the run and the evidence can be found, whichever agent did the work.
