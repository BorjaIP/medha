---
name: medha-init
model: low
description: >
  Medha project initializer. On first run, detects missing config and asks the user for
  their Obsidian vault path, writing it to ~/.config/medha/config.md. Then creates a
  new Medha project (one project.md file) inside the vault's `medha/` directory and
  fills its one-line description from the repository context. Also runs in auto mode when
  another Medha command finds the project not initialized. Use when the user says "create a new Medha project", "init a project", "start a new
  project in Medha", or runs `/medha-init name:<slug>`.
---

## Invocation

```
/medha-init [name:<slug>] [title:"Human readable title"] [description:"One-line summary"] [repo:<absolute path>]
```

| Argument | Required | Description |
|---|---|---|
| `name` | interactive: yes | Project slug: kebab-case, used as the folder name and the `project:` field. In auto mode it defaults to the kebab-case basename of the git toplevel. |
| `title` | no | Human-readable title. Defaults to the title-cased slug. |
| `description` | no | One-line summary. When given it is used as is; otherwise it is derived (see "Description derivation"). |
| `repo` | no | Absolute path of the code repository. Defaults to the current git toplevel when there is one; otherwise left empty. |

Format reference: `docs/protocol.md`. Primitives used: READ, GREP, WRITE, EDIT.

## Modes

- **Interactive** (the user runs `/medha-init`): may ask questions, as written in the steps.
- **Auto mode**: see "Auto mode" below; used by the init guard of the other commands.

## Steps

### 1. Resolve config

Config path: `${XDG_CONFIG_HOME:-$HOME/.config}/medha/config.md`. If it exists, READ `vault:` and continue.

If it is missing (first-run setup):
1. Tell the user Medha is not configured and ask once: "What is the absolute path to your Obsidian vault?"
2. Validate that the path exists on disk. Stop until answered.
3. WRITE the config file:

````markdown
---
vault: <absolute-path>
delivery:
---

# Medha Configuration

> `vault`: absolute path of the Obsidian vault root. Projects live in `<vault>/medha/<slug>/project.md`.
> `delivery` (optional): a free-text sentence passed verbatim to the harness workflow by
> `/medha-run`, for example `single PR; I accept size:exception`. Leave it empty to let the
> harness use its own default.
````

### 2. Validate arguments

Extract `name`, `title`, `description`, `repo`. `name` must match `^[a-z0-9]+(-[a-z0-9]+)*$`; if missing or invalid, ask once (interactive) or derive it (auto mode). Generate `title` from the slug when absent (`my-app` -> `My App`).

### 3. Check for an existing project

If `<vault>/medha/<slug>/project.md` already exists, this is a re-run:

- If its description line (the first `> ` line under the heading) still starts with `> TODO:`, go to "Description derivation" and replace that one line only.
- Otherwise say `already initialized: <path>` and stop.
- Never change anything else on a re-run: no other line, no other file, no tasks, no frontmatter.

If the folder exists without a `project.md`, warn and ask whether to continue (interactive) or stop and report (auto mode). Never overwrite an existing file.

### 4. Create the project note

Create `<vault>/medha/` if needed, then create the project folder and its empty `notes/` folder with `scripts/medha-init.sh <vault>/medha/<slug>` (plugin copy: `${CLAUDE_PLUGIN_ROOT:-$PLUGIN_ROOT}/scripts/medha-init.sh`; installed copy: `~/.config/medha/scripts/medha-init.sh`; when neither is available, `mkdir -p <vault>/medha/<slug>/notes` does the same). Then WRITE `<vault>/medha/<slug>/project.md` from `templates/Project.md` (plugin copy: `${CLAUDE_PLUGIN_ROOT:-$PLUGIN_ROOT}/templates/Project.md`; installed copy: `~/.config/medha/templates/Project.md`). Replace the Templater expressions with literal values:

- `title`: the title; `project`: the slug; `status: active`.
- `repo`: the path when known, otherwise remove the line.
- The description line under the heading: the `description` argument if given, otherwise the line from "Description derivation" (formatted `> <line>`), otherwise the `> TODO: add a one-line description of this project.` placeholder.

**Text safety.** Before writing any title, description, acceptance, note or reason into a vault note or log, wrap every tag-like placeholder such as `<branch-name>`, `<name>` or `</x>` in backticks, unless it is already inside backticks. Obsidian reads a bare `<word>` as an unclosed HTML tag and stops rendering everything below it. Plain text like `a < b` needs no change. `medha-log.sh` applies this rule to log text by itself; `medha-lint.sh` reports any that slipped through. A derived description already has backticks and HTML stripped (see "Description derivation"); this rule covers a `description` argument given as is.

`notes/` starts empty and stays optional: it holds the project's durable knowledge, one note per subject (decisions, findings, measurements) and never a database, so a run that leaves nothing worth keeping writes nothing there. The `logs/` folder appears later, when the first event or `/medha-archive` writes to it.

Run `scripts/medha-lint.sh <project.md>` (look in the plugin's `scripts/` first (`${CLAUDE_PLUGIN_ROOT:-$PLUGIN_ROOT}/scripts`, empty outside a plugin), then `~/.config/medha/scripts/`, then the repository's `scripts/`; if not found, say the check was skipped). A note with no tasks is valid.

Log the creation: `medha-log.sh event <vault>/medha/<slug> init - "<description source>"` (the evidence file, `argument` or `placeholder`). Logging rule: look for `medha-log.sh` in `${CLAUDE_PLUGIN_ROOT:-$PLUGIN_ROOT}/scripts/` first (empty outside a plugin), then `~/.config/medha/scripts/`, then the repository's `scripts/`. If it is missing or fails, print a one-line warning and continue; logging must never fail or block the command.


### 5. Confirm

```
Project initialised: <vault>/medha/<slug>/project.md
Description: <the line, or "placeholder kept: <reason>">
Evidence: <source file or command, or "none">

Next:
  /medha-add "<description>" project:<slug>     queue a task for later
  /medha-run "<description>" project:<slug>     record and execute a task now
```

## Description derivation

Runs when creating a project without a `description` argument and on a re-run whose description is still the `> TODO:` placeholder.

**Repo:** the `repo:` frontmatter value or argument; otherwise the git toplevel of the current directory (`git rev-parse --show-toplevel`). With no repo, keep the placeholder and tell the user in one line: `Description left as placeholder: no repository found.`

**Evidence, in this order; stop at the first source that yields a usable sentence:**

1. `README.md` (or `README*`): the first meaningful paragraph (skip badges, images, HTML, link-only lines, tables of contents, headings); if there is only a title, use the title plus its tagline (a blockquote or italic line right after it).
2. Package manifests: `package.json` `description`; `pyproject.toml` `[project] description` or `setup.cfg` `description`; `Cargo.toml` `description`; `go.mod` module path combined with the README title.
3. The head of `CLAUDE.md` or `AGENTS.md` (first meaningful paragraph).
4. Last resort: the repository name from `git remote get-url origin`, as "Repository <name>." and nothing more.

**Writing the line:**

- One plain sentence in English, at most 140 characters, no markdown (strip emphasis, links, backticks, HTML). Condense or cut at a word boundary; translate non-English evidence faithfully.
- Use only what the evidence says: never invent. Do not guess the purpose from file names, dependencies or the project name.
- If no source yields a usable sentence, keep the `> TODO:` placeholder and tell the user exactly why in one line, for example `Description left as placeholder: README.md has no paragraph and no manifest has a description.`
- Interactive mode only: when evidence is insufficient, ask the user once for the description. Never ask in auto mode.
- The final report shows the chosen line and its evidence source (file, or `git remote`).

## Auto mode

Used by the init guard of the other commands (add, run, done, daily, status, archive) when Medha is not initialized for the current project. Same steps as above, with these differences:

- No questions, except the vault path when `~/.config/medha/config.md` is missing.
- The project slug is the `project:` argument when the calling command received one; otherwise the kebab-case basename of the git toplevel (lower-case, non-alphanumeric runs to `-`). With no repo and no `project:` argument, stop and say so.
- `title` defaults from the slug; `repo` is the git toplevel.
- A description that cannot be derived stays a placeholder; do not ask.
- Finish with a single line, then return control to the calling command: `Initialized <slug> (<vault>/medha/<slug>/project.md); description: <line or placeholder>.`
