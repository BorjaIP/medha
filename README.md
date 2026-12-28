<div align="center">

<img src="docs/images/hero-neutral.jpg" width="100%" alt="Medha, a task ledger any agent can sign: a girl with cables running from her head into a wall of dead machines, in near-black.">

# Medha

**Done is not a claim. It is a receipt.** You write the intent and what would prove it; agents find the
way there. Medha keeps both as plain Markdown in your vault, and an agent's task cannot close without a
link to the evidence.

> A task does not close on the agent's word, the same way nobody is hired on one.

[![release](https://img.shields.io/github/v/release/BorjaIP/medha?filter=!nightly)](https://github.com/BorjaIP/medha/releases)
[![tests](https://github.com/BorjaIP/medha/actions/workflows/tests.yml/badge.svg)](https://github.com/BorjaIP/medha/actions/workflows/tests.yml)
[![license](https://img.shields.io/github/license/BorjaIP/medha)](LICENSE)
[![Obsidian](https://img.shields.io/badge/Obsidian-community-7C3AED?logo=obsidian&logoColor=white)](https://community.obsidian.md/plugins/medha)
[![Hermes](https://img.shields.io/badge/Hermes-marketplace-black)](https://hermesagent.com/marketplace/medha)

</div>

<p align="center">
  <a href="https://borjaip.com/medha/">Website</a> ·
  <a href="CHANGELOG.md">What changed</a> ·
  <a href="docs/protocol.md">The protocol</a> ·
  <a href="FOR-AGENTS.md">Set it up</a> ·
  <a href="AGENTS.md">Rules for agents</a>
</p>

![An agent claims a task, the board changes and the Run and Trace lines land](docs/images/demo.gif)

![The Medha board in Obsidian](docs/images/board.png)

Medha keeps one Markdown note per project in your Obsidian vault. Each project is a folder:
`project.md` is the ledger, `logs/` keeps the receipts by date and `notes/` the durable
knowledge by subject. Each task records the intent, the acceptance, when it ran (repository,
branch, base commit) and a trace that points to the evidence. **No service, no port, no
database**: the vault is the ledger.

## Why

You run agents all day across Claude Code, Codex and Hermes. Each one leaves a trace in a
terminal you closed. The work happened; the record did not survive and a week later you
cannot answer *what did they actually do?*

Medha answers that with the smallest possible thing: who did it, how, when and what proves
it.

- **Your method, not theirs.** TDD, a spec tool, the flow your harness ships or none: you
  state the outcome, and the receipt is the same whatever drove the work.
- **Markdown all the way down.** No database, no port, no daemon: one project, one note, in
  the vault you already open.
- **The board is for you.** Totals, the review queue, what each agent is working on. The
  agent never needs to look at it.
- **Who signs is your policy, not the tool's.** Review first is the default; a project can
  declare otherwise with `land.threshold` and `land.transport`, and then `medha queue --land`
  closes a task whose `confidence` reaches the bar, over a pull request, a push or nothing at
  all. The receipt is required either way, so a loop signs nothing it cannot prove.

![Left, what the agent does; right, what Medha records](assets/flow.svg)

## Intent, goal, acceptance, loop

Medha fits **intent-driven development**. The term has no single definition; here it means that a
person writes the outcome, the limits and the proof, and the agent chooses the steps. Medha does not
need a spec or a list of steps to start.

| | What you write | Where it lives |
|---|---|---|
| **Intent** | why it matters and what must stay true | the task's `**Description:**`, or a note when it needs more room |
| **Goal** | the outcome, in one line | the task's `**Title:**` |
| **Acceptance** | what proves it, each item naming the command that decides it | the task's `**Acceptance:**` |
| **Check** | the command Medha runs to judge the work | `verify.md`, written or approved by a person |

```bash
medha add "Search answers in under 200 ms" --project atlas --owner agent --slug fast-search \
  --description "People leave when search feels slow. Results must not change." \
  --acceptance '1. `bash tests/latency.sh` exits 0.'
```

Then the loop runs, and it ends with you:

1. **Work.** `/medha-run task:fast-search` hands the task to your agent, which works it with its own flow.
2. **Verify.** `medha verify` runs the check and writes the result on the task. The agent can ask for
   the check but cannot pass in another command.
3. **Review.** `medha review` refuses work without a passing check or, when the project uses
   `verify: ci`, without its pull request.
4. **Close.** You accept it or send it back with a reason. A project can also let proven merges close
   by themselves.

When one attempt is not enough, add `mode::goal` to the task line and a `stop:` command to the
project's `loop.md`:

```bash
medha run --project atlas --goal fast-search --iterations 8 --budget 25m --harness hermes
```

Each iteration starts a fresh agent on the same branch. The loop ends when `stop:` exits 0, or earlier
on a budget, a stalled number or the iteration limit. Reaching the goal never closes the task: it goes
to review if the check passes, and is blocked if not. `--harness` needs a driver declared in your [configuration](docs/configuration.md);
[goal mode](docs/loop.md#goal-mode) has the rest.

## Install

One line for the assistant you already use. Where the harness ships a plugin, that is the
whole install.

| | Assistant | One line |
|---|---|---|
| <img src="docs/images/icons/hermes.png" width="16" height="16" alt=""> | **[Hermes](https://hermesagent.com/marketplace/medha)** | `hermes plugins install medha` |
| <img src="docs/images/icons/claude-code.svg" width="16" height="16" alt=""> | **Claude Code** | `/plugin install medha --marketplace BorjaIP/medha` |
| <img src="docs/images/icons/codex.svg" width="16" height="16" alt=""> | **Codex** | `codex plugin marketplace add BorjaIP/medha`<br>`codex plugin add medha@medha` |
| <img src="docs/images/icons/pi.svg" width="16" height="16" alt=""> | **Pi** | the prompt below |
| <img src="docs/images/icons/opencode.svg" width="16" height="16" alt=""> | **OpenCode** | the prompt below |
| <img src="docs/images/icons/grok-bot.png" width="16" height="16" alt=""> | **Grok Bot** | the prompt below |
| <img src="docs/images/icons/obsidian.svg" width="16" height="16" alt=""> | **[Obsidian](https://community.obsidian.md/plugins/medha)** | search *Medha* in the community plugin store |

Or hand it to the agent, which is the same thing with fewer steps:

```text
Install Medha from https://github.com/BorjaIP/medha. Read its README, add the
skills for this session and stop when `medha status` passes.
```

The `medha` binary alone, with no Rust toolchain, comes from the latest release: `sh install.sh` on
Linux x86_64 and macOS, `powershell -File install.ps1` on Windows. Both check the archive against
the release's `SHA256SUMS`, take `--dry-run`, and read `MEDHA_RELEASE_BASE` and `MEDHA_INSTALL_DIR`.

For a harness with nothing but a shell, `medha init --skills <DIR>` writes the nine
`SKILL.md` files under `<DIR>/<skill>/SKILL.md`, straight from the binary: no clone, no
network, and `<DIR>` must already exist.

```bash
medha init --skills ~/.claude/skills
```

Nothing else is copied: the skills call `medha` verbs and the binary is the runtime.

## Requirements

Two tools are needed for the ledger to work, and two are optional because only some choices
need them.

| Tool | Needed for | Without it |
|---|---|---|
| `git` | every receipt: the `sha:` is proved an ancestor of `origin/main` | no receipt can be proved, so nothing closes itself |
| `bash` | the `command:` line of `verify.md` | `medha verify` cannot run the acceptance |
| `gh`, authenticated | `medha pr` and `land.transport: pr` | use `land.transport: push` or `none`, and open the pull request yourself |
| a reviewer that writes `.medha/review.json` | the confidence score reaching `land.threshold` | the review counts as absent and costs 25 points |

Medha does not call any reviewer. The file is the contract (`docs/review-contract.md`), so
PR Agent, Toro, CodeRabbit, a second model or you writing it by hand all count the same: whatever
writes a `verdict` next to the work is the reviewer. The same holds for the test framework and
for the flow a harness runs; Medha records what happened and never chooses either.

## Setup

There is nothing to run by hand: paste this where your agent reads its rules and it knows
where the ledger is and which skill to launch. `~/.config/medha/config.md` holds one line
with `vault: /path/to/your/vault`; the first skill asks for it if it is missing.

```text
This vault keeps a Medha ledger in medha/<project>/project.md.

- No ledger yet: /medha-init.
- Work to start: /medha-run "<the outcome I want>". Opens the
  task, works it with your own flow, fills the receipt.
- Something found on the way: /medha-track.
- What needs me: /medha-daily. Is it coherent: /medha-status.
- Receipt from git when the project has one: repo, branch,
  base, commits. Without git, leave repo and branch empty and
  point the Trace at the files or notes that changed.
- Never mark a task done: /medha-done is mine. Never reopen
  one. Never write a date or a test you did not read.
```

That is the whole configuration: the agent knows the commands, you keep the decision.
No hook, no wrapper, no service to keep alive.

## Documentation

Everything else is a file away and your agent can read it for you.

| | |
|---|---|
| [concepts](docs/concepts.md) | what a task is and what the ledger is not |
| [comparison](docs/comparison.md) | how it sits next to Backlog.md, Task Master and Beads |
| [protocol](docs/protocol.md) | the exact Markdown format, fields and rules |
| [workflow](docs/workflow.md) | the loop from request to archive |
| [loop](docs/loop.md) | goal mode, budgets, boundaries and every way a run stops |
| [skills](docs/skills.md) | every skill and what it does |
| [harnesses](docs/harnesses.md) | exact commands per harness and what is verified |
| [ci](docs/ci.md) | every job a pull request runs, how long it takes and what its red means |
| [bench](docs/bench.md) | one closed task copied into trials, and the report that compares them |
| [hidden acceptance](docs/hidden-acceptance.md) | the reward-hacking threat model, the policy and a review checklist |
| [configuration](docs/configuration.md) | every setting and its default |
| [faq](docs/faq.md) | receipts, Markdown vs a database, Windows, Syncthing, locks |
| [changelog](CHANGELOG.md) | what changed in each version |

## License

MIT.
