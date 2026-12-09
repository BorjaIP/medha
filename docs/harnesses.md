# The ledger inside Claude Code and Codex

Medha is a plugin: nine skills and nothing running in the background. No server, no port, no
process to supervise. The skills read and write the same `medha/<project>/project.md` the CLI and
the Obsidian plugin use, and they find the scripts through `${CLAUDE_PLUGIN_ROOT}/scripts` in
the plugin's own copy, then `~/.config/medha/scripts/`, then the repository.

## Claude Code

One line, from a session:

```
/plugin install medha --marketplace BorjaIP/medha
```

That is the whole install: the marketplace entry is `.claude-plugin/marketplace.json`, the manifest
`.claude-plugin/plugin.json`, and the skills are the repository's `skills/medha-*`, which land as
`/medha-status`, `/medha-add`, `/medha-done`, and so on. Update with `/plugin`; remove with
`/plugin uninstall medha`.

### What that install actually puts on disk

A plugin install copies the **whole repository** into
`~/.claude/plugins/cache/medha/medha/<version>/` — tests, `hermes/`, `src/`, docs — and registers
the nine `skills/medha-*` from it. The scripts are already there: they are files, not a registered
component, so a skill reaches them through `${CLAUDE_PLUGIN_ROOT}/scripts`, the only form Claude
Code substitutes (see *How a skill finds its scripts* below). Nothing lands in `~/.config/medha/`,
and `config.md` still appears on the first `/medha-init`.

The version in `.claude-plugin/plugin.json` is what decides when an update arrives: Claude Code
pins it, so `main` can move while a plugin user keeps the old copy until that number changes. A fix
merged without a bump is a fix nobody with a plugin install receives.

Working on the plugin itself, load the checkout instead of the installed copy:

```
claude --plugin-dir /path/to/medha
```

Check it before trusting it:

```
claude plugin validate . --strict
```

## Codex

Codex reads the same repository — and, it turns out, the same
`.claude-plugin/marketplace.json`. Two commands, from a shell:

```
codex plugin marketplace add BorjaIP/medha
codex plugin add medha@medha
```

Then start a new session. `codex plugin list` shows `medha@medha  installed, enabled  0.6.3`.
There is also a browser (`codex /plugins`) over the same marketplaces. Codex invokes skills with
`$` where Claude Code uses `/`: `$medha-status`, `$medha-add`.

## The skills

| Skill | Writes? | What it does |
|---|---|---|
| `medha-status` | no | counts per state, and what looks stale |
| `medha-daily` | no | the cross-project digest |
| `medha-add` | yes | append a backlog task |
| `medha-init` | yes | create a project note in the vault |
| `medha-run` | yes | start a task and record the run |
| `medha-done` | yes | close a task **with** the trace that proves it |
| `medha-track` | yes | move a task between states |
| `medha-note` | yes | project or task note in the vault |
| `medha-archive` | yes | move closed tasks to the archive |

`medha-done` refuses to close without a trace. That is the product: a task does not close on the
agent's word.

## What this plugin is not

There is no MCP server and no hook. Everything here is instructions a model reads plus the scripts
it calls, which is what a plugin is when the work is a file format and a few checks. If a future
harness needs a tool surface, that is a separate decision with its own PR.

## What each harness brings

Medha ships no flow: the harness decides how the work happens and Medha records that it did.
This table is what each one offers, so the skill can stop carrying it.

| Harness | Tasks at once | Worktrees | Flow | Board access |
|---|---|---|---|---|
| **Hermes** | subagents, one per task | `git worktree add` yourself | whatever is installed | the plugin's tools |
| **Claude Code** | subagents, one per task | the installed flow usually makes one per task | usually installed (ODD, `/review`, TDD) | `scripts/medha-*.sh` |
| **Codex** | one thread: parallel is your call | your call | your call | `scripts/medha-*.sh` |
| **OpenCode** | subagents | your call | custom commands | `scripts/medha-*.sh` by hand |

"Your call" means the harness does not decide it and Medha will not either: pick the mechanism
the harness documents. What Medha asks of every harness is the same three things, and they are
in `skills/medha-run`.

### How a skill finds its scripts

Claude Code substitutes `${CLAUDE_PLUGIN_ROOT}` in the skill text and nothing else. The shell default
form `${CLAUDE_PLUGIN_ROOT:-$PLUGIN_ROOT}` and the unbraced `$CLAUDE_PLUGIN_ROOT` reach Bash
literally, where the variable is unset, so the path collapses to `/scripts/<name>` and every helper
lookup fails. Measured on Claude Code 2.1.316 with a throwaway plugin: the braced form ran the
plugin's own script, the other two printed `/scripts/probe.sh: No such file or directory` and
`PLUGIN_ROOT_UNSET`. The variable is not exported to the Bash tool either, so a script cannot find
its siblings through the environment. `tests/plugin-manifest-test.sh` rejects both shapes.
