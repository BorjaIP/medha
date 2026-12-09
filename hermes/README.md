<img src="../docs/images/hero-blue.jpg" width="100%" alt="A girl with cables running from her neck into a concrete wall, in the blue of Hermes.">

# Medha for Hermes

The agent's side of the [Medha](../README.md) ledger: seven tools over the same
`<vault>/medha/<project>/project.md` notes the board reads, in plain Markdown.

| Tool | What it does |
|---|---|
| `medha_list` | Tasks with project, slug, status, priority and title; filter by `project`, `status` or `repo` (an `owner/name`, or a path to your checkout). |
| `medha_ready` | The tasks an agent may start now: backlog, agent owned, every `blocked_by` settled, in priority order. |
| `medha_add` | Appends an `owner::agent status::backlog` task; the slug defaults to a kebab-case form of the title. |
| `medha_start` | Moves a task to `in-progress` and stamps its `**Run:**` block before any work starts. Refuses an agent task while the project has `review_wip_cap` tasks in review (5 by default). |
| `medha_done` | Flips the checkbox, sets `status::done` and writes the `**Trace:**` receipt. |
| `medha_status` | Health: tasks per status, projects without `notes/`, logs idle over 31 days. |
| `medha_review` | The review queue with verdict, evidence, class (`merged`, `reversible`, `inspect`) and `stale`. `action=accept` closes the given `slugs`, `accept_merged` closes what is already on `origin/main` (a plan unless `yes`), `back` returns one slug to `in-progress` with a `reason`. No `**Trace:**`, a stale verdict or a failed one is refused unless `force`. |

`vault:` comes from `~/.config/medha/config.md`. Any call may pass `vault=<path>`, but only
that vault or one listed under `vaults:` in the same file: anything else is refused, so a tool
the model drives cannot be pointed at an arbitrary folder. One session can read two vaults
without rewriting the config under the other one's feet and the write lock follows the vault
that was used.

The lock is one `mkdir` directory per vault, named after the `cksum` of the vault path,
under `${XDG_STATE_HOME:-$HOME/.local/state}/medha/locks/` (`MEDHA_LOCK_DIR` overrides
it) — outside the vault on purpose, because the vault gets replicated between machines.

No network, no database, no telemetry, standard library only: the vault is the store.

## Installing it, and what each install gives you

There are two paths and they do not install the same thing:

| Path | Gives you | Missing |
|---|---|---|
| `hermes plugins install medha` | the seven tools above, over any vault the config allows | `/medha-init`, `/medha-run`, trace collection, `/medha-archive`, `/medha-daily` — the plugin registers tools, not skills |
| `bash install.sh --tool hermes` | the nine `medha-*` skills in `~/.hermes/skills/`, the scripts in `~/.config/medha/scripts/` and the project template | the typed tools, which only the plugin provides |

Both write to the same `<vault>/medha/<project>/project.md`, so installing both is the full loop:
the skills carry the workflow and the tools give an agent that has no skills a typed way in.

Either path needs `~/.config/medha/config.md` with a `vault:` line; `board.py` refuses to guess.
`/medha-init` writes it, and it is also the only thing that creates a project folder.

Install, the skills and the full loop: [`../README.md`](../README.md) and
[`../docs/harnesses.md`](../docs/harnesses.md).
