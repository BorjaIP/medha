# Guardrails

- A guardrail here is a refusal that a file produces, an exit code or a check, never an instruction in a prompt.
- The scope says what it protects: `repository` (the code and what reaches `main`), `vault` (the ledger across tasks) or `task` (one task's own run and receipt), so a run that proposes to skip one can say what it would put at risk.
- A guardrail is named in this table and enforced by a file, or it is a wish.
- An override is written down only for `--override-wip` (in `logs/<YYYY-MM>.md`) and `--no-baseline` (in the task's `**Baseline:**` line); the other override paths below leave no line of their own.
- One case has no override: `main` never takes an unpinned action, not even by the human's decision; the line is edited in a PR, although GitHub itself would not stop an administrator.

| Guardrail | Scope | Enforced by | Signals | May be overridden by | Does not cover |
|---|---|---|---|---|---|
| The suite is green | repository | `.github/workflows/tests.yml` | `suite` | a repository admin merging past it | Behaviour that neither `tests/run.sh` nor the one fixture lint asserts still passes. |
| The PR body follows the template | repository | `.github/scripts/check-pr-body.sh` | `template` | a repository admin merging past it | It checks four headings, non-empty sections and three ticked boxes, not whether any of it is true. |
| A PR review verdict is published | repository | `.github/workflows/pr-agent.yml` | `PR Agent - Review` | a repository admin merging past it | Only `changes_required` is red: `needs_review` concludes `neutral`, which branch protection counts as passing, and the verdict is floored at `needs_review` whenever one of its deterministic checks cannot be evaluated — which is why the job waits for the head's other checks first, and why the check can stay `neutral` on a diff nobody objected to. The reader is a model. |
| Actions are pinned by sha | repository | `tests/pins-test.sh` | `suite` | nobody | It reads `uses:` lines in `.github/workflows/*.yml` only, and branch protection does not bind administrators, so a red merge by the owner would still land. |
| The three manifests agree on the version | repository | `tests/run.sh` | `suite` | a repository admin merging past it | It compares version strings, not what each package contains. |
| A code file fits the cap and adds no comment | repository | `src/bin/xtask.rs` | `suite` | a repository admin merging past it | The baseline in `tests/repo-standards-baseline.tsv` freezes every file that was already over 300 lines or already carried comments, so it stops growth and leaves the debt where it is; its `--write` accepts whatever the tree is at that moment, a 600-line idea split into two 300-line files passes, and a comment that shares a line with code is invisible. It reads a shell heredoc body as fixture text for the `<<EOF`, `<<'EOF'`, `<<"EOF"` and `<<-EOF` spellings only, so a body opened with `<<\EOF` still counts as comments. |
| The crate is clippy-clean and rustfmt-formatted | repository | `.github/workflows/tests.yml` | `lint` | a repository admin merging past it | Clippy reads the lint levels in `Cargo.toml` plus `-D warnings`; an `#[allow]` inside a function silences it there without appearing here, and rustfmt says nothing about style that is legal but ugly. |
| A GitHub release comes from main and matches its tag | repository | `.github/workflows/release.yml` | `release`, `exit 1` | nobody | The tag is already pushed when this one refuses. |
| A rendered PR body carries evidence | repository | `medha pr` | `exit 2` | nobody | `gh pr create` skips the verb, and the evidence line is matched as text, never run. |
| Unclaimed commits are reported | repository | `medha audit` | `exit 1` | running without `--strict` | It trusts a `Medha-Task:` trailer without looking for that task, and the release checklist runs it as a report. |
| An unattended round starts on a clean, green tree | repository | `medha preflight` | `exit 8` | `MEDHA_BASELINE="<command>"`, which redefines green | It protects only a round whose launcher calls it. |
| The project file is well formed | vault | `medha lint` | `exit 1` | nobody | Nothing lints a vault on every write, so it holds only when somebody runs it. |
| A blocker resolves and there is no cycle | vault | `medha lint` | `exit 1` | nobody | An `external:<name>` blocker is never checked, and with several files only the last one is. |
| Review and done carry a Trace | vault | `medha lint` | `exit 1` | nobody | `owner::me` is exempt and the Trace only has to exist, so lint never asks a `done` task for a passing receipt. |
| A review in the ledger carries a Baseline | vault | `medha lint` | `exit 1` | `--no-baseline "<reason>"` | A `done` task without one only warns. |
| No review with a failed outcome | vault | `medha lint` | `exit 1` | nobody | `budget-stop`, `aborted` and no outcome all pass, and with several files only the last one is checked. |
| A KPI says what it makes invisible | vault | `medha lint` | `exit 1` | nobody | It counts the words of `blind::` rather than judging them, and it only sees the one KPI the frontmatter declares. |
| The review queue has a cap | vault | `medha start` | `exit 7` | `--override-wip "<reason>"`, or raising `review_wip_cap:` | `owner::me` tasks are never capped, and a status edited by hand goes around it. |
| Only a reviewed task with a Trace is closed | vault | `medha queue` | `exit 4`, `exit 5` | nobody | A status edited by hand goes around it. |
| A stale or red verdict is not closed | vault | `medha queue` | `exit 6` | `--force` | A task with no verdict closes without `--force`, and with the repository absent from this machine nothing can be called stale. |
| Closing records a lesson | vault | `medha queue` | `exit 9` | nobody | A status edited by hand closes a task without one. |
| Credentials stay out of the logs | vault | `medha log` | `exit 0` | nobody | The caller sees success, and only text written through this verb is filtered, by pattern. |
| A migration does not rewrite what git cannot undo | vault | `medha migrate` | `exit 1` | `--force-ignored` | A project outside any git repository is rewritten with no clean-tree check. |
| An unattended round starts on a free project and the right host | vault | `medha preflight` | `exit 8` | `MEDHA_HOST` | Without a `host::` line any host passes with a warning. |
| The night does not start on a peer that cannot answer or on a window under 30m | vault | `medha nightly` | `exit 1`, `exit 6` | nobody | The connect happens once, at launch, so a peer that dies halfway through the night is not caught; with no `--until` no window is measured at all. |
| A done task is not restarted | task | `medha start` | `exit 3` | nobody | Editing the status by hand reopens the task. |
| A running task is not started twice | task | `medha start` | `exit 3` | `--resume` | `medha track` still continues a task already `in-progress`. |
| A claim is released, not closed | task | `medha done` | `exit 4` | nobody | It reads the status and nothing else: a task in `review` goes back with `--reopen`, and the `**Run:**` line is left for the next `start` to overwrite. |
| A blocked task is not claimed | task | `medha start` | `exit 3` | a person editing `blocked_by::` on the task line | A blocker in `review` with a passing receipt counts as settled, and a status edited by hand goes around it. |
| A task that asks first is not claimed with a question open | task | `src/verbs/start/questions.rs` | `exit 3` | a person answering the `**Question:**` line in the vault | Only `medha start` and `medha track` check it; whether an answer is true, or the questions were the right ones, is for the reviewer who reads them. |
| An over-budget task is not claimed | task | `medha start` | `exit 8` | a person raising `budget::` on the task line | Only the attempts cap is compared, by counting `· back:` and `**Rejected:**`: tokens, wall and calls are metered by `medha exec` alone. |
| A person writes the acceptance command | task | `medha verify` | `exit 2`, `exit 18` | nobody | `written-by: me` is a declaration, not a credential: an agent with write access to the vault can write it. `written-by: agent` or no line is refused with `exit 18`. |
| Only started work is verified | task | `medha verify` | `exit 3`, `exit 6` | nobody | It reads the status, not whether any work was done. |
| A run is judged inside its repository | task | `medha verify` | `exit 6` | `land.allow_outside: true` in `config.md` | `repo:` itself is taken as written, and once outside paths are allowed any git work tree is accepted. |
| A transcript is not evidence | task | `medha verify` | `exit 7` | nobody | It recognises only a `sessions/` path on the `**Trace:**` line itself. |
| The acceptance command passes | task | `medha verify` | `exit 5` | nobody | It is only as strong as the one command in `verify.md`. |
| Work stays inside its declared files | task | `medha verify` | `exit 5` | a person editing `touch::` on the task line | It compares uncommitted and untracked files with `HEAD`, so a change committed before verifying is invisible. |
| Review needs a passing receipt | task | `medha review` | `exit 6` | nobody | `medha verify` stamps the first `**Run:**` line and `medha review` reads the last, so with two of them an old pass outlives a new failure. |
| Review needs a baseline | task | `medha review` | `exit 5` | `--no-baseline "<reason>"` | A task started outside `medha start` may have none, and a skipped or waived one satisfies it. |
| A red baseline needs a pass on a new commit | task | `medha review` | `exit 6` | `--no-baseline "<reason>"` | Any other commit satisfies it, including one that changes nothing relevant. |
| The runner takes only a task in progress | task | `medha exec` | `exit 3` | nobody | Work launched without the runner is never asked. |
| An unreadable budget runs nothing | task | `medha exec` | `exit 4` | nobody | A readable cap that is far too generous is accepted, and the turn caps (`turns::`, `maxturn::`) are read by the same check. |
| A budget stops the run | task | `medha exec` | `exit 8` | a person raising `budget::`, `turns::` or `maxturn::` on the task line | Tokens and calls are metered only from JSON usage in the output, a command run outside the runner has no wall cap, and `maxturn::` is unenforced when the stream reports no `input_tokens`. |
| A round runs on a readable contract | task | `medha loop` | `exit 4` | nobody | It validates the frontmatter of `loop.md` and the KPI command, never the body; the plan gate (exit 6) and the eight stop conditions are returned as `exit_code`, so a text search for `exit` cannot see them. |
| A harness name is one the table knows | task | `medha harness` | `exit 4` | nobody | It knows three names; anything else in the `harnesses:` line, including a harness that exists, is refused rather than guessed at. |
| Only a clean worktree the ledger recorded is reaped | task | `medha cleanup` | `exit 1` | nobody | The path comes from a `**Worktree:**` block or a run's `checkout:`. `git status --porcelain` sees tracked and untracked files but not stashes, submodules or a worktree on another host; a path where `git status` fails, one `git worktree list` does not name, one an open task still names, or a review task's whose branch still has an open pull request (or `gh` cannot say) is refused. A repository checkout is refused when a `**Worktree:**` block names it and skipped when only a run's `checkout:` does. |
| A review finding is answered before a task closes | task | `medha done` | `exit 20` | nobody | It reads `.medha/findings-<N>.md` for the pull requests the task's Run, Trace and Note lines name, so a pull request named nowhere, and a file somebody deleted, are both invisible; `--force` does not reach it. |

## Outside the table

- **No vault in a pull request** is a wish: `CONTRIBUTING.md` and the PR template ask for it, and nothing reads the diff for it.
- **Which checks `main` requires** (`suite`, `template`, `pr_agent`, `rust`, `lint`, `PR Agent - Review`) is a GitHub branch protection setting, not a file here, so no test notices when it changes; `docs/ci.md` writes the set down and gives the command that reads it back.
- **What keeps this table true** is `tests/guardrail-map-test.sh`. It sees the `MedhaError` classes and exit codes written in `src/verbs/`: a new refusal in a module those verbs share, or one reusing a code its verb already has in a row, goes unnoticed.
