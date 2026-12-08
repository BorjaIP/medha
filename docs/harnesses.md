# The ledger inside Claude Code and Codex

Medha is a plugin: nine skills and nothing running in the background. No server, no port, no
process to supervise. The skills read and write the same `medha/<project>/project.md` the CLI and
the Obsidian plugin use, and they find the scripts the same way they always have — the plugin's
own `scripts/`, then `~/.config/medha/scripts/`, then the repository.

## Claude Code

One line, from a session:

```
/plugin install medha --marketplace BorjaIP/medha
```

That is the whole install: the marketplace entry is `.claude-plugin/marketplace.json`, the manifest
`.claude-plugin/plugin.json`, and the skills are the repository's `skills/medha-*`, which land as
`/medha-status`, `/medha-add`, `/medha-done`, and so on. Update with `/plugin`; remove with
`/plugin uninstall medha`.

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
