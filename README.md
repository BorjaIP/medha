<p align="center">
  <img src="docs/images/icon-rounded.png" width="540" />
</p>

# Medha

> A human traceability ledger for agent work: what was asked, when it ran, and where the evidence is.

Medha keeps one Markdown note per project in your Obsidian vault. Each task in it records the request, the run (dates, repository, branch) and a trace that points to the evidence.

**Division of labour:** Medha records and points; [gentle-ai](https://github.com/Gentleman-Programming/gentle-ai) (v4, Organic Driven Development plus Engram) generates, executes and remembers the work. Medha does not plan or orchestrate: `/medha-run` records the task before work starts, lets ODD do the work, then fills the metadata from git and moves the task to `review` for you.

<p align="center">
  <img src="docs/images/medha-flow.svg" alt="How a Medha task flows" width="900" />
</p>

*One task from request to archive. Editable source: [docs/diagrams/medha-flow.html](docs/diagrams/medha-flow.html).*

## How Medha uses gentle-ai

| gentle-ai produces | Medha records |
|---|---|
| `odd/tasks/<slug>.md`, the task document, in the repository | The task line with its status in `project.md` |
| Work-unit commits on the feature branch | The Run block: start and end, repo, branch, base |
| An Engram mirror under the topic `odd/<slug>/tasks` | The Trace: link to the `odd/` document (a Windows UNC path), commits, PR |
| | The monthly log `logs/YYYY-MM.md`; the Obsidian plugin shows it all as a board |

How the two connect:

- gentle-ai v4 has no workflow commands to learn. ODD applies to every request by itself; `/medha-run` is the only trigger Medha adds.
- `/medha-run` writes the task to the vault note **before** the work, then asks ODD to use the task slug as the feature name (`odd/tasks/<slug>.md`).
- If the Medha config has a `delivery:` sentence, it is passed to ODD verbatim.
- `/medha-run` runs in the main thread, never as a subagent, and never toggles gentle-ai's receipt-driven review switch.
- Run and Trace are filled from git and `gh` by `medha-trace.sh`, not from the model's own summary.
- Review is yours: the run ends in `review`, and only `/medha-done` closes a task.

What is not guaranteed:

- The model can ignore the slug. Medha then records the real document name it detects.
- Small tasks create no ODD document. The Trace then carries commits and a diffstat only.
- Skill steps are instructions; how faithfully they are followed depends on the model.
- gentle-ai may ask you questions mid-run; `/medha-run` waits for your answer.
- Medha cannot ask ODD for its progress. Task state comes from the run itself.
- Windows UNC links are meant for WSL; elsewhere they are plain text pointers.

## Where things live

| What | Where |
|---|---|
| Config, scripts, templates | `~/.config/medha/` |
| Project note with all tasks | `<vault>/medha/<project>/project.md` |
| Archived tasks and events | `<vault>/medha/<project>/logs/YYYY-MM.md` |
| ODD task document | `<repo>/odd/tasks/<slug>.md` |
| Engram mirror | topic `odd/<slug>/tasks` |

## Requirements

- An Obsidian vault (any folder of Markdown works; Obsidian is only the viewer).
- [Claude Code](https://claude.com/claude-code) with [gentle-ai](https://github.com/Gentleman-Programming/gentle-ai) v4.0.0 or later for `/medha-run`. SDD was retired in v4 and ODD is the default workflow, which `/medha-run` relies on. Codex gets the skills installed, but the ODD flow is only designed for Claude Code with gentle-ai.
- `git` (required by `/medha-run`); `gh` optional, for the pull request field.
- bash, awk, sed, grep and coreutils for the helper scripts (the lint script was tested with gawk). Links to repository documents are Windows UNC paths and are meant for WSL; elsewhere they are plain text pointers.

## Install

```bash
# Claude Code (default)
bash <(curl -fsSL https://raw.githubusercontent.com/BorjaIP/medha/main/install.sh)

# Codex
bash <(curl -fsSL https://raw.githubusercontent.com/BorjaIP/medha/main/install.sh) --tool codex

# From a local checkout (no network), previewing first
git clone https://github.com/BorjaIP/medha && cd medha
bash install.sh --source . --dry-run
bash install.sh --source .
```

Options: `--tool claude|codex|all`, `--source <dir>`, `--obsidian [<vault>]`, `--dry-run`. The installer is idempotent. It writes:

| What | Where |
|---|---|
| Skills | `~/.claude/skills/medha-*/` (and `~/.codex/skills/` for Codex) |
| Helper scripts (`medha-lint.sh`, `medha-trace.sh`, `medha-migrate.sh`, `medha-log.sh`, `medha-index.sh`) | `~/.config/medha/scripts/` |
| Templates | `~/.config/medha/templates/` |

Skills from older Medha versions that no longer exist are moved (not deleted) to `~/.config/medha/retired-skills-<date>/`, together with a backup of any installed skill it overwrites.

Open a new Claude Code session after installing or updating: a running session keeps the skill text it loaded at the time (observed while testing this repository).

## Obsidian board plugin

An optional Obsidian plugin shows every project and task as a board: totals, tasks by status with expandable details, project progress, the review queue and recent activity. It reads the `project.md` notes of your vault; nothing leaves Markdown. The **Add task** button is the only thing it writes: it adds a task of your own (`owner::me`, `status::backlog`) to the end of the chosen project's `## Tasks`, with no AI involved. Agent work still goes through `/medha-run`.

```bash
bash install.sh --source . --obsidian /path/to/vault   # or --obsidian alone to use `vault:` from the config
```

This copies `manifest.json`, `main.js` and `styles.css` from `plugin/` to `<vault>/.obsidian/plugins/medha/`. It does not enable the plugin: reload Obsidian, then turn on **Medha** under Settings > Community plugins (restricted mode must be off). Open the board from the ribbon icon or the command "Medha: Open board". Settings: the Medha folder (default `medha`) and an optional name for the greeting.

## Quick start

```
/medha-init name:my-app            # first run asks for your vault path
/medha-run "add rate limiting to the login endpoint"
/medha-daily                       # what needs you today
/medha-done add-login-rate-limit   # accept the result after reviewing it
```

Every command other than `/medha-init` checks that Medha is initialized and, if not, runs init for you first.

## Commands

| Command | What it does |
|---|---|
| `/medha-init` | Create the vault project note; fills the description from the repo. |
| `/medha-add` | Queue a task (agent or human) without running it. |
| `/medha-run` | Record a task, run it through ODD, complete Run and Trace, set `review`. |
| `/medha-done` | Accept a task in `review` (or send it back with a reason). |
| `/medha-daily` | Everything that needs your attention today. |
| `/medha-status` | Counts by status and owner across projects. |
| `/medha-archive` | Move done tasks to the monthly log `logs/YYYY-MM.md`. |

→ [Skills reference](docs/skills.md)

## States

`backlog -> in-progress -> review -> done`, plus `blocked`. `review` means "look at the result", not "it is correct"; only you move a task to `done`. The exact file format, the Run and Trace blocks and the state machine are specified in [docs/protocol.md](docs/protocol.md), and `scripts/medha-lint.sh <project.md>` validates a note.

## Limits

- The Markdown protocol is agent-agnostic; the installers are not. Only Claude Code and Codex installers exist.
- Skills are instructions for a model. How faithfully they are followed depends on the model; the scripts and `medha-lint.sh` exist to check the parts that can be checked mechanically.
- Metadata comes from git and `gh`, not from the model's account of itself.
- The one-line `curl` install and the Codex installer have not been run end to end; the tested install path is a local checkout with `--source`.
- The `/medha-run` flow was validated end to end in a sandbox and on the author's own vault. It has not been verified in a fresh session by other people, and it has no automated tests.
- The flow diagram was rendered and checked by eye only, in a rasterizer with a fallback font; the intended fonts and GitHub's rendering were not checked.
- The vault and the repository are separate: the vault holds pointers, the `odd/` documents live in the repository.

## Migrating from the old format

Earlier versions used plans, approvals and several files per project. See section 7 of [docs/protocol.md](docs/protocol.md) and run `scripts/medha-migrate.sh` (dry run first, `--apply` after reviewing).

## Documentation

| Document | Contents |
|---|---|
| [concepts.md](docs/concepts.md) | What Medha is, how it relates to ODD and Engram |
| [workflow.md](docs/workflow.md) | A task from request to done |
| [skills.md](docs/skills.md) | One section per command |
| [configuration.md](docs/configuration.md) | Config file, vault layout, installed files |
| [protocol.md](docs/protocol.md) | File format and state machine specification |

## Tests

```bash
bash tests/run.sh
```
