# Skills

Every skill except `/medha-init` first checks that Medha is initialized (config with a vault, project resolved, `project.md` exists); if not, they say so, run init in auto mode (asking only for the vault path when the config is missing) and then continue. The project is the `project:` argument, otherwise the one whose `repo:` matches the current git repository.

Skills are instructions for a model: they are structurally tested (`tests/skills-test.sh`) but their behavior depends on the model that follows them. Notes written to the vault are in English. File format: [protocol.md](protocol.md).

## What makes a skill load

The `description` in a skill's frontmatter is not a summary: it is the trigger. An agent decides
whether to load the skill from that line alone, before it has read anything else in the file, so a
description that describes the skill instead of the moment to use it is a skill nobody loads.

Write the trigger in words a person would say when asking for the work:

```yaml
description: >
  Medha task creation skill. Use when the user says "add a task", "queue this for later",
  or runs /medha-add.
```

`medha lint` warns, per file, when a `SKILL.md` description carries neither `Use when ...` nor a
quoted phrase:

```
skills/medha-add/SKILL.md:4: warning: description has no trigger: say "Use when the user says \"...\""
```

It is a warning and never an error: a repository written before the rule must not go red the day
it lands. Run `medha lint skills/*/SKILL.md` to see where you stand.

## /medha-init

```
/medha-init [name:<slug>] [title:"..."] [description:"..."] [repo:<path>]
```

Creates `<vault>/medha/<slug>/project.md` from the template, plus an empty `notes/` folder for the project's durable notes and the config on first run. The one-line description comes from the `description` argument or is derived from the repository (README, manifests, `CLAUDE.md`/`AGENTS.md`); if the evidence is insufficient it keeps a `TODO` placeholder and says why. Re-running only fills a placeholder description and changes nothing else.

## /medha-add

```
/medha-add "<title or description>" [project:<slug>] [owner:me|agent] [type:...] [priority:...] [acceptance:"..."]
/medha-add "Update the deploy docs" priority:low
```

Records a `backlog` task and nothing else. Defaults: `owner::agent`, `priority::medium`, type inferred. Generates a unique kebab-case slug.

## /medha-run

```
/medha-run "<description>" [project:<slug>] [priority:...] [type:...]
/medha-run task:<slug>
/medha-run next
```

The single trigger of the flow. Writes the task as `in-progress` with a `**Run:**` block first, runs the work through ODD in the main thread (slug as the ODD feature name, `delivery` from the config), then fills the Run end and the `**Trace:**` block from git and `gh` via `medha trace` and sets `review`. `task:<slug>` starts a backlog task or resumes an interrupted `in-progress` one (keeping the original start and base); `next` takes the first agent task in `backlog`. It never sets `done`, never toggles receipt-driven development and does not push. Needs git and, for the work itself, Claude Code with gentle-ai ODD.

### Durable notes after a run

A run that decided something lasting (a format, a rejected approach, a name, a constraint) appends a dated block to a note in the project's `notes/`: it creates the file if the topic is new and appends if a note on that topic already exists. The note gets a `[[wikilink]]` from the project note's notes list; when there is no such list, the link goes on the task's `**Trace:**` line. A run that decided nothing writes nothing: an empty note is worse than no note because it makes the directory look maintained.

A durable note is not a log of the run (that is `**Run:**`), not a summary of the diff (that is `**Trace:**`) and not the lesson (that is one line in `notes/lessons.md`).

Example of a block appended to `notes/export-format.md`:

```markdown
## 2026-03-14: exports are CSV with a header row

- **Why:** the consumers are spreadsheets and shell scripts, both read CSV without extra tooling.
- **Rules out:** JSON export and headerless files, until a consumer needs nested data.
```

## /medha-done

```
/medha-done <slug> [note:"review comment"]
/medha-done <slug> reopen:"reason"
```

Your decision after reviewing. Moves a `review` task to `done` (agent tasks need a Trace block) and adds your note if given. `reopen` sends it back to `in-progress` with the reason, keeping Run and Trace so `/medha-run task:<slug>` resumes it.

## /medha-daily

```
/medha-daily
```

Read-only. Across active projects: tasks in `review`, your own `backlog`/`in-progress` tasks and `blocked` tasks, with the trace link of each review item and the command to act on it.

## /medha-note

```
/medha-note <topic> [project:<slug>] [from:<source>]
```

Writes durable knowledge by subject: one note under `notes/`, extended in place when the
subject already has one. A note answers "what do we know", a log line answers "what
happened" — if the material is an event, it is not a note.

| Argument | Meaning |
|---|---|
| `<topic>` | The subject, kebab-case: `mobile-auth-flow`. |
| `project` | Defaults to the project whose `repo:` matches the working directory. |
| `from` | Defaults to the conversation and the files the session touched. |

## /medha-status

```
/medha-status [project:<slug>]
```

Read-only. A table of counts by status and owner per active project plus totals. Flags `in-progress` tasks started more than 24 hours ago as possibly stale (interrupted session).

## /medha-track

```
/medha-track [<what you are about to do>] [project:<slug>]
```

Makes sure the work at hand is a task before it starts: `medha track` finds the task or creates it and starts it, and anything found on the way becomes a backlog line instead of a lost thought. With no argument it reads the board and says what the agent should be doing.

## /medha-archive

```
/medha-archive [project:<slug>]
```

For every `done` task runs `medha log archive`, which moves the block verbatim into the project's `logs/YYYY-MM.md` under a timestamped heading and removes it from `project.md` in one step. Problems (task missing, not done, already archived) are reported and that task is skipped. Nothing is deleted. Secrets are the one exception to verbatim: a credential-shaped token inside the block is written as `[redacted]`.

## Logs and digest

`/medha-add`, `/medha-run`, `/medha-done` and `/medha-init` append one-line lifecycle events through `medha log event`; a missing or failing verb only prints a warning. `/medha-daily` and `/medha-status` build their report from `medha index` output instead of reading whole notes and never read `logs/`; `/medha-status` suggests `/medha-archive` past about 20 done tasks.
