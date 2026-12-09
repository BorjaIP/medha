# Integrations

Medha is a Markdown folder, so the ledger itself works with any agent that can read and
write a file (`scripts/medha-*.sh` is the whole runtime). What changes per harness is what
ships on top: skills for Claude Code and Codex, a plugin for Hermes. No SDK, no daemon, no
API key and nothing to install for the board, which is Obsidian or `medha-status`.

| Agent | What to install | What the agent can do with Medha | What it cannot |
|---|---|---|---|
| **Claude Code** | either `/plugin install medha --marketplace BorjaIP/medha`, which copies the repository into the plugin cache and registers the same nine skills, or `bash install.sh` (default `--tool claude`): `~/.claude/skills/medha-*/SKILL.md`, `~/.config/medha/scripts/*.sh`, `~/.config/medha/templates/Project.md` | the nine skills — `/medha-init`, `/medha-add`, `/medha-run`, `/medha-done`, `/medha-daily`, `/medha-note`, `/medha-status`, `/medha-archive`, `/medha-track`; `/medha-run` records the task as `in-progress` before the first write, executes with whatever flow is already installed (ODD, a review skill, TDD) and fills Run and Trace from git through `medha-trace.sh` | set `status::done` (only you do), push or open a PR on its own, answer the flow's questions for you, query across projects, or write to one project from two sessions: one writer per vault, enforced by the lock. Skill behavior depends on the model that follows it — `tests/skills-test.sh` checks structure, not behavior |
| **Codex** | `bash install.sh --tool codex`: the same skills under `~/.codex/skills/medha-*/SKILL.md`, with the model hints rewritten to `gpt-4o-mini`/`gpt-4o` (`MEDHA_CODEX_LOW`/`MEDHA_CODEX_MEDIUM` override them) | the same skills and the same scripts, over the same notes; per `docs/configuration.md` you drive the run yourself and the receipt is still `medha-trace.sh` | the same three refusals as Claude Code. Whether Codex honors the `model:` hint is up to Codex, the default model names are not verified against current Codex and no full run is verified here against a live Codex session |
| **Hermes** | `hermes plugins install medha` (the [catalogue](https://hermesagent.com/marketplace/medha) entry; from a clone, `hermes plugins validate ./hermes --install-deps`), or `bash install.sh --tool hermes` for the nine skills, the scripts and the template — the plugin registers tools, not skills, so a plugin-only install has no `/medha-init`, `/medha-run` or archive | the plugin's seven tools over the same `project.md` notes: `medha_list` (filter by `project`, `status` or `repo`), `medha_add` (an `owner::agent status::backlog` task), `medha_start` (in `in-progress` with its `**Run:**`), `medha_done` (checkbox, `status::done`, `**Trace:**`), `medha_ready` (the tasks nothing blocks), `medha_status` (tasks per status, missing `notes/`, stale logs) and `medha_review` (accept, accept a merged task, or send it back). `vault:` comes from `~/.config/medha/config.md`; any call may pass `vault=<path>` instead | execute or track a run: there is no `/medha-run`, no trace collection, no `/medha-init` (the project note comes from the skills or the template), no `/medha-daily` and no archive. `medha_review` is the sanctioned way to accept or send back, but `medha_done` still closes a task on its own, so "only the human closes" is a convention on this side, not a mechanism |
| **OpenClaw** (or any other harness) | `git clone https://github.com/BorjaIP/medha && cd medha`, then `bash install.sh --tool codex` if it reads `~/.codex/skills/`, or copy `skills/*/SKILL.md` wherever it looks for skills. The runtime is the same three commands: `scripts/medha-start.sh <project.md> <slug>`, `scripts/medha-verify.sh <project> <slug>`, `scripts/medha-trace.sh <project> <slug>` | read the board as Markdown, take a task to `in-progress`, run its acceptance command, write the receipt. No plugin, no daemon, no key | the same three refusals as the others, and no `/medha-*` slash command unless the harness reads skills from a path `install.sh` writes. There is no OpenClaw-specific adapter in this repository: the row is the generic path, verified on Claude Code and Codex only |

## Verified and how

Read in this repository to write the two rows above: `install.sh` (targets, paths, model
defaults), `docs/configuration.md` (installed files), `docs/skills.md` and `skills/*/SKILL.md`
(the nine skills, their arguments and their rules), `hermes/plugin.yaml` and `hermes/__init__.py`
(the seven tools, `provides_tools`, `vault=`) and `scripts/medha-lock.sh` (the lock).

Not verified: any of it against a live Codex or OpenClaw session. This repository ships no
OpenClaw support — no installer target, no docs, no plugin — so the row says `not verified`
instead of describing something that does not exist. The Codex limitation is the one its own
docs state: the model names are not verified and whether the tool honors the hint is up to it.
