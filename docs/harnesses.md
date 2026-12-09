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

## Agent by agent

Medha is a Markdown folder, so the ledger itself works with any agent that can read and
write a file (`scripts/medha-*.sh` is the whole runtime). What changes per harness is what
ships on top: skills for Claude Code and Codex, a plugin for Hermes. No SDK, no daemon, no
API key and nothing to install for the board, which is Obsidian or `medha-status`.

| Agent | What to install | What the agent can do with Medha | What it cannot |
|---|---|---|---|
| **Claude Code** | `bash install.sh` (default `--tool claude`): `~/.claude/skills/medha-*/SKILL.md`, `~/.config/medha/scripts/*.sh`, `~/.config/medha/templates/Project.md` | the eight skills — `/medha-init`, `/medha-add`, `/medha-run`, `/medha-done`, `/medha-daily`, `/medha-note`, `/medha-status`, `/medha-archive`; `/medha-run` records the task as `in-progress` before the first write, executes with whatever flow is already installed (ODD, a review skill, TDD) and fills Run and Trace from git through `medha-trace.sh` | set `status::done` (only you do), push or open a PR on its own, answer the flow's questions for you, query across projects, or write to one project from two sessions: one writer per vault, enforced by the lock. Skill behavior depends on the model that follows it — `tests/skills-test.sh` checks structure, not behavior |
| **Codex** | `bash install.sh --tool codex`: the same skills under `~/.codex/skills/medha-*/SKILL.md`, with the model hints rewritten to `gpt-4o-mini`/`gpt-4o` (`MEDHA_CODEX_LOW`/`MEDHA_CODEX_MEDIUM` override them) | the same skills and the same scripts, over the same notes; per `docs/configuration.md` you drive the run yourself and the receipt is still `medha-trace.sh` | the same three refusals as Claude Code. Whether Codex honors the `model:` hint is up to Codex, the default model names are not verified against current Codex and no full run is verified here against a live Codex session |
| **Hermes** | `hermes plugins install medha` (the [catalogue](https://hermesagent.com/marketplace/medha) entry; from a clone, `hermes plugins validate ./hermes --install-deps`) | the plugin's six tools over the same `project.md` notes: `medha_list` (filter by `project`, `status` or `repo`), `medha_add` (an `owner::agent status::backlog` task), `medha_start` (in `in-progress` with its `**Run:**`), `medha_done` (checkbox, `status::done`, `**Trace:**`), `medha_ready` (the tasks nothing blocks) and `medha_status` (tasks per status, missing `notes/`, stale logs). `vault:` comes from `~/.config/medha/config.md`; any call may pass `vault=<path>` instead | execute or track a run: there is no `/medha-run`, no trace collection, no `/medha-init` (the project note comes from the skills or the template), no `/medha-daily` and no archive. `medha_done` can close a task, so "only the human closes" is a convention on this side, not a mechanism |
| **OpenClaw** (or any other harness) | `git clone https://github.com/BorjaIP/medha && cd medha`, then `bash install.sh --tool codex` if it reads `~/.codex/skills/`, or copy `skills/*/SKILL.md` wherever it looks for skills. The runtime is the same three commands: `scripts/medha-start.sh <project.md> <slug>`, `scripts/medha-verify.sh <project> <slug>`, `scripts/medha-trace.sh <project> <slug>` | read the board as Markdown, take a task to `in-progress`, run its acceptance command, write the receipt. No plugin, no daemon, no key | the same three refusals as the others, and no `/medha-*` slash command unless the harness reads skills from a path `install.sh` writes. There is no OpenClaw-specific adapter in this repository: the row is the generic path, verified on Claude Code and Codex only |

### Verified and how

Read in this repository to write the rows above: `install.sh` (targets, paths, model
defaults), `docs/configuration.md` (installed files), `docs/skills.md` and `skills/*/SKILL.md`
(the eight skills, their arguments and their rules), `hermes/plugin.yaml` and `hermes/__init__.py`
(the six tools, `provides_tools`, `vault=`) and `scripts/medha-lock.sh` (the lock).

Not verified: any of it against a live Codex or OpenClaw session. This repository ships no
OpenClaw support — no installer target, no docs, no plugin — so the row says `not verified`
instead of describing something that does not exist. The Codex limitation is the one its own
docs state: the model names are not verified and whether the tool honors the hint is up to it.
