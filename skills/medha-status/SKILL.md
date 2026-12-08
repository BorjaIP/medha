---
name: medha-status
model: low
description: >
  Medha status skill. Read-only. Prints task counts by status and owner for every
  active project plus a total and flags in-progress tasks whose run started more than 24
  hours ago as possibly stale. Use when the user says "show project status", "what's the
  state of my projects", or runs `/medha-status`.
---

## Invocation

```
/medha-status [project:<slug>]
```

| Argument | Required | Description |
|---|---|---|
| `project` | no | Limit the output to one slug. Omit for all active projects. |

Format reference: `docs/protocol.md`. Primitives used: READ, GREP. This skill never writes anything.

## Init guard

Before the steps below, check that Medha is initialized:

1. The config file `${XDG_CONFIG_HOME:-$HOME/.config}/medha/config.md` exists and has a `vault:` value.
2. The project resolves (the `project:` argument; otherwise the project whose `repo:` frontmatter matches the current git toplevel; otherwise the kebab-case basename of the git toplevel) and `<vault>/medha/<project>/project.md` exists.

If anything is missing, say in one line "Medha is not initialized for this project; running /medha-init first", run the `/medha-init` steps inline in auto mode (no questions except the vault path when the config is missing), then continue the original command without making the user retype it.

Cross-project commands (`/medha-daily`, `/medha-status`) only require the config and at least one project. If there is none, apply this guard to the current repository; if the current directory is not a repository, say there is nothing to show and stop.

## Steps

1. READ `${XDG_CONFIG_HOME:-$HOME/.config}/medha/config.md`; take `vault:`. (The init guard guarantees it exists.)
2. For each `<vault>/medha/*/project.md` READ only the frontmatter; keep those with `status: active` (and the given slug, if any). If none, report that and stop.
3. For each kept project run `medha-index.sh <project.md>` (look in the plugin's `scripts/` first (`${CLAUDE_PLUGIN_ROOT:-$PLUGIN_ROOT}/scripts`, empty outside a plugin), then `~/.config/medha/scripts/`, then the repository's `scripts/`; if not found, say the digest is unavailable and stop). Build the report from its output only: `total=`, the `counts` and `owner_counts` lines, `stale=` lines and `done_count=`/`archive_hint=`. Do not read the whole note, Never read `logs/`.
4. Staleness: the `stale=` lines are the possibly stale tasks (in-progress agent tasks whose run started more than 24 hours ago or has no Run block); resume them with `/medha-run task:<slug>`. READ a task's block only if you need more detail than the digest gives.
5. Print one block per project and a total:

```
## <title> (<slug>)

| Status      | Agent | Me |
|-------------|-------|----|
| backlog     |   N   |  N |
| in-progress |   N   |  N |
| review      |   N   |  N |
| blocked     |   N   |  N |
| done        |   N   |  N |

possibly stale: <slug> (started <YYYY-MM-DD HH:MM>)
<N> done tasks: run /medha-archive

-----------------------------------------
Total: <P> active project(s) · <B> backlog · <I> in-progress · <R> review · <K> blocked · <D> done
```

Omit zero rows, omit the stale line when there is nothing to flag and print the archive line only when the digest has `archive_hint=yes` (N is its `done_count`).
