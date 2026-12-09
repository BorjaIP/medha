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
delivery:
---
```

| Field | Required | Meaning |
|---|---|---|
| `vault` | yes | Absolute path of the vault root. Projects live in `<vault>/medha/<slug>/project.md`. |
| `vaults` | no | The extra vaults a call may name with `vault=<path>`. The configured `vault` is always allowed; anything not in this list is refused. One `- path` per line or an inline `[a, b]`. |
| `delivery` | no | Free-text sentence that `/medha-run` passes verbatim to ODD, for example `single PR; I accept size:exception`. Empty means ODD defaults. |

## Vault layout

```
<vault>/medha/<slug>/
  project.md          the project note, with all tasks
  logs/YYYY-MM.md     append-only events and archived tasks, created on first write
```

Project frontmatter: `title`, `project` (slug), `status` (`active|paused|done|archived`), optional `repo` (`owner/name` from the git remote, used to match the current directory to a project), `tags`. Only `active` projects appear in `/medha-daily` and `/medha-status`. The task line, blocks and rules are specified in [protocol.md](protocol.md); validate with `scripts/medha-lint.sh <project.md>`.

## Installed files

`install.sh` places files under your home directory:

| Path | Content |
|---|---|
| `~/.claude/skills/medha-*/SKILL.md` | The nine skills (Claude Code). |
| `~/.codex/skills/medha-*/SKILL.md` | The same skills, when installed with `--tool codex` or `all`. |
| `~/.hermes/skills/medha-*/SKILL.md` | The same skills for Hermes, when installed with `--tool hermes` or `all`. The Hermes plugin registers tools only, so without this the workflow skills are missing. |
| `~/.config/medha/scripts/` | `medha-lint.sh`, `medha-trace.sh`, `medha-migrate.sh`, `medha-log.sh`, `medha-index.sh`, `medha-lock.sh` (executable). |
| `~/.config/medha/templates/Project.md` | Template used by `/medha-init`. Stale `Plan.md` and `Task.md` are moved to `retired-skills-<timestamp>/templates/` by the installer. |
| `~/.config/medha/retired-skills-<date>/` | Only when needed: skills from older versions and backups of overwritten skills. |

Skills look for helper scripts in the plugin's own `scripts/` (a plugin install), then in `~/.config/medha/scripts/`, then in the `scripts/` folder of the Medha repository, and skip the check (saying so) if none exists.

## Model hints

Each skill has a `model: low|medium` frontmatter hint. The installer rewrites it per tool: defaults `haiku`/`sonnet` for Claude, `gpt-4o-mini`/`gpt-4o` for Codex. Hermes keeps `low`/`medium` as written: it chooses the model per session, not per skill. Override at install time:

```bash
MEDHA_CLAUDE_LOW=haiku MEDHA_CLAUDE_MEDIUM=sonnet \
MEDHA_CODEX_LOW=<model> MEDHA_CODEX_MEDIUM=<model> \
  bash install.sh --source .
```

The Codex defaults are not verified against current Codex model names; set them to what your account offers. Whether a tool honors the hint is up to the tool.

## Installer options

`--tool claude|codex|hermes|all` (default `claude`), `--source <dir>` (install from a local checkout, no network), `--dry-run` (print actions, change nothing). The installer is idempotent: a second run changes nothing.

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
