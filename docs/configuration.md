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
harnesses: hermes, claude-code, codex
delivery:
land.threshold: 80
land.transport: pr
---
```

| Field | Required | Meaning |
|---|---|---|
| `vault` | yes | Absolute path of the vault root. Projects live in `<vault>/medha/<slug>/project.md`. |
| `vaults` | no | The extra vaults a call may name with `vault=<path>`. The configured `vault` is always allowed, and so is any folder inside an allowed vault; anything else is refused. One `- path` per line or an inline `[a, b]`. |
| `harnesses` | no | The order `medha harness` reports, most preferred first, one line, comma-separated. Defaults to `claude-code, hermes, codex`; `medha harness set <names>` rewrites this one line and nothing else. |
| `review` | no | The marker a review comment carries so `medha findings` can find it: the body of the comment that contains this string is read as the review. Defaults to `pr-agent:review:full`; set it to your reviewer's marker, or leave it and pass a body with `--body-file`. |
| `delivery` | no | Free-text sentence that `/medha-run` passes verbatim to ODD, for example `single PR; I accept size:exception`. Empty means ODD defaults. |
| `land.threshold` | no | Integer 0-100, default `80`. The minimum `confidence` [protocol.md](protocol.md) computes for a task that `medha queue --land` may land. One number per vault: there is no per-task override. |
| `land.transport` | no | `pr`, `push` or `none`, default `pr`. What runs after a task clears the threshold: `gh pr merge --squash --delete-branch` (needs an authenticated `gh`), `git push origin HEAD:main` (needs a clean tree and a remote you may write to), or nothing at all. |
| `land.allow_outside` | no | `true` or `false`, default `false`. Whether `medha verify` may judge a `checkout:` outside the root of `repo:`, such as a worktree created beside it. |

The `land.*` lines are read at indent 0. A threshold outside 0-100, an unknown transport or an
`allow_outside` that is neither word is a usage error, exit 2, on the call that reads it — never a silent fallback to the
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

`medha init --skills <DIR>` writes the nine skills into a directory that already exists:

| Path | Content |
|---|---|
| `<DIR>/medha-*/SKILL.md` | `medha-add`, `medha-archive`, `medha-daily`, `medha-done`, `medha-init`, `medha-note`, `medha-run`, `medha-status` and `medha-track`. |

The files are compiled into the binary with `include_str!`, so the install needs neither a checkout
nor a network. Point `<DIR>` at the folder your harness reads skills from: `~/.claude/skills`,
`~/.codex/skills` or `${HERMES_HOME:-~/.hermes}/skills`. A directory that does not exist is a usage
error (exit 2), and the verb prints every path it wrote. A second run rewrites the same nine files
with the same bytes.

Nothing in a skill names a file; if a verb is missing from the binary on the machine, the skill says
which one and carries on.

The skills call `medha` verbs, so nothing else is installed: no helper scripts and no templates. A
plugin install carries `templates/Project.md` at the plugin root, which is where `/medha-init` reads
it; the copy under `~/.config/medha/templates/` is not written by any installer.

## Model hints

Each skill carries a `model: low|medium` frontmatter hint, and `medha init --skills` writes the file
as it is. Unset, each harness runs the skills on whichever model it already uses; whether it honors
the hint is up to the harness.

## Checking the ledger

```bash
medha status            # human report
medha status --no-color # for logs or CI
medha status --check    # also refresh what the Obsidian board shows
```

Reads `vault:` from the config and reports: projects and their tasks per status, the
totals, logs whose last dated entry is older than 31 days, projects without a `notes/`
folder and the installed plugin version. Exit status: `0` coherent, `1` a project note
cannot be read or the plugin manifest is not valid JSON, `2` usage error.

`--check` also writes `<vault>/medha/.board.json`, whole, on every run: how long each open Run has
been claimed (`stale` past 12 hours, or `--stale-after HOURS`) and the state of the pull request a
task in review names in its Trace, from one `gh pr list` per project. Without `gh` the file says it
does not know. The board does not read this file: it takes the claim age from the `**Run:**` line and
the PR number from the `**Trace:**`.

## Uninstalling

`medha init --skills` only writes, and no verb deletes outside the vault. Remove the nine
`medha-*` folders from the skills directory you installed into:

```bash
rm -rf ~/.claude/skills/medha-*
```

The vault, `config.md` and any plugin folder inside the vault stay.

## Migrating from the old format

Old projects (plans, approvals, several files) can be converted with `medha migrate <project-dir> --dest <dir>` (dry run on a copy) and `--apply` once reviewed. Legacy files go to `archive-legacy/`. The mapping is in section 7 of [protocol.md](protocol.md). Take a backup first if the vault folder is git-ignored; the verb refuses `--apply` there unless `--force-ignored` is given.
