# The layout

One root, inside the vault, owned by Medha. Everything Medha reads or writes lives under it, so
the answer to "where does this go?" is always the same and never depends on how somebody names
their private folder.

## Why a root and not `private/`

`private/` is a convention of *this* vault. A stranger's vault may keep unpublished material in
`private/`, in `wiki/`, in `99-inbox/`, or publish everything and keep nothing private at all.
A tool that hardcodes `private/` works for one person and fails quietly for everyone else.

So Medha asks for the vault once (`vault:` in `~/.config/medha/config.md`) and then owns exactly
one folder inside it:

```text
<vault>/
└── medha/                        ← the root. Relative, configurable by moving the vault.
    ├── <project>/project.md      the board: one file per project (protocol §2)
    ├── <project>/logs/           receipts by date (protocol §8)
    ├── <project>/notes/          knowledge by subject (protocol §9)
    ├── sessions/<harness>/       transcripts, written by `medha harvest`
    │   ├── claude-code/*.md
    │   ├── hermes/*.md
    │   └── index.md              one per harness, rewritten on every import
    ├── journal/                  the curated note: asked / done / open, one per session
    └── inbox/                    proposals waiting for a person (distill output)
```

Nothing outside `medha/` is written by Medha. Ever. That is the whole promise, and it is what
makes the tool safe to point at a vault that also holds things it must not touch.

## The four folders, and what each one is for

| Folder | Written by | Contents | Editable by hand |
|---|---|---|---|
| `<project>/` | `medha add/start/done`, or a person | the board and its task lines | yes — it is plain Markdown |
| `sessions/<harness>/` | `medha harvest` only | one transcript per session, complete and automatic | no; regenerated, treated as an archive |
| `journal/` | a person or an agent, after the session | what was asked, what was done, what is open | yes — this is the note you keep |
| `inbox/` | the distill pass | proposals with `source:` and `proposes:` | yes — accepting one moves it out |

The split between `sessions/` and `journal/` is the important one. An archive of every turn is
not knowledge; a summary that cannot be traced to a turn is not evidence. They live together so
the link between them is a relative path, never a lookup.

## Reserved names

`sessions`, `journal`, `inbox`, `templates`, `logs`, `notes` are not valid project slugs. A
project called `sessions` would collide with the folder above it; `medha layout` treats that as
an error, not a warning.

## Privacy is a property of the root's location

Medha cannot know whether your vault is published. What it can do is refuse to be the reason a
transcript ends up on a website:

- `medha layout` checks whether the root is ignored by git when the vault lives in a repository,
  and reports `error root-published` when it is not.
- The same check belongs in whatever your static site generator uses to exclude folders. In this
  vault `medha/` is in `.gitignore` and in Quartz's `ignorePatterns`, which is why the transcripts
  can live there.

If your vault publishes everything, put the root somewhere the site does not read
(`<vault>/private/medha/` works because the *vault* is the anchor, not the name) — the layout
inside is unchanged.

## Portability, in one table

| What you have | Command | Needs |
|---|---|---|
| a vault and nothing else | `medha init`, `medha add`, `medha done` | Python 3.10+, no service |
| several agents leaving transcripts | `medha harvest import --write` | the same, plus read access to their stores |
| a vault already organised differently | `medha layout` | nothing: it reports, it never moves |
| a static site | put `medha/` in the ignore list | the check above |

## What `medha layout` reports, and what it will not do

It prints one line per deviation, with the fix named, and exits non-zero only on errors:

| Code | Level | Meaning |
|---|---|---|
| `root-missing` | warn | no `medha/` yet: run `medha init` |
| `boards-outside-root` | warn | a `project.md` elsewhere that looks like a board — two registries |
| `legacy-project-records` | info | older `project_id:` documents; they are not boards and stay put |
| `transcript-outside-sessions` | error | a transcript somewhere else: one home or none |
| `journal-outside-root` | warn | a curated session note away from its transcripts |
| `harness-without-index` | warn | a `sessions/<harness>/` folder with no `index.md` |
| `folder-without-board` | warn | notes under the root that no board owns |
| `reserved-name` | error | a project slug that collides with a folder |
| `root-published` | error | git does not ignore the root |

**It never moves a file.** Moving someone's notes is a decision with a diff, a backup and a
moment of their attention; a checker that also moves things is a migration tool wearing a
checker's clothes.

## Version

Layout **v1**, 2026-12-07. Additive changes keep the version: a new folder under the root is v1
as long as nothing existing moves. Anything that relocates a path the protocol already names is
v2, with a migration note in `CHANGELOG.md`.
