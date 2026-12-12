# The GitHub side

A pull request goes from open to a closed task with nobody in the middle. GitHub hosts the merge,
the binary closes the ledger and the only settings involved live on the repository, not on a machine.
This page is the whole wiring: what to switch on, what to check and what to run when something is
stuck.

Nothing here needs a timer, a cron, a webhook server or a daemon. If you are about to schedule
something that watches pull requests, you are on the wrong path: read section 1 again.

## 1. Let GitHub merge on green

Auto-merge is the watcher. It is a repository setting and it is off by default, which is why green
pull requests can sit for hours with no process to blame.

```sh
gh api repos/<owner>/<repo> -q .allow_auto_merge          # false means nothing can arm
gh api -X PATCH repos/<owner>/<repo> \
  -F allow_auto_merge=true -F delete_branch_on_merge=true
```

With it on, arming takes one call and there is nothing else to keep alive:

```sh
gh pr merge <n> --auto --squash --delete-branch
```

GitHub holds the pull request and merges it the instant the required checks pass. `medha pr` does this
for you and skips it for `--draft`.

## 2. Make the checks required

Required contexts are a property of the branch, not of the repository files. Read them before writing,
then append. A `PUT` on the whole protection object silently drops whatever you do not send.

```sh
gh api repos/<owner>/<repo>/branches/main/protection \
  -q '{contexts: .required_status_checks.contexts, strict: .required_status_checks.strict}'

gh api -X PATCH repos/<owner>/<repo>/branches/main/protection/required_status_checks \
  -F strict=true \
  -f "contexts[]=suite" -f "contexts[]=template" -f "contexts[]=pr_agent" \
  -f "contexts[]=rust" -f "contexts[]=lint" -f "contexts[]=PR Agent - Review"
```

The working set is `suite`, `template`, `pr_agent`, `rust`, `lint`, `PR Agent - Review`. Keep
`strict: true`: the branch must be up to date, which is what stops two half-tested pull requests from
landing on each other. `docs/ci.md` says what each of the six runs and what its red looks like.

## 3. Make sure the reviewer actually runs

A required check that does not run counts as passing, and the three verdicts conclude differently:
`no_concerns_found` publishes `success`, `needs_review` publishes `neutral`, `changes_required`
publishes `failure`. Branch protection counts `success`, `skipped` and `neutral` as satisfied, so a
reviewer asking for eyes does not block a merge — only `changes_required` does. `gh pr checks` prints
`skipping` for the `neutral` one, which is why the review comment is the place to read the verdict.

What does block with everything green is a required context that has not reported yet: #177 showed
`blocked` for a while with five green and the verdict `neutral` because the `pr_agent` job itself was
still running, and it merged unattended the moment that job finished. A `neutral` check and a missing
one look alike in `gh pr checks`; the difference is whether the upgrade row says `pass` or `pending`.

Because the verdict is only `no_concerns_found` when CI on the reviewed head has finished, the
`pr-agent` job waits for the other checks before it invokes the reviewer. Without that wait every
review runs against a pending head and the best it can say is `needs_review`.

One setting turns that into a trap. A pull request over the size cap fails a deterministic check
("Changed lines within cap"), which floors the verdict at `needs_review`: `no_concerns_found` becomes
unreachable, and the check can never be green. The cap is **host-only** — PR-Agent drops
`max_changed_lines` from a repository settings file, so writing it in `.pr_agent.toml` does nothing
and the value falls back to the built-in 100 — so it lives in the workflow as
`PR_REVIEWER__MAX_CHANGED_LINES` (2500), which is the trusted layer. `tests/docs-truth-test.sh`
fails if the repository file grows the key back or the workflow loses it.

Check it on a real pull request:

```sh
gh pr checks <n>          # and read the review comment for the verdict behind the line
```

## 4. The lifecycle, in commands

| Step | Who | Command | What it proves |
|---|---|---|---|
| claim | agent | `medha start <slug>` | `status::in-progress` plus `**Run:** started <date> <time>` |
| finish | agent | `medha review <slug> --trace "PR #<n>"` | the task finished and names its pull request |
| arm | agent | `medha pr …` | the body follows the template, auto-merge armed |
| merge | GitHub | none | the required checks passed |
| close | whoever runs next | `medha queue <project> --accept-merged` | the merge commit is on `origin/main` |

The trace has to carry `PR #<n>`. A squash merge creates a new commit, so the branch head is never an
ancestor of `origin/main` and a trace that only holds the head sha can never be proved. `--accept-merged`
resolves `PR #<n>` to the merge commit and closes the task with the trace as its lesson.

Run the close step at the start of a dispatch, before new work is chosen. It is one command, it is
idempotent and it is the only thing that keeps the board honest after a merge.

## 5. Red is unfinished work

A pull request with a failing required check is not waiting in review, it is broken. Send it back with
the reason so the next run picks it up on the same branch:

```sh
medha queue <project> --back <slug> "PR Agent - Review: secrets-in-diff"
```

Fixing is an agent run with a budget (`start` refuses with exit 8 when the attempts are spent). A red
review is a verdict about the code, not a broken pipeline and it re-runs on every push, so expect two
to four rounds.

## 6. When it stalls

- **`BEHIND` with auto-merge armed.** With `strict: true`, auto-merge does not update the branch for
  you. Run `gh pr update-branch <n>` and it merges on the next green.
- **`CONFLICTING` after several merges.** The usual collision is `CHANGELOG.md`: every pull request
  adds a bullet at the top. Resolve it on the branch, keep both bullets.
- **The pull request merged and the task did not close.** Nothing ran the close step. Run
  `medha queue <project> --accept-merged --dry-run` and read what it classifies. If it says nothing is
  on main, the trace carries a sha that is not the merge commit, or no `PR #<n>`.
- **The reviewer says `skipping`.** The cap in section 3, or the workflow's own skip conditions
  (drafts, bot comments, path filters). A gate that never runs is not a gate.

## 7. What this repository deliberately does not do

- No systemd unit, no cron, no `launchd` job. A loop that only works on the machine where somebody
  installed it is not part of the framework.
- No webhook receiver. The merge is GitHub's job and the ledger closes on the next command that
  touches it.
- No cache file for the board. The panel reads the task, the `**Run:**` stamp and `PR #<n>`.
