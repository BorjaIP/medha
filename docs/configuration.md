# Configuration

## Config file

```
${XDG_CONFIG_HOME:-$HOME/.config}/medha/config.md
```

Created by `/medha-init` on first run (it asks for the vault path). The binary reads the file line
by line, with or without the `---` fences, and takes a key only at the start of a line. These
keys are all it reads; any other line is ignored:

```markdown
---
vault: /absolute/path/to/obsidian/vault
vaults:
  - /absolute/path/to/a/second/vault
harnesses: hermes, claude-code, codex
repo: /absolute/path/to/a/repository
trace.docs: docs/tasks
land.threshold: 80
land.transport: pr
land.allow_outside: false
---
```

| Field | Required | Meaning |
|---|---|---|
| `vault` | yes | Absolute path of the vault root. Projects live in `<vault>/medha/<slug>/project.md`. |
| `vaults` | no | The extra vaults a call may name with `vault=<path>`. The configured `vault` is always allowed, and so is any folder inside an allowed vault; anything else is refused. One `- path` per line or an inline `[a, b]`. |
| `harnesses` | no | The order `medha harness` reports, most preferred first, one line, comma-separated. Defaults to `claude-code, hermes, codex`; `medha harness set <names>` rewrites this one line and nothing else. |
| `drivers` | no | Commands for `medha run --harness`, keyed by harness label. No built-in commands. |
| `review` | no | The marker a review comment carries so `medha findings` can find it: the body of the comment that contains this string is read as the review. Defaults to `pr-agent:review:full`; set it to your reviewer's marker, or leave it and pass a body with `--body-file`. |
| `repo` | no | The repository `medha preflight` checks when `MEDHA_REPO` is unset ([nightly.md](nightly.md)). A path; `~` is expanded. No default: without either, preflight fails its first check. |
| `trace.docs` | no | Directory relative to the repository root. `medha trace` snapshots its immediate `.md` files. No directory by default, except for the 0.7 fallback below. |
| `land.threshold` | no | Integer 0-100, default `80`. The minimum `confidence` [protocol.md](protocol.md) computes for a task that `medha queue --land` may land. One number per vault: there is no per-task override. |
| `land.transport` | no | `pr`, `push` or `none`, default `pr`. What runs after a task clears the threshold: `gh pr merge --squash --delete-branch` (needs an authenticated `gh`), `git push origin HEAD:main` (needs a clean tree and a remote you may write to), or nothing at all. |
| `land.allow_outside` | no | `true` or `false`, default `false`. Whether `medha verify` may judge a `checkout:` outside the root of `repo:`, such as a worktree created beside it. |

In 0.7, if `trace.docs` is unset and `odd/tasks/` exists, each trace invocation warns once
and prints both the current and legacy names. Add `trace.docs: odd/tasks` to keep that directory
without the warning or aliases. Absolute paths, parent components and directories resolving
outside the repository are refused.

The `land.*` lines are read at indent 0. A threshold outside 0-100, an unknown transport or an
`allow_outside` that is neither word is a usage error, exit 2, on the call that reads it — never a silent fallback to the
default.

`MEDHA_VAULTS`, a `:`-separated list of paths (`;` on Windows), adds to that allow-list without a config edit: a `mktemp -d` vault for a test, or a second checkout that passes `--vault` its own. It never changes which vault is the default.

## Declared drivers

```markdown
drivers:
  hermes:
    command: "/opt/my tools/drive" --task {slug} --dir {worktree} --input {brief} --model {model}
    quota: rate limit|429|usage limit
```

Indent each label by two spaces and its fields by four. Use each label once: `claude-code`,
`codex`, `hermes`, `opencode`, `cursor`, `human` or `unknown`. Each needs one `command`.
Optional `quota` lists one to eight literal substrings separated by `|`, each 1–80 characters
after trimming spaces. Control characters are forbidden. After a nonzero driver exit, `medha run` checks
the last 64 KiB of that launch's combined stdout and stderr, ignoring case. A match
[pauses the run](loop.md#driver-quota) without spending a task attempt. Without a list
or a match, normal exit handling applies. Choose distinctive terms: even a quoted example counts.
With quota detection enabled, Medha holds output until the command ends, then discards it on a hit
or appends it to the task log otherwise. For an ad hoc command, supply the same list with
`--quota 'rate limit|429|usage limit'` before `--`.

`medha harness list` shows label, command and quota separated by tabs.
Keep credentials outside the template and quota list. Medha refuses `Bearer`, `--api-key` and
`token=` in commands. Only declare trusted executables.

`medha status --agents` lists each project's declared and observed driver labels, never
the executable. Labels without journals are idle; an unlabeled run is unknown. Each unfinished
run and the last completion per label have one row per task. The journal supplies the latest
phase, recorded task spend and evidence path. Age is minutes since start or completion.
Paused workers stay visible even if the runner has exited; other unfinished runs with a dead
runner show as interrupted. A PID is not proof of identity.

Outcome, stop reason and whether an attempt needed a person come from the matching digest,
not live PR state. Missing evidence is unknown, not zero. Use `--json` for the `agents` array.
This view neither writes files nor contacts the forge and cannot be combined with `--check`.

Write `command` on one line. Unquoted whitespace separates arguments. An unquoted `#`
at the start of a word begins a comment. Single quotes preserve every character inside.
In double quotes, backslash escapes only `"`, `\` and `$`; outside quotes it escapes only
a space. Other backslashes stay literal. Adjacent quoted and unquoted parts form one word;
`''` or `""` alone supplies an empty argument. An unclosed quote reports the config line.
Medha launches the program directly, without shell expansion, pipes or redirection.
After splitting, it replaces `{slug}` (task), `{worktree}` (checkout directory), `{brief}`
(brief file path) and `{model}` (required `--model` value when referenced) once per argument.
Other or unmatched braces are errors.

Print one JSON object per line on stdout or stderr, for example
`{"usage":{"input_tokens":120,"output_tokens":30}}`. At least one counter must be numeric.
`exec` adds those counters for each event, including `result.usage` and `message.usage`
(the maximum per string `message.id` for repeated messages). Top-level `usage` with
`"type":"result"` is a cumulative total: the larger of that maximum and the event sum wins.
Nested `{"type":"tool_use","id":"c1"}` objects count calls, once per string ID or each time
without one. Without token usage the Budget records unknown tokens and calls; `run` warns.

For a dollar budget, report the launch total as a non-negative JSON number, for example
`{"type":"result","total_cost_usd":1.23}` or `{"usage":{"cost_usd":1.23}}`. Either field works
on the event, `message`, `result`, or their `usage` objects. Repeated totals count once: the
largest wins, rounded to the nearest cent (half up). Medha never derives prices from tokens.
Negative, nonfinite or overflowing costs count as over budget, not as missing reports.

## Vault layout

```
<vault>/medha/<slug>/
  project.md          the project note, with all tasks
  logs/YYYY-MM.md     append-only events and archived tasks, created on first write
```

Project frontmatter: `title`, `project` (slug), `status` (`active|paused|done|archived`), optional `repo` (the absolute path of the code repository, as in [protocol.md](protocol.md); the skills match it against `git rev-parse --show-toplevel`, so a path is the form that always matches. The binary also reads a URL or `owner/name`, whose last segment it looks up under `$MEDHA_REPOS`, default `~/projects`), `tags`. Only `active` projects appear in `/medha-daily` and `/medha-status`. The task line, blocks and rules are specified in [protocol.md](protocol.md); validate with `medha lint <project.md>`.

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

## Checking installed skills

`medha skills check [--dir <DIR>]...` compares the nine skills in each directory (default
`~/.claude/skills` and `~/.hermes/skills`) with the ones compiled into the binary and writes nothing.
It prints one line per problem and exits 6 when there is any, 0 otherwise:

| Line | Meaning |
|---|---|
| `missing <path>` | the skill's `SKILL.md` is not there |
| `stale <path>` | the file differs from the embedded copy |
| `legacy-script <path>` | a file in the skill folder names `medha-*.sh`, `mdn-*.sh` or `~/.config/medha/scripts` |
| `no-medha-on-path` | no `medha` executable is on `PATH` |

Fix a report by running `medha init --skills <DIR>` again.

## Model hints

The skills carry no `model:` hint: each harness runs them on the model the session already uses.
They used to say `model: low` or `model: medium`: those words are effort levels, not model names,
and no harness was found to read them as intended, so the hint is gone rather than kept unverified.

## The harness in the Run line

`medha start --harness <type>[:<model>]` writes `harness <type>:<model>` into the `**Run:**` line,
verbatim, with `<type>` one of `claude-code`, `codex`, `hermes`, `opencode`, `cursor`, `human`; a
flag the list does not know is a usage error and nothing is written. Without it the line keeps the
detected `harness:<type>`. `medha lint` accepts both forms and rejects a `<type>` outside the list,
and `medha bench report` groups trials by the spec, so the model is part of the variant.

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
