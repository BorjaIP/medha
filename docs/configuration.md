# Configuration

## Config file

```
${XDG_CONFIG_HOME:-$HOME/.config}/medha/config.md
```

Created by `/medha-init` on first run (it asks for the vault path). Only the YAML frontmatter is read:

```markdown
---
vault: /absolute/path/to/obsidian/vault
vaults:
  - /absolute/path/to/a/second/vault
repo: /absolute/path/to/the/default/repository
delivery:
---
```

`scripts/medha-config.sh` is the only reader in shell (`get <key>`, `list <key>`); every script that
needs the config sources it. `hermes/board.py` reads the same file in Python and
`tests/config-test.sh` checks that the two agree. A value loses its quotes, a trailing ` # comment`
and a leading `~/` becomes `$HOME`. A file with no frontmatter is read as bare `key: value` lines.

| Field | Required | Meaning |
|---|---|---|
| `vault` | yes | Absolute path of the vault root. Projects live in `<vault>/medha/<slug>/project.md`. |
| `vaults` | no | The extra vaults a call may name with `vault=<path>`. The configured `vault` is always allowed; anything not in this list is refused. One `- path` per line or an inline `[a, b]`. |
| `repo` | no | The repository `medha-preflight.sh` checks when `MEDHA_REPO` is not set. Same forms as the `repo` of a project (below). |
| `delivery` | no | Free-text sentence. Only the `/medha-run` skill reads it, no script does: it passes the sentence verbatim to the flow that does the work, for example `single PR; I accept size:exception`. Empty means the flow's defaults. |

No other key is read. An unknown key is ignored.

## Vault layout

```
<vault>/medha/<slug>/
  project.md          the project note, with all tasks
  logs/YYYY-MM.md     append-only events and archived tasks, created on first write
```

Project frontmatter: `title`, `project` (slug), `status` (`active|paused|done|archived`), optional `repo` (what the scripts use to find the code: an absolute path, which `/medha-init` writes, or a URL or `owner/name` whose last segment is looked up under `$MEDHA_REPOS`, default `~/projects`; the same field the protocol describes), `tags`. Only `active` projects appear in `/medha-daily` and `/medha-status`. The task line, blocks and rules are specified in [protocol.md](protocol.md); validate with `scripts/medha-lint.sh <project.md>`.

## Installed files

`install.sh` places files under your home directory:

| Path | Content |
|---|---|
| `~/.claude/skills/medha-*/SKILL.md` | The nine skills (Claude Code). |
| `~/.codex/skills/medha-*/SKILL.md` | The same skills, when installed with `--tool codex` or `all`. |
| `~/.config/medha/scripts/` | `medha-lint.sh`, `medha-trace.sh`, `medha-migrate.sh`, `medha-log.sh`, `medha-index.sh`, `medha-lock.sh` (executable). |
| `~/.config/medha/templates/Project.md` | Template used by `/medha-init`. Stale `Plan.md` and `Task.md` are moved to `retired-skills-<timestamp>/templates/` by the installer. |
| `~/.config/medha/retired-skills-<date>/` | Only when needed: skills from older versions and backups of overwritten skills. |

Skills look for helper scripts in `~/.config/medha/scripts/` first, then in the `scripts/` folder of the Medha repository and skip the check (saying so) if neither exists.

## Model hints

There are none. Skills used to carry `model: low|medium`. The plugin path shipped the words as
they were and only `install.sh` rewrote them, to Claude names that were not checked and to Codex
names that are not in Codex's catalog. A hint that means something on one path and nothing on the
other is worse than none, so the line is gone from every skill, `install.sh` no longer rewrites
it and the `MEDHA_CLAUDE_*` and `MEDHA_CODEX_*` variables are ignored. Choose the model in the
harness, where its own names are valid.

## Installer options

`--tool claude|codex|all` (default `claude`), `--source <dir>` (install from a local checkout, no network), `--dry-run` (print actions, change nothing). The installer is idempotent: a second run changes nothing.

## Checking the ledger

```bash
medha-status            # human report
medha-status --no-color # for logs or CI
```

Reads `vault:` from the config and reports: projects and their tasks per status, the
totals, logs whose last dated entry is older than 31 days, projects without a `notes/`
folder and the installed plugin version. Exit status: `0` coherent, `1` a project note
cannot be read or the plugin manifest is not valid JSON, `2` usage error.

## Uninstalling

```bash
bash install.sh --uninstall --dry-run
bash install.sh --uninstall
```

Removes the `medha-*` skills from `~/.claude/skills` and `~/.codex/skills` and the
`medha-*.sh` scripts from `~/.config/medha/scripts`. It never touches the vault,
`config.md` or the templates and it is safe to run twice.

## Migrating from the old format

Old projects (plans, approvals, several files) can be converted with `scripts/medha-migrate.sh <project-dir> --dest <dir>` (dry run on a copy) and `--apply` once reviewed. Legacy files go to `archive-legacy/`. The mapping is in section 7 of [protocol.md](protocol.md). Take a backup first if the vault folder is git-ignored; the script refuses `--apply` there unless `--force-ignored` is given.
