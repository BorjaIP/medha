# The ledger inside Claude Code, Codex and Hermes

Medha is a plugin: nine skills and nothing running in the background. No server, no port, no
process to supervise. The skills read and write the same `medha/<project>/project.md` the CLI and
the Obsidian plugin use, and every step they take is a verb of the `medha` binary: no script is
installed next to them and no skill names a file.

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

Then start a new session. `codex plugin list` shows `medha@medha` as installed and enabled.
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

There is no MCP server, no hook and no tool. Everything here is instructions a model reads plus the
`medha` commands it calls, which is what a plugin is when the work is a file format and a few
checks. A harness that needs a typed surface gets it from the binary, not from a second
implementation inside the plugin.

## Running a harness

`medha harness list` shows [declared drivers](configuration.md#declared-drivers) for
`medha run --harness <label>`, including each command and its optional list of literal,
case-insensitive quota terms. The preference order from `medha harness` is independent.

## What each harness brings

Medha ships no flow: the harness decides how the work happens and Medha records that it did.
This table is what each one offers, so the skill can stop carrying it.

| Harness | Tasks at once | Worktrees | Flow | Board access |
|---|---|---|---|---|
| **Hermes** | subagents, one per task | `git worktree add` yourself | whatever is installed | `medha`, through the plugin's skills |
| **Claude Code** | subagents, one per task | the installed flow usually makes one per task | usually installed (ODD, `/review`, TDD) | `medha` |
| **Codex** | one thread: parallel is your call | your call | your call | `medha` |
| **OpenCode** | subagents | your call | custom commands | `medha` by hand |

"Your call" means the harness does not decide it and Medha will not either: pick the mechanism
the harness documents. What Medha asks of every harness is the same three things, and they are
in `skills/medha-run`.

## Agent by agent

Medha is a Markdown folder, so the ledger itself works with any agent that can read and
write a file (`medha` is the whole runtime). What changes per harness is what
ships on top: the same nine skills for Claude Code, Codex and Hermes. No SDK, no daemon, no
API key and nothing to install for the board, which is Obsidian or `medha-status`.

| Agent | What to install | What the agent can do with Medha | What it cannot |
|---|---|---|---|
| **Claude Code** | `/plugin install medha --marketplace BorjaIP/medha`; without the plugin store, `medha init --skills ~/.claude/skills` writes the nine `~/.claude/skills/medha-*/SKILL.md` | the nine skills — `/medha-init`, `/medha-add`, `/medha-run`, `/medha-done`, `/medha-daily`, `/medha-note`, `/medha-status`, `/medha-archive`, `/medha-track`; `/medha-run` records the task as `in-progress` before the first write, executes with whatever flow is already installed (ODD, a review skill, TDD) and fills Run and Trace from git through `medha trace` | set `status::done` (only you do), push or open a PR on its own, answer the flow's questions for you, query across projects, or write to one project from two sessions: one writer per vault, enforced by the lock. Skill behavior depends on the model that follows it — `tests/skills-test.sh` checks structure, not behavior |
| **Codex** | `codex plugin marketplace add BorjaIP/medha` then `codex plugin add medha@medha`; without the plugin store, `medha init --skills ~/.codex/skills` writes the same nine files under `~/.codex/skills/medha-*/SKILL.md` | the same skills and the same verbs, over the same notes; per `docs/configuration.md` you drive the run yourself and the receipt is still `medha trace` | the same three refusals as Claude Code. Whether Codex honors the `model:` hint is up to Codex, and no full run is verified here against a live Codex session |
| **Hermes** | `hermes plugins install medha` (the [catalogue](https://hermesagent.com/marketplace/medha) entry; from a clone, `hermes plugins validate ./hermes --install-deps`) | the same nine skills Claude Code and Codex get, and each writes through the `medha` binary: `medha add`, `medha start`, `medha done`, `medha trace`, `medha log event`, `medha archive`, `medha queue`. `plugin.json` declares the nine skill paths and `tools: []`: there is no second implementation of the ledger inside the plugin | register a tool, a hook or a slash command: a portable package carries skills and MCP servers, and Medha ships no server. `medha done` closes a task, so "only the human closes" is a convention on this side, not a mechanism |
| **OpenClaw** (or any other harness) | `medha init --skills <the folder it reads skills from>`. The runtime is the same three commands: `medha start <project.md> <slug>`, `medha verify <project> <slug>`, `medha trace` | read the board as Markdown, take a task to `in-progress`, run its acceptance command, write the receipt. No plugin, no daemon, no key | the same three refusals as the others, and no `/medha-*` slash command unless the harness reads skills from the folder you passed to `medha init --skills`. There is no OpenClaw-specific adapter in this repository: the row is the generic path, verified on Claude Code and Codex only |

### Verified and how

Read in this repository to write the rows above: `src/skills.rs` (the nine embedded files and
where they are written), `docs/configuration.md` (installed files), `docs/skills.md` and `skills/*/SKILL.md`
(the nine skills, their arguments and their rules), `hermes/plugin.json` (the nine skill paths,
`tools: []`) and `medha lock` (the lock).

Not verified: any of it against a live Codex or OpenClaw session. This repository ships no
OpenClaw support — no installer target, no docs, no plugin — so the row says `not verified`
instead of describing something that does not exist. The Codex limitation is the one its own
docs state: the model names are not verified and whether the tool honors the hint is up to it.
