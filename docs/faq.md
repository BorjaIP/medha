# Frequently Asked Questions

## What is a receipt?

A receipt is the factual record attached to a task after work runs. It has two indented blocks under the task line in `project.md`: `**Run:**` (start and end timestamps, repository, branch, base commit, and — when `verify.md` is configured — a `verified` timestamp plus `outcome passed` or `outcome failed`) and `**Trace:**` (commit hashes, diffstat, pull request number, or links to changed files). Those values are collected from `git`, `gh`, and the verification command's exit code rather than copied from what an agent says in chat.

## What does "done is a receipt" mean?

An agent telling you "all done" in a terminal leaves nothing you can audit a week later. Medha separates doing the work from closing the task: the agent moves a task to `review` once it has recorded `**Run:**` and `**Trace:**` (and passed your `verify.md` acceptance command, if the project has one), and you decide whether to mark it `done` or send it back to `in-progress`. For `owner::agent` tasks, Medha refuses to close a task that has no `**Trace:**` block.

## Why Markdown and not a database?

Plain Markdown outlives every tool around it. You can read, diff, grep, back up, and sync `project.md` with any editor or sync tool, with no server, no port, no daemon, and no schema migration when you switch tools. A local binary database like SQLite does not merge cleanly across synced machines and turns your task history into an opaque file that only one program can open.

## Why not just use GitHub Issues?

GitHub Issues lives online, per repository, and tied to one host. Medha keeps one local ledger across all your projects — including local experiments, homelab notes, and projects with no GitHub remote or no git repository at all — with no API tokens, no rate limits, and no network required. When a project does use GitHub, Medha still links pull requests (`PR #42`) and commit hashes in `**Trace:**` instead of duplicating GitHub's UI.

## Does it need my API keys?

No. Medha makes no LLM calls, runs no background service, and never asks for model or platform API keys. The ledger is strictly local file I/O plus local `git` commands. The only optional external tool it calls is `gh` (using whatever authentication you already have) when collecting a pull request number for a trace.

## Do I need Claude Code?

No. Any agent or shell that can run the `medha` command — or read and write the plain Markdown format in [protocol.md](protocol.md) — uses the exact same ledger. Medha ships skills usable by Claude Code, Codex, Hermes, and any harness that reads Agent Skills, and it does not require a specific coding workflow or model.

## Can I use it without Obsidian?

Yes. Obsidian is only an optional visual board over the same Markdown files (`<vault>/medha/<project>/project.md`). Any folder on disk works as the vault configured in `config.md`, and every workflow — adding tasks, tracking runs, checking status, reviewing, and archiving — works from the terminal and any text editor.

## Does it work on Windows?

The Obsidian plugin (`isDesktopOnly: false`) works natively on Windows, macOS, Linux, and mobile. The single Rust `medha` binary targets Windows natively, reading `%APPDATA%\medha\config.md`, keeping locks under `%LOCALAPPDATA%\medha\locks`, and preserving CRLF line endings byte-for-byte. If you are still running the older bash helper scripts from `scripts/`, those require WSL or another POSIX shell (and convert WSL paths with `wslpath` when available).

## What if I edit `project.md` by hand?

You can edit `project.md` in Obsidian or any text editor at any time — it is your file. Keep the YAML frontmatter (`project:` and `status:`), keep the five required inline fields (`owner::`, `status::`, `priority::`, `type::`, `slug::`) on each `- [ ] #task` line, keep `[x]` matched to `status::done`, and wrap bare angle-bracket placeholders like `<name>` in backticks so Obsidian does not read them as HTML. Run the linter afterwards to catch any typo before an agent reads the file.

## What happens if two agents run at once?

Agents can work in parallel on separate tasks or git worktrees; only writes to the vault are serialized. Medha takes one per-vault lock in your machine-local state directory (`${XDG_STATE_HOME:-~/.local/state}/medha/locks` on Unix, `%LOCALAPPDATA%\medha\locks` on Windows) so two writers cannot interleave a task edit and its log entry. A second writer waits up to `MEDHA_LOCK_TIMEOUT` seconds (default `10`) and exits with code `3` without modifying any file if the lock is still held.

## What happens when Syncthing conflicts?

Because the lock lives outside the vault on each machine, two different machines editing the same `project.md` at the same time can still produce a Syncthing `*.sync-conflict-*` sibling file. Medha never auto-merges conflicts: open both files in your editor, keep the task blocks you want, delete the conflict file, and run the linter to confirm there are no duplicate slugs or broken blocks. To avoid conflicts in practice, run agents on one host per project at a time.

## How do I delete a task?

Normally you archive finished tasks rather than deleting them: archiving moves `status::done` blocks verbatim from `project.md` into `logs/YYYY-MM.md` so the receipt is kept while `project.md` stays short. In the Obsidian board, you can delete your own (`owner::me`) tasks that are not `in-progress` with the Delete button; agent tasks and in-progress tasks cannot be deleted from the UI. If you need to remove a mistake or duplicate directly, delete its `- [ ] #task` line and its indented block in your editor, and remove its slug from any other task's `blocked_by::` field if referenced.

## How do I move a project?

Move the `<vault>/medha/<slug>/` folder — including `project.md`, `logs/`, `notes/`, and any `verify.md` — to its new location. If you moved the entire vault, update `vault:` in `config.md` (`~/.config/medha/config.md` on Unix, `%APPDATA%\medha\config.md` on Windows). If you renamed the project folder, update `project:` in `project.md`'s frontmatter to match the new kebab-case folder name (the Obsidian plugin reads the slug from the folder name), and update `repo:` if the code repository moved on disk.

## Does Medha touch the rest of my vault?

No. Everything Medha reads or writes stays inside `<vault>/medha/` (plus its own config and lock directories outside the vault). The Obsidian plugin only walks the configured `medha/` root folder, and CLI calls refuse any `--vault` path that is neither inside a vault allowed by `vault:` or `vaults:` in `config.md` nor named in `MEDHA_VAULTS`.

## Is there a hosted version?

No, and there is no plan for one. Medha is a local Markdown convention, a CLI, and an optional Obsidian plugin; your vault folder on disk is the entire backend. If you want your ledger across devices, sync the vault folder with Syncthing, Git, or whatever you already use.

## What does it cost?

Nothing. Medha is free and open-source under the MIT license (`LICENSE`), with no paid tier, no account, and no telemetry.
