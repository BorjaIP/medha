<img src="../docs/images/hero-blue.jpg" width="100%" alt="A girl with cables running from her neck into a concrete wall, in the blue of Hermes.">

# Medha for Hermes

Nine skills and no tools. Every skill is instructions, and every instruction that touches the
ledger runs the `medha` binary in a shell, exactly as the Claude Code and Codex skills do. The
Markdown format and its rules live in [`../docs/protocol.md`](../docs/protocol.md).

## What ships

`plugin.json` is the manifest: `name`, `version`, `description` and nothing that describes
behaviour, because the Agent Plugins v1 schema has no field for skills. The nine skills ship as
directories under `skills/`, each with its `SKILL.md`, and a Hermes that reads the package
discovers them there — the schema ignores a `skills` key in the manifest, which is how an earlier
package of this one installed with nothing in it. The nine are `medha-add`, `medha-archive`,
`medha-daily`, `medha-done`, `medha-init`, `medha-note`, `medha-run`, `medha-status` and
`medha-track`, and they are byte-identical to the top-level `skills/` the other harnesses get:
`tests/skills-test.sh` fails when the two trees differ.

There is no Python in this directory, no import of a `medha` module and no MCP server. The
previous version registered seven tools from `__init__.py` and `board.py`; a second
implementation of the ledger that lagged the binary on every verb. Those files are gone, and
the binary is the only writer.

## The binary does the writing

`medha` must be on `PATH`; the plugin ships instructions, not the CLI. Install it from a
release or build it from a clone with `cargo build --release`. If the command is missing, a
skill stops, prints the install line and never edits `project.md` by hand.

`vault:` comes from `~/.config/medha/config.md` and every command takes `--vault <path>` to
name another one. The binary takes the vault lock itself. No network, no database, no
telemetry: the vault is the store.

## Where each old tool lives now

| Old tool | What it did | The command that does it |
|---|---|---|
| `medha_list` | tasks with project, slug, status, priority and title; by `project`, `status` or `repo` | `medha list --project <slug> --status <status> --repo <owner/name>` |
| `medha_ready` | the backlog tasks nothing blocks, owned by an agent | `medha ready --project <slug>` |
| `medha_add` | an `owner::agent status::backlog` task, slug from the title | `medha add "<title>" --project <slug> [--slug <kebab>] [--priority <p>] [--type <t>] [--description <text>] [--acceptance <text>]` |
| `medha_start` | `in-progress` with its `**Run:**` before the first write | `medha start <slug> --project <slug> --run "<body>"` |
| `medha_done` | checkbox, `status::done`, the `**Trace:**` receipt | `medha done <slug> --project <slug> --trace "<evidence>" [--run <text>]` |
| `medha_status` | tasks per status, projects without `notes/`, stale logs | `medha status` |
| `medha_review` `action=list` | the review queue with class (`merged`, `reversible`, `inspect`) and `stale` | `medha queue <project>` |
| `medha_review` `action=accept` | close the named slugs, refusing no `**Trace:**` or a bad verdict | `medha queue <project> --accept <slug>... --lesson "<one line>"` |
| `medha_review` `action=accept_merged` | close what is already on `origin/main`; a plan unless confirmed | `medha queue <project> --accept-merged [--yes]` |
| `medha_review` `action=back` | one slug back to `in-progress` with a reason | `medha queue <project> --back <slug> "<reason>"` |

The rest of the loop the skills drive: `medha trace start <repo>` and `medha trace finish`, the
`**Trace:**` receipt; `medha review <slug> --trace "<evidence>"`, the move to `review`;
`medha log event <project-dir> <event>`, the monthly log; `medha archive <project>`, the done
tasks into it; plus `medha init`, `medha index`, `medha lint`, `medha daily` and
`medha verify`. Free text is one shell argument, single-quoted, because a title is the person's
words and not a fragment of the command.

## Install

```
hermes plugins install medha
```

From a clone, `hermes plugins validate ./hermes` checks the package before a harness loads it.
For a Hermes that has no plugin install, `medha init --skills ~/.hermes/skills` writes the nine
`SKILL.md` files and nothing else from this directory.

## What this plugin cannot do

It cannot register a tool, a hook or a slash command: a portable package carries skills and MCP
servers, and Medha ships no server. It cannot set `status::done` for you: `/medha-done` is the
step where a person accepts the receipt, and `medha done` refuses an agent task with no trace
and no lesson. Skill behaviour depends on the model that follows it, so the structure is
checked by `tests/skills-test.sh` and the manifest by `tests/plugin-manifest-test.sh`, not by
hoping.

Install, the skills and the full loop: [`../README.md`](../README.md).
