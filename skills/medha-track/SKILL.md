---
name: medha-track
model: low
description: >
  Medha tracking skill. Makes sure the work an agent is about to do exists as a task before it
  starts and that anything discovered on the way becomes a task instead of a lost thought. Use
  at the start of any session that touches a repository with a Medha project, when the user says
  "track this", "add it to medha", "what am I working on", or runs `/medha-track`.
---

## Invocation

```
/medha-track [<what you are about to do>] [project:<slug>]
```

With no argument, it reads the working directory and the board and tells the agent what it should
be doing. It never asks a question unless the project cannot be resolved.

## Init guard

Before the steps below, check that Medha is initialized:

1. The config file `${XDG_CONFIG_HOME:-$HOME/.config}/medha/config.md` exists and has a `vault:` value.
2. The project resolves (the `project:` argument; otherwise the project whose `repo:` frontmatter matches the current git toplevel; otherwise the kebab-case basename of the git toplevel) and `<vault>/medha/<project>/project.md` exists.

If anything is missing, say in one line "Medha is not initialized for this project; running /medha-init first", run the `/medha-init` steps inline in auto mode (no questions except the vault path when the config is missing), then continue the original command without making the user retype it.

Cross-project commands (`/medha-daily`, `/medha-status`) only require the config and at least one project. If there is none, apply this guard to the current repository; if the current directory is not a repository, say there is nothing to show and stop.

## Why this exists

An agent that works without a task leaves a trace in a terminal that nobody reads. The rule is
one sentence: **if it is worth doing, it is worth being a line in the ledger.** The cost is one
`medha track`; the benefit is that the next session, on another machine, with another harness,
knows what happened and why.

## Steps

1. Run:

```
medha track "<what you are about to do>" --project <slug>
```

It matches an open task by slug or by title, or creates one, and starts it under one vault lock:
`**Run:**` and `**Baseline:**` before any work, `created` and `run-started` logged, and it prints
`tracking:`, `created:` and `next:`. With no argument, `medha track` only reads the board and
prints the open tasks and `next:`.

   - `--no-start` records the task without starting it; `--run "<body>"` sets the `**Run:**` line;
     `--type <t>` types a new task.
   - **Quoting.** Each `<placeholder>` is one shell argument: single-quote the value and close the
     quote as `'\''` when the text itself carries a single quote, so a `"`, a backtick or `$(...)`
     in what you are about to do can neither break the command nor execute.
   - It refuses to start a task whose `blocked_by` is unsettled, and refuses at the review cap
     (exit 7) unless `--override-wip "<reason>"` — that is the person's call.
   - `<!-- binary: not yet -->` the no-argument form prints a task table plus `next:`, not the
     three-line `tracking/created/next` template (that is what `track <what>` prints).

2. Match what the agent is about to do against that list, by meaning, not by wording:
   - **There is a task for it** -> `medha track "<its slug>" --project <slug>` uses it. Do not
     create a duplicate.
   - **There is a task that covers part of it** -> narrow the work to the task and add the rest as
     a separate task.
   - **There is no task** -> `medha track` creates it from the description (type inferred,
     priority `medium` unless the user said otherwise) and starts it; `/medha-add` when it should
     stay in the backlog.
   - **The work is trivial and reversible** (read a file, answer a question) -> no task. The ledger
     is for work that leaves a change, not for reading.
3. While working, anything discovered that is worth doing later becomes its own task: a bug found
   on the way, a test that should exist, a doc that contradicts the code. Write it in the same
   session, with a one-line description of why. Do not batch them at the end, when the details are
   already gone.
4. When the work ends, leave the receipt (the `/medha-run` skill covers the format) and stop. The
   task waits in `review`: only a human closes it.

## Rules

- Never create a task for something already done and never reopen a `done` task to add work: a
  new task is cheaper and tells the truth.
- Never set `priority`. The agent may suggest, the human ranks.
- Never mark anything `done`. `review` is as far as an agent goes.
- One task per intention. If the title needs an "and", it is two tasks.
- All text written to the vault is in English.

## Output

Three lines, no more:

```
tracking: <slug> (<status> -> in-progress)
created: <slug> | none
next: <the next ready task for this project, or "nothing ready">
```

That is the output of `medha track <what>`: relay it, do not rebuild it.
