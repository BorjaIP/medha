# The GitHub side

GitHub merges the pull request. Medha checks the merge before closing the task in the ledger.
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

GitHub merges when the required checks pass. Standalone `medha pr` tries to arm auto-merge
unless you pass `--draft` or `--no-auto`. Check its output to see whether arming succeeded.

## 2. Make the checks required

Required contexts are a property of the branch, not of the repository files. Read them before writing,
then append. A `PUT` on the whole protection object silently drops whatever you do not send.

```sh
gh api repos/<owner>/<repo>/branches/main/protection \
  -q '{contexts: .required_status_checks.contexts, strict: .required_status_checks.strict}'

gh api -X PATCH repos/<owner>/<repo>/branches/main/protection/required_status_checks \
  -F strict=true \
  -f "contexts[]=suite" -f "contexts[]=template" -f "contexts[]=pr_agent" \
  -f "contexts[]=rust" -f "contexts[]=lint" -f "contexts[]=PR Agent - Review" \
  -f "contexts[]=owner_merge"
```

The working set is `suite`, `template`, `pr_agent`, `rust`, `lint`, `PR Agent - Review`,
`owner_merge`. Keep `strict: true`: the branch must be up to date, which is what stops two
half-tested pull requests from landing on each other. `docs/ci.md` says what each of the seven runs
and what its red looks like.

`owner_merge` needs one more setting, and it comes first: an environment named `owner-merge` with
the owner as its required reviewer and **Prevent self-review** off (the owner opens the pull
requests, so the owner has to be able to approve their own run). Create it before the context is
required; a job that names a missing environment gets one with no rules, and the job's own step then
fails it red rather than letting it pass unseen.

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

A `neutral` verdict passing is deliberate for the model's judgment and wrong for two of its fixed
checks. A sensitive path (workflows, `.pr_agent.toml`, manifests, IaC, migrations, the gate's own
script, the review contract) or a diff over the size cap makes `owner-merge.yml` hold the pull request
in `owner_merge`: the job waits for the owner's approval, a waiting required check blocks auto-merge,
and nothing a run does can release it. Everything else that caps the verdict still passes as
`neutral`. `docs/ci.md` has the counts behind that split.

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

**Loop policy.** The loop always arms squash auto-merge for PRs
targeting the default branch only. With `close: merged` in the project's `loop.md`, the loop
closes the task itself once the merge commit is on `origin/main`, taking a one-line lesson from
the PR title.

The [native runner](loop.md) arms auto-merge itself. Here is the standalone workflow:

| Step | Who | Command | What it proves |
|---|---|---|---|
| claim | agent | `medha start <slug>` | `status::in-progress` plus `**Run:** started <date> <time>` |
| open | agent | `medha pr …` | the body follows the template; check for `auto-merge armed` |
| finish | agent | `medha review <slug> --trace "PR #<n>"` | the task finished and names its pull request |
| release | the owner | **Review deployments** on the run | only when `owner_merge` waits: the owner read a sensitive or oversized diff |
| merge | GitHub | none | the required checks passed |

Keep `PR #<n>` in the trace: a squash creates a new commit, so the branch head alone is not proof.
After the merge, choose the scope:

- **Project:** `medha queue <project> --accept-merged` previews eligible tasks without writing.
  Check the list, then run `medha queue <project> --accept-merged --yes --lesson "<lesson>"`.
  One lesson applies to the whole batch. If omitted, the current CLI uses the first line of each
  trace, not the PR title.
- **One task:** `medha done <slug> --merged <n> --lesson "<lesson>"` checks that the task names
  the PR and that its merge commit is on `origin/main`. For agent tasks a lesson is required.
  Use one line that does not repeat the task title.

## 5. Red is unfinished work

A pull request with a failing required check is not waiting in review, it is broken. Send it back with
the reason so the next run picks it up on the same branch:

```sh
medha queue <project> --back <slug> "PR Agent - Review: secrets-in-diff"
```

A required check that is **waiting** is not red. `owner_merge` waiting means the owner must review
the diff: do not send the task back, do not push to "fix" it, do not approve the run with the
owner's token. `medha queue --land` refuses it at once with `waits for its owner` and records `owner`
in `land.json`; it never polls it. Only a rejected run is red, and only then does the task go back.

Fixing is an agent run with a budget (`start` refuses with exit 8 when the attempts are spent). A red
review is a verdict about the code, not a broken pipeline and it re-runs on every push, so expect two
to four rounds.

## 6. When it stalls

- **`medha queue --land` says `behind main`.** The checks are green but `gh` reports
  `mergeStateStatus: BEHIND`, so it merges nothing, exits 6 and records `behind` in `land.json`. Run
  the `gh pr update-branch <n>` it prints. That changes the head, so the judged sha no longer matches:
  pull the branch, verify and review it again, then land. `medha` never updates the branch itself.
  Red, conflicting and waiting-for-owner results are reported first, and running checks are still
  waited for.
- **`BEHIND` with auto-merge armed.** With `strict: true`, auto-merge does not update the branch for
  you. Run `gh pr update-branch <n>` and it merges on the next green.
- **`blocked` with `owner_merge` waiting.** That is the gate working. The owner opens the run from
  the pull request's checks, reads the `merge_scope` summary and approves or rejects it.
- **`CONFLICTING` after several merges.** The usual collision is `CHANGELOG.md`: every pull request
  adds a bullet at the top. Resolve it on the branch, keep both bullets.
- **The pull request merged and the task did not close.** Run
  `medha queue <project> --accept-merged --dry-run` and read what it classifies. If it says nothing is
  on main, the trace carries a sha that is not the merge commit, or no `PR #<n>`.
- **The reviewer says `skipping`.** The cap in section 3, or the workflow's own skip conditions
  (drafts, bot comments, path filters). A gate that never runs is not a gate.

## 7. What this repository deliberately does not do

- No systemd unit, no cron, no `launchd` job. A loop that only works on the machine where somebody
  installed it is not part of the framework.
- No webhook receiver. Merging on GitHub and closing the ledger are separate steps.
- No cache file for the board. The panel reads the task, the `**Run:**` stamp and `PR #<n>`.
