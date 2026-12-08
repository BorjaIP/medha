<div align="center">

<img src="docs/images/hero-neutral.jpg" width="100%" alt="A girl with cables running from her neck into a concrete wall, in a room full of dead machines.">

# Medha

**Done is not a claim. It is a receipt.** Medha keeps a task ledger as plain Markdown in your vault. A
task cannot close without a run, a commit and a link to the evidence, so every agent that says it
finished has to show it. No service, no database.

> A task does not close on the agent's word, the same way nobody is hired on one.

[![License: MIT](https://img.shields.io/badge/license-MIT-black.svg)](LICENSE)
[![Markdown only](https://img.shields.io/badge/storage-Markdown-black)](docs/protocol.md)
[![No database](https://img.shields.io/badge/database-none-black)](docs/concepts.md)
[![Agents](https://img.shields.io/badge/agents-claude%20code%20%C2%B7%20codex%20%C2%B7%20hermes-black)](docs/skills.md)

</div>

<p align="center">
  <a href="CHANGELOG.md">What changed</a> ·
  <a href="docs/protocol.md">the protocol</a> ·
  <a href="docs/skills.md">the skills</a>
</p>

![The Medha board in Obsidian](docs/images/board.png)

Medha keeps one Markdown note per project in your Obsidian vault. Each project is a folder:
`project.md` is the ledger, `logs/` keeps the receipts by date and `notes/` the durable
knowledge by subject. Each task records what was asked, when it ran (repository, branch,
base commit) and a trace that points to the evidence. **No service, no port, no database**:
the vault is the ledger.

## Why

You run agents all day across Claude Code, Codex and Hermes. Each one leaves a trace in a
terminal you closed and each one tells you it finished. You would not hire a person on that,
and you should not close a task on it either.

Medha is the smallest thing that makes an agent answer for its work: a task line with an owner,
a run and a trace, in the folder you already open. Three mechanisms do the enforcing and none of
them is the agent agreeing to behave:

- **A commit has to belong to a task.** `Medha-Task: <slug>` in the trailer, checked by
  [`medha-audit.sh`](scripts/medha-audit.sh): a commit no task claims, or a task no commit
  proves, is a red audit rather than a memory.
- **A review settles on a verdict, not an opinion.** [`medha-verify.sh`](scripts/medha-verify.sh)
  runs the command you wrote, records `outcome passed|failed` and a task blocked by it only
  advances on `passed`.
- **A task declares the files it may touch.** `touch::` is checked against the real diff by
  [`medha-verify.sh`](scripts/medha-verify.sh), so
  "I only changed what I said" stops being a promise, because the same runner compares it.

What that buys you, in the order it matters:

- **The board is for you.** Totals, the review queue, what each agent is working on. The
  agent never needs to look at it.
- **Only you close a task, while the human is in the loop.** No agent moves anything to `done` and the scripts refuse to close
  one without a trace. The ledger cannot inflate itself.
- **Agnostic by construction.** One Markdown file, read by any agent that can read a file.

## Install it as a plugin

Claude Code, one line:

```
/plugin install medha --marketplace BorjaIP/medha
```

Codex: `codex plugin marketplace add BorjaIP/medha` and `codex plugin add medha@medha`. Then
`/medha-status` in Claude Code, `$medha-status` in Codex. Nine skills, no server, no background
process. Details: [docs/harnesses.md](docs/harnesses.md).

## How it works

A task in `medha/<project>/project.md`:

```markdown
- [ ] #task owner::agent status::in-progress priority::high type::feature slug::readme-rebuild
  **Title:** Rebuild the README
  **Acceptance:** install is one block; every claim links to the file that proves it.
```

When the run ends, the agent fills the receipt:

```markdown
  **Run:** started 2026-11-30 23:00 · ended 2026-11-30 23:41 · repo /home/borja/projects/medha · branch feat/readme · base aee93f5
  **Trace:** commit 18dbffe · diffstat 39 files, 688+/688− · tests/run.sh passed
```

Before the task can leave `review`, someone runs the acceptance command you wrote:

```markdown
# medha/atlas/verify.md
command: bash tests/run.sh
```

```markdown
  **Run:** verified 2026-11-30 23:41 · outcome passed · sha:18dbffe · diff:+688/-688,39f
```

The receipt names the commit it judged. If the branch moves afterwards, the queue shows the
pass as `[stale]` and refuses to close it until it is verified again (or you pass `--force`).

The agent can ask for that check. It cannot choose what the check is, because the command is a
file you wrote and not an argument it passes. A `review` task only settles the tasks waiting on
it when the verdict is `passed`, so a night of work advances the graph on evidence instead of on
an agent saying it is done.

Four ownership classes and only one of them is the agent's:

| Class | Who writes it | Who closes it |
|---|---|---|
| `owner::agent` | the agent, through `/medha-run` | you, with `/medha-done` |
| `owner::me` | you, from the board or the note | you |
| unchecked checkbox | you, anywhere in the vault | you |
| ticket elsewhere (Jira) | the agent, as a pointer | the system of record |

## How Medha uses gentle-ai

gentle-ai brings the flow; Medha keeps the receipt. Its ODD turns the task into
`odd/tasks/<slug>.md`, does the work as commits and runs the review and Medha records none
of that twice: one task line, one `**Run:**` written before the first write, one `**Trace:**`
read from git, a log line per event and a note per subject.

That flow is a default, not a dependency. ODD, a review skill or plain TDD all work and
Claude Code, Codex and Hermes are examples of harnesses, not requirements: the contract is
Markdown in the vault, so any agent that can write a file can keep the ledger.

![Left, what the agent harness produces; right, what Medha records](assets/flow.svg)

## Install

One line for the assistant you already use:

| | Assistant | One line |
|---|---|---|
| <img src="docs/images/icons/hermes.svg" width="8" height="16" alt=""> | **[Hermes](https://hermesagent.com/marketplace/medha)** | `hermes plugins install medha` |
| <img src="docs/images/icons/claude-code.svg" width="16" height="16" alt=""> | **Claude Code** | `bash <(curl -fsSL https://raw.githubusercontent.com/BorjaIP/medha/main/install.sh)` |
| <img src="docs/images/icons/codex.svg" width="16" height="16" alt=""> | **Codex** | the same, ending in `--tool codex` |
| <img src="docs/images/icons/obsidian.svg" width="16" height="16" alt=""> | **[Obsidian](https://community.obsidian.md/plugins/medha)** | search *Medha* in the community plugin store |

Anything with a shell takes the same prompt:

```text
Install Medha from https://github.com/BorjaIP/medha. Read its README, add the skills for
this session and stop when `medha-status` passes.
```

The installer writes the skills to `~/.claude/skills/medha-*/`, the helper scripts to
`~/.config/medha/scripts/` and the templates to `~/.config/medha/templates/`. With the
Obsidian board: `--obsidian /path/to/vault`. It is idempotent and `--dry-run` shows what it
would do. Open a new agent session afterwards: a running session keeps the skills it loaded.

Without a clone, `uvx medha init my-app --vault ~/Documents/vault` writes the same ledger,
because the package and the scripts read the same `medha/` folder.

## Setup

There is nothing to run by hand: paste this where your agent reads its rules and it knows
where the ledger is and which skill to launch. `~/.config/medha/config.md` holds one line
with `vault: /path/to/your/vault`; the first skill asks for it if it is missing.

```text
This vault keeps a Medha ledger in medha/<project>/project.md.

- No ledger yet: /medha-init.
- Work to start: /medha-run "<what I asked>". Opens the task,
  works it with your own flow, fills the receipt.
- Something found on the way: /medha-track.
- What needs me: /medha-daily. Is it coherent: /medha-status.
- Receipt from git when the project has one: repo, branch,
  base, commits. Without git, leave repo and branch empty and
  point the Trace at the files or notes that changed.
- Never mark a task done: /medha-done is mine. Never reopen
  one. Never write a date or a test you did not read.
```

The same queue from a terminal, without asking an agent anything:

```
scripts/medha-review.sh                             # everything waiting on you, with evidence
scripts/medha-review.sh --accept atlas add-rate-limiting fix-429-copy --lesson "..."   # one or several
scripts/medha-review.sh --accept-merged atlas --yes --lesson "..."  # close what is already on origin/main
scripts/medha-review.sh --back   atlas add-rate-limiting "the 429 path has no test"
scripts/medha-review.sh --digest                    # the queue in a few lines; silent when empty
scripts/medha-review.sh --weekly                    # lessons of the week and candidates for a rule
```

## Use it from Hermes

The agent side ships as a Hermes plugin in [`hermes/`](hermes): `medha_list`, `medha_ready`,
`medha_add`, `medha_start`, `medha_done`, `medha_status` and `medha_review` read the same notes, with `vault:` taken from
`~/.config/medha/config.md` and touch nothing else. A call may pass `vault=<path>` instead,
provided it is that vault or one listed under `vaults:` in the same file. The config is the
default, not the ceiling and the write lock follows whichever vault was used.

A project declares the repository it belongs to (`repo: owner/name` in its frontmatter), so
`medha_list` can be asked for "what am I working on" with the working directory instead of a
project name; the same board is read from more than one machine, where the clone lives
elsewhere.

```bash
hermes plugins install medha                           # the catalogue entry
hermes plugins validate ./hermes --install-deps        # the check the catalog runs
```

## The board

An optional Obsidian plugin reads the `project.md` notes and shows every project: totals,
tasks by status with their details, project progress, the review queue and recent
activity. It reads Markdown and writes exactly one thing, the **Add task** button, which
appends a `owner::me` task without any AI involved.

```bash
bash install.sh --source . --obsidian /path/to/vault
```

Then enable **Medha** in Settings → Community plugins and open it from the ribbon.

## Try it

[`examples/demo/`](examples/demo) is a ready-made vault: two projects, six and four tasks, a review queue and a done task with its receipt. Copy its `medha/` folder into an empty vault, or open the folder directly in Obsidian with the plugin enabled. Every project, task, path and name in it is fictional.

## Check it, remove it

```bash
medha-status          # projects, tasks per state, stale logs, missing notes/, plugin version
install.sh --uninstall --dry-run
```

`~/.config/medha/scripts/medha-status.sh` exits `0` when the ledger is coherent and `1` when a project note cannot
be read or the plugin manifest is not valid JSON. Uninstalling removes the skills and the
scripts; the vault, `config.md` and the templates are left alone.

## Where it sits

| | Medha | [Backlog.md](https://github.com/MrLesk/Backlog.md) | [Task Master](https://github.com/eyaltoledano/claude-task-master) | [Beads](https://github.com/steveyegge/beads) / Gas Town |
|---|---|---|---|---|
| Where the state lives | a folder in **your** vault | a `backlog/` folder in the repo | `.taskmaster/` in the repo | a Dolt database |
| Needs a server or a binary | no | no | no | yes |
| Works with any agent | yes, it is files | mostly | via MCP or its CLI | mostly |
| Who closes a task | **you**, or the loop on a passed receipt | the agent can | the agent can | the agent can |
| The receipt | commit, PR, run, files | notes | none | database rows |
| Who picks the method | you: TDD, ODD or any plan | its own | its own PRD and TDD loop | its own workflow |

The point is not the board. It is that the ledger outlives the agent: change harness, change
machine, change model, the notes and their receipts stay.

That column is human-in-the-loop, which is what ships today. The agentic loop — the loop closes a verified task and leaves you a report — is the second mode: [docs/comparison.md](docs/comparison.md).

Checked by hand on 2026-12-06 against each project's README. If a cell stops being true, delete
the row instead of softening it.

Long version, including when each of the others is the better choice: [docs/comparison.md](docs/comparison.md).

## Integrations

| Agent | What works | Install |
|---|---|---|
| **Claude Code** | the full loop: `/medha-init`, `/medha-run`, `/medha-done`, `/medha-daily` | `install.sh` (default) |
| **Codex** | skills and scripts; you drive the run yourself | `install.sh --tool codex` |
| **Hermes** | the six board tools, as a plugin | `hermes plugins install medha` |
| **GitHub Copilot** | no adapter needed: it runs `medha-*.sh` like any other command (not verified by us yet) | point it at the repo |
| **Cursor** | no adapter needed: the skills are plain `SKILL.md` files (not verified by us yet) | `install.sh` |
| **Gemini CLI** | no adapter needed: the scripts, no plugin (not verified by us yet) | `install.sh --tool codex` |
| **Any other** | a CLI and a Markdown folder | `medha-*.sh` from `scripts/` |

No adapter is required by any of them: the ledger is Markdown and the writes go through
`medha-*.sh`, so a harness that can run a shell command can use it. The Hermes plugin is the
only one that also gets a typed tool surface.

Exact commands per harness, what each one can and cannot do with the ledger and what is
verified: [docs/integrations.md](docs/integrations.md).

## Design rules

1. **Minimal.** Installing it is copying two folders and enabling a plugin.
2. **Configurable.** Folders, prefixes, models and the pre-flight sentence are settings.
3. **Legible.** If this README takes more than two minutes, the project has failed.
4. **Agnostic.** The same notes are read by Claude Code, Codex and Hermes. No SDK.

## Documentation

| | |
|---|---|
| [concepts](docs/concepts.md) | what a task is and what the ledger is not |
| [comparison](docs/comparison.md) | how it sits next to Backlog.md, Task Master and Beads |
| [protocol](docs/protocol.md) | the exact Markdown format, fields and rules |
| [workflow](docs/workflow.md) | the loop from request to archive |
| [skills](docs/skills.md) | every skill and what it does |
| [configuration](docs/configuration.md) | every setting and its default |
| [changelog](CHANGELOG.md) | what changed in each version |
| [releasing](RELEASING.md) | how a version is cut |
| [versions](docs/versions.md) | which build is in your vault, in CI and in a release |
| [medha-audit.sh](scripts/medha-audit.sh) | which commits no task claims |

## Limits

- Markdown is a ledger, not a database: no queries across projects and one writer at a
  time per vault (the lock serialises them instead of merging them).
- The model can ignore the slug; Medha then records the document name it actually finds.
- Small tasks produce no task document, so the trace carries commits and a diffstat only.
- Skill steps are instructions, not guarantees. The receipt is what makes the difference
  visible.
- **One executor host per project.** The lock is a directory: it does not cross machines, so
  Syncthing replicates the ledger and never arbitrates it. Two hosts writing the same
  `project.md` is a `*.sync-conflict-*`, not a merge.
- **The tests that decide a task are the human's and the worker can read them.** Acceptance
  commands live in `verify.md`, which the worker can open. Held-out tests are the mitigation,
  not a feature: nothing here hides a suite from the agent that runs it.
- **Budgets are enforced outside the model.** `scripts/medha-exec.sh` stops a run on the
  `budget::` of its task; a budget written in the prompt does not. A stop is recorded as
  `blocked` with the dimension that caused it, never as `review`.

## License

MIT.
