# Guardrails

- A guardrail here is a refusal that a file produces, an exit code or a check, never an instruction in a prompt.
- The scope says what it protects: `repository` (the code and what reaches `main`), `vault` (the ledger across tasks) or `task` (one task's own run and receipt), so a run that proposes to skip one can say what it would put at risk.
- A guardrail is named in this table and enforced by a file, or it is a wish.
- An override is written down only for `--override-wip` (in `logs/<YYYY-MM>.md`) and `--no-baseline` (in the task's `**Baseline:**` line); the other override paths below leave no line of their own.
- One case has no override: `main` never takes an unpinned action, not even by the human's decision; the line is edited in a PR, although GitHub itself would not stop an administrator.

| Guardrail | Scope | Enforced by | Signals | May be overridden by | Does not cover |
|---|---|---|---|---|---|
| The suite is green | repository | `.github/workflows/tests.yml` | `suite` | a repository admin merging past it | Behaviour that neither `tests/run.sh` nor the one fixture lint asserts still passes. |
| The PR body follows the template | repository | `scripts/check-pr-body.sh` | `template` | a repository admin merging past it | It checks four headings, non-empty sections and three ticked boxes, not whether any of it is true. |
| A PR review verdict is published | repository | `.github/workflows/pr-agent.yml` | `PR Agent - Review` | a repository admin merging past it | Only `changes_required` is red, because `needs_review` concludes `neutral`, which branch protection counts as passing, and the reader is a model. |
| Actions are pinned by sha | repository | `tests/pins-test.sh` | `suite` | nobody | It reads `uses:` lines in `.github/workflows/*.yml` only, and branch protection does not bind administrators, so a red merge by the owner would still land. |
| The three manifests agree on the version | repository | `tests/run.sh` | `suite` | a repository admin merging past it | It compares version strings, not what each package contains. |
| A GitHub release comes from main and matches its tag | repository | `.github/workflows/release.yml` | `release`, `exit 1` | nobody | `pypi.yml` publishes on the same tag with neither check, and the tag is already pushed when this one refuses. |
| A rendered PR body carries evidence | repository | `scripts/medha-pr.sh` | `exit 2` | nobody | `gh pr create` skips the script, and the evidence line is matched as text, never run. |
| Unclaimed commits are reported | repository | `scripts/medha-audit.sh` | `exit 1` | running without `--strict` | It trusts a `Medha-Task:` trailer without looking for that task, and the release checklist runs it as a report. |
| An unattended round starts on a clean, green tree | repository | `scripts/medha-preflight.sh` | `exit 8` | `MEDHA_BASELINE="<command>"`, which redefines green | It protects only a round whose launcher calls it. |
| The project file is well formed | vault | `scripts/medha-lint.sh` | `exit 1` | nobody | Nothing lints a vault on every write, so it holds only when somebody runs it. |
| A blocker resolves and there is no cycle | vault | `scripts/medha-lint.sh` | `exit 1` | nobody | An `external:<name>` blocker is never checked, and with several files only the last one is. |
| Review and done carry a Trace | vault | `scripts/medha-lint.sh` | `exit 1` | nobody | `owner::me` is exempt and the Trace only has to exist, so lint never asks a `done` task for a passing receipt. |
| A review in the ledger carries a Baseline | vault | `scripts/medha-lint.sh` | `exit 1` | `--no-baseline "<reason>"` | A `done` task without one only warns. |
| No review with a failed outcome | vault | `scripts/medha-lint.sh` | `exit 1` | nobody | `budget-stop`, `aborted` and no outcome all pass, and with several files only the last one is checked. |
| A KPI says what it makes invisible | vault | `scripts/medha-lint.sh` | `exit 1` | nobody | It counts the words of `blind::` rather than judging them, and with several files only the last one is checked. |
| The review queue has a cap | vault | `scripts/medha-start.sh` | `exit 7` | `--override-wip "<reason>"`, or raising `review_wip_cap:` | `owner::me` tasks are never capped, and a status edited by hand goes around it. |
| Only a reviewed task with a Trace is closed | vault | `scripts/medha-review.sh` | `exit 4`, `exit 5` | nobody | `medha done` and `medha_done` go through the Python `accept()`, which applies the same rules but cannot be called by the shell, so the two are kept equal by `tests/writers-test.sh`. A status edited by hand goes around both. |
| A stale or red verdict is not closed | vault | `scripts/medha-review.sh` | `exit 6` | `--force` | A task with no verdict closes without `--force`, and with the repository absent from this machine nothing can be called stale. |
| Closing records a lesson | vault | `scripts/medha-review.sh` | `exit 9` | nobody | The Python `accept()` asks for one too, and `done_task()` goes through it; the lesson is one line and its quality is nobody's check. |
| Credentials stay out of the logs | vault | `scripts/medha-log.sh` | `exit 0` | nobody | The caller sees success, and only text written through this script is filtered, by pattern. |
| A migration does not rewrite what git cannot undo | vault | `scripts/medha-migrate.sh` | `exit 1` | `--force-ignored` | A project outside any git repository is rewritten with no clean-tree check. |
| An unattended round starts on a free project and the right host | vault | `scripts/medha-preflight.sh` | `exit 8` | `MEDHA_HOST` | Without a `host::` line any host passes with a warning. |
| A task waits for its blockers | task | `scripts/medha-start.sh` | `exit 5`, `exit 6` | removing the name from `blocked_by::` | An `external:` blocker is never resolved by a script, a task already running is not asked again and a status edited by hand goes around it. |
| A done task is not restarted | task | `scripts/medha-start.sh` | `exit 3` | nobody | `medha start` and `medha_start` refuse too, but editing the status by hand reopens the task. |
| A person writes the acceptance command | task | `scripts/medha-verify.sh` | `exit 2` | nobody | Nothing stops an agent with write access to the vault from editing `verify.md`. |
| Only started work is verified | task | `scripts/medha-verify.sh` | `exit 3`, `exit 6` | nobody | It reads the status, not whether any work was done. |
| A transcript is not evidence | task | `scripts/medha-verify.sh` | `exit 7` | nobody | It recognises only a `sessions/` path on the `**Trace:**` line itself. |
| The acceptance command passes | task | `scripts/medha-verify.sh` | `exit 5` | nobody | It is only as strong as the one command in `verify.md`. |
| Work stays inside its declared files | task | `scripts/medha-verify.sh` | `exit 5` | a person editing `touch::` on the task line | It compares uncommitted and untracked files with `HEAD`, so a change committed before verifying is invisible. |
| Review needs a passing receipt | task | `scripts/medha-review.sh` | `exit 6` | nobody | `medha-verify.sh` stamps the first `**Run:**` line and this reads the last, so with two of them an old pass outlives a new failure. |
| Review needs a baseline | task | `scripts/medha-review.sh` | `exit 5` | `--no-baseline "<reason>"` | `medha_start` and `medha start` write none, so a task they started cannot go to review until `--no-baseline` waives it, and a skipped or waived one satisfies it. |
| A red baseline needs a pass on a new commit | task | `scripts/medha-review.sh` | `exit 6` | `--no-baseline "<reason>"` | Any other commit satisfies it, including one that changes nothing relevant. |
| The runner takes only a task in progress | task | `scripts/medha-exec.sh` | `exit 3` | nobody | Work launched without the runner is never asked. |
| An unreadable budget runs nothing | task | `scripts/medha-exec.sh` | `exit 4` | nobody | A readable cap that is far too generous is accepted. |
| A budget stops the run | task | `scripts/medha-exec.sh` | `exit 8` | a person raising `budget::` on the task line | Tokens and calls are metered only with `python3` and JSON usage in the output, and a command run outside the runner has no wall cap. |
| A round runs on a readable contract | task | `scripts/medha-loop.sh` | `exit 4` | nobody | It validates the frontmatter of `loop.md` and the KPI command, never the body; the plan gate (exit 6) and the eight stop conditions report through `die` or a variable, so the coverage check cannot see them. |

## Outside the table

- **No vault in a pull request** is a wish: `CONTRIBUTING.md` and the PR template ask for it, and nothing reads the diff for it.
- **Which checks `main` requires** (`suite`, `template`, `PR Agent - Review`) is a GitHub branch protection setting, not a file here, so no test notices when it changes.
- **What keeps this table true** is `tests/guardrail-map-test.sh`. It sees `exit N` and `refuse N` lines: a new refusal through `die` or `return N`, one in the Python package, or a new one reusing a code its script already has in a row goes unnoticed.
