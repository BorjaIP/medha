---
name: medha-daily
model: low
description: >
  Medha daily review skill. Read-only. Surfaces what needs the human today across all
  active projects: tasks in review (the agent finished and is waiting for you), your own
  tasks in backlog or in progress and blocked tasks. Use when the user says "what do I
  need to do today", "show my tasks", "what is waiting for my review", "daily medha",
  or runs `/medha-daily`.
---

## Invocation

```
/medha-daily
```

No arguments. Always scans all active projects. Format reference: `docs/protocol.md`. Primitives used: READ, GREP. This skill never writes anything.

## Init guard

Before the steps below, check that Medha is initialized:

1. The config file `${XDG_CONFIG_HOME:-$HOME/.config}/medha/config.md` exists and has a `vault:` value.
2. The project resolves (the `project:` argument; otherwise the project whose `repo:` frontmatter matches the current git toplevel; otherwise the kebab-case basename of the git toplevel) and `<vault>/medha/<project>/project.md` exists.

If anything is missing, say in one line "Medha is not initialized for this project; running /medha-init first", run the `/medha-init` steps inline in auto mode (no questions except the vault path when the config is missing), then continue the original command without making the user retype it.

Cross-project commands (`/medha-daily`, `/medha-status`) only require the config and at least one project. If there is none, apply this guard to the current repository; if the current directory is not a repository, say there is nothing to show and stop.

## Steps

1. READ `${XDG_CONFIG_HOME:-$HOME/.config}/medha/config.md`; take `vault:`. (The init guard guarantees it exists.)
2. Run:

```
medha daily
```

It discovers every `<vault>/medha/*/project.md` with `status: active`, digests each with the same function `medha index` uses and prints the brief: **A - Review** (agent finished or you asked for review; it waits for `/medha-done`), then **B - Mine** (`owner::me`, backlog or in-progress, `priority::high` first), then **C - Blocked**, skipping projects with no items. Relay its output; do not read the notes yourself. Never read `logs/`. READ a task's full block (GREP its `slug::`) only when you need a Trace link or Note the brief did not carry.
3. The brief is:

```
Medha Daily - <YYYY-MM-DD>
--------------------------------------------

<title> (<slug>)
  [review]  <slug>  (<priority>): <title> -> <trace, or "-">
  [mine]    <slug>  (<priority>): <title>
  [blocked] <slug>  (<priority>): <title> (<note, or "no note">)
```

   `<!-- binary: not yet -->` there is no owner column and no status column, so the older `<title> [<owner>]` / `<status>` shape cannot be reproduced verbatim; do not reconstruct it by reading the notes.

   After the brief print the actions that apply: `/medha-done <slug>` for review items, `/medha-run task:<slug>` for unblocked agent work the user wants started.

4. Summary line, the last line of the same report, omitting zero counts:

```
--------------------------------------------
<N> need your attention · <X> in review · <Y> mine · <Z> blocked
```

   If every bucket is empty, print `All clear: nothing needs your attention.`

## Notes

- `in-progress` agent tasks are not listed here; `/medha-status` shows them and flags stale runs.
- Agent tasks in `backlog` are not listed: they are deferred on purpose and started with `/medha-run`.
