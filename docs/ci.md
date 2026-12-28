# What CI does with a pull request

Every pull request is judged by files in this repository, and GitHub performs the merge the moment
those files say yes: no timer, no watcher, no machine of anybody's. This page is the pipeline
itself — which workflow fires, which of its jobs blocks, how long each one takes, how to reproduce
it locally, and the handful of settings that live on the repository instead of in a file.

The neighbours: [`github.md`](github.md) is the merge path and the branch-protection commands,
[`guardrails.md`](guardrails.md) is the index of every refusal the code produces. This page is the
middle, the CI.

## 1. What a pull request triggers

| Workflow | Fires on | Jobs | Can block the merge |
|---|---|---|---|
| `tests.yml` | every pull request; a push to `main` | `rust`, `lint`, `suite`, `os-matrix` | yes, `rust`, `lint` and `suite` are required; `os-matrix` reports |
| `pr-template.yml` | a pull request opened, edited, reopened or synchronized | `template` | yes, required |
| `pr-agent.yml` | a pull request opened, synchronized, reopened or ready for review; a `/command` comment | `pr_agent` | yes, it publishes `PR Agent - Review` |
| `owner-merge.yml` | a pull request opened, synchronized, reopened or ready for review, as `pull_request` | `merge_scope`, `owner_merge` | yes, `owner_merge` is required: on a sensitive path or a diff over the size cap it waits for the owner |
| `scorecard.yml` | a weekly cron, and a pull request that touches `.github/**` | `analysis` | no |
| `nightly.yml` | a push to `main`, 03:17 UTC, or by hand | `nightly` | no |
| `release.yml` | a tag matching `[0-9]*` | `release` | no |
| `release-cli.yml` | a tag matching `v*` | `linux`, `macos`, `windows`, `publish` | no |

`tests/docs-truth-test.sh` reads this table and the workflow files: a job in `.github/workflows/`
that this page does not name is a red `suite`, so the page cannot quietly fall behind.

## 2. The seven required contexts

`main` requires, with `strict: true` (the branch must be up to date before merging):

| Context | Published by | What it means |
|---|---|---|
| `rust` | `tests.yml` → `rust` | `cargo test --locked` |
| `lint` | `tests.yml` → `lint` | `cargo fmt --all --check` and clippy at `-D warnings` |
| `suite` | `tests.yml` → `suite` | `bash tests/run.sh`, which carries `cargo xtask check-repo` and the guardrail map |
| `template` | `pr-template.yml` → `template` | the PR body follows `.github/pull_request_template.md` |
| `pr_agent` | `pr-agent.yml` → `pr_agent` | the reviewer workflow finished; it also publishes the next row |
| `PR Agent - Review` | `pr-agent.yml` → `pr_agent` | the review verdict from `.pr_agent.toml` |
| `owner_merge` | `owner-merge.yml` → `owner_merge` | skipped when nothing in the diff is the owner's; otherwise it waits until the owner approves it |

`os-matrix` is not in that list on purpose, and no amount of wanting it there fixes it: a matrix job
publishes one check per leg, `os-matrix (macos-latest)` and `os-matrix (windows-latest, …)`, so a
context with the bare name would wait for a check nobody ever publishes. The three legs report; they
do not block.

Read them before changing them, then append — a `PUT` on the whole protection object silently drops
whatever is not in the payload:

```sh
gh api repos/BorjaIP/medha/branches/main/protection \
  -q '{contexts: .required_status_checks.contexts, strict: .required_status_checks.strict}'

gh api -X PATCH repos/BorjaIP/medha/branches/main/protection/required_status_checks \
  -F strict=true \
  -f "contexts[]=suite" -f "contexts[]=template" -f "contexts[]=pr_agent" \
  -f "contexts[]=rust" -f "contexts[]=lint" -f "contexts[]=PR Agent - Review" \
  -f "contexts[]=owner_merge"
```

Admins are not enforced against (`enforce_admins: false`), so the owner can still merge past a red
one; nobody else can, and [`guardrails.md`](guardrails.md) writes down that hole in the rows it
belongs to.

Two conclusions matter, because they are where a required check becomes decoration:

- **`skipped` and `neutral` count as passing; only `failure` blocks.** `PR Agent - Review` publishes
  `success` for `no_concerns_found`, `neutral` for `needs_review` and `failure` for
  `changes_required`, so a reviewer asking for eyes does not hold the merge. `gh pr checks` prints
  `skipping` for the `neutral` one, which is why the review comment is the place to read the verdict.
- **A required context that has not reported yet does block**, and it looks like a neutral verdict in
  `gh pr checks`: #177 sat `blocked` with five green until the `pr_agent` job finished, then merged
  unattended.
- **The verdict cannot be clean while CI is running.** Its deterministic checks fail when they cannot
  be evaluated, and "CI on reviewed head" is one of them, so the `pr-agent` job waits for the other
  checks on the head before it reviews. The size cap is `PR_REVIEWER__MAX_CHANGED_LINES` in
  `pr-agent.yml` (2500), because the key is host-only and a repository file cannot set it.
- **A required check that never runs is satisfied.** That is why the workflow files are pinned by sha
  and why `tests/pins-test.sh` exists.
- **A job waiting for an environment reviewer has not reported, so it blocks.** That is the one
  wait `owner_merge` uses on purpose: `neutral` cannot hold a merge, a check that is still `waiting`
  can, and only a person can release it.

### What the owner merges by hand

`PR Agent - Review` caps its verdict at `needs_review` when one of its deterministic checks fails,
and `needs_review` is `neutral`, so a cap alone never held anything: #263 changed a workflow, tripped
"sensitive paths", concluded `neutral` and merged three seconds later. Two of those checks now hold
the merge through `owner_merge` instead, and the rest stay a `neutral` that passes:

| PR-Agent check | Fired on the last 60 merged pull requests | Holds the merge | Why |
|---|---|---|---|
| sensitive paths | 7 | yes | CI, the reviewer's own settings, manifests, IaC, migrations: what decides every later merge |
| changed lines within cap (2500) | 2 | yes | 2500 is this repository's own limit for what one review judges; past it the verdict says the least |
| risky shapes and deleted files | 31 | no | a keyword match (`token`, `secret`) on ordinary Rust; holding these would stop half the merges |
| human authors | 20 | no | it fires on the owner's own commits (`bot or unlinked author`) |
| CI on reviewed head, head current | 1, 0 | no | the required checks and `strict: true` already hold both |
| the model's own `needs_review` | 11 | no | the judgment of a model keeps passing as `neutral`, as before |

`.github/scripts/owner-merge.sh` holds the path list: PR-Agent v0.51.0's
`DEFAULT_SENSITIVE_PATHS`, plus `.github/scripts/**` and `docs/review-contract.md`, because the gate's
own script and the reviewer's policy are what a pull request would loosen first. The size cap is
the same 2500 as `PR_REVIEWER__MAX_CHANGED_LINES`, and `tests/owner-merge-test.sh` fails when the two
disagree. Bumping the reviewer's pin means re-reading its default list.

## 3. Job by job, and how to run it here

| Job | Runs | Refuses | Locally, the same thing |
|---|---|---|---|
| `rust` | Rust 1.90, `cargo test --locked` | a failing unit or integration test | `cargo test --locked` |
| `lint` | 1.90 with `--component clippy,rustfmt` | code rustfmt would rewrite, or any clippy warning | `cargo fmt --all --check && cargo clippy --all-targets --all-features -- -D warnings` |
| `suite` | `cargo build --release`, `bash tests/run.sh`, then `medha lint` on a synthetic fixture vault | a failing shell, node or plugin suite; a vault the linter rejects | `cargo build --release && bash tests/run.sh` |
| `os-matrix` | `cargo test` on Ubuntu and macOS; on Windows `--lib --test atomic --test codec --test exit_codes --test lock` | a test that only passes on Linux | `cargo test` on the three systems, or the same subset on Windows |
| `template` | `.github/scripts/check-pr-body.sh` with the body in `$BODY` | a body missing one of the four headings, an empty section, an unticked box | `gh pr view <n> --json body -q .body \| .github/scripts/check-pr-body.sh` |
| `pr_agent` | `the-pr-agent/pr-agent` at a pinned sha, `.pr_agent.toml` | a review that concludes `changes_required`; anything else is `neutral`, which passes | open the pull request and read the verdict |
| `merge_scope` | `.github/scripts/owner-merge.sh` from the base branch, on the file list the API returns | nothing: it decides whether `owner_merge` runs; a file list or a script it cannot read makes it run, and it stays green so the hold never reads as a fix | `gh api repos/BorjaIP/medha/pulls/<n>/files --jq '.[].filename' \| CHANGED_LINES=<n> MAX_CHANGED_LINES=2500 bash .github/scripts/owner-merge.sh` |
| `owner_merge` | nothing until the owner approves it in the `owner-merge` environment, then a check that the environment has a required reviewer | a merge nobody approved; an environment with no reviewer is red | — |
| `analysis` | OSSF Scorecard | nothing that blocks | — |
| `nightly` | builds the CLI, runs the suite and vault checks, then publishes the plugin prerelease | a failed build or check stops publication | `cargo build --release && bash tests/run.sh && node tests/vault-e2e.js` |
| `release` | the release checklist against the tag | a tag that is not on `main`, a version that disagrees | `cargo xtask check-versions` |
| `linux`, `macos`, `windows`, `publish` | build and publish the CLI for the three targets | a target that does not compile | `cargo build --release` |

Windows runs a subset on purpose: the verbs suite feeds POSIX shell lines (`trap`, `sed -i`, `sleep`)
to the binary and compares byte-exact output, so that harness stays on Linux and macOS until it is
ported.

### Reading the reviewer's comment

The reviewer writes one comment per pull request and edits it in place (`persistent_comment`), so the
newest copy is always the whole story; the line `Review updated until commit <sha>` says which head it
judged. Read it top-down:

1. **`Merge recommendation`** — `No concerns`, `Needs review` or `Changes required`. That word is the
   verdict, and it is what the required check publishes: `no_concerns_found` → `success`,
   `needs_review` → `neutral`, `changes_required` → `failure`. `gh pr checks` prints `skipping` for
   the `neutral` one, so a `skipping` line is not a review that stood down.
2. **`Merge recommendation checks`** — the deterministic half, one line each, `✅` or `⚠️`:
   `CI on reviewed head` (the head's other checks finished and passed), `Head is current with its
   base`, `Human authors`, `No sensitive paths or risky changes` (workflow files, `.pr_agent.toml`,
   secrets — a change there makes `needs_review` the best possible verdict, on purpose), and
   `Changed lines within cap` (2500). A `⚠️` here is why the verdict is not `No concerns`, and the
   sentence after the name says what to do about it. A sensitive path or a diff over the cap also
   holds `owner_merge` for the owner; the other `⚠️` lines do not hold anything.
3. **The findings** — `path:line` with a one-line fix each, under the guide table. `changes_required`
   with findings is the normal loop: answer them in the branch, and the next push re-reviews.

Read the newest copy from a terminal:

```sh
gh pr view <n> --json comments \
  --jq '[.comments[] | select(.body | test("Merge recommendation checks"))] | last | .body'
```

A `pr_agent` job that fails instead of publishing a verdict is a different failure: the log names it,
and the one seen here is a review response truncated by the model's output budget, not a finding.

## 4. What the last real run cost

Pull request #175, seven commits, three of them documentation, one new workflow job:

| Job | Duration |
|---|---|
| `suite` | 1m55s |
| `pr_agent` | 3m11s |
| `os-matrix` (windows) | 2m15s |
| `os-matrix` (macos) | 55s |
| `os-matrix` (ubuntu) | 50s |
| `rust` | 30s |
| `lint` | 28s |
| `template` | 4s |

Four minutes from open to mergeable, and the merge itself was auto-merge firing on the last green
check, not a person. `suite` is the long pole because it builds the release binary; `pr_agent` is the
other one and it is a model call, not a machine.

## 5. When it is red

| Signal | Read this | Then |
|---|---|---|
| `lint` | the clippy output in the job log | `cargo fmt --all` or fix the lint; `#[allow]` needs a reason in the review, because the row in `guardrails.md` cannot see it |
| `rust` | the failing test name | `cargo test --locked <name>` |
| `suite` | `bash tests/run.sh` locally; it names the sub-suite that failed | re-run that one script; the suite prints the tail of its output on failure |
| `os-matrix (windows)` | almost always a POSIX assumption in a new test | put the case in the shell suite or gate it by platform |
| `template` | `.github/scripts/check-pr-body.sh` prints one line per missing thing | publish the body with `medha pr`, which fills the template |
| `PR Agent - Review` | the review comment it posts | answer it in the branch; a comment posted while the review runs cancels it |
| `owner_merge` waiting | the `merge_scope` summary names the paths or the size | nothing for an agent: it is not red and not a fix. The owner approves the run (**Review deployments**) and the armed merge goes through, or merges by hand. A rejection turns it red, and only then does the task go back |
| `cargo xtask check-repo` inside `suite` | the file and the number | split the file or drop the comment; `--write` is only for after a split |

### The review's findings

The review does not live in a review object: it is one persistent issue comment, the one whose
body carries `pr-agent:review:full` (or the `review:` marker in `config.md`), and that is why
`pulls/N/reviews` reads empty. `medha findings <project.md> <slug> --pr <N>` writes it to
`.medha/findings-<N>.md`, and the answer to each finding is a line in that file, `- [x] fixed by
<sha>` or `- [x] refused: <one line>`. A `neutral` verdict passes branch protection, so a task
whose findings nobody answered cannot close: `medha done` exits 20 and names the id.

## 6. Adding a gate, in four edits

A guardrail that only lives in prose is a wish. To add one:

1. **The refusal** — a test in `tests/`, a case in an existing suite, a job in
   `.github/workflows/tests.yml`, or a code path that exits non-zero.
2. **The wiring** — a line in `tests/run.sh` when it belongs to `suite`; nothing when it is its own
   job.
3. **The row** in [`guardrails.md`](guardrails.md) with scope, enforcer path, signal, override and
   blind spot. `tests/guardrail-map-test.sh` fails a row whose file is missing or whose signal the
   enforcer never prints, and fails a verb exit code that no row mentions.
4. **This page** when the gate is a new job: `tests/docs-truth-test.sh` fails when a job is not
   named here.

If it has to block rather than report, add the context to the required set with the `PATCH` above —
that is the only step no file can do for you.

## 7. What no file in this repository controls

| Setting | Where | Read it |
|---|---|---|
| required contexts, `strict` | branch protection | the `gh api` in section 2 |
| `allow_auto_merge`, `delete_branch_on_merge` | repository settings | `gh api repos/BorjaIP/medha -q '{auto: .allow_auto_merge, del: .delete_branch_on_merge}'` |
| `PR_REVIEWER__MAX_CHANGED_LINES` | the `pr-agent.yml` step env; host-only, so `.pr_agent.toml` cannot set it | `grep MAX_CHANGED_LINES .github/workflows/pr-agent.yml` |
| the `owner-merge` environment and its required reviewer | Settings → Environments | `gh api repos/BorjaIP/medha/environments/owner-merge -q '.protection_rules'` |
| `OPENROUTER_API_KEY` | repository secret | `gh secret list` |
| which branches exist to delete | none | `gh pr view <n> --json headRefName` |

`docs-truth-test.sh` stops at the files it can read. The settings above are the reason
[`guardrails.md`](guardrails.md) has an "Outside the table" section: a guardrail enforced by a
GitHub setting is enforced by something this repository cannot test.

## 8. Why the workflows read the way they do

The rule in [`AGENTS.md`](../AGENTS.md) is no comments, and a workflow is not an exception, so
every `#` line that used to explain these files moved here. The one `#` left in them is the version
after a `uses:` line (`# v7.0.1`): `tests/pins-test.sh` matches that pattern, so it is data, not prose.

- **`tests.yml`** — `suite` stays on Linux because `tests/run.sh` drives the built binary, node and a
  POSIX shell harness, not the crate. The three-OS matrix runs the crate's own unit and integration
  tests; on Windows it runs only the ones that do not shell out (`--lib --test atomic --test codec
  --test exit_codes --test lock`), because the verbs suite asserts byte-exact output of `trap`,
  `sed -i`, `sleep` and `echo >&2`.
- **`pr-agent.yml`** — the reviewer is pinned to v0.51.0 by commit sha because the Scorecard job here
  treats a floating ref as an unpinned dependency. `issue_comment` answers `/commands` only, and never
  a bot's own comment. The wait step exists because `_ci_check` in `pr_agent/algo/merge_verdict.py`
  fails when it cannot evaluate the head's CI: while `tests` is still running the verdict can only be
  `needs_review`, so `no_concerns_found` would be unreachable and a clean pull request could never
  satisfy the required check. Reviewing a finished head is the whole point, so the step polls every
  check that is not PR-Agent's own. The `GITHUB_ACTION_CONFIG__*` entries are bootstrap:
  `.pr_agent.toml` is read from the default branch, so on the pull request that introduces a key the
  file is not there yet and the model falls back to its default. They can go once the file is on
  `main`. `PR_REVIEWER__MAX_CHANGED_LINES` lives here and not in `.pr_agent.toml` because PR-Agent
  classifies that key as host-only and drops it from a repository settings file, and the built-in 100
  floors every pull request over 100 changed lines at `needs_review`;
  `tests/docs-truth-test.sh` fails if the key comes back to the toml.
- **`owner-merge.yml`** — `pull_request`, because GitHub blocks `pull_request_target` on public
  repositories unless an Actions event policy allows it: #266 shipped on `pull_request_target` and run
  49383967550 ended `startup_failure` with no jobs, so the gate never reported. `merge_scope` checks
  out the base sha and runs the base branch's script on the file list the API returns, never the pull
  request's code, so a pull request cannot loosen the path list or the cap it is judged by. The
  workflow file itself is the pull request's copy, and that was never the line of defence: under
  either trigger a pull request that edits `.github/workflows/` can add a job named `owner_merge` that
  passes, because branch protection matches a check by name and by the GitHub Actions app. Such a pull
  request is a sensitive path, the gate a hostile author would have to remove holds it, and
  `tests/owner-merge-test.sh` fails when a second workflow reports `owner_merge`. The agent runs on
  the owner's admin token, which can change branch protection outright, so the gate guards against an
  accident, not against that token. `merge_scope` never ends red: a file list or a script it cannot
  read sets `owner=true`, and `owner_merge` also runs when `merge_scope` did not succeed, so an error
  holds the merge instead of letting it through or sending the task back. Its environment is what
  waits, and its one step fails when the environment has no required reviewer, because GitHub
  creates a missing environment with no rules and the job would otherwise pass unseen. The `pr-agent`
  wait step skips a `waiting` check for the same reason it skips its own: nothing a machine does will
  finish it.
- **`pr-template.yml`** — `gh pr create --body "…"` skips the template file, so the body is checked
  here instead of trusted: four headings and the checklist ticked, or red. The body arrives through
  the environment, never inside the script. A pull request authored by `dependabot[bot]` from a
  `dependabot/` branch is exempt, because a bot body never carries the headings.
- **`nightly.yml` and `release.yml`** — the nightly is a build of `main` published as a prerelease on
  the fixed tag `nightly`, so a fix can be tried in a real vault before it becomes a version; nothing
  in it publishes a version. `release.yml` tags the bare version with no `v` because Obsidian
  downloads `releases/download/<version>/main.js` and never rewrites the tag. Its board-opens step is
  the part unit tests cannot see: 0.5.1 shipped an empty board with a green suite. A missing changelog
  section never blocks a fix release. Attestations are published so the plugin directory can verify
  where the assets came from.
- **`release-cli.yml`** — the same bare tag as the plugin, because the installers pull from
  `releases/latest` and both halves have to sit on the release the tag names. macOS gets one binary
  for both architectures (`lipo` merges the slices). Each platform proves its own archive: the zip
  about to be uploaded, a `SHA256SUMS` holding its line, and a `file://` base for `install.sh`.
  `workflow_dispatch` takes a tag so the pipeline can be proven without cutting a release.
- **`scorecard.yml`** — copied from `examples/scorecard.yml` in `ossf/scorecard-action` and kept close
  to it; everything in it is that action's own boilerplate.
- **`.pr_agent.toml`** — every override has a reason, and the long-form policy is
  [`review-contract.md`](review-contract.md). Five findings is what a person reads, six is where the
  list stops being a review; one comment per push, edited in place, so a re-review does not stack
  threads nobody closes; `/describe` is off because the body already follows the template.

The two Cargo features are the only other prose this repository keeps out of comments. `test-failpoints`
compiles the fault-injection hooks in `src/atomic/failpoint.rs`, and a release build omits them.
`xtask` is what `cargo xtask <command>` needs; the alias in `.cargo/config.toml` switches it on, so a
plain `cargo build` does not ship a second binary.
