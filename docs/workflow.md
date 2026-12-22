# Workflow

One task, from request to done. See the [README example](../README.md#intent-goal-acceptance-loop) and [protocol.md](protocol.md) for the ledger format.

<p align="center">
  <img src="images/medha-flow.svg" alt="How a Medha task flows" width="900" />
</p>


## 0. Track first, then work

Every agent session starts by asking the board, not by asking you: `/medha-track` reads the project,
matches what the agent is about to do against the open tasks, creates the task when it is missing
and starts it. Anything discovered on the way (a bug, a missing test, a doc that lies) becomes a task
in the same session, while the detail is still fresh.

That is the whole adoption rule: **if it is worth doing, it is worth being a line in the ledger.** Reading
a file to answer a question is not worth a task; a change, a decision or a follow-up is.

## 1. Initialize (once per project)

```
/medha-init name:my-app
```

The first run asks for the vault path and writes `~/.config/medha/config.md`. It then creates `<vault>/medha/my-app/project.md`, fills the one-line description from the repository (README, manifests, `CLAUDE.md`/`AGENTS.md`; it keeps a placeholder rather than invent one) and links the repository path in `repo:`. You can skip this step: any other command runs init automatically when needed.

## 2. Request

Either run immediately:

```
/medha-run "add rate limiting to the login endpoint"
```

or queue it and run later:

```
/medha-add "add rate limiting to the login endpoint" priority:high
/medha-run task:add-login-rate-limit      # or: /medha-run next
```

## 3. What `/medha-run` does

1. Runs `medha trace start` to snapshot the branch and base commit.
2. Writes the task to `project.md` as `in-progress` with a `**Run:**` block, before any work.
3. Gives the harness the outcome, intent, constraints and acceptance criteria. The harness chooses how to do the work.
4. Runs `medha trace finish` to collect the end time, commits, diff stats, any configured document changes and, with `--pr`, the pull request.
5. Uses `medha review` to record the `**Trace:**` and set `review` once the [review gate](protocol.md#the-gate-in-progress-to-review) passes.

If the session is interrupted, the task stays `in-progress`; `/medha-run task:<slug>` resumes it and keeps the original start and base. If an unanswered question blocks the work, the task becomes `blocked` with a note.

## 4. Review and close

```
/medha-daily                          # lists tasks in review, yours and blocked
/medha-done add-login-rate-limit      # accept, optionally note:"looks good"
/medha-done add-login-rate-limit reopen:"also cover the API route"
```

`review` is your look at the result, not a verification. `/medha-done` only records your decision.

When the repository merges the pull request itself, reading the diff is not the step: the
required checks are the judge and `medha queue --accept-merged` closes the task. That path is
`docs/github.md`.

## 5. Housekeeping

```
/medha-status      # counts by status and owner; flags interrupted runs; hints when to archive
/medha-archive     # move done tasks to archived.md and log the move
```

## Requirements recap

`/medha-run` needs git, the Medha CLI and a [harness](harnesses.md) that can follow the skill. Document links use Windows paths when `wslpath` can translate them.
