---
name: medha-note
model: low
description: >
  Medha note skill: creates or completes one durable note under
  `<vault>/medha/<project>/notes/<topic>.md` from what the session established, and links it
  from the project. Use when the user says "write this down", "save this decision", "note
  this", "apunta esto", or runs `/medha-note <topic>`; also right after a run that decided
  something lasting.
---

## Invocation

```
/medha-note <topic> [project:<slug>] [from:<source>]
```

`<topic>` is the subject, in kebab-case if the user gave a title: `mobile-auth-flow`,
`lock-namespacing`. One note per subject, edited in place — never a second file for the same
subject and never a dated copy.

| Argument | Default |
|---|---|
| `project` | The project whose `repo:` matches the current git toplevel; otherwise ask once. |
| `from` | The conversation, plus the files the session touched. |

The format of the project note and its blocks is defined in `docs/protocol.md`. Primitives used below: READ, GREP, EDIT, INSERT, WRITE.

## Rules

- A note is knowledge by subject; a log line is a receipt by date. If what you have is "what happened", it belongs in `medha-log.sh`, not here.
- One subject, one file. GREP `notes/` for an existing note on the same subject first: if it exists, append a section instead of creating a sibling.
- Facts only, in English, with the reason kept: "we chose X because Y", not "X is the standard".
- Never write secrets, tokens or credentials into a note. A note is a vault file, and the vault is replicated.
- Never set `status::done`. Only the human does that.
- All text written to the vault is in English.

## Init guard

Before the steps below, check that Medha is initialized:

1. The config file `${XDG_CONFIG_HOME:-$HOME/.config}/medha/config.md` exists and has a `vault:` value.
2. The project resolves (the `project:` argument; otherwise the project whose `repo:` frontmatter matches the current git toplevel; otherwise the kebab-case basename of the git toplevel) and `<vault>/medha/<project>/project.md` exists.

If anything is missing, say in one line "Medha is not initialized for this project; running /medha-init first", run the `/medha-init` steps inline in auto mode (no questions except the vault path when the config is missing), then continue the original command without making the user retype it.

Cross-project commands (`/medha-daily`, `/medha-status`) only require the config and at least one project. If there is none, apply this guard to the current repository; if the current directory is not a repository, say there is nothing to show and stop.

## Steps

1. READ the project note; take `vault:` from the config, `<project>` as above.
2. `ls <vault>/medha/<project>/notes/ 2>/dev/null` and GREP the topic across those files. If a note already covers the subject, open it and go to step 4.
3. Create the note with the frontmatter this vault uses (`title`, `created`, `aliases`, `tags`) and one `##` heading per idea, not one heading per paragraph.
4. Write the content: the decision or fact, the reason, and the file or command that proves it. Cite `path:line` for anything read from the repository. If the note already had a section on this, extend it instead of repeating it.
5. Link it from the project note, once, in the place the protocol keeps references. If the project note has no such place, add the link under the task that produced it.
6. READ the note back. Run `medha-lint.sh <project.md>` and fix any diagnostic before continuing.
7. Log: `medha-log.sh event <vault>/medha/<project> note <topic> "<one line>"`. Logging must never fail or block: if the script is missing, print a one-line warning and continue.

**Text safety.** Before writing any title, description or note text into a vault note or log, wrap every tag-like placeholder such as `<branch-name>` or `</x>` in backticks, unless it is already inside backticks. Obsidian reads a bare `<word>` as an unclosed HTML tag and stops rendering everything below it. Plain text like `a < b` needs no change. `medha-log.sh` applies this rule to log text by itself; `medha-lint.sh` reports any that slipped through.

## Report

One line: the note path, and whether it was created or extended.
