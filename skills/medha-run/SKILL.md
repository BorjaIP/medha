---
name: medha-run
model: medium
description: >
  Runs one task or a batch and records it: in-progress before the first write, Run and Trace
  from git and gh when the work ends. Medha records how the work happened, it never decides it.
  Accepts a free-text description, `task:<slug>` to run or resume, `next`, or `tasks:a,b,c`.
---

## Invocation

```
/medha-run "<description>" [project:<slug>] [priority:high|medium|low] [type:feature|fix|research|chore]
/medha-run task:<slug> [project:<slug>]
/medha-run next [project:<slug>]
/medha-run tasks:<slug>,<slug>,<slug> [project:<slug>]
```

## The only three things Medha asks

1. **`in-progress` before the first write.** `medha-start.sh` sets it and writes the `**Run:**`
   and `**Baseline:**` lines. A task being worked on that still says `backlog` makes the board
   lie for as long as the work lasts.
2. **One board write at a time.** `medha-start.sh` and `medha-log.sh` take the vault lock
   themselves: run as much in parallel as the harness can keep apart, serialise only the file.
3. **Run and Trace come from `medha-trace.sh`, never from memory.** It reads the branch, the
   commits and the PR. A remembered sha is a receipt nobody can audit.

Everything else — TDD, ODD, a `/review` skill, the plan the harness already has — belongs to the
harness. Use the flow that is installed; do not reimplement one here, and do not answer its
questions for the user.

## Guard

Config at `${XDG_CONFIG_HOME:-$HOME/.config}/medha/config.md` with `vault:` (and an optional
`delivery:` sentence). The project note is `<vault>/medha/<project>/project.md`; the project is
the `project:` argument, else the note whose `repo:` matches `git rev-parse --show-toplevel`,
else the kebab-case basename of the toplevel.

If either is missing, say "Medha is not initialized for this project; running /medha-init first",
run those steps inline (no questions except the vault path), and continue the original command
without making the user retype it.

Scripts live in `${CLAUDE_PLUGIN_ROOT:-$PLUGIN_ROOT}/scripts` (a plugin install), else `~/.config/medha/scripts/`, else the repository's `scripts/`. If `medha-trace.sh` or `medha-lint.sh` is missing, say which check was skipped and carry on. Logging is `medha-log.sh event <vault>/medha/<project> …`: if it fails, print one line and continue — it must never block the run.

## Run

1. **Pick the task.** `task:<slug>` must be `owner::agent` and `backlog` or `in-progress`,
   otherwise report its state and stop. `next` is the first agent backlog line. A description
   becomes a unique kebab-case slug: no `slug::<slug>` in the note, no `odd/tasks/<slug>.md`.
   An `in-progress` task with a `**Run:**` block is a **resume**: keep `started` and `base`, and
   log `run-started <slug> resumed`.
2. **Record before executing.** `medha-trace.sh start <repo>`, and keep its output — it is the
   snapshot `finish` needs. Note a dirty tree in a `**Note:**` line; never stash, reset or clean.
   Then `medha-start.sh <project.md> <slug> "…"`. Exit 7 is the review queue at its cap: stop and
   show the queue, because `--override-wip` is the person's to ask for.
3. **Do the work** with whatever flow the harness has, and hand it the Title, Description and
   Acceptance as the brief. With `budget::`, start it through
   `medha-exec.sh <note> <slug> -- <command>` so the caps apply from outside; exit 8 is a budget
   stop — report the `**Budget:**` line, do not rerun it, do not edit `budget::`, do not move the
   task to `review`.
4. **Close the metadata.** `medha-trace.sh finish <repo> <base> <snapshot> --slug <slug> --pr`,
   then fill `ended` and the branch it reports, insert `**Trace:**` (the odd document link,
   `engram odd/<slug>/tasks`, `commits <shas>`, `PR <n>`, `diffstat`), and set `status::review`
   keeping the `[ ]`. If the run stopped on an unresolved question: `status::blocked`, with a
   one-line `**Note:**`.
5. **Lint, log, report.** `medha-lint.sh`, then log the outcome. Reply in three lines: slug, what
   changed, the trace. The task waits for the human and `/medha-done` closes it.

Batches (`tasks:a,b,c`): one worker per task and no two workers on the same file — check it from
each task's description and `git log --name-only`, and serialise when in doubt. A task that edits
`project.md` is never parallel with another. Several tasks under a `loop.md` contract are
`medha-loop.sh`, whose exit status is the decision.

A run that decided something lasting gets `/medha-note <topic>`; a run that decided nothing gets
no note at all.

## Traps

| Trap | What it costs |
|---|---|
| Hand-editing `project.md` | a line that looks identical and cannot be checked — every status change goes through the scripts |
| Setting `status::done` | only the human does that, from `review` |
| Answering the flow's question | the run closes on an assumption |
| A bare `<placeholder>` in a note | Obsidian reads it as an unclosed HTML tag and stops rendering below it: wrap it in backticks |
| Reimplementing review or a test loop | the harness already has one and Medha's copy would drift from it |
| A note when nothing was decided | an empty note makes the directory look maintained |
