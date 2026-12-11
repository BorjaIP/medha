---
name: medha-archive
model: low
description: >
  Medha archive skill. Moves the done tasks of a project, with their full Run and
  Trace blocks, from project.md to the project's archived.md through medha archive and
  leaves a stub that links back to each block. Nothing is deleted. Use when the user
  says "archive tasks", "clean up done tasks", "move done to history", or runs
  `/medha-archive`.
---

## Invocation

```
/medha-archive [project:<slug>]
```

`project` defaults to the project whose `repo:` matches the current git toplevel; otherwise ask once. Format reference: `docs/protocol.md`. Primitives used: READ, GREP, EDIT, INSERT, WRITE.

## Rules

- Move, never delete: `medha archive` writes the block to the project's `archived.md` and leaves a stub in `project.md` in one step, plus one `archived` bullet in `logs/YYYY-MM.md`. Never edit `project.md`, `archived.md` or the logs by hand for this.
- Blocks are archived verbatim, including `**Run:**`, `**Trace:**` and `**Note:**`. The only rewrite is a secret: `medha archive` replaces a credential-shaped token with `[redacted]` and warns on stderr, so never paste a token into a task block expecting it to survive.
- Only `- [x]` tasks with `status::done` are moved. Review, blocked and open tasks are never touched.

## Init guard

Before the steps below, check that Medha is initialized:

1. The config file `${XDG_CONFIG_HOME:-$HOME/.config}/medha/config.md` exists and has a `vault:` value.
2. The project resolves (the `project:` argument; otherwise the project whose `repo:` frontmatter matches the current git toplevel; otherwise the kebab-case basename of the git toplevel) and `<vault>/medha/<project>/project.md` exists.

If anything is missing, say in one line "Medha is not initialized for this project; running /medha-init first", run the `/medha-init` steps inline in auto mode (no questions except the vault path when the config is missing), then continue the original command without making the user retype it.

Cross-project commands (`/medha-daily`, `/medha-status`) only require the config and at least one project. If there is none, apply this guard to the current repository; if the current directory is not a repository, say there is nothing to show and stop.

## Steps

1. READ `${XDG_CONFIG_HOME:-$HOME/.config}/medha/config.md`; take `vault:`. (The init guard guarantees it exists.)
2. Resolve the project and READ `<vault>/medha/<project>/project.md`; verify `project:` in the frontmatter.
3. Run:

```
medha archive <project.md>
```

It moves every `- [x]` task with `status::done`, skips one already in `archived.md` (and says why), writes `archived.md` and the log bullet before `project.md`, and prints the report of step 6. A non-zero exit is a real failure: report its message and stop. Never retry by hand.
4. READ `project.md` back and confirm each archived slug is now a stub whose `**Trace:**` is `[[archived#<slug>]]`, and that `archived.md` holds `## <slug>` with the whole block.
5. Run `medha lint <project.md>`. The stub keeps a `**Trace:**`, so a `done` task stays legal; `archived.md` is not linted.
6. Confirm with the report the verb printed:

```
Archived <N> task(s) from <slug>:
  - <slug>: <title>
Skipped <M>:
  - <slug> (<reason>)
Archived: <vault>/medha/<slug>/archived.md
```
