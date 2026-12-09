# Delegation

Four writers touch this repository and the vaults Medha runs on. This page says who may write what. It is a contract, not a gate: only the refusals listed in [guardrails.md](guardrails.md) are enforced by a file, and every other "never" below is a wish that the writer is asked to keep.

| Writer | May read | May write | Never |
|---|---|---|---|
| **The person** | everything | the vault, the repository (`main` included), branch protection | |
| **A delegated coding agent** (Claude Code in a worktree) | the repository and its worktree's own branch | commits, pushes of its own branch, a pull request | `main`; `.github/workflows/` in the same push as product code; the vault; a secret |
| **The vault agent** (Lilith / Hermes) | the vault, `pkm/medha/*/project.md`, the specs | notes, receipts, board lines | the repository's `main`; `scripts/` outside a pull request it opened itself; a push |
| **Medha at runtime** | `medha/<project>/project.md`, `medha/<project>/loop.md`, `.medha/` (created on first round), the locks | task lines, receipts, budget lines, `medha/<project>/loop.md` counters, locks | its own source; `done`, because closing is `scripts/medha-review.sh` with a receipt, invoked by a person |

The person is the only row with an empty "Never": they are the override of last resort. Every override in [guardrails.md](guardrails.md) ends with somebody, and branch protection does not bind an administrator.

`.medha/` sits in the vault's project folder, beside `loop.md`, not in this repository.

One "never" is weaker than it reads: `medha done` and the `medha_done` tool close a task without running `scripts/medha-review.sh`, so "never `done`" holds for the scripts and the loop, not for the Python package or the Hermes plugin. They do apply its rules (see below), but they are a second implementation of them.

## One owner per operation

Every change to the status of a task has one script that owns it. A copy elsewhere either
calls the owner or refuses what the owner refuses; it never has rules of its own. The Python
package ships without the scripts, so its copies are checked against the owner by
`tests/writers-test.sh`, which runs both on the same note and compares the result.

| Operation | Owner | Other writers | Refuses |
|---|---|---|---|
| backlog to in-progress | `scripts/medha-start.sh` | `start_task()` (`medha start`, `medha_start`) | done task, unmet or external `blocked_by`, review cap, spent budget (Python; the runner checks it in the shell) |
| in-progress to review | `scripts/medha-review.sh --review` | none: the skill calls it, nothing else writes `status::review` | no passing receipt, no Baseline, a red Baseline with a pass on the same commit |
| review to done | `scripts/medha-review.sh --accept` | `accept()` and `done_task()` (`medha done`, `medha_review`, `medha_done`) | not in review, no Trace, failed or stale verdict, no lesson. A task of `owner::me` closes from any open status |
| review to in-progress | `scripts/medha-review.sh --back` | `back_task()` | not in review, no reason. Both write the `**Rejected:**` line and the `reopened` log line |
| done to the log | `scripts/medha-log.sh archive` | none | not done |
| every log line | `scripts/medha-log.sh event` | the Python writers call it when `scripts/` is beside the package, and write the same line otherwise | a secret is dropped or redacted |

`done_task()` is not a rule set of its own: it writes the Trace and Run it was given and then calls
`accept()`, putting the note back when `accept()` refuses. A baseline is measured only by
`medha-start.sh`, so a task started by the Python package has none and `--review` refuses it until
`medha-start.sh <note> <slug> --no-baseline "<reason>"` says why.

## Rules

- One owner per shared file inside a batch: `CHANGELOG.md`, `tests/run.sh` and `docs/protocol.md` are integrator-owned, so parallel branches append and the integrator merges.
- A delegated agent works in `~/projects/medha-worktrees/<name>`, never in the shared checkout, whose local branch is `feat/distill` and was 20+ commits behind `main` on 2026-12-08.
- `.github/workflows/` is edited in its own pull request, so a workflow change can be reverted without reverting product code.
- The vault is never carried in a pull request, and the one place that refuses on it is `scripts/check-pr-body.sh`, which rejects an unticked no-vault box but reads no diff, while `scripts/medha-pr.sh` ticks that box itself.

## Review routing

`.github/CODEOWNERS` says who is asked to review each root path. It blocks nothing, on purpose: the repository has one owner, so `require_code_owner_reviews` is off and `main` requires 0 approvals. Both are GitHub settings rather than files here, so no test notices when they change.
