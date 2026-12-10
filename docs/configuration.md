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
land.threshold: 80
land.transport: pr
---
```

| Field | Required | Meaning |
|---|---|---|
| `vault` | yes | Absolute path of the vault root. Projects live in `<vault>/medha/<slug>/project.md`. |
| `vaults` | no | The extra vaults a call may name with `vault=<path>`. The configured `vault` is always allowed, and so is any folder inside an allowed vault; anything else is refused. One `- path` per line or an inline `[a, b]`. |
| `delivery` | no | Free-text sentence that `/medha-run` passes verbatim to ODD, for example `single PR; I accept size:exception`. Empty means ODD defaults. |
| `land.threshold` | no | Integer 0-100, default `80`. The minimum `confidence` [protocol.md](protocol.md) computes for a task that `medha queue --land` may land. One number per vault: there is no per-task override. |
| `land.transport` | no | `pr`, `push` or `none`, default `pr`. What runs after a task clears the threshold: `gh pr merge --squash --delete-branch` (needs an authenticated `gh`), `git push origin HEAD:main` (needs a clean tree and a remote you may write to), or nothing at all. |

Both `land.*` lines are read at indent 0. A threshold outside 0-100 or an unknown transport is
a usage error, exit 2, on the `--land` call that reads it — never a silent fallback to the
default.

`MEDHA_VAULTS`, a `:`-separated list of paths, adds to that allow-list without a config edit: a `mktemp -d` vault for a test, or a second checkout that passes `--vault` its own. It never changes which vault is the default.

## Vault layout

```
<vault>/medha/<slug>/
  project.md          the project note, with all tasks
  logs/YYYY-MM.md     append-only events and archived tasks, created on first write
```

Project frontmatter: `title`, `project` (slug), `status` (`active|paused|done|archived`), optional `repo` (`owner/name` from the git remote, used to match the current directory to a project), `tags`. Only `active` projects appear in `/medha-daily` and `/medha-status`. The task line, blocks and rules are specified in [protocol.md](protocol.md); validate with `medha lint <project.md>`.

## Installed files

`install.sh` places files under your home directory:

| Path | Content |
|---|---|
| `~/.claude/skills/medha-*/SKILL.md` | The nine skills (Claude Code). |
| `~/.codex/skills/medha-*/SKILL.md` | The same skills, when installed with `--tool codex` or `all`. |
| `${HERMES_HOME:-~/.hermes}/skills/medha-*/SKILL.md` | The same skills, when installed with `--tool hermes` or `all`. Skills only: the plugin is a manifest and the nine files, so no Python is copied. |
| `~/.config/medha/scripts/` | `medha-lint.sh`, `medha-trace.sh`, `medha-migrate.sh`, `medha-log.sh`, `medha-index.sh`, `medha-lock.sh` (executable). |
| `~/.config/medha/templates/Project.md` | Template used by `/medha-init`. Stale `Plan.md` and `Task.md` are moved to `retired-skills-<timestamp>/templates/` by the installer. |
| `~/.config/medha/retired-skills-<date>/` | Only when needed: skills from older versions and backups of overwritten skills. |

Skills look for helper scripts in `~/.config/medha/scripts/` first, then in the `scripts/` folder of the Medha repository and skip the check (saying so) if neither exists.

## Model hints

Each skill has a `model: low|medium` frontmatter hint. The installer leaves it alone unless you pin
models yourself, so by default each harness runs the skills on whichever model it already uses. To
pin them at install time:

```bash
MEDHA_MODEL_LOW=<your-fast-model> MEDHA_MODEL_MEDIUM=<your-default-model> \
  bash install.sh --source .
```

Whether a harness honors a `model:` frontmatter hint is up to the harness.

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

Removes the `medha-*` skills from `~/.claude/skills`, `~/.codex/skills` and
`${HERMES_HOME:-~/.hermes}/skills` and the
`medha-*.sh` scripts from `~/.config/medha/scripts`. It never touches the vault,
`config.md` or the templates and it is safe to run twice.

## Migrating from the old format

Old projects (plans, approvals, several files) can be converted with `medha migrate <project-dir> --dest <dir>` (dry run on a copy) and `--apply` once reviewed. Legacy files go to `archive-legacy/`. The mapping is in section 7 of [protocol.md](protocol.md). Take a backup first if the vault folder is git-ignored; the verb refuses `--apply` there unless `--force-ignored` is given.
