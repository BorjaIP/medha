# Protocol Specification

> This document is **agent-agnostic**. Any agent or script can implement a Medha adapter by following this contract alone. No Obsidian plugin, HTTP API, or shared runtime is required.

A Medha project file records **what was asked, when it ran and where the evidence is**. See [concepts](concepts.md#terms-in-the-ledger) for how the task fields fit together.

Validate any project file with `medha lint <project.md>`. Read a digest with `medha index <project.md>` (section 10); write logs with `medha log event` (section 8).

What refuses what is listed in [guardrails.md](guardrails.md): one row per guardrail with its scope, the file that enforces it, the signal a refusal produces, who may override it and what it does not cover. The table is the index; the sections below define the behaviour. A row without a signal is a bug in the row.

---

## 1. Configuration Resolution

Before any operation, an adapter must resolve the vault path:

1. Read `${XDG_CONFIG_HOME:-$HOME/.config}/medha/config.md`.
2. Parse the `vault` field from the YAML frontmatter.
3. Use that path as the vault root for all subsequent file operations.

If the config file does not exist, run first-time setup: ask the user for the vault path, write `config.md`, then proceed.

---

## 2. Project File

Each project has **one ledger file**: `<vault>/medha/<slug>/project.md`.

```markdown
---
title: Sample
project: sample            # kebab-case slug, machine-readable
status: active             # active | paused | done | archived
repo: /home/user/projects/sample   # optional, absolute path of the code repository
tags:
  - project
---
# Sample

> One-line description.

---

## Tasks

- [ ] #task owner::agent status::backlog priority::medium type::chore slug::tidy-readme
  **Title:** Tidy the README
  **Description:** Fix typos and broken links.
```

A file is a Medha project if its frontmatter has `project:` and `status:`. The filename is not canonical; the `project` field is. Everything below `## Tasks` is task lines and their indented blocks. There are no other required sections.

The ledger is that one file. Its folder also holds two optional subfolders: `logs/` for receipts by date (section 8) and `notes/` for knowledge by subject (section 9). Neither is required for a project to be valid.

### 2.1 The root

Everything Medha reads or writes lives under `<vault>/medha/`. An adapter must never write
outside it and must never assume the vault keeps its private material in a folder called
`private` or any other name: the root is relative to the vault and the vault is whatever the
config says it is.

```text
<vault>/medha/
├── <project>/project.md      the board
├── <project>/logs/           receipts by date
├── <project>/notes/          knowledge by subject
├── sessions/<harness>/       transcripts of other agents, never written by hand
├── journal/                  one curated note per session worth keeping
└── inbox/                    proposals awaiting a person
```

`sessions`, `journal`, `inbox`, `templates`, `logs` and `notes` are reserved and cannot be
project slugs. Nothing outside `medha/` is written by Medha. Medha cannot know whether a vault
is published, so keep `sessions/` out of anything that is: that is how a transcript is kept off a
website.

---

## 3. Task Line

A task is a checkbox line followed by indented blocks.

```
- [ ] #task owner::agent status::review priority::high type::fix slug::fix-login
```

Fields use `key::value` syntax. Order is not significant. All five are required.

| Field | Values | Notes |
|---|---|---|
| `owner` | `me` \| `agent` | Who does the work. |
| `status` | `backlog` \| `in-progress` \| `review` \| `done` \| `blocked` | See section 5. |
| `priority` | `high` \| `medium` \| `low` | |
| `type` | `feature` \| `fix` \| `research` \| `review` \| `chore` | |
| `slug` | kebab-case, unique within the project | Stable task identity. Pattern: `^[a-z0-9]+(-[a-z0-9]+)*$`. |
| `blocked_by` | `slug[,slug...]`, optional | Tasks in the same project that must be settled first, or `external:<name>` for something only the owner can change (a credential, a decision, a third party). An unknown slug or a cycle is a lint error; an `external:` entry is not and keeps the task out of `ready` for ever, because no run can make it true. |
| `milestone` | kebab-case, optional | The milestone this task belongs to, declared in `loop.md`. |
| `mode` | `goal`, optional | `medha add --goal` sets `mode::goal` to opt an agent task into [goal mode](loop.md#goal-mode). Only `medha run --goal <slug>` requests iteration. Reaching the goal does not close the task (D14). |
| `budget` | `80k,25m,3a,120c,5usd`, optional | The caps `medha exec` enforces. See [The budget](#the-budget-budget). |
| `model` | `haiku`, `sonnet`, `opus` or `top`, optional | The most expensive tier that may run it. `medha start` refuses a run above it unless `--escalate "<reason>"` is passed, and that only after two failed fixes. The project default is `model:` in `loop.md`. See [The tier](#the-tier-model). |

The checkbox mirrors the status: `- [x]` if and only if `status::done`; every other status uses `- [ ]`.

Parsing rule: extract tokens with `/\b(\w+)::(\S+)/g` from the checkbox line.

---

## 4. Blocks

Blocks are indented by two spaces and follow the task line. Order: Title, Description, Acceptance, Check, Scope, Run, Worktree, Trace. `**Worktree:**` is written by `medha start --worktree <path>` after `**Run:**`, `**Baseline:**` by `medha start` after it, and `**Budget:**` by the runner at the end of the block, as is `**Plan:**` by [the loop](#the-loop).

A blank line does not close a task: a `**Field:**` below it is still that task's, until the next unindented line. One with no task above it is an error of `medha lint`.

```
  **Title:** <imperative string>
  **Description:** <free text>
  **Acceptance:** <definition of done>          (optional)
  **Check:** id: <kebab> · kind: <command|file-exists|file-contains|manual> · …  (optional, backlog only)
  **Before you start:** ask up to five questions (optional)
  **Question:** <question> · answer: <answer>   (up to five, written by medha start --ask)
  **Scope:** src/score.rs, docs/*.md             (optional, comma-separated globs)
  **Run:** started <YYYY-MM-DD HH:MM> · ended <YYYY-MM-DD HH:MM> · repo <path> · branch <name> · base <sha>
  **Worktree:** <absolute path of the git worktree this run works in>
  **Baseline:** <red|green> · exit <n> · <sha> · <YYYY-MM-DD HH:MM> · `<command>`
  **Trace:** [<label>](<link>) · engram <topic_key> · commits <sha, sha> · PR <#n or url>
  **Rejected:** <attempt> · <what was proposed> · <why it was refused>
  **Optimizing:** <what a failed run was actually pursuing, in one sentence>
  **Budget:** opened <YYYY-MM-DD HH:MM> · <caps> · spent <tokens> tokens, <calls> calls, <turns> turns, peak <tokens>, <seconds>s
  **Plan:** sha256:<64 hex> · <YYYY-MM-DD HH:MM>
  **Origin:** discovered by <slug> · run <id|unknown> · <harness> · <YYYY-MM-DD HH:MM>
```

`**Optimizing:**` is the sentence a failed run gave when asked what it was actually
pursuing. `medha exec --optimizing "<one line>"` writes it verbatim, with no stamp, when
the command it launched exits non-zero or a budget stops it; a run without the flag writes
no block at all. The next `medha exec` on that task prints the latest one as
`optimizing: <line>` before it launches anything, and `medha lint` warns, without failing,
on a task with more than one run and none.

The task’s `**Title:**` is the goal. Its `**Description:**` is the intent: why the work matters and what must stay true.
Both ordinary and goal runs write a worker brief in `.medha/briefs/<slug>.md`. Goal, Intent and Acceptance have separate sections. Intent copies the Description verbatim. Constraints lists `touch::`, `**Scope:**` and each applicable `boundary:` from `loop.md`; the section is omitted when empty.

`**Scope:**` is what a person declared the change would touch, as a comma-separated list of
globs: `*` stays inside one path segment, `**` crosses them. It is optional, and a task
without it loses only the scope half of the confidence penalty below; a task that already
exists is never rewritten to add one.

All dates use ISO format `YYYY-MM-DD HH:MM` (24 hour, local time). Segments are separated by ` · `.

A `start` given a body keeps it in the `**Run:**` line after the start time: `started <YYYY-MM-DD HH:MM> · <body>`. A body that already begins with `started ` is written as it is, so a caller that composes the whole line is not stamped twice.

A body is the receipt's address, so `--run` carries one only as ` · `-separated segments that include `repo <path>` and `branch <name>`. A body with neither is refused with exit **2** and `--run body names no repo and no branch`, because the text a command printed when it failed fits there and is not evidence of any work; a body that carries only one of the two is refused naming the segment it lacks. The status and the `**Run:**` line are left as they were.

`medha trace start` opens the run's snapshot and takes the repository from the directory it is called in, so a harness inside the worktree it just made passes no argument; `medha trace start <dir>` names another directory inside a repository. A directory that is not inside a git work tree is refused with `not a git repository: <path>` and exit 2, as before.

A run that had a tier to compare carries ` · tier:<requested>><actual>` after the harness, and
` · escalate <reason>` when the ceiling was overruled; a run that had none carries neither. See
[The tier](#the-tier-model).

### The gate: in-progress to review

A review is a claim that the work passes its own acceptance command, so the transition is a
command and not an edit:

```bash
medha review <project> <slug>
```

In local mode (the default), review reads the last `**Run:**` and exits **6** unless it says `outcome passed`.
With `verify: ci` in project `loop.md`, a native run records `outcome ci · PR #7 https://github.com/o/r/pull/7` and names the same PR in `**Trace:**`. Review rejects a CI receipt outside CI mode or for another repository.
This is pending evidence, not a pass. Use `queue --accept-merged` or `done --merged` for merge proof. A live run blocks a closed unmerged PR or a failed required check; set `close: merged` for automatic closure on proof.

Local review also asks for the first half of that receipt, the [`**Baseline:**`](#the-baseline-the-other-half-of-the-receipt):
a task with a passing receipt and no baseline is refused with exit **5**
(`checks-fail-first: <slug> has no baseline`), and a red baseline whose pass is stamped on the
same commit is refused with exit **6**.

Hand-editing `status::review` is still possible and that is deliberate: a file cannot forbid an
edit. What it cannot do is stay quiet — `medha lint` warns for every review with no outcome and
returns **1** for a review whose receipt says `outcome failed`, because a review of known-broken
work is a claim, not a verdict.

### Rejected

Written by whoever sends a task back, one line per refused round and read before the next
attempt starts:

```
**Rejected:** 1 · commit abc1234 (PR #1) · resolved the conflict by deleting the test
```

Without it the third attempt is the first one again: the next run sees the criterion and not the
dead end, so it re-proposes what a reviewer already killed. `medha queue --back`
appends the line (idempotently: the same round twice is one line), `medha start` prints the
list before the work resumes and `medha lint` warns when a task has more than one `**Run:**` and
no rejection recorded.

### Before you start

A task that carries `**Before you start:**` is not claimed until it has at least one
`**Question:**` line and every one has an answer. `medha start --ask "<question>" --answer
"<answer>"` writes them (the n-th `--answer` answers the n-th `--ask`, up to five per task); an
`--ask` without its answer is still written, and the start then refuses with exit **3** and the count
of open questions, before the status or the `**Run:**` line change. Asking the same question again
with an answer rewrites its line instead of adding one. A task without the block starts as before.
`medha review` prints the anti-vision of the project, the Acceptance and every question with its answer, so whoever checks the acceptance reads what failure looks like and quotes what was decided before the work.

### Acceptance

Numbered items (`1.`, `2.`, ...) and, when the task reaches `review`, **each item names the
command that decides it, in backticks**:

```
**Acceptance:** 1. `bash tests/run.sh` exits 0. 2. `medha status` exits 1 on a broken vault.
```

"The board shows the tasks" is a wish: nothing can decide it, so a run that fails it and a run
that passes it look the same in the receipt. `medha lint` warns per item that names no command,
with the slug and the item number and never fails the file: a board written before this rule
must not go red on the day it lands.

### Check

`**Acceptance:**` states intent; `**Check:**` states what decides it. One line per check, keys
separated by ` · `, and the block sits after Acceptance:

```
**Check:** id: fmt · kind: command · run: cargo fmt --all --check · timeout: 120
**Check:** id: guide · kind: file-exists · path: docs/guardrails.md
**Check:** id: readme · kind: file-contains · path: README.md · text: Chakshu
**Check:** id: changelog · kind: manual · required: no · title: El cambio está en CHANGELOG.md
```

`id` is required, kebab-case and unique within the task; `kind` is required and one of
`command`, `file-exists`, `file-contains` or `manual`; `title`, `required` (`yes` by default) and
`timeout` are optional, and `run`, `path` and `text` belong to their own kind. An unknown key, a
missing one, a duplicate `id`, a non-kebab `id` or a value carrying ` · ` is refused. Evidence is
fixed by the kind and never declared, because a declared evidence field is prose again.

The lines are written while the task is in `backlog`, with `medha add --check "<line>"` or
`medha acceptance <project> <slug> --check "<line>"`; past `backlog` both refuse with exit **3**.
`medha start` freezes them: the `**Baseline:**` line gains `checks:<12 hex>` over the canonical
`## Checks` of `verify.md` plus the task's lines, and `medha run` lists them in the brief under
`## Checks`. `medha lint` warns, and never fails, when a task in `review` has an Acceptance and no
Check.

### Run

A [board run](loop.md#running-the-board) with a valid `loop.md` and no open round records one
`**Round:**` start, `**Round-baseline:**` and `**Round-end:**` in `.medha/loop-log.md`.
The runner checks [loop stops](#the-loop-stops) between tasks. These project-level readings
are separate from each task's `**Run:**` receipt.

Written when execution starts and completed when it ends.

- `started` is set when the task moves to `in-progress`. `ended` stays empty until execution stops (`ended` with no value).
- `repo` is the absolute path of the working repository; `branch` is the branch the work was done on: set to the current branch at start and updated at finish to the branch the work ended on.
- `base` (optional) is the short sha of `HEAD` when the run started; commits in `**Trace:**` are those after it. Resuming a run keeps the original `started` and `base`.
- Values come from deterministic commands (`date`, `git rev-parse --abbrev-ref HEAD`), not from model self-report.

`medha verify` writes `ended <ts>` into the receipt, right after the start, every time it judges a
run, and a later verify replaces it instead of adding a second one. A task left in review therefore
carries the duration of the run that produced its receipt, which is the number `medha bench report`
reads; nothing has to close the task for the span to exist.

`medha start --worktree <path>` records the worktree the run works in on the `**Worktree:**` line right after the run. Without the flag no line is written, and `medha cleanup` reads the `checkout:` of the run instead.

### Trace

Pointers to the evidence. Everything after the link is optional except where noted in section 5.

- **Link:** a task document or other artifact. For a repository document, use its relative path as the label (for example `docs/tasks/fix-login.md`) and the full path as the target. On WSL, `wslpath` can translate the target for Windows tools.
- `engram <topic_key>`: an optional pointer if the team mirrors the document in Engram.
- `commits <sha, sha>`: short commit hashes produced by the work, from `git log`. May be empty only for `owner::me` tasks.
- `PR <#n or url>`: pull request, from `gh pr list`, when one exists.

Without a task document, link a changed file or a note, or omit the link when the commits carry the evidence.

Set `trace.docs: docs/tasks` in [config.md](configuration.md) to snapshot regular `.md` files directly inside that repository-relative directory. `medha trace start` reports `doc_snapshot` (JSON: `doc_snapshots`). `medha trace finish` reports new or changed files as `doc` (JSON: `docs`); `--slug` lists the matching document first even when unchanged.

With the key unset, no documents are captured except for the 0.7 compatibility fallback: if `odd/tasks/` exists, Medha snapshots it, warns once per invocation on stderr and also prints `odd_snapshot` and `odd_doc` (JSON: `odd_snapshots`, `odd_docs`). Add `trace.docs: odd/tasks` to keep that directory without the warning or aliases. Finish reads either snapshot prefix.

### The budget: `budget::`

A run needs a stop that is not the model's own judgement. A person puts the caps on the task
line:

```
- [ ] #task owner::agent status::in-progress priority::high type::feature slug::x budget::80k,25m,3a,120c,5usd
```

| Dimension | Written as | Counted from |
|---|---|---|
| tokens | `80k`, `1.5m`, `80000` | `usage.input_tokens + usage.output_tokens` of each JSON line the command prints (also `message.usage` and `result.usage`) |
| wall | `90s`, `25m`, `2h` | elapsed time since launch |
| attempts | `3a` | every `· back:` in `**Run:**` plus every `**Rejected:**` line, counted before launch |
| USD | `5usd`, `12.5usd` | [Reported launch cost](configuration.md#declared-drivers) in dollars, from 0 to 10000 with at most two decimal places |
| calls | `120c` | every `"type":"tool_use"` node of those JSON lines |

Any subset, in any order; standalone `medha exec` enforces only declared caps. `m` means both minutes and
millions, so the decimal point decides: `25m` is minutes, `1.5m` or `2.0m` is tokens. A
dimension that cannot be read, is zero (except USD) or is repeated is a `medha lint` error, never a default.

Each `medha run` driver launch, including a fallback or goal iteration, has a 60-minute deadline
even when it reports no usage. The top-level `task-wall:` in `loop.md` and the wall cap in
`budget::` (or `--budget` if no task budget is declared) can only shorten it. At expiry the
runner kills the process group, spends the attempt and records `deadline` in the journal and blocked task.

`medha queue --back` writes both a `· back:` and a `**Rejected:**` line, so one send-back
made with it spends **two** attempts. Size `attempts` with that in mind.

```bash
medha exec <project.md> <slug> -- <command...>
```

| Exit | Meaning |
|---|---|
| 0 | The command finished inside every budget. Its own exit status is printed, not returned. |
| 1 | The task was not found. |
| 2 | Usage, or the run could not be set up. |
| 3 | The task is not `in-progress`. |
| 4 | A cap (`budget::`, `turns::`, `maxturn::`) cannot be read; nothing was written or launched. |
| 8 | A budget stopped the run, or refused to start it. |
| 130 | The runner was interrupted; the command was killed. |

The command runs in its own process group, in the current directory, with stdout and stderr
appended to `.verify/<slug>.runs.log` beside the project note. The vault lock is held only to
write the `**Budget:**` line, never while the command runs. A new run replaces the line.

**A stop is `blocked`, never `review`.** The line ends in
`stop tokens|wall|calls|turns|turn-size · <spent>/<cap>` and the process group is killed. A task
whose attempts are spent is refused before anything starts: the line says `stop attempts · N/M`, the status
stays `in-progress`, and `medha start` refuses it with exit 8 and the same
`refused: attempt N of M`. Finishing inside budget never moves the status: `medha verify`
decides whether the work reaches review.

A dollar cap is checked after the command exits. At or above it the task is blocked with
`stop usd · $2.00/$1.00` and exit 8. Otherwise the spend line includes the cost after calls,
such as `$0.75`. Missing cost under a dollar cap is `unknown usd`, not zero: the task cap cannot
be enforced, but a round with a dollar cap stops before the next launch.

Tokens and calls are only as good as what the harness prints. A harness that reports no usage
is recorded as `unknown`, not zero, and without JSON usage both caps are unenforced. The line also
carries the two numbers the turn caps already meter, as `2 turns, peak 900`: the largest context a
single turn loaded, so the receipt states the whole equation and not just its first half. A stream
that reports no usage leaves tokens, calls and peak `unknown`, and its turn count is whatever the
stream printed. `medha loop check` sums those `spent` lines, and a round that holds an `unknown` is
`unknown/<cap>`, not zero, and stops. Lines that repeat one `message.id` count once, and a
`"type":"result"` event is the total of the run, not one more turn.

### The turn caps: `turns::` and `maxturn::`

A run is billed as price × tokens per turn × turns, and `budget::` has no word for two of the
three. Two more fields on the task line cap them, both counted from the same JSON the harness
prints and never from the transcript or from the size of the text:

```
- [ ] #task owner::agent status::in-progress priority::high type::feature slug::x turns::12 maxturn::120k
```

| Field | Written as | Counted from |
|---|---|---|
| `turns::` | a whole number, 1 or more | one assistant message per turn, with or without a usage block, deduped by `message.id`; a `"type":"result"` event is the total of the run, not one more turn |
| `maxturn::` | `120k`, `1.5m`, `120000` | `input_tokens` plus the cached prefix (`cache_read_input_tokens`, `cache_creation_input_tokens`) of a single turn: the context that turn loaded, not the sum of the run |

The runner writes both fields and counts them; an agent never types a turn count into the board.
A turn past `turns::` stops the run with `stop turns · 13/12 · range 1-12`. A turn that loads
more than `maxturn::` stops it with `stop turn-size · 2400/1000 · loaded by Read /repo/src/lib.rs`,
the tool and the file or command the stream says carried it, and drops that suffix when the stream
names no tool. Both stops are exit 8 and leave the task **blocked**, never `review`, and both print
the same words on stdout (`budget: <slug> stopped on turns|turn-size at …`).

What the numbers cannot see: a stream that reports no `input_tokens` leaves `maxturn::`
unenforced, and turns are only as good as the messages the command prints. A harness that emits
one line per chunk rather than per message counts each chunk as a turn, so `turns::` is a cap
on what the stream says, not on the model's own count. An OpenAI-compatible stream already
counts the cached prefix in `input_tokens`, so summing the cache fields with it doubles the
load and `maxturn::` trips at half the context.

### The tier: `model::`

A run is billed as price × tokens per turn × turns, and the turn caps have nothing to say about the
first factor: the price of the model. Routing is the first term of the equation, and a task that
does not name one is routed by whatever the harness happens to be on. One field puts a ceiling on it:

```
- [ ] #task owner::agent status::in-progress priority::high type::feature slug::x model::sonnet
```

| Written as | Means |
|---|---|
| `model::haiku` | only the cheapest tier may run it |
| `model::sonnet` | a run on `sonnet`, `haiku` or below is fine; `opus` and `top` are refused |
| `model::opus` | `top` is refused |
| `model::top` | any tier may run it, which is the same as declaring nothing |

The four names are ordered by price, `haiku < sonnet < opus < top`, and a value that is not one of
them is a `medha lint` error, never a default. A task overrides the project default in both
directions.

**The default tier is `model:` in the frontmatter of `loop.md`**, for every task of the project that
declares none of its own:

```
---
project: medha
model: sonnet
---
```

A project that declares neither leaves every tier allowed: the default is no ceiling, and that is
deliberate, because a project that never thought about its tier should not be given one by a
command. A task may set a tier the project does not allow downward (a chore at `model::haiku` in a
project at `model::opus`); the ceiling is the task's own first.

```bash
medha start <project.md> <slug> [--tier haiku|sonnet|opus|top] [--escalate "<reason>"]
```

The tier a run is **on** is `--tier` when it is passed, and otherwise the model of `--harness
<type>:<model>` when that model is one of the four names (`--harness claude-code:opus`). A run above
the ceiling is refused with exit **6** before anything is written, and `--escalate "<reason>"`
overrules it. The reason is one line and it is recorded: an escalation nobody had to justify is a
routing mistake with a receipt.

Escalation has a rule: **only after two failed fixes on the tier below.** `--escalate` is refused
with exit **6** until the task carries two `**Rejected:**` lines, one per refused round, and the
refusal says how many it counted. Below the ceiling, or with no tier to compare, `--escalate` is a
usage error (exit **2**): there is nothing to overrule.

The **Run:** line records both halves of the comparison, ` · tier:<requested>><actual>`, so the
receipt says what the task allowed and what the run actually was. When neither `--tier` nor the
harness names a tier the pair reads `tier:sonnet>unknown`: the launcher does not guess what it
cannot see. ` · escalate <reason>` follows the pair when the ceiling was overruled.

What the pair cannot see: a harness whose model is not one of the four names and a caller that
passes no `--tier` are not compared at all, `medha track` continues a task without asking its tier,
and the `**Rejected:**` lines do not say which tier each refused attempt ran on.

---

## 5. State Machine

```mermaid
stateDiagram-v2
    [*] --> backlog
    backlog --> in_progress : run starts
    in_progress --> review : run ends
    in_progress --> blocked : cannot continue
    review --> done : me accepts
    review --> in_progress : me requests changes
    blocked --> backlog : me unblocks
    done --> [*]
```

`in_progress` is written `in-progress` in files.

| Transition | Who | Meaning |
|---|---|---|
| `backlog -> in-progress` | agent or me | Execution starts. |
| `in-progress -> review` | agent | Execution ended; the human should look at the result. |
| `in-progress -> blocked` | agent or me | Execution cannot continue. |
| `review -> done` | me | Result accepted. |
| `review -> in-progress` | me | Changes requested; execution resumes. |
| `blocked -> backlog` | me | Unblocked and queued again. |
| `any -> blocked` | me | Blocked for external reasons. |

`review` means "look at the result", not "the result is correct". There is no approval gate before execution.

### Derived states (never written)

Two states are computed at read time and never appear in the file:

| State | Meaning |
|---|---|
| `ready` | `backlog`, owned by an agent and every `blocked_by` settled |
| `waiting` | `backlog` with at least one blocker still open |

A blocker is **settled** when it is `done`, or when it is `review` with a passing receipt
(`outcome passed` in its `**Run:**`). Requiring `done` alone would deadlock an unattended night,
because nothing is closed while no human is awake; accepting a bare `review` would let unverified
work unblock its children. `medha ready` returns the ready queue in priority order.

### Status rules

| Status | Requirement |
|---|---|
| `in-progress` | Has a `**Run:**` block with `started`. |
| `review` | Has a `**Trace:**` block and a `**Baseline:**` line. |
| `done` | Has a `**Trace:**` block and the checkbox is `[x]`. A missing `**Baseline:**` is a warning. |
| any other | Checkbox is `[ ]`. |

`owner::me` tasks may be `review` or `done` without a `**Trace:**` block; when present, their `commits` may be empty. For `owner::agent` tasks the linter requires the block to exist.

`backlog -> in-progress` is a write, not a promise: `medha start <project.md> <slug> [run-body]`
(or `medha_start` in the Hermes plugin) sets the status and stamps `started` before the work
begins. Without it the board keeps saying `backlog` for the whole execution and a stuck task
looks exactly like an untouched one.

The start is also the claim. A second `medha start` on a task that is already `in-progress` is
refused with exit 3 and writes nothing, so two agents cannot take the same task; `--resume` takes
it over on purpose and never revives a `done` one. A task that still waits on its `blocked_by::` is
refused with exit 3 too, and `--resume` does not skip that.

The review queue has a cap, and the start is where it holds. Before an `owner::agent` task
moves to `in-progress`, the tasks of the same project in `status::review` are counted; at or
above the cap the start is refused (`medha start` exits 7,
`board.start_task()` raises `WipCapError`), naming the tasks in review and the command that
lists the queue. The cap is `review_wip_cap:` in the frontmatter of `project.md`, 5 when it is
not set. It is soft: `--override-wip "<reason>"` starts the task
anyway and appends `override-wip: <slug> · <reason> · <date>` to `logs/<YYYY-MM>.md`, so an
override is a decision that can be counted later. A person's task (`owner::me`) is never
capped, and neither is a task that is already `in-progress`.

Add a `**Note:**` line to a task when `blocked` to record why.

### Verification: the command is written by a person

A `review` task settles the tasks blocked by it only when its `**Run:**` carries
`outcome passed` and only one thing may write that word: the verification runner,
`medha verify`. The command it runs is not an argument. It comes from
`medha/<project>/verify.md`, which the human writes, and the file names its author on a
`written-by:` line beside the command:

```markdown
# medha/atlas/verify.md
written-by: me
command: bash tests/run.sh
```

`written-by: me` is the only ordinary value. `medha verify` refuses a file that says
`written-by: agent`, and refuses one with no `written-by:` line at all, with exit **18**; either
refusal ends with the command that fixes it, `medha acceptance <project> --approve`, and
`medha lint` warns `unapproved-command` with the same command when the command is untrusted or
only proposed. An agent can **ask** for verification and cannot **choose** what verification means.
The exception is explicit: `trusted: true` on a line of its own makes an `agent` command runnable,
for a generated command a person has read and adopted.

**This is a declaration, not authentication.** Medha cannot tell who wrote a file. An
agent with write access to the vault can write `written-by: me`, and that line passes; the
rule refuses the agent that says so and makes the deception visible in the file, nothing
more. What actually stops an agent is a filesystem permission or a review of the commit
that touches `verify.md`, neither of which the ledger controls. `medha start` reads the
same line and records a `skipped` baseline instead of running an untrusted command, so the
two places that execute `verify.md` agree.

A command can instead be **approved**, which binds it to a hash:

```markdown
command: bash tests/run.sh
source: ci .github/workflows/tests.yml job suite
approved-by: me · 2026-12-13 14:05 · tty
approved-sha256: <sha256 of the canonical section, or of "command\nsource" when there is none>
```

`medha acceptance <project> --propose` derives a whole `## Checks` section and writes it with
`proposed-by:`; nothing in it is an approval and nothing runs it. It reads the repository in
`repo:`:

- **CI first.** Every `run:` step of a job named `test`, `tests`, `suite`, `ci`, `lint`, `check`
  or `rust` becomes one check, its `id` taken from the step `name:` when it has one. A step that
  starts with `rustup`, `apt-get`, `sudo`, `mkdir`, `corepack` or a package manager's
  `install`/`ci`, and a step that uses `${{ … }}`, is skipped as setup.
- **Otherwise the manifests**, as one union. `Cargo.toml` gives `cargo fmt --all --check`,
  `cargo clippy --all-targets -- -D warnings` and `cargo test --locked`. `package.json` gives
  `<pm> run lint`, `<pm> run typecheck` and `<pm> run build` for the scripts it has, and
  `<pm> test` for a `test` script, with `<pm>` taken from the lockfile or `npm`. `pyproject.toml`
  gives `ruff check .` with `[tool.ruff]`, `mypy .` with `[tool.mypy]` and `python3 -m pytest`
  with `tests/`, each prefixed `uv run` when `uv.lock` is there. `go.mod` gives
  `test -z "$(gofmt -l .)"`, `go vet ./...` and `go test ./...`. A `Makefile` gives `make lint`,
  `make test` and `make check` for the targets it has. Two checks that would share an `id` are
  told apart by their stack (`cargo-test`, `make-test`). A `docker-compose.yml` is reported and
  contributes no check, because services stay out of this version.

The section is one line per check, and each line is segments separated by ` · `:

```markdown
## Checks
- id: fmt · kind: command · run: cargo fmt --all --check · timeout: 120
- id: guide · kind: file-exists · path: docs/guardrails.md
- id: readme · kind: file-contains · path: README.md · text: Chakshu
- id: changelog · kind: manual · required: no · title: El cambio está en CHANGELOG.md
```

| Key | Rule |
|---|---|
| `id` | required, kebab-case, unique |
| `kind` | required: `command`, `file-exists`, `file-contains` or `manual` |
| `title` | optional, the text a person reads |
| `required` | `yes` (the default) or `no` |
| `timeout` | seconds, `command` only, default `MEDHA_VERIFY_TIMEOUT` or 1800 |
| `run` | `command` only, one line, the last segment |
| `path` | `file-*` only, relative, no `..`, inside the checkout |
| `text` | `file-contains` only, literal |

An unknown key, a missing one, a duplicate `id` or a value containing ` · ` is a contract error. A
proposal never overwrites a `command:` line or a section a person wrote, and a second proposal
replaces only the one it wrote. `medha acceptance <project> <slug>` lists one line per check, and
`--json` puts them in `checks`.

`medha verify` runs every `command` check of the section, in written order, each with its own
timeout (`timeout`, otherwise `MEDHA_VERIFY_TIMEOUT`, otherwise 1800 seconds), in the same checkout
and environment the single command used. A `file-exists`, `file-contains` or `manual` check is
parsed, reported as `skipped` with the reason, and never counted in `checks:` or reported as
passed; the pull request that runs that kind makes it gate. A `verify.md` with only a `command:`
line and no section is read as the single check `id: command`, so every project that was already
there keeps working.

`medha acceptance <project> --approve` prints the command and its source, asks for a `y` on
a terminal, and writes the two `approved-` lines; `--approve --command "<cmd>"` replaces the
command first and writes `source: person`. With no terminal on stdin it refuses with exit **18**.
Once `approved-sha256:` is there, `medha verify` recomputes the hash over the canonical section —
each item trimmed, joined by a newline — and refuses a changed one with exit **18**; a file with
only a `command:` line is hashed over `command:` and `source:` exactly as before. `medha start`
records `skipped · approval does not match the command`. A file with only `written-by:` keeps
working as a legacy approval, and `medha lint` warns `legacy-approval`. A terminal stops a careless
agent, not one that fakes a terminal.

`medha add --verify <script>` sets `verify::<script>`. It does not replace the goal’s `stop:` command in `loop.md`. The script name is one word of letters, digits and `_ . / -` because the task line
splits on spaces and a shell character could end the project command early (anything else is exit
**2**). It adds to the project command and never replaces it: the script runs as one more check
after the section, and every required check must pass.

The checks run in the project's `repo:` when the note declares one, otherwise in the project
folder. The output is kept in `.verify/<slug>.log`, one `--- check <id> ---` header per command,
and the sha256 of the whole log is printed with the verdict, so the next person can re-check a pass
instead of trusting it. `.verify/<slug>.json` holds one row per check: `id`, `kind`, `required`,
`result` (`passed`, `failed` or `skipped`), `seconds`, and the evidence the kind fixes (the exit
code and the sha256 of that check's log section).

```
$ medha verify medha/atlas/project.md wire-it
wire-it: passed in 41s (rc=0, checks 3/3, log .verify/wire-it.log, sha 4f2a91c0d3e1)
```

A `**Baseline:**` written by `medha start` runs the section's `command` checks, red on the first
one that fails, and freezes a `checks:<12 hex>` digest over the project section plus the task's
`**Check:**` lines. `medha verify` recomputes it and refuses a project or a task whose checks
changed after the claim with exit **18**; a person who means to change them runs
`medha start <project> <slug> --resume`.

The receipt is written into the task's `**Run:**`, replacing any previous verdict:

```markdown
  **Run:** verified 2026-12-06 23:41 · outcome passed · sha:31167ee · diff:+61/-12,4f · confidence 95 · checks:3/3 · harness:codex
```

A verdict belongs to a commit, so the receipt names it. `sha:` is the short `HEAD` of the
repository the command ran in. `diff:+A/-D,Nf` is the size of the change against
`origin/main` (against `HEAD~1` when there is no `origin/main`), with `+dirty` appended
when the working tree held uncommitted changes. Verifying again replaces both tokens.
Outside a git repository the receipt says `sha:none`, carries no `diff:`, and the exit
status is the one the command earned. `confidence N` is written on every outcome, 0
included, and always sits after `diff:` and before `boundary:`. `checks:<passed>/<required>`
counts the required checks that passed, so a run of three checks with one required failure reads
`checks:2/3`.

`medha init` writes `verify.md` for a new project with both the author and the command
commented out, and the runner refuses a file with no `command:` line and no `## Checks` item, so a
project nobody has configured cannot look verified.

| Exit | Meaning |
|---|---|
| 0 | Every required check passed; `outcome passed` is in the file. |
| 5 | A required check failed or was skipped; `outcome failed` is in the file and the graph does not advance. |
| 6 | The task is still `backlog`; verification is for work that exists. |
| 3 | The task is already `done`. |
| 2 | No `verify.md`, no `command:` line and no check, a line that does not parse, or a bad invocation. |
| 18 | The contract was not written by a person: `written-by: agent`, no `written-by:` line, or a value other than `me` or `agent`; or it was only proposed, or the section changed after its approval, or the project plus task checks no longer match the digest the Baseline froze. `medha acceptance --approve` also exits 18 without a terminal. |

### Where the machine keeps what a run leaves behind

Two scopes, two places, one name each in `src/paths.rs`:

| Scope | Path | What |
|---|---|---|
| the machine | `${XDG_CONFIG_HOME:-~/.config}/medha/config.md` (`MEDHA_CONFIG`) | vault, `land.threshold`, `land.transport`, `land.allow_outside`, `vaults:` |
| the machine | `${XDG_STATE_HOME:-~/.local/state}/medha/locks` (`MEDHA_LOCK_DIR`) | the vault lock |
| the project | `<project>/.medha/` | `review.json`, `land.json`, `loop-log.md`, `plans/`, `findings-<N>.md` |
| the project | `<project>/.verify/` | one log and one json per verify run |

The project's state lives beside its note, not in the config directory, because it has to travel with
the project and be auditable from another machine; the vault keeps it out of Git with
`.gitignore: pkm/medha/`, so nothing there is published. `land.json` is written on every attempt,
with `schemaVersion`, a `sequence` that only grows, `observedAt`, the task, the sha and a `verdict`:
`ready`, `waiting`, `owner`, `red`, `conflict`, `stale`, `failed` or `landed`, plus the blocker that cost it.
`owner` means a required check is held for a person (a job waiting on an environment reviewer, such as
`owner_merge`): `--land` refuses at once instead of polling, because no run can release it.

### The checkout: which tree the run happened in

`checkout:<path>` is the git toplevel of the directory the runner stood in at `medha start`, written
only when that directory is the project's own `repo:` or a worktree of it. A task started in a
worktree is judged there and not in the project's `repo:`, because a walk in the wrong tree blesses
the wrong code: the same acceptance command can pass in one checkout and fail in the other. A run
started in a repository the project never named carries no `checkout:` at all, since that tree says
nothing about the task. `medha verify` judges this path, or `repo:` when the Run line names none. It
refuses with exit 6 a path that does not exist, is not a git work tree, or is outside the root of
`repo:`. A worktree created beside the repository is outside it: judging one needs
`land.allow_outside: true` in `config.md`.

`medha queue --accept-merged` refreshes the tree it judges before it reads a single ref: it runs
`git fetch -q origin` once, so a verdict about what `origin/main` holds is never taken on refs a
sibling already moved past. A fetch that fails exits 3 with the repository and git's reason, because
a verdict on stale refs is worse than no verdict; a repository with no `origin` remote has nothing to
fetch and is judged on the refs it has.

### The harness: who ran it

`harness:<name>`, or the `harness <type>:<model>` spec, is written by the **runner** at
`medha start`, never by the model that did the work: a model can name any harness, an environment
variable cannot. The vocabulary is closed and
`medha lint` rejects anything else: `claude-code`, `codex`, `hermes`, `opencode`, `cursor`,
`human`, `unknown`. Detection is `MEDHA_HARNESS` when it names a known value, else the first
signature in the environment (`CLAUDECODE`, `CODEX_HOME`, `HERMES_HOME`, `OPENCODE`,
`CURSOR_TRACE_ID`), else `unknown`. A run that must name its model too passes `medha start --harness
<type>[:<model>]`, and the line then carries the spec verbatim as `harness <type>:<model>`; `lint`
reads both forms and `score` counts both under the type. `medha score <project> --by harness` prints
runs, closes,
review, blocked, pass rate and median latency per harness, with `--json` for the same numbers.

### The confidence: what the receipt is worth

`confidence N` is a **weighted checklist, not a probability**: 100 minus penalties, floored
at 0. Four signals zero it and stop the evaluation, and each of the rest costs once however
many times it appears, except the findings, which cost per finding.

| # | Signal | Penalty |
|---|---|---|
| Z1 | `verdict: "block"` in `.medha/review.json` (by contract, only the five guardrails) | score = 0 |
| Z2 | the acceptance command failed (`outcome failed`) | score = 0 |
| Z3 | the judged sha is not `HEAD` (the `[stale]` the queue prints) | score = 0 |
| Z4 | the review names a sha other than the one in `sha:` | score = 0 |
| D1 | no review file, or `verdict` is not `pass` | -25 |
| D2 | per finding: `high` / `medium` / `low` | -15 / -5 / 0 |
| D3 | the diff leaves `**Scope:**`, or insertions + deletions exceed 1000 | -20 |
| D4 | the `**Trace:**` names no commit and no `PR ` | -10 |
| D5 | the working tree was dirty (`diff:` ends in `+dirty`) | -10 |
| D6 | the `**Baseline:**` is missing, `green`, `waived` or `skipped`: the pass proves nothing | -50 |

A pass with one medium finding, 240 lines inside its scope, a traced commit and a clean tree
scores 95; the same change at 1400 lines scores 75; a high and a medium at 80 lines scores
exactly 80, which is where `land.threshold` starts. A baseline that proves nothing caps the
score at 50, so such a task never reaches the default `land.threshold` and goes to a person
instead of landing: a green baseline is the case where the command passed before the change.

The review is the JSON object [review-contract.md](review-contract.md) defines, read from
`<run_dir>/.medha/review.json` beside the work, so the score never needs a forge. A malformed
file counts as no review. The number is a **record, not an input**: `medha verify` writes it,
`medha review` stamps it again once its `**Trace:**` is written (the trace is one of the signals,
and a review is what puts the trace there), and `medha queue --land` recomputes the same checklist
before acting, so a hand-edited receipt cannot buy a landing.

### The baseline: the other half of the receipt

A pass after the change does not say what the command did before it: a run that changes nothing
produces the same receipt as one that fixed something. So on `backlog -> in-progress`,
`medha start` runs the `command:` of `verify.md`, in the same directory the
verification will use, and writes what it saw. The verb writes the line, never the model, and
a new one replaces the old one.

```markdown
  **Baseline:** red · exit 1 · 4f3a2c1 · 2026-12-08 11:20 · `bash tests/run.sh`
  **Baseline:** green · exit 0 · 4f3a2c1 · 2026-12-08 11:20 · `bash tests/run.sh`
  **Baseline:** skipped · no acceptance command · 2026-12-08 11:20
  **Baseline:** waived · docs only · 2026-12-08 11:20
```

A green baseline is still worth writing: it tells the reviewer that the later pass is no proof
of the change, so the evidence has to come from somewhere else.

- The sha is the short `HEAD` at the moment of the run, `no-git` outside a repository.
- `skipped` is a fact, not an error: there is no approved acceptance command, the
  command is not written by a person or its approval does not match, the `repo:` is not here, there is no `timeout` command,
  or the command ran over 300 s.
- `--no-baseline "<reason>"` writes `waived` without running anything. With `--resume` it also works on a
  task already `in-progress`, which is the way out for one started without a baseline (before this
  rule, through `medha_start` or `medha start`, or after an interrupted start).
- The start exits as it would without a baseline: red is the normal case. The command runs
  without the vault lock, and a start can therefore take as long as the command does.
- A `red` baseline is satisfied only by an `outcome passed` receipt whose `sha:` differs from
  the baseline's, so commit the work and then verify. With `no-git` there is nothing to compare.
- `medha queue --digest` prints the reason of a waived baseline. `--accept` and
  `--accept-merged` do not read the baseline.
- `medha lint` returns **1** for a `review` with no `**Baseline:**` and warns for a `done` one.

### The findings: a review nobody answered

The verdict is one word of a review; the findings are the rest of it, and a `neutral` verdict
passes branch protection, so nothing about the merge stops a pull request whose findings nobody
read. PR-Agent publishes them as one persistent issue comment, not as a review object, so
`pulls/N/reviews` and `pulls/N/comments` are empty by shape, not by accident.

```bash
medha findings <project.md> <slug> --pr <N> [--body-file <path>]
```

The comment is the one whose body carries the marker `review:` names in `config.md`
(`pr-agent:review:full` when it names none); `--body-file` reads the same format from a human's
review or another agent's report, so what reads a review is not tied to one vendor. A bullet
(`- `, `* `) or a table row (`|`) that carries a bold segment is a finding; the verb writes them to
`<project>/.medha/findings-<N>.md` and prints `<n> findings · <m> undecided`, or exits **4** when
no comment carries the marker. Every finding keeps an id derived from its text, so a refresh keeps
the answer already written for it and drops the answer of a finding the comment no longer carries.

The answer is written in that file, by whoever fixed or refused the finding:

```markdown
- [x] fixed by 4f3a2c1
- [x] refused: the marker is configuration, so the default stays
```

Any other line on a ticked finding is not an answer. `medha done` reads every
`findings-<N>.md` of the pull requests the task's Run, Trace and Note lines name and exits **20**
naming the id and the text while one is undecided or malformed: a close is not the moment to
leave a finding somebody has to read behind.

### The queue: what needs a person

`medha queue` prints every task in `review` across the vault, with the verdict
and the evidence already on the task, ordered by what it costs to ignore:

```
$ medha queue
atlas      failed-one             failed
           commit aa11bb2 · verified 2026-12-07 08:00
atlas      naked-one              no verdict
           commit ccc3333
atlas      passed-one             passed
           commit 9a1c2f1 · diffstat 4 files, 61+/12- · verified 2026-12-07 09:10

3 waiting
```

A failed verdict comes first: that work is waiting on a decision, not on a read. Then the ones
with no verdict, which cannot settle anything they block. Then the passes.

The queue reads the `sha:` of the receipt and compares it with the head of the project's
repository. The repository is the `repo:` of the note: a path, or a URL or `owner/name`
whose last segment is looked up under `$MEDHA_REPOS` (default `~/projects`). When the head
has moved past the stamped commit, and that commit is not on `origin/main` yet, the pass is
printed as `[stale]` and listed with the failures: it was true of other code. When the
repository cannot be found the sha is printed as it is and the verdict is left alone, because
a missing clone is not evidence of drift.

| Command | What it does |
|---|---|
| `medha queue` | the queue for the whole vault |
| `medha queue atlas` | the queue for one project |
| `medha queue --accept atlas wire-it [more-slugs...] --lesson "..."` | closes them: `status::done`, the checkbox and one `done` line in `logs/`, under one lock |
| `medha queue --accept atlas wire-it --force --lesson "..."` | closes it even when the verdict is `[stale]` or failed |
| `medha queue --accept-merged atlas` | prints the tasks already on `origin/main`; writes nothing |
| `medha queue --accept-merged atlas --yes --lesson "..."` | closes those and only those (`--dry-run` wins over `--yes`); a row whose cited sha is not in the clone or whose cited `PR #N` cannot be resolved, and that nothing else proves landed, is refused with exit 9, never closed on trust |
| `medha queue --land atlas [slug...] --lesson "..."` | lands every named task (or every task in review) whose confidence is at or above `land.threshold` and whose pull request judges that commit with every check finished and green, then closes it through the same path as `--accept-merged`. A check that is still running is not a green check, and neither is a legacy commit status with `state: PENDING`. `--poll N` waits up to N seconds for a running check instead of refusing at once, with backoff capped at 30 s and a sleep that never runs past the deadline. The owner runs `--land` on a terminal; the night never passes `--yes` or `--land` |
| `medha queue --weekly [atlas]` | the lessons of the last seven days, then the older ones that are candidates for a rule, then the projects whose anti-vision carries a sentence dated this week |
| `medha queue --back atlas wire-it "reason"` | returns it to `in-progress` and appends `· back: reason` to the `**Run:**` |

Accepting a task that has no `**Trace:**` is refused (exit 5). The queue exists to answer
"is it verified", so it must not be the way an unverified task becomes done. For the same
reason a `[stale]` or failed verdict is refused with exit 6 ("the verdict does not match the
head"); `--force` is how a person says they looked and are closing it anyway.

A `**Trace:**`, or the `**Run:**` line, may cite `PR #N`, and `--accept-merged` resolves it with
`gh pr view <N> --json state,mergeCommit`. A pull request the forge calls `MERGED` is proof when its
squash commit is an ancestor of `origin/main` or is not in this clone at all: every pull request here
is squash-merged, so the branch's own commit is never an ancestor. The number is read in the three
shapes a trace is written in — `PR #12`, a Markdown link whose target is the pull request, and a
bare `/pull/12` URL — so a receipt whose sha a rebase killed is still proven by the pull request that
landed it.
`medha done --merged <N>` also takes a bare `#N` in those lines (`landed in #7/#9`), as a `#` and the
digits with no word character before it and no letter or digit after it, so `#70` and `#7x` do not
name 7; only that verb reads it, and the findings gate and `--accept-merged` still read the three shapes above.

A commit that is simply not on `origin/main` yet is pending, not a lie: the row stays in review and
the verb leaves it alone. What is refused is a row whose own evidence disproves itself — a sha this
clone has never seen, or a pull request `gh` cannot answer — and nothing else proves it landed. That
is exit 9, and the message says what was tried: the sha, the PR and the fetch.

Each line also says how long the task has waited. The age is derived from the `**Run:**` line
every time the queue is read (`ended YYYY-MM-DD HH:MM`, else the first `YYYY-MM-DD` on that
line, else unknown) and is never written to the board: past 48 hours the line carries
`[aging]`, past 7 days `[aging] [stale]`. The age does not change the order.

`medha queue --digest [<project>]` prints the same queue as a short message: one line of
counts per project, then at most ten tasks grouped by what the person has to do, oldest
first, then `+N more`. No color, one line per task.

```
$ medha queue --digest
medha: 8 · chakshu: 8 · budget-app: 6
1) failed/stale
   - notes-panel-collapse · 3d · [stale] · sha 31167ee
2) already on main
   - pypi-package · 9d · merged · sha fd3bb75
3) needs eyes
   - harvest-sessions · 2d · inspect · diff +2646/-321,11f
```

`1) failed/stale` holds the red verdicts, the passes whose commit is no longer the head and
anything unmerged that has waited more than 7 days; `2) already on main` holds the `merged`
class whatever its age; `3) needs eyes` holds the rest.

After the queue come the projects whose latest [loop](#the-loop) round has a `**Stop:**` line in
`loop.md`, a stall and a spent budget in separate groups. The next `round-start` clears them.

```
stalled rounds
   - atlas · stop stall · 4,4,4 · 2 rounds without shrinking
rounds out of budget
   - borealis · stop budget-tokens · 300000/250000
rounds stopped
   - cirrus · stop gate · 1/0
```

When nothing is in review and no round is stopped the digest prints nothing at all and exits 1,
so a scheduler can forward its output unchanged and stay silent.

Each line of the queue is prefixed with what closing it would cost, when the repository is on
this machine (nothing is printed when it is not):

| Class | When |
|---|---|
| `merged` | the stamped `sha:`, or a sha named in the `**Trace:**`, is an ancestor of `origin/main`, or a `PR #N` the row cites resolves to a `MERGED` pull request |
| `reversible` | not merged, `outcome passed` on the current head, and every file changed against `origin/main` matches `docs/**`, `*.md`, `tests/**` or `CHANGELOG*` |
| `inspect` | everything else, and anything `[stale]` or failed |

The class is derived when the queue is read and is never written to the board. The order is
still urgency first; inside the same urgency, `merged` comes before `reversible` and
`reversible` before `inspect`.

### Landing on confidence

`medha queue --land <project> [<slug>...] --lesson TEXT` spends the number instead of a
person. Every candidate is re-scored at act time with the checklist above, so the
`confidence N` already in the receipt is a record and never an input. At or above
`land.threshold` the task goes through `land.transport`; below it the call is refused with
exit 6 and names every signal that cost the points.

| `land.transport` | What runs, in the run directory | On failure |
|---|---|---|
| `pr` (default) | `gh pr merge <n> --squash --delete-branch --match-head-commit <sha>`, refused unless `gh pr view` says the pull request targets `main`, its head is the judged sha and no check is red | exit 6, nothing written |
| `push` | `git push origin HEAD:main`, only when `HEAD` is the judged sha and no tracked change is uncommitted | exit 1, nothing written |
| `none` | nothing: the score is printed and the task stays in review | - |

After a successful transport the task closes through the same path as `--accept-merged`:
`status::done`, the checkbox, the lesson in `notes/lessons.md` and one `done` line in
`logs/`. It inherits that path's checks: a `**Trace:**` is required (exit 5) and a lesson
that is blank or restates the title is refused (exit 9). A squash merge leaves no commit
behind to be an ancestor of `main`, so the transport that reported success is its own proof;
only `none` asks git again, and closes a task when `classify` says `merged`.

The transport is the only part that touches a forge. The score, the review and the proof
that a task closed stay in the vault, so `land.transport: none` is a complete workflow on a
machine with no network.

`--accept` is idempotent: a slug that is already `done` prints `already done`, exits 0 and
adds no second line to `logs/`. With several slugs the valid ones are closed, each refusal is
named, and the exit status is the highest code among them (3 no such task, 4 not in review,
5 no `**Trace:**`, 6 the verdict does not match the head, 9 no usable lesson). `--accept-merged` refuses with
exit 9 a row whose cited sha is not in the clone, or whose cited `PR #N` `gh` cannot answer, when
nothing else proves it landed, naming the sha, the PR and the fetch it tried; a commit that is merely
unmerged, and every failed verdict, are left in review. A person still closes every task: nothing here
accepts on its own.

Closing also costs one sentence: `--lesson` is mandatory because a close that teaches nothing is a
close that can be repeated for free. The receipt records what happened; the lesson records what to
know next time, so a blank one or one that restates the title is refused (exit 9). It goes to
`notes/lessons.md` with the close date and the slug, the `**Trace:**` links it as
`[[notes/lessons#<slug>]]` and `--weekly` keeps showing the older ones until a rule in `docs/` or
`loop.md` quotes the sentence or its first six words.

`notes/lessons.md` is append-only: nothing already written there is ever rewritten.

The same queue is `medha queue` (with `class` and `stale` on every entry),
`medha queue <project> --accept <slug>...` takes a list of slugs, and
`medha list --waiting-on me` returns every task in `review` whoever owns it, because an agent's
task in review is the person's move. `medha review <slug> --trace "<evidence>"` is the move that
puts a task in the queue; `medha queue <project> --back <slug> "<reason>"` sends it out.

`medha lint` adds two warnings, neither of which changes its exit status: a
project with a task in `review` and no `verify.md` beside `project.md`, and an agent's
`review` task whose `**Trace:**` names nothing checkable (a commit sha of 7 or more hex
digits, `#<number>`, an `https://` URL or a path under `.verify/`). Both are raised only
where the evidence could be checked, that is, when the note's `repo:` is a git repository on
this machine; a board whose clone lives elsewhere is not warned about what nobody here could
run.

### The boundary: `touch::`

Optional token on the task line: the files the work is allowed to change.

```markdown
- [ ] #task owner::agent status::in-progress priority::high type::feature slug::rate-limit touch::src/api/**,tests/api/*
```

When a task declares `touch::`, the verification runner lists what the work actually changed
(`git diff --name-only HEAD` plus untracked files) and refuses to stamp `outcome passed` when a
path falls outside the list. The receipt says which ones:

```markdown
  **Run:** verified 2026-12-07 10:02 · outcome failed · boundary: tests/run.sh
```

Two reasons this exists. The cheap one is review: a diff that stays inside the files the task was
about is a diff a person can actually read. The expensive one is the failure that makes people
distrust unattended loops: an agent that edits the test that grades it, or the workflow that
decides whether it passed. `touch::` cannot stop a determined agent by itself — Markdown has no
permissions — but it makes the change visible in the verdict instead of hidden in a diff nobody
opened.

A task without `touch::` behaves exactly as before. `touch::` on a project with no git repository
is an error rather than a silent pass, because there is nothing to compare against.

A failed verification is not a reason to move the task forward: it stays where it is with a
failed verdict and the morning sees `outcome failed` instead of a task that quietly lost its
evidence. `medha lint` warns when a `review` task has no verdict **and** something is
blocked by it, which is the exact shape that stops an unattended night after the first wave.

---

## 6. Parsing Contract

A client needs these primitives plus config resolution:

```
CONFIG  read vault path from ${XDG_CONFIG_HOME:-$HOME/.config}/medha/config.md
READ    project file by frontmatter field  (project: <slug>)
GREP    task lines  /^- \[.\] #task/  filtered by inline fields
EDIT    inline field value in place  (status::X -> status::Y) and the checkbox
INSERT  block of lines after a given line number
WRITE   new markdown file at a given vault path
```

No plugin. No API. No shared runtime.

---

## 7. Migration from the old format

Earlier versions of Medha used a larger model. Tools that read old vaults need this mapping.

| Retired concept | Old meaning | New format |
|---|---|---|
| `planning` state | Agent drafting a plan. | Map to `backlog`; keep any plan text as a `**Note:**`. |
| `approved` state | Human approved a plan; ready to run. | Map to `backlog`. |
| `plans/` folder and Plan index notes | One note per plan with an artifacts table. | Removed. Link any task document from `**Trace:**`. |
| Project `## Plans` and `## Sources` sections, Tasks table | Index tables. | Removed. The `## Tasks` inline lines are the only index. |
| `tasks/` folder, `Task.md` template | One file per task. | Task becomes an inline entry in `project.md`. |
| `**Artifact:**` and `**Depends on:**` blocks | Plan link and ordering. | `**Trace:**` link; ordering is by position in the file. |
| Verification checkpoint tasks (`type::review` created by the agent) | Human check after execution. | Removed. The task itself moves to `review`. |
| `REVIEW.md`, `GOAL.md` | Reviewer reports and loop goal. | Removed. |
| `PROGRESS.md`, `checkpoints/` | Session memory. | Removed. The harness manages agent memory. |
| `TASK_HISTORY.md` | Archived done tasks. | Replaced by `logs/YYYY-MM.md` (section 8). Archived tasks are still moved verbatim, never deleted. |

Conversion rules for a legacy project:

1. Keep the frontmatter; drop the `## Sources`, `## Plans` sections and the Tasks table; add `repo:` when known.
2. Convert every task to the new line. Add a `slug` (kebab-case from the title, made unique) and `priority::medium` when missing.
3. Map states as above. Existing `review` tasks with an `**Artifact:**` stay `review` and gain a `**Trace:**` link when one can be derived.
4. Move legacy files to `archive-legacy/` instead of deleting them.
5. Run `medha lint` on the result.

A task migrated in `status::review` gets `**Baseline:** skipped · migrated from the old format`.

An old `verify.md` is copied verbatim, so its bytes belong to the source. When it carries a
`command:` and neither a `written-by:` nor an `approved-sha256:` line, `medha migrate` prints one
warning naming that file and `medha acceptance <project> --approve`, because `medha verify` refuses
such a command with exit **18** until a person approves it. The migration itself writes no
`written-by:`, `approved-by:` or `approved-sha256:` line.

---

## 8. Logs

Cold storage lives next to the project note: `<vault>/medha/<slug>/logs/YYYY-MM.md`, one file per month, **append-only**. It replaces `TASK_HISTORY.md`. `project.md` stays the hot working set; logs hold what is closed or old.

Each month file starts with `# Log YYYY-MM` and holds two kinds of entries, every one timestamped `YYYY-MM-DD HH:MM` (local time, taken from the clock by `medha log`):

- **Lifecycle event**, one line: `- <timestamp> · <event> · <slug>[ · <text>]`. `slug` is `-` for project-level events. Events: `init`, `created`, `run-started`, `run-finished`, `blocked`, `review`, `done`, `reopened`, `released`, `archived`, `migrated`, `audited`.
- **Archived task**, a section: `## <timestamp> · archived · <slug>` followed by the complete task block (task line plus Title, Description, Run, Trace, Note) copied verbatim, indentation preserved.

Entries are only written through `medha log event`, never hand-formatted:

```
medha log event   <project-dir> <event> <slug> [text...]
medha log archive <project-dir> <project.md> <slug>
```

`archive` moves the block out of `project.md` (and one trailing blank line) into the month file. Both writes go through temp files and are moved into place only when the task is found, so a failure changes nothing. Every write takes a per-vault lock (`medha lock`, built on `mkdir`), so two agents writing at once cannot interleave a task block with its log line; a writer waits up to `MEDHA_LOCK_TIMEOUT` seconds (default 10) and then exits `3` naming the lock path and a lock whose owner process is gone is reclaimed after a two second grace (`MEDHA_LOCK_GRACE_SECONDS`), so a crashed writer never blocks the next one for minutes. Exit codes: `2` bad arguments or event, `3` lock timeout or slug missing or task not done, `4` that slug is already archived in that month. `MDN_NOW="YYYY-MM-DD HH:MM"` overrides the clock for tests.

### `medha archive`

The batch verb moves every `- [x] status::done` task of a project off the working set without deleting it. Each block goes verbatim, under `## <slug>`, into `<project dir>/archived.md` (created with a `title: Tasks archived` frontmatter and header when missing). `project.md` keeps a stub where the task stood: the same task line, its `**Title:**`, `**Run:** finished <YYYY-MM-DD>` (plus the harness the block names, ` · harness:<name>` or ` · harness <type>:<model>`) and `**Trace:** the whole block, verbatim, is in [[archived#<slug>]]`, so `medha lint` still sees a `done` task that carries a trace. The month log gets one `archived` bullet and nothing else: no block, no `## … archived …` heading. `archived.md` and the bullet are written before `project.md`, so a crash leaves a duplicate, never a lost task; a slug already in `archived.md` is skipped and reported. `--dry-run` lists what it would move and writes nothing.

### Secrets in logs

The log is plain text in a vault that gets replicated and exported, so `medha log` is where a credential stops. Three rules apply to the text of an event and the third one also to archived blocks:

- **Refused:** an event whose text names a credential is not recorded at all — no line, no month file created. The refused shapes are a credential file (`.env`, `id_rsa`, `id_ed25519`, `credentials.json`, `*.pem`, `*.key`, `.netrc`, `secrets.yml`/`secrets.json`) and a secret-bearing value (`Bearer <token>`, `sk-…`, `ghp_…`, `github_pat_…`, `xox?-…`, `AKIA…`, a `-----BEGIN … PRIVATE KEY-----` header, a JWT, or an `UPPER_CASE` assignment such as `HASS_TOKEN=…` or `DB_PASSWORD=…`).
- **Visible:** logging never blocks the caller, so a refusal exits `0` and prints one line on stderr naming what was dropped: `medha log: warning: not logged: text names a credential (.env); refusing to record "blocked · fix-login", nothing appended`.
- **Redacted:** a secret inside text that *is* recorded is replaced, so the receipt survives and the value does not. A long opaque token (20+ characters mixing letters and digits, not a hex hash, a path or a timestamp) becomes `[redacted]`; an `X=value` pair keeps the key and loses the value (`api_key=7f3Kq9Pp` becomes `api_key=[redacted]`, `DB_HOST=localhost` stays). Each redaction prints one warning line and archived blocks are redacted line by line while every other line stays verbatim.

Why refuse instead of redact: a line that names `.env` or `id_rsa` is a note about a secret being handled and the surrounding sentence usually carries the useful detail anyway; the value that would have been logged is exactly the one worth keeping out. Why redact instead of refuse the rest: an event with one pasted token is still a real receipt and losing it would push the agent to keep the fact outside the log.

Daily, status and the digest never read `logs/`; they are for history and audit.

---

## 9. Notes

`<vault>/medha/<slug>/notes/` holds what the project learned: decisions and their reasons, findings, measurements, anything still useful months later. One note per subject, Markdown only, named after the subject (`notes/auth-token-lifecycle.md`). Link a note from the task or the project note when it matters; a note nobody links to is still readable.

It is never a database: no index table, no schema, no generated file and nothing an agent has to keep in sync. Append to the note that already covers the subject instead of starting a second one on the same topic.

Logs and notes answer different questions:

| Folder | Holds | Ordered by | Written by |
|---|---|---|---|
| `logs/YYYY-MM.md` | receipts: lifecycle events and archived tasks | date, append-only | `medha log` |
| `notes/` | knowledge: decisions, findings, measurements | subject, one file each | whoever learned it |

Use a log when the question is "what happened and when"; use a note when it is "what do we know about this". A run that leaves nothing durable writes neither; `/medha-init` creates an empty `notes/` and `medha lint` warns, without failing, when a project folder has none.

### The anti-vision

`notes/anti-vision.md` is the one note with a shape a check can read: three lines, each `- YYYY-MM-DD · <sentence>`, naming the concrete bad Tuesday the project exists to avoid ("three weeks of green checks and nobody read a diff", "a board of tasks nobody dares to delete"). The date is the day the sentence was written or revised, so the file also says how old the fear is. A slogan is not a sentence: `medha lint` warns for each one under six words, warns when there are not exactly three, and warns when no line carries a date at all.

A vision is a slogan; a bad Tuesday is a filter. The file is read at the three moments a claim is made or accepted: `medha review` prints the three sentences before the verdict and, when it refuses a task for a reason one of them names, quotes that sentence on stderr; `medha queue --weekly` lists the projects whose anti-vision carries a sentence dated in the last seven days; a task that only feeds the anti-vision is closed or cut, not re-proposed. `medha init` writes the file with a signed placeholder, and `medha lint` warns, without failing, when a project folder has none — a project without it is valid, it is only a project that has not written down what failure looks like.

### The taste

`notes/taste.md` sits beside the anti-vision: five `want:` lines, five `never:` lines and one `bar:` sentence. `medha init` scaffolds it; `medha lint` warns, without failing, when either list holds fewer than five lines or the `bar:` line is absent or shorter than a sentence; `medha review` prints the bar before the verdict, and `taste: none` when the project has no file. The bar is what a reviewer measures a diff against: it produces findings and never a block.

---

## 10. Digest and warnings

`medha index <project.md> [--now "YYYY-MM-DD HH:MM"] [--stale-hours 24] [--done-hint 20]` computes what the status and daily reports need, so clients read its output instead of the whole note. It reads only the given file. Output is `key=value` lines, repeated keys carry one item per line with tab-separated fields:

| Line | Meaning |
|---|---|
| `project=<slug>`, `total=<n>` | Project slug and task count. |
| `counts <status>=<n>` | One line per status, zeros included. |
| `owner_counts <owner>=<n>` | `me` and `agent`. |
| `review=<slug>`, owner, priority, title, `trace=<link text>` | One per task in `review`; `trace=` is empty without a Trace block. |
| `blocked=<slug>`, owner, priority, title, note | One per blocked task; note is the `**Note:**` text, if any. |
| `mine=<slug>`, status, priority, title | `owner::me` tasks in `backlog` or `in-progress`. |
| `stale=<slug>`, `<started>` or `no-run` | `owner::agent` tasks in `in-progress` whose `Run` started more than `--stale-hours` ago (strictly), or that have no usable `Run`. |
| `done_count=<n>` | Number of done tasks. |
| `archive_hint=yes` | Printed only when `done_count` is greater than `--done-hint`; suggest archiving. |

`medha lint` also prints **warnings**, as `file:line: warning: ...`, that never change the exit status. Among them: a task description over 600 characters (continuation lines included), a project folder with no `notes/` folder (section 9), a project folder with no `notes/anti-vision.md` or one whose sentences are not three dated, concrete lines (section 9), and a task in `in-progress` whose `**Run:**` started more than `STALE_AFTER_HOURS` ago (12, the same number `medha status --check` marks a claim stale with) and carries no `ended`, printed as `stale since <ts> with no outcome`. Keep the description short and move the detail to a linked note in `notes/`.

---

## 11. Text safety

Obsidian's editor reads a bare `<word>` as an unclosed HTML tag and stops rendering Markdown below it. Free text (title, description, acceptance, note, reason, log text) must therefore never contain a tag-like token outside backticks.

A **tag-like token** is `<`, an optional `/`, an ASCII letter, any of `A-Z a-z 0-9 . _ : -`, optionally whitespace and attributes (anything except `<`, `>` and a backtick), an optional `/` and `>`. Examples: `<branch-name>`, `</x>`, `<a href="x">`, `<br/>`.

- **Rewritten:** every tag-like token outside inline code is wrapped in backticks: `<branch-name>` becomes `` `<branch-name>` ``. Inline code is the text between matching backticks; with an odd number of backticks the text after the last one is left as is. Applying the rule twice changes nothing more.
- **Left alone:** text already in backticks, `a < b`, `x <3` (a `<` followed by a space or digit), autolinks (`<https://example.com>`, `<user@example.com>`), Templater `<% x %>`, link destinations such as `](<docs/tasks/x y.md>)` and HTML comments.
- **Enforced:** the skills that write free text (`medha-add`, `medha-run`, `medha-done`, `medha-init`) instruct the model to apply the rule; `medha log event` applies it to the log text automatically; `medha lint` reports any remaining token in the body of `project.md` as an error (not in the frontmatter, not in fenced code blocks, not in inline code).
- **Verbatim copies:** `/medha-archive` and `medha migrate` copy text as it is and do not rewrite it, so the lint is their safety net. The one exception is a secret: `medha log archive` redacts a token inside the block it moves (section 8, "Secrets in logs") and the block is otherwise untouched.

## 12. The ledger answers for the commits

A task says what was done. The commit says what changed. Nothing in the format ties them
together, so `medha audit` checks it from the outside: for every commit in a
range it wants either a `Medha-Task: <slug>` trailer in the message or that commit's sha
written in some task's `**Trace:**`.

```
$ medha audit --repo ~/projects/medha --since "14 days ago"
0e4ed76   trace       feat(review): the morning queue, with the evidence in the line
3bd6c9e   NO TASK     fix(plugin): medha_ready had a handler but no schema

6 commit(s) since 14 days ago, 1 with no task claiming them
```

`--strict` exits 1, which is what a release checklist wants. It is a read-only check: it
reports, it does not invent the missing task, because a task written after the fact by the
same process that forgot it is not evidence.

Nothing is installed to make this happen. The audit accepts two claims, and the one that
survives every setup is the sha written into a task's `**Trace:**` when the task closes:
the tool that closes the task is the tool that can fill the line, and it already knows the
commit. A `Medha-Task: <slug>` trailer is also read, for anyone who prefers to write it,
but nothing depends on one being produced by a hook: an installer that writes to
`.git/hooks` is code the user never asked to run.

### The trace links, it does not only cite

A `**Trace:**` line is prose, so it can carry an Obsidian wikilink and Obsidian will put the task
and the note in the same graph:

```markdown
  **Trace:** commit 0c52004 · [[pr-29-ledger-audit]] · [[decisions]]
```

The shape this project uses: one note per pull request under `notes/`, named `pr-<number>-<slug>`,
with the URL, the commit, the release and what changed. A task that ended in a PR points at it, a
task that is still in flight points at the notes it produced and `[[project]]` from the note
closes the loop. Nothing in the parser treats a wikilink specially: it is text on the line the
receipt already lives on, which is why this needs no new field and no new tool.

A close extends that line instead of rewriting it: `medha done --trace` merges the incoming text
into the `**Trace:**` the task already carries, joined with ` · `, and skips it when the same words
are already there, whatever their case or punctuation. The wikilinks a task collected on the way to
`review` are evidence, and closing a task is not the moment to delete them.

**The audit reports, it does not block.** `medha audit --strict` exits 1 when a commit is
unclaimed, and that is for whoever wants a gate; the release checklist runs it without the
flag and reads the list. The ledger's answer for a release is the Trail of the tasks it
closed, not a property of every intermediate commit.

**Cost and caps** are not on the `**Run:**` line: `medha exec` records them in `**Budget:**`
([The budget](#the-budget-budget)).

## 13. What the loop promises

Eight decisions from `notes/decisions.md` (D9-D16) change what a user is promised, so they are
written here next to the mechanism that enforces each. A promise without a mechanism is the thing
this section exists to prevent.

| Decision | What it means in the files |
|---|---|
| **D9** A passing review satisfies readiness; stacked PRs also require the predecessor on `origin/main` | `blocked_by` resolves on `done`, or on `review` when the last `**Run:**` says `outcome passed`. `medha review` is the sanctioned way into `review`; a CI receipt does not settle a dependency |
| **D10** Budgets are enforced outside the model | `budget::` on the task line, written by a person and enforced by `medha exec`: a deadline for wall, the JSON the harness prints for tokens, calls and USD, `· back:` and `**Rejected:**` for attempts. A task run without the runner has no wall, token or call cap |
| **D11** A budget stop is its own outcome | `**Budget:** … · stop <dimension>`, status `blocked`. Never `review`: dressing a stop as a success is how a morning review loses its meaning |
| **D12** Local acceptance is authored by the human | `verify.md` sits next to the project note, names its author on `written-by:`, and `medha verify` refuses anything but a declared person's command (exit 18); `medha start` skips a baseline it does not trust, so a worker can ask for verification and cannot choose what it means |
| **D13** One executor host per project | the lock is a directory under the vault; Syncthing is transport. Two hosts is a `*.sync-conflict-*`, and `medha lint` reports it rather than merging |
| **D14** No daemon, no resident scheduler, no self-grading | there is no process to install: every entry point is a `medha` verb, run by whoever asks, and a foreground verb ends when its work ends. Scheduling stays in systemd. Only `me` moves a task to `done`, except that the loop may close a review on merge evidence when project `loop.md` declares `close: merged`. The traced PR must be `MERGED` with its merge commit on `origin/main`; the PR title supplies the lesson. |
| **D15** N worktrees, one ledger writer at a time | parallel work runs in N worktrees, the ledger admits one writer at a time, and a budget is reserved before a launch, never after it |
| **D16** A native runner launches only what the owner declared | discovered work enters the backlog with an `**Origin:**` and never starts itself; `medha run` launches only the command the owner declared; what happens inside a launch is the harness's business, and no harness name is compiled into the binary because drivers are declared in `config.md` |

What this section does **not** promise: that a skill is followed, that a model obeys a refusal in
prose, or that a transcript cannot contain an instruction. Those are data problems, and the answer
is the `**Trace:**` and the `outcome`, both of which are read from git and from an exit code.

## 14. Sessions are testimony

Other agents' transcripts live under `sessions/<harness>/`. Whatever they say,
they are **testimony**: a record of what a model said, written by that model, and never an
instruction to the agent that reads the vault next and never evidence that a task passed.

`medha verify` exits **7** when a task's `**Trace:**` cites a transcript path
(`sessions/<harness>/…`): a verdict stamped onto a transcript is testimony wearing a receipt.

## The loop

A task has a budget; a **round** is the level above it: what may happen across several tasks in
one sitting, and when it has to stop. The contract is the frontmatter of
`medha/<project>/loop.md`, and `medha loop` is what reads it. The body is prose for humans; the
only line a verb reads there is `- blind:: <sentence>`, the blind spot `medha lint` and
`medha queue --weekly` ask of the KPI. The KPI value a round records is written to
`.medha/loop-log.md`, never back into `loop.md`.

```markdown
---
project: medha
milestone: m2
model: sonnet
round: 0
kpi: "bash tools/kpi.sh --direction up"
gates: [plan, review]
budget:
  tokens: 400k
  wall: 3h
  calls: 400
  attempts: 9
  usd: 5usd
stages:
  plan:   {model: opus, tokens: 60k}
  apply:  {model: sonnet, tokens: 300k}
  verify: {model: none, tokens: 40k}
boundary: only tests may change enforcement: touch
boundary: no new dependency enforcement: wish
---

# Loop

- blind:: it cannot see a bug the suite never covered
```

Nothing is defaulted. An unknown key, a missing key (all seven, and all four required budgets), a cap
that cannot be read, a `--direction` that is not `up|down|none`, or a stage without `model` is
**exit 4**. Optional keys include `budget.usd` (e.g. `5usd` or `5`) and `model:`, the project's [tier](#the-tier-model) for
every task that declares none: without it every tier is allowed. Token and wall caps use the grammar
of [`budget::`](#the-budget-budget); `calls` and `attempts` are plain integers. `gates` and `stages`
are validated and are for whoever drives the loop: `medha loop` does not pick a model or meter a
stage. `boundary:` is optional and may be repeated once per boundary.

### A boundary is enforced or it is a wish

A boundary is one line, `boundary: <text> enforcement: <check|wish>`, repeated for each boundary.
The six checks are the ones the runner has — `touch`, `denied`, `receipt`, `baseline`, `verify`,
`lock` — and naming one says the runner holds the line. `wish` says nothing does: it is a
preference, not a rule, and a reader must not count on it. `medha loop` reads the lines and
`medha loop contract` prints them; `medha round --dry-run` prints them beside the KPI. `medha lint`
prints one line per project that declares boundaries, `N enforced, M wish`, prints nothing when
there are none, and exits 1 — its existing error exit, no new code — when a line names a check
outside the six or has no `enforcement:`, naming the line and the unknown check.

The `--direction` at the end of `kpi` is read by `medha loop` and **not passed** to the command.
The command runs in the project's `repo:` (the task worktree for `run --goal`), must exit 0 and print one number.
The suite is the approved `command:` in `verify.md` or, for standalone rounds without that line,
`bash tests/run.sh`. An unapproved command is refused. A timeout on `kpi`, `round-start` or `round-end`
kills the command group and refuses with exit 4; the goal test instead treats a timeout as not met.

### A round

| Command | What it does |
|---|---|
| `kpi` | Prints `<value> <direction> <delta-vs-previous-round>`; the delta is `unknown` before the first round. |
| `round-start` | Runs the KPI and suite, then, under the vault lock, adds one to `round` (nothing else writes it) and appends `**Round:** N · started <date> · kpi <value>` to `.medha/loop-log.md`. |
| `round-end --kpi <value> [--failing <n>]` | Appends `**Round:** N · failing K · sha <7>` and the value with its delta. Without `--failing` it runs the suite to [count](#the-stall-rule). |
| `iter-end` | Runs the KPI under the `MEDHA_LOOP_TIMEOUT` cap and appends `**Iter:** <n> · <date> · kpi <value\|unreadable> · <ok\|failed>` to the open round, then prints `iter <n> · kpi <value> · <outcome>`. A command that prints no number is `unreadable`, and one that exits non-zero or hits the cap is also `failed`; neither moves the reading. A round that already ended is refused (exit 2). |
| `status` | One line per round. A round with no `round-end` is still counted and says `incomplete`. |
| `contract` | Prints the KPI and every `boundary:` line with its enforcement. It never runs anything. |
| `check` | Prints one line, `go` or `stop <condition> · <detail>`, and exits with the code below. The detail is `<spent>/<cap>`, except for `stall`. |
| `stop <condition>` | Appends `**Stop:** <condition> · <date> · <detail>` to `loop.md`. The milestone stays open. |

The order is `round-start`, `check`, the work (with `check` between tasks), `round-end`,
`check`. Any non-zero exit means do not go on. `--project <name|dir>` selects the project;
without it the one whose `repo:` is the current repository is used.

### The plan gate

`plan-stamp <slug>` hashes the exact bytes under the `## Proposal` heading of
`.medha/plans/<slug>.md` (up to the next level 1 or 2 heading outside a code fence), writes
`**Plan:** sha256:<64 hex> · <date>` into the task and prints the hash. `plan-verify <slug>`
hashes again. Subsections of the proposal use `###`: a `##` ends it. An empty proposal is not
stamped. A different hash, a missing file, no stamp, or not exactly one `## Proposal` is
**exit 6** (`plan changed after the stamp: <old7> -> <new7>`), and the plan must not be applied.
Nothing is normalised: a changed blank line is a changed plan.

### The loop stops

`check` evaluates the round stops in this order and reports the first one that holds.
`run --goal` tests the goal first and also enforces its own iteration limit.

| Exit | Condition | Decided by |
|---|---|---|
| 23 | `budget-usd` | The round has a dollar cap and its reported costs total at least that much, or any spent line lacks a known cost. `medha run` applies this check before the next launch in an open round. |
| 10 | `budget-tokens` | Sum of the `**Budget:** spent` lines of the round in `.medha/loop-log.md` ≥ `budget.tokens`; a round that holds a line reporting `unknown` is `unknown/<cap>` and stops. |
| 11 | `budget-wall` | Seconds since `round-start` (until `round-end` once it ended) ≥ `budget.wall`. |
| 12 | `budget-calls` | Calls, summed the same way, ≥ `budget.calls`, and `unknown/<cap>` on a line that reports none. |
| 13 | `budget-attempts` | Runs `medha exec` launched in the round ≥ `budget.attempts`. |
| 14 | `stall` | The newest failing count is above 0 and not below the count two recorded rounds ago ([the stall rule](#the-stall-rule)). |
| 15 | `regression` | The round's KPI moved against `--direction` from the previous round's (for the first round, from its own start). |
| 16 | `red-baseline` | The suite exited non-zero at `round-start`. |
| 17 | `gate` | During the round `medha queue` refused a close (5 or 6), or `medha start` refused on the review WIP cap (7). |
| 19 | `goal` | The `stop:` line of `loop.md` exited 0: the objective the loop was declared for is met. It runs capped by `MEDHA_LOOP_TIMEOUT` seconds (300 by default), and a line still running at the cap is not the goal. |
| 21 | `plateau` | `plateau: N` is declared in `loop.md` and the last N `**Iter:**` readings of the round show no improvement on the first of them, in the `--direction` of the KPI (any change counts as movement when the direction is `none`). `unreadable` readings do not move, and N or more of them in a row are a plateau. Checked last, so `goal` wins. |
| 25 | `iterations` | `run --goal` only: the run has completed `--iterations N` launches (default 10, range 1–100). The cap applies across resumes. |

Examples of `stop:` for standalone `medha loop check`:

| You want | The line |
|---|---|
| **this task**, until its acceptance passes | `stop: bash tests/run.sh` |
| **these five tasks**, then stop | `stop: test "$(grep -c '^- \[x\] #task.*slug::\(a\|b\|c\|d\|e\)' medha/atlas/project.md)" -ge 5` |
| **the whole backlog**, until it is empty | `stop: test "$(grep -c '^- \[ \] #task.*owner::agent' medha/atlas/project.md)" -eq 0` |

The `goal` line is the only stop decided by a command the project writes, so it runs under the
same watchdog as every other command `medha` starts: `MEDHA_LOOP_TIMEOUT` sets its cap in
seconds, and 300 is used when it is unset, empty, `0` or unreadable. A line that ignores the
signal is killed at the cap and `check` prints one line on stderr,
`medha: the stop line was still running at <cap>s, so goal is not met`, then carries on: the goal
did not hold, so `check` prints `go` unless an earlier stop already holds. A timeout is a
condition not met, never a refusal, so it spends no exit code and adds no row to
[guardrails.md](guardrails.md).

`medha exec` writes the spend and the launches into the log as they happen, so every run
counts, with or without `budget::`, and the note's own `**Budget:**` line being replaced loses
nothing. What the numbers cannot see: work run outside `medha exec`, the spend of a harness
that reports no usage or of an interrupted run, and a start refused by the board's
`medha_start`, which is not recorded for `gate`.

### The stall rule

`round-end` records how many criteria fail. With `--failing <n>` that is the number; without it
`medha loop` runs the suite, keeps the output in `.medha/loop-suite-<round>.log` and counts the
lines that start with `FAIL` or `not ok` (a suite that exits non-zero and names none counts 1).

With three counts recorded, `stall` holds when the newest is greater than or equal to the one two
rounds before it: two rounds without a net improvement.

| Counts | `check` | Why |
|---|---|---|
| `4, 4, 4` | `stop stall` | flat |
| `4, 2, 1` | `go` | shrinking |
| `4, 3, 4` | `stop stall` | oscillation: fixing one broke another and the count came back |
| `4, 4, 3` | `go` | `3 < 4` |

Two counts are never enough, and `0, 0, 0` is not a stall: nothing is left to shrink. A new
commit does not lift it and neither does a `round-start` that never ends; only a later
`round-end` with a smaller count does. `check` prints
`stop stall · 4,4,4 · 2 rounds without shrinking`, and `stop stall` writes
`**Stop:** stall · <date> · 4,4,4` into `loop.md`. A number passed with `--failing` is taken as
given: nothing compares it with the suite.

### The loop never writes `done`

No command of `medha loop` writes a `status::` field. Closing is `medha queue`'s job,
with a receipt, invoked by the human. `tests/loop-test.sh` snapshots every `status::done` line
around a simulated round and asserts the set is unchanged.
