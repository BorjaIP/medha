# For agents

You have been handed this repository and a ledger to go with it. This is the order that works: what to
install, what to switch on, how to prove each step and the rules for changing the code. Every step
below has a command whose output you can check. If a step does not produce that output, stop there and
fix it before going on.

Details live in `docs/`; this file is the map and the order.

## 1. What you need

- **Rust stable with cargo.** `Cargo.lock` pins the dependencies. `cargo build --release` is the only
  build anyone needs.
- **`gh`, authenticated, with admin on the repository.** Auto-merge and branch protection are
  repository settings, not files and arming them needs admin. `gh auth status` must say so.
- **`git`.**
- **A vault.** A folder, usually an Obsidian vault. The ledger is Markdown inside it and nothing else.
  A project is `medha/<project>/` with `project.md`, `logs/`, `notes/` and `verify.md`.

## 2. Build it, then prove the build

```sh
cargo build --release
./target/release/medha --help        # the command list, including queue, start, review, done
cargo test --locked                  # the unit and integration tests
bash tests/run.sh                    # the shell suite, which needs the release binary
```

Four green. Do not continue on three.

## 3. Create one project

```sh
medha init <path/to/vault/medha/<project>>     # project.md, notes/, verify.md, loop.md
```

`docs/workflow.md` section 1 covers the layout. One thing a machine cannot do for you: **`verify.md`
carries the acceptance command and a `written-by:` line** and a person writes it. `medha verify`
refuses without it, on purpose, because an agent must not be able to plant its own acceptance
command. Ask for that line instead of writing it.

Then `medha lint` reads every task back and reports anything the protocol forbids.

## 4. Prove the loop, one task

```sh
medha add "Wire the thing" --project <project> --slug wire-the-thing
medha start wire-the-thing --project <project>        # status::in-progress + **Run:** started …
medha verify wire-the-thing --project <project>       # runs verify.md, stamps the outcome
medha review wire-the-thing --project <project> --trace "PR #12"   # finished, names its PR
medha queue <project> --accept-merged --dry-run       # what a merge would close
```

`start` refuses with exit 3 when the task is blocked and exit 8 when its attempts are spent. Those are
the two negatives that keep an unattended round honest. `review` is what puts a task in front of the
gate; `done` closes it and needs a lesson.

## 5. Wire GitHub, once per repository

Three settings and one file. `docs/github.md` has the commands and the failure modes, `docs/ci.md`
the job-by-job map of what a pull request runs; in short:

1. Turn on auto-merge and delete-branch-on-merge (`gh api -X PATCH repos/<o>/<r>`).
2. Make the checks required on `main`, including `PR Agent - Review`, with `strict`.
3. Raise `max_changed_lines` in `.pr_agent.toml` past the biggest pull request the repository
   produces, or the required reviewer reports `skipped` and `skipped` counts as passing.

Then `medha pr` opens a pull request with the template filled in, arms the merge and stops. GitHub
merges when the checks pass. Nothing is scheduled, on any machine, ever.

## 6. Who closes what

| The situation | Who acts | Command |
|---|---|---|
| Nobody is on the task | the dispatcher | `medha ready`, then `medha start` |
| The work is finished with a pull request | the agent | `medha review <slug> --trace "PR #<n>"` |
| The pull request is green | GitHub | auto-merge, no command |
| The merge landed | whoever runs next | `medha queue <project> --accept-merged` |
| A required check is red | the harness | `medha queue <project> --back <slug> "<check>"` |

Run the close step at the start of every dispatch. It is the only thing that keeps the board equal to
the repository and it is idempotent.

## 7. Rules for a change here

- **No comments. None, in any language**: not `//`, not `///`, not `//!`, not `/* */`, not a trailing
  note at the end of a line. `cargo xtask check-repo` fails on a comment line and there is no baseline
  to freeze one in. The names carry the meaning; anything a person needs to read is a paragraph in
  `docs/`, next to the code that it explains.
- **Help text is data, never a comment.** `clap` renders `#[command(about = "…")]` and
  `#[arg(help = "…")]`; a doc comment above the same item is the same thing written in the one place
  this repository does not allow. Same for every other macro that reads attributes.
- **300 lines per file, with no exception list.** `cargo xtask check-repo` fails a file over the cap,
  a file that gains a comment, and a file that shrinks the frozen list unless the line is removed
  with it. Above the cap, split by responsibility and re-export the moved names (`pub use`) so every
  importer keeps resolving; never split by line number and never change a signature to fit.
- **Folders by the product's vocabulary**, one module per file: a verb that grows becomes
  `src/verbs/<verb>/` with its parts beside it, not a second flat file next to the first.
- One subject per commit, Conventional Commit subject, no attribution trailers.
- The pull request body has four headings: What changed, Why, How it was verified, Checklist. `medha pr`
  renders it.
- `cargo fmt --all --check`, `cargo clippy --all-targets --all-features -- -D warnings`,
  `cargo test --locked`, `cargo xtask check-repo` and `bash tests/run.sh` before pushing. The suite
  includes the guardrail map: every exit code in `src` has a row in `docs/guardrails.md` or is
  allowlisted and it fails when a new one appears without a row.
- Prose is English, no em dashes and never a comma before "and".
- Claim before the first write. Release with `medha done --release` when the work moves elsewhere,
  instead of closing a task that did not finish.
- Never force-push a branch somebody else is pushing to.

## 8. Where the details live

| File | It answers |
|---|---|
| `docs/protocol.md` | the ledger format: tasks, statuses, fields |
| `docs/workflow.md` | the day to day: track, request, run, review, housekeeping |
| `docs/github.md` | the pull request side: settings, protection, auto-merge, failures |
| `docs/review-contract.md` | what a reviewer is allowed to block on |
| `docs/guardrails.md` | every refusal and its exit code |
| `docs/configuration.md` | every config key and its default |
| `docs/loop.md`, `docs/nightly.md` | the unattended round |
| `docs/bench.md` | a closed task copied into trials, and the report that compares them |
