---
name: medha-done
description: >
  Medha review-closing skill. The human accepts a task that is in review, marking it
  done with an optional review note, or sends it back to in-progress with a reason. Use
  when the user says "mark as done", "accept this task", "close the task", "I reviewed
  it", "reopen the task", or runs `/medha-done`.
---

## Invocation

```
/medha-done <slug> [project:<slug>] [note:"review comment"] [lesson:"one line worth keeping"]
/medha-done <slug> [project:<slug>] reopen:"reason"
```

The format and the state machine are defined in `docs/protocol.md`. Primitives used: READ, GREP, EDIT, INSERT.

## Rules

- This is the human's decision. Run it only when the user asks for it; never close a task on your own initiative.
- Never invent verification. Write only the comment the user gave. Do not claim that tests passed or that the work was checked.
- Never modify `**Run:**` or `**Trace:**` by hand: a reopen leaves both untouched, and `medha done` appends the lesson link to Trace itself.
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
   When the task carries `**Question:**` lines, quote each answer next to the Acceptance item it bears on before closing: those answers are what the work was promised against.

### Close (default)

4. Run:

```
medha done <project.md> <slug> --lesson "<what you would want to know next time>" [--note "<the user's comment>"]
```

It validates the transition (an agent task must be in `review`; a person's may be `review`, `backlog` or `in-progress`; an already `done` task is reported, not an error), refuses an agent task with no `**Trace:**` (exit 5), writes the lesson to `notes/lessons.md`, flips the checkbox and `status::done`, appends the `**Note:**` when one is given, and logs `done` itself. Logging must never fail or block the close: a log line that does not land is a warning on stderr and the task is done.

   - `--lesson` is required for `owner::agent` (exit 9): the one line worth keeping next time, never a restatement of the title, never blank. Optional for `owner::me`. When the person closes an agent task, take it from the run's `**Note:**` or the decision in its Trace; if the run left neither, ask once — never invent one.
   - A `failed`, `budget-stop`, `aborted` or stale verdict is refused (exit 6). `--force` is the person's call, not the agent's.
   - **Quoting.** Each `<placeholder>` is one shell argument: single-quote the value and close the quote as `'\''` when the text itself carries a single quote, so a `"`, a backtick or `$(...)` in the lesson or in the person's comment can neither break the command nor execute. Never build the line by concatenating unquoted text.
   - **Text safety.** `medha done` wraps every tag-like placeholder such as `<branch-name>` in backticks itself and refuses text that names a credential; the rule still governs anything this skill writes into the note by hand.

### Reopen (`reopen:"reason"`)

4. Run:

```
medha done <project.md> <slug> --reopen "<reason>"
```

It requires `owner::agent status::review` (otherwise exit 4), keeps `[ ]`, `**Run:**` and `**Trace:**` untouched so a later `/medha-run task:<slug>` resumes with the original `started` and `base`, sets `status::in-progress`, appends `**Note:** Reopened: <reason>` and logs `reopened` itself. `--reopen` cannot be combined with `--note`, `--lesson`, `--trace`, `--run` or `--force`.

### Finish

5. Reply in one or two lines: slug, new status and for a reopen the command to resume it: `/medha-run task:<slug>`. The verb prints `<slug>: done` or `<slug>: in-progress (reopened)`.

### Closing a batch that merged

After a merge wave the board and GitHub disagree until the close step runs: auto-merge closes the pull request and touches no note. Run `medha queue <project> --accept-merged` first **without `--yes`**: it lists every task in review whose PR or sha is already on `origin/main`, with the sha that proves it, and prints `nothing written; run again with --yes to close them`. That list is the review a person would otherwise do by hand, so quote it before writing. Re-run with `--yes` to close them all. A receipt sha that a rebase erased is still proved through the `**Trace:**` PR, so a merged row closes even when its old sha is no longer an ancestor of `main`.

Before promising that a board is clean, audit it read-only: `medha lint --receipts --project <project>` prints one line per receipt, run or approval that no longer says what happened, each with the command that resolves it, and exits 1 when it finds any. `--annotate` appends an `audit <date>` Note to the rows whose receipt is not their own. It takes the project **slug**, not the path to `project.md` — a path is refused as `project must be kebab-case`.

## Edge cases

| Case | Handling |
|---|---|
| Slug not found | Report it; do not guess a similar slug. |
| Agent task in review without Trace | Refuse; the run did not finish. |
| `owner::me` task without Run or Trace | Allowed to close; the protocol does not require them. |
| Several `**Note:**` lines | Append another; never overwrite an earlier one. |
| Task `blocked` or in `review` whose PR merged | Close it with the merge as the proof: `medha done <slug> --project <p> --merged <N> --lesson "<the line worth keeping>"`. It needs no receipt, writes `receipt none` into the Trace and still requires a real `--lesson` — derive it from the Trace or the Note, never invent one for work somebody else did. It refuses unless the row's `**Run:**`, `**Trace:**` or `**Note:**` already names that PR as `PR <n>`, `#<n>` or a `/pull/<n>` link, and `gh` cannot prove the merge. |
| A project with no acceptance command | `medha acceptance <project> --propose` detects the command from the repository (the CI job's `run:` block, else `cargo test --locked`, `npm test`, a `Makefile` target) and writes it as a proposal nothing runs; `--approve` then records that a person typed `y`, with a hash that ties the command to that answer, so editing the command afterwards makes `medha verify` refuse. Check the proposed command before answering: a CI job's `run:` block arrives whole, toolchain install and fixture setup included, and `--approve --command '<what a person types>'` is how it gets fixed. |
