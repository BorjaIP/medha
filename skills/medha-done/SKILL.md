---
name: medha-done
model: low
description: >
  Medha review-closing skill. The human accepts a task that is in review, marking it
  done with an optional review note, or sends it back to in-progress with a reason. Use
  when the user says "mark as done", "accept this task", "close the task", "I reviewed
  it", "reopen the task", or runs `/medha-done`.
---

## Invocation

```
/medha-done <slug> [project:<slug>] [note:"review comment"]
/medha-done <slug> [project:<slug>] reopen:"reason"
```

The format and the state machine are defined in `docs/protocol.md`. Primitives used: READ, GREP, INSERT, and the scripts.

## Rules

- This is the human's decision. Run it only when the user asks for it; never close a task on your own initiative.
- Never invent verification. Write only the comment the user gave. Do not claim that tests passed or that the work was checked.
- Never modify `**Run:**` or `**Trace:**` and never edit the status by hand: the scripts do.
- All text written to the vault is in English.

## Init guard

Before the steps below, check that Medha is initialized:

1. The config file `${XDG_CONFIG_HOME:-$HOME/.config}/medha/config.md` exists and has a `vault:` value.
2. The project resolves (the `project:` argument; otherwise the project whose `repo:` frontmatter matches the current git toplevel; otherwise the kebab-case basename of the git toplevel) and `<vault>/medha/<project>/project.md` exists.

If anything is missing, say in one line "Medha is not initialized for this project; running /medha-init first", run the `/medha-init` steps inline in auto mode (no questions except the vault path when the config is missing), then continue the original command without making the user retype it.

Cross-project commands (`/medha-daily`, `/medha-status`) only require the config and at least one project. If there is none, apply this guard to the current repository; if the current directory is not a repository, say there is nothing to show and stop.

## Steps

1. READ `${XDG_CONFIG_HOME:-$HOME/.config}/medha/config.md`; take `vault:`. (The init guard guarantees it exists.)
2. Resolve the project: the `project:` argument; otherwise the project whose `repo:` matches the current git toplevel; otherwise ask once. READ `<vault>/medha/<project>/project.md` and verify `project:` in the frontmatter.
3. GREP `slug::<slug>` among the task lines. If not found, report it and stop. Read the task's status, owner and blocks.

### Close (default)

Closing is `medha-review.sh --accept`; this skill does not edit the task line. The script is the
one writer of `done`: it holds the vault lock, ticks the box, links the lesson and writes the log
line, and it refuses what must not be closed. Find it as the Scripts section of `/medha-run` says.

4. Ask the user for the lesson if they gave none: one line, what they would want to know next time,
   not a restatement of the title. Closing needs one.
5. Run `medha-review.sh --accept <project> <slug> --lesson "<lesson>"`. Add `--force` only when the
   user says to close a stale or failed verdict anyway. The refusals are the script's:
   - exit 3, no such task: report it and stop.
   - exit 4, not in review: report the status and stop. `backlog` and `in-progress` agent tasks are
     executed with `/medha-run`; a task of `owner::me` is the exception and closes from any open status.
   - exit 5, no `**Trace:**`: the run is incomplete; suggest `/medha-run task:<slug>`.
   - exit 6, the verdict is stale or failed: say so and let the user choose `--force` or a new
     `medha-verify.sh`.
   - exit 9, no usable lesson: ask again.
6. If the user gave a comment, INSERT `  **Note:** <comment>` as the last block of the task (after Trace).
   This is the only line this skill writes, and only after the script succeeded.

   **Text safety.** Before writing any title, description, acceptance, note or reason into a vault note or log, wrap every tag-like placeholder such as `<branch-name>`, `<name>` or `</x>` in backticks, unless it is already inside backticks. Obsidian reads a bare `<word>` as an unclosed HTML tag and stops rendering everything below it. Plain text like `a < b` needs no change. `medha-log.sh` applies this rule to log text by itself; `medha-lint.sh` reports any that slipped through.

### Reopen (`reopen:"reason"`)

4. Run `medha-review.sh --back <project> <slug> "<reason>"`. It moves the task from `review` to
   `in-progress`, keeps `**Run:**` and `**Trace:**`, writes the `**Rejected:**` line so the next
   attempt does not propose the same idea, and logs `reopened`. Exit 4: the task is not in review;
   report its state and stop.

### Finish

8. READ the note back and confirm the task line, checkbox and note. Run `scripts/medha-lint.sh <project.md>` (look in the plugin's `scripts/` first (`${CLAUDE_PLUGIN_ROOT:-$PLUGIN_ROOT}/scripts`, empty outside a plugin), then `~/.config/medha/scripts/`, then the repository's `scripts/`; if not found, say the check was skipped) and fix any diagnostic that points at this task.
9. The script already logged `done` or `reopened` with `medha-log.sh event` under the same lock; do not log it again. A log that cannot be written must never fail or block the command: the script prints one warning and carries on.
10. Reply in one or two lines: slug, new status and for a reopen the command to resume it: `/medha-run task:<slug>`.

## Edge cases

| Case | Handling |
|---|---|
| Slug not found | Report it; do not guess a similar slug. |
| Agent task in review without Trace | The script refuses (exit 5); the run did not finish. |
| `owner::me` task without Run or Trace | Allowed to close; the protocol does not require them. |
| Several `**Note:**` lines | Append another; never overwrite an earlier one. |
