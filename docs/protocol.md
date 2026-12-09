# Protocol Specification

> This document is **agent-agnostic**. Any agent, script or program can implement a Medha adapter by following this contract alone. No Obsidian plugin, HTTP API, database, daemon or shared runtime is required, and no particular workflow, memory store or filesystem layout is assumed.

Medha is the human traceability ledger. A project file records **what was asked, when it ran and where the evidence is**. It is plain Markdown in a folder; the `medha` binary is the reference implementation of every rule below.

Validate any project file with `medha lint <project.md>`. Read a digest with `medha index <project.md>`; write logs with `medha log` (sections 8 and 10).

What refuses what is listed in [guardrails.md](guardrails.md): one row per guardrail with its scope, the file that enforces it, the signal a refusal produces, who may override it and what it does not cover. The table is the index; the sections below define the behaviour. A row without a signal is a bug in the row.

There is no daemon, background scheduler or database: every operation is a direct `medha <verb>` invocation, and only a human moves a task to `done`.

---

## 1. Configuration and Lock Paths

Before any operation, an adapter resolves the config file, reads the vault path from its YAML frontmatter and uses that path as the vault root.

| Role | Unix / macOS | Windows | Env override |
|---|---|---|---|
| Config file | `${XDG_CONFIG_HOME:-$HOME/.config}/medha/config.md` | `%APPDATA%\medha\config.md` | `MEDHA_CONFIG` |
| Lock directory | `${XDG_STATE_HOME:-$HOME/.local/state}/medha/locks` | `%LOCALAPPDATA%\medha\locks` | `MEDHA_LOCK_DIR` |
| Repo lookup root | `~/projects` | `%USERPROFILE%\projects` | `MEDHA_REPOS` |

- **Precedence:** on every OS a non-empty `MEDHA_CONFIG` overrides the config file path and a non-empty `MEDHA_LOCK_DIR` overrides the lock directory. An empty variable counts as unset.
- **Missing base variable:** when the platform base variable is unset (`HOME` with no `XDG_*` variable on Unix, `APPDATA` or `LOCALAPPDATA` on Windows), `medha` exits `2`. `medha config path` and `medha lock path <dir>` print the resolved path and create nothing.
- **Allow-list:** `config.md` declares the default `vault:` and optional extra `vaults:` (inline `[a, b]` or a YAML `- path` list). A `--vault <path>` flag or `MEDHA_VAULT` value is canonicalized and refused with exit `2` when it is not listed.
- **`~` expansion:** a leading `~`, `~/` or `~\` in `vault:` or `vaults:` expands to `$HOME` on Unix and macOS and to `%USERPROFILE%` on Windows.
- **First run:** when no config file exists, `medha init` asks for the vault path and writes `config.md`.
- **Lock location:** the per-vault write lock lives outside the vault, in a machine-local state directory. A lock directory inside the vault or inside a Syncthing-synced folder is refused with exit `2`.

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

A file is a Medha project when its frontmatter has `project:` and `status:`.

- Line 1 is exactly `---` and the frontmatter closes with a line that is exactly `---`.
- `project:` and `status:` are required; `status:` is one of `active`, `paused`, `done`, `archived`.
- The folder name `<slug>` MUST equal the frontmatter `project:` value.
- Scalar values (`title:`, `project:`, `status:`, `repo:`) are unquoted and contain no `#`.
- New files are written as UTF-8 without a BOM. Existing LF or CRLF line endings are preserved.
- The tasks live under one exact `## Tasks` heading (H2, one space, capital `T`). A file has at most one, and the task list holds no `## ` sub-headings. A `- [ ] #task` line in prose or a fenced block is not a task.
- There are no other required sections. The folder also holds two optional subfolders: `logs/` for receipts by date (section 8) and `notes/` for knowledge by subject (section 9).

### 2.1 The root

Everything Medha reads or writes lives inside `<vault>/medha/`. An adapter must never write outside it and must never assume the vault keeps its private material in a folder called `private` or any other name: the root is relative to the vault and the vault is whatever the config says it is.

```text
<vault>/medha/
├── <project>/project.md      the board
├── <project>/logs/           receipts by date
├── <project>/notes/          knowledge by subject
├── sessions/<harness>/       imported harness transcripts (written by a tool, not by hand)
├── journal/                  one curated note per session worth keeping
└── inbox/                    proposals awaiting a person
```

`sessions`, `journal`, `inbox`, `templates`, `logs` and `notes` are reserved: they cannot be project slugs and MUST NEVER contain a `project.md`. Nothing outside `medha/` is written by Medha.

`<vault>/medha/sessions/<harness>/` is reserved for imported harness transcripts. They are marked `untrusted: true` and are testimony, never evidence (section 5, "Verification").

---

## 3. Task Line

A task is a checkbox line at column 0 followed by indented blocks.

```text
- [ ] #task owner::agent status::review priority::high type::fix slug::fix-login
```

The checkbox is `- [ ]`, `- [x]` or `- [X]`, followed by the `#task` marker. Fields use `key::value` syntax, are separated by spaces and may come in any order. The first five are required.

| Field | Values | Notes |
|---|---|---|
| `owner` | `me` \| `agent` | Who does the work. |
| `status` | `backlog` \| `in-progress` \| `review` \| `done` \| `blocked` | See section 5. |
| `priority` | `high` \| `medium` \| `low` | |
| `type` | `feature` \| `fix` \| `research` \| `review` \| `chore` | |
| `slug` | kebab-case, unique within the project | Stable task identity. Pattern: `^[a-z0-9]+(-[a-z0-9]+)*$`. |
| `blocked_by` | `slug[,slug...]`, optional | Tasks in the same project that must be settled first, or `external:<name>` for something only the owner can change (a credential, a decision, a third party). An unknown slug or a cycle is a lint error; an `external:` entry is not and keeps the task out of `ready` for ever, because no run can make it true. |
| `touch` | comma-separated repo-relative globs, no spaces, optional | The files the work may change (section 5, "The boundary"). |

The checkbox mirrors the status: `[x]` if and only if `status::done`; every other status uses `[ ]`.

**Parsing rule:** extract tokens with `/([\w-]+)::(\S+)/g` from the `#task` line. A value contains no spaces. A key that appears twice on one line is rejected with exit `4`.

**Extension tokens.** Any other `key::value` token (for example `milestone::` or `budget::`) is valid syntax and is preserved verbatim by every parser. Its value matches `\S+`, and its key MUST NOT be one of the names the Obsidian plugin exposes as task properties: `project`, `path`, `line`, `checked`, `fields`, `title`, `description`, `acceptance`, `note`, `run`, `trace`.

---

## 4. Blocks

Blocks are indented by exactly two spaces and follow the task line. There are no blank lines inside a task block and exactly one blank line between tasks. A block starts with a label: one `\w+` word followed by a colon, **inside** the bold markers (`**Word:**`).

Canonical slot order, used for every insertion: `Title`, `Description`, `Acceptance`, `Run`, `Baseline`, `Trace`, `Rejected`, `Note`, then the compatibility slots `Budget` and `Plan`, which parsers preserve verbatim. Unknown labels are kept after those. A task has at most one `**Run:**` and one `**Trace:**`: they are edited in place, never repeated.

```text
  **Title:** <imperative string>
  **Description:** <free text>
  **Acceptance:** 1. `<command>` exits 0. 2. ...
  **Run:** started <YYYY-MM-DD HH:MM> · ended <YYYY-MM-DD HH:MM> · repo <path> · branch <name> · base <sha>
  **Baseline:** <red|green> · exit <n> · <sha> · <YYYY-MM-DD HH:MM> · `<command>`
  **Trace:** commits <sha, sha> · PR #<n> · [<label>](<link>) · engram <topic_key>
  **Rejected:** <attempt> · <what was proposed> · <why it was refused>
  **Note:** <why it is blocked, or anything a reader needs>
```

All timestamps are local 24-hour `YYYY-MM-DD HH:MM`: never ISO with a `T`, never time only. Segments are joined by ` · ` (U+00B7 with a space on each side).

### Acceptance

Numbered items (`1.`, `2.`, ...). When the task reaches `review`, **each item names the command that decides it, in backticks**. "The board shows the tasks" is a wish: nothing can decide it. `medha lint` warns (exit `0`) per numbered item on a `review` task that names no command, with the slug and the item number.

### Run

Written when execution starts and completed when it ends.

- `started` is set when the task moves to `in-progress`. `ended` stays empty until execution stops.
- `repo` is the absolute path of the working repository and `branch` the branch the work was done on, set at start and updated at finish.
- `base` (optional) is the short sha of `HEAD` when the run started; the commits in `**Trace:**` are those after it. Resuming a run keeps the original `started` and `base`.
- `started`, `ended`, `repo` and `branch` come before any free-text suffix such as `· back: <reason>`.
- The verification receipt is appended or replaced by `medha verify` (section 5): `verified <ts> · outcome <passed|failed> · sha:<short|none> · diff:+A/-D,Nf[+dirty]`, or `· boundary: <paths>` when `touch::` was violated.
- Values come from deterministic commands (`date`, `git rev-parse`), not from model self-report.

### Baseline

`red` or `green` with the exit status, short sha (`no-git` outside a repository), time and the command that ran, or `skipped · <reason> · <ts>` or `waived · <reason> · <ts>` (section 5, "Baseline").

### Trace

Pointers to the evidence. Everything is optional except where section 5 says otherwise.

- `commit <sha>` or `commits <sha1>, <sha2>`: short lowercase hex hashes produced by the work, from `git log`. The list ends at the next ` · ` or at the end of the line. It may be empty only for `owner::me` tasks.
- `PR #<digits>`: the pull request when one exists (uppercase `PR`, one space, `#`, digits).
- Optional pointers, none of them mandatory: a Markdown link to a task document or artifact, an Obsidian wikilink such as `[[notes/lessons#<slug>]]`, an `engram <key>` mirror, an `odd/` document path.

### Rejected

One line per refused round, written by whoever sends a task back and read before the next attempt starts, so the next run sees the dead end and not only the criterion (`**Rejected:** 1 · commit abc1234 (PR #1) · resolved the conflict by deleting the test`).

`medha review back` (or `medha done --reopen`) appends the line idempotently: the same round twice stays one line. `medha start` prints prior rejections before work resumes, and `medha lint` warns when a task has more than one `**Run:**` and no `**Rejected:**` line.

---

## 5. State Machine, Verification and Review

```mermaid
stateDiagram-v2
    [*] --> backlog
    backlog --> in_progress : run starts
    in_progress --> review : run ends
    in_progress --> blocked : cannot continue
    review --> done : human accepts
    review --> in_progress : human requests changes
    blocked --> backlog : human unblocks
    done --> [*]
```

`in_progress` is written `in-progress` in files.

| Transition | Who | Meaning |
|---|---|---|
| `backlog -> in-progress` | agent or human | Execution starts. |
| `in-progress -> review` | agent | Execution ended with a passing receipt; the human should look at the result. |
| `in-progress -> blocked` | agent or human | Execution cannot continue. |
| `review -> done` | human | Result accepted. |
| `review -> in-progress` | human | Changes requested; execution resumes. |
| `blocked -> backlog` | human | Unblocked and queued again. |
| `any -> blocked` | human | Blocked for external reasons. |

`review` means "look at the result", not "the result is correct". There is no approval gate before execution. The retired states `planning` and `approved` are rejected by `medha lint` (exit `1`).

### Derived states (never written)

| State | Meaning |
|---|---|
| `ready` | `backlog`, owned by an agent, every `blocked_by` settled |
| `waiting` | `backlog` with at least one blocker still open |

A blocker is **settled** when it is `done`, or when it is `review` with `outcome passed` in its `**Run:**`. Requiring `done` alone would deadlock an unattended night, because nothing is closed while no human is awake; accepting a bare `review` would let unverified work unblock its children. `medha ready` returns the ready queue in priority order.

### Status rules

| Status | Requirement |
|---|---|
| `in-progress` | Has a `**Run:**` block with `started`. |
| `review` | Has a `**Trace:**` block and a `**Baseline:**` line. |
| `done` | Has a `**Trace:**` block and the checkbox is `[x]`. A missing `**Baseline:**` is a warning. |
| any other | Checkbox is `[ ]`. |

`owner::me` tasks may be `review` or `done` without a `**Trace:**` block; when present, their `commits` may be empty. For `owner::agent` tasks the block must exist. `medha lint` exits `1` for a `review` task with no `**Baseline:**` and warns (exit `0`) for a `done` task without one. It warns for every `review` task with no outcome and exits `1` for a `review` task whose receipt says `outcome failed`.

`backlog -> in-progress` is a write, not a promise: `medha start <slug> --project <project>` (or positionally `medha start <project.md> <slug> [run-body]`) sets `status::in-progress` and stamps `started` before work begins. Without it the board keeps saying `backlog` for the whole execution and a stuck task looks exactly like an untouched one.

**The review cap.** Before an `owner::agent` task moves to `in-progress`, `medha start` counts the `status::review` tasks of the same project; at or above `review_wip_cap:` (frontmatter of `project.md`, default `5`) it exits `7` naming the tasks in review. The cap is soft: `--override-wip "<reason>"` starts the task anyway and appends `- override-wip: <slug> · <reason> · <date>` to `logs/YYYY-MM.md`, so an override is a decision that can be counted later. `owner::me` tasks and tasks already `in-progress` are never capped. A `blocked` task carries a `**Note:**` line saying why.

### Verification

A `review` task settles the tasks it blocks only when its `**Run:**` carries `outcome passed`, and only one thing may write that word: `medha verify <slug> --project <project>`. The command it runs is not an argument. It comes from `<vault>/medha/<project>/verify.md`, which the human writes:

```markdown
command: bash tests/run.sh
```

So an agent can **ask** for verification and cannot **choose** what verification means. The command runs in the project's `repo:` when declared, otherwise in the project folder. Its output is kept in `.verify/<slug>.log` and the SHA-256 of that output is printed with the verdict, so the next person can re-check a pass instead of trusting it.

It prints `wire-it: passed in 41s (rc=0, log .verify/wire-it.log, sha 4f2a91c0d3e1)` and replaces any previous verdict in the task's `**Run:**`:

```markdown
  **Run:** verified 2026-12-06 23:41 · outcome passed · sha:31167ee · diff:+61/-12,4f
```

A verdict belongs to a commit. `sha:` is the short `HEAD` of the repository the command ran in. `diff:+A/-D,Nf` is the size of the change against `origin/main` (against `HEAD~1` when there is none), with `+dirty` appended when the working tree held uncommitted changes. Outside a git repository the receipt says `sha:none` and carries no `diff:`.

`medha init` creates `verify.md` with the `command:` line commented out, and `medha verify` exits `2` when no active `command:` line exists, so a project nobody has configured cannot look verified.

| Exit | Meaning |
|---|---|
| 0 | The command passed; `outcome passed` is in the file. |
| 2 | No `verify.md`, no `command:` line, a bad invocation, or `touch::` used outside a git repository. |
| 3 | The task is already `done`. |
| 5 | The command failed, or the work left its `touch::` boundary; `outcome failed` is in the file. |
| 6 | The task is still `backlog`; verification is for work that exists. |
| 7 | The task's `**Trace:**` cites a `sessions/<harness>/` path. |

Imported transcripts under `<vault>/medha/sessions/<harness>/` carry `untrusted: true` and are never evidence that a task passed: a verdict stamped onto a transcript is testimony wearing a receipt.

### Baseline

A pass after the change does not say what the command did before it. So on `backlog -> in-progress`, `medha start` runs the `command:` of `verify.md` in the directory verification will use, outside the vault lock, and writes `**Baseline:**`, replacing any previous line.

```markdown
  **Baseline:** red · exit 1 · 4f3a2c1 · 2026-12-08 11:20 · `bash tests/run.sh`
  **Baseline:** green · exit 0 · 4f3a2c1 · 2026-12-08 11:20 · `bash tests/run.sh`
  **Baseline:** skipped · no verify.md · 2026-12-08 11:20
  **Baseline:** waived · docs only · 2026-12-08 11:20
```

- A green baseline is still worth writing: it tells the reviewer the later pass is no proof of the change.
- `skipped` is a fact, not an error: no `verify.md`, no `command:` line, the `repo:` is not on this machine, there is no `timeout` command, or the command ran over 300 s.
- `--no-baseline "<reason>"` writes `waived` without running anything. It also works on a task already `in-progress` that has no baseline yet.
- A `red` baseline is satisfied only by an `outcome passed` receipt whose `sha:` differs from the baseline's, so commit the work and then verify. With `no-git` there is nothing to compare.

### Review queue and closing

`medha review` prints every task in `review` across the vault (or one project), ordered by urgency: failed or `[stale]` first, then unverified, then passed. The `sha:` of the receipt is compared with the head of the project's repository, found through `repo:` (a path, or a URL or `owner/name` whose last segment is looked up under `MEDHA_REPOS`). When the head has moved past the stamped commit and that commit is not on `origin/main`, the pass is `[stale]`. A repository that cannot be found leaves the verdict alone: a missing clone is not evidence of drift.

| Command | What it does |
|---|---|
| `medha review` | the review queue for the whole vault |
| `medha review atlas` | the review queue for one project |
| `medha review promote atlas wire-it` | `in-progress -> review`; exits `6` unless the last `**Run:**` says `outcome passed` (alias `--review`) |
| `medha review accept atlas wire-it [...] --lesson "..."` | closes slugs (`status::done`, `[x]`, `notes/lessons.md`, one `done` log line) under one vault lock |
| `medha review accept atlas wire-it --force --lesson "..."` | closes even when the verdict is `[stale]` or failed |
| `medha review accept-merged atlas` | prints tasks whose sha is an ancestor of `origin/main`; writes nothing |
| `medha review accept-merged atlas --yes --lesson "..."` | closes those and only those (`--dry-run` wins over `--yes`) |
| `medha review weekly [atlas]` | lessons from the last 7 days plus older unquoted rule candidates |
| `medha review back atlas wire-it "reason"` | returns the task to `in-progress`, appends `· back: reason` to `**Run:**` and adds a `**Rejected:**` line |

The `--review`, `--accept`, `--accept-merged`, `--back`, `--digest` and `--weekly` flag forms are aliases. `medha done <slug> --project <project> --lesson "..."` closes one task and `--reopen "<reason>"` sends it back, both while holding the vault lock.

- Promotion also needs a baseline: a passing receipt with no `**Baseline:**` is refused with exit `5`, and a red baseline whose pass is stamped on the same commit with exit `6`.
- Accepting a task with no `**Trace:**` is refused (exit `5`); a `[stale]` or failed verdict is refused with exit `6` unless `--force` says a person looked.
- `accept` is idempotent: a slug already `done` prints `already done`, exits `0` and adds no second log line. With several slugs the valid ones are closed, each refusal is named, and the exit status is the highest code among them.
- `medha review digest [<project>]` prints a compact summary grouped as `1) failed/stale`, `2) already on main`, `3) needs eyes` (at most 10 tasks, then `+N more`), or nothing and exit `1` when empty. It shows the reason of a waived baseline; `accept` and `accept-merged` do not re-check the baseline.
- `medha list --waiting-on me` returns every task waiting on the human, including any task in `review` whoever owns it.

**Cost classes and aging** are derived when the queue is read and never written. A line is `merged` when its `sha:` (or a sha in `**Trace:**`) is an ancestor of `origin/main`; `reversible` when not merged, `outcome passed` on the current head and every changed file matches `docs/**`, `*.md`, `tests/**` or `CHANGELOG*`; otherwise `inspect`. Inside one urgency level `merged` sorts before `reversible` before `inspect`. Past 48 hours of waiting the line carries `[aging]`, past 7 days `[aging] [stale]`.

**Lessons.** Closing costs one sentence: `--lesson` is mandatory because a close that teaches nothing can be repeated for free. A blank lesson, or one that restates the title, is refused with exit `9`. It is appended to the append-only `notes/lessons.md` with the close date and the slug, and `**Trace:**` links it as `[[notes/lessons#<slug>]]`.

### The boundary: `touch::`

When a task declares `touch::`, `medha verify` lists what the work changed (`git diff --name-only HEAD` plus untracked files) and refuses to stamp `outcome passed` when a path falls outside the globs. The receipt names them, and the exit status is `5`:

```markdown
  **Run:** verified 2026-12-07 10:02 · outcome failed · boundary: tests/run.sh
```

A diff that stays inside the files the task was about is a diff a person can read, and the boundary makes an agent editing the test that grades it visible in the verdict. It cannot stop a determined agent by itself, since Markdown has no permissions. A task without `touch::` is unaffected; `touch::` outside a git repository is exit `2`, not a silent pass. A failed verification never moves a task forward.

---

## 6. Parsing, Byte-Stability and Lock Contract

A client needs these primitives plus config resolution:

```text
CONFIG  resolve config.md (section 1) and read the vault path
READ    project file by frontmatter field  (project: <slug>)
GREP    task lines  /^- \[.\] #task/  filtered by inline fields
EDIT    inline field value in place  (status::X -> status::Y) and the checkbox
INSERT  block of lines after a given line number
WRITE   new markdown file at a given vault path
```

No plugin. No API. No shared runtime.

**Byte-stability.** A mutating command touches only the bytes it must:

- the file's existing LF or CRLF line endings are preserved, and no UTF-8 BOM is emitted on new files;
- every untouched line, field, comment and custom section is byte-identical afterwards;
- edits are minimal byte splices of the task line or block, never a reformat of the file.

**Atomic writes.** A file is written to a sibling temporary file named `~syncthing~medha-*.tmp` (not `.md`, and ignored by Syncthing), flushed with `fsync` and renamed over the target. On Windows a rename that fails with a sharing violation is retried.

**The lock.** Every mutating command takes the per-vault exclusive OS lock (`medha lock path <dir>` prints it, `medha lock run <dir> -- <command...>` holds it around a command):

- the file is `<sha256-32>.lock` in the lock directory of section 1, held with `flock` on Unix and `LockFileEx` on Windows, with an `O_CREAT|O_EXCL` `.lock.excl` fallback where the OS lock is unavailable;
- it is never unlinked on release;
- a writer waits up to `MEDHA_LOCK_TIMEOUT` seconds (`--wait`, default `10`) and then exits `3` naming the lock path and its holder.

**One executor host per project.** The vault lock is machine-local and never replicates through Syncthing. Syncthing is transport, not a lock service: running writers on two hosts against the same project at the same time can produce Syncthing `*.sync-conflict-*` sibling files. Medha never auto-merges them and they must be resolved manually. Git merge markers (`<<<<<<<`, `=======`, `>>>>>>>`) inside `project.md` are rejected with exit `4`.

---

## 7. Exit Codes and CLI Surface

| Code | Meaning |
|---:|---|
| 0 | Success, including an idempotent no-op. |
| 1 | Operational failure, lint errors, nothing to do, task not found. |
| 2 | Usage error, invalid flag, unreadable config, vault not in the allow-list, missing `verify.md`. |
| 3 | Lock timeout, or a precondition state mismatch. |
| 4 | Malformed ledger contract, task not in `review`, slug already archived. |
| 5 | Verification failed, or `**Trace:**` or `**Baseline:**` missing on close. |
| 6 | Receipt or gate refusal. |
| 7 | Review WIP cap reached, or the trace cites a harvested transcript. |
| 8 | Budget exceeded, or a preflight check failed. |
| 9 | A lesson is required or unusable. |
| 10-17 | Reserved for loop stop reasons; see [loop.md](loop.md), which documents the optional loop and round contracts outside this spec. |
| 130 | Interrupted by SIGINT. |

With `--json`, a failure writes one envelope to **stderr** only, keys sorted and no trailing newline: `{"code":2,"details":{},"error":"usage","message":"...","ok":false}`.

**Global flags:** `--vault <path>` (also `MEDHA_VAULT`), `--json`, `--no-color`, `--now "YYYY-MM-DD HH:MM"` (also `MDN_NOW`; `--now` wins), `--wait <seconds>` (also `MEDHA_LOCK_TIMEOUT`, default 10), `-V` / `--version`.

| Verb | Purpose | Section |
|---|---|---|
| `medha init` | create a project (`project.md`, `verify.md`, `logs/`, `notes/`) and first-run config | 1, 2 |
| `medha add` | append a task to the backlog | 3, 4 |
| `medha list`, `medha ready` | filter tasks; list the ready queue | 5 |
| `medha start`, `medha done`, `medha verify`, `medha review` | the task lifecycle | 5 |
| `medha trace` | collect git metadata for a run (read-only) | 4 |
| `medha track`, `medha daily`, `medha status` | what needs a person; vault health (read-only) | 10 |
| `medha index` | deterministic digest of one project file (read-only) | 10 |
| `medha lint` | validate a project file | all |
| `medha log`, `medha archive` | append receipts; move done tasks to the month log | 8 |
| `medha note` | create or complete a note | 9 |
| `medha audit` | commit accountability report | 12 |
| `medha config path`, `medha lock path\|run` | inspect config; hold the vault lock | 1, 6 |

The protocol defines the behaviour of every verb; `medha --help` lists what a given build ships.

---

## 8. Logs

Cold storage lives next to the project file: `<vault>/medha/<slug>/logs/YYYY-MM.md`, one file per month, **append-only**. `project.md` stays the hot working set; logs hold what is closed or old.

Each month file starts with `# Log YYYY-MM` and holds two kinds of entries, every one timestamped `YYYY-MM-DD HH:MM` (local time, from the clock):

- **Lifecycle event**, one line: `- <timestamp> · <event> · <slug>[ · <text>]`. `slug` is `-` for project-level events. Events: `init`, `created`, `run-started`, `run-finished`, `blocked`, `review`, `done`, `reopened`, `archived`, `migrated`. The review-cap override is the one other line shape: `- override-wip: <slug> · <reason> · <date>`.
- **Archived task**, a section: `## <timestamp> · archived · <slug>` followed by the complete task block (task line plus its blocks) copied verbatim, indentation preserved.

Entries are written through `medha log` (or `medha archive`), never hand-formatted:

```text
medha log event   <project-dir> <event> <slug> [text...]
medha log archive <project-dir> <project.md> <slug>
medha archive [<project>] [slug...] [--dry-run]
```

`medha log archive` (and the batch `medha archive`) moves the block out of `project.md`, plus at most one trailing blank line, into the month file atomically under the per-vault lock (section 6). Exit codes: `2` bad arguments or event, `3` lock timeout, slug missing or task not done, `4` slug already archived in that month. `--now` or `MDN_NOW="YYYY-MM-DD HH:MM"` overrides the clock.

### Secrets in logs

The log is plain text in a vault that may be synced or exported, so `medha log` enforces three secret-hygiene rules on events, and rule 3 line by line on archived blocks:

- **Refused:** an event whose text names a credential is not recorded: no line, no month file created. Refused shapes are a credential file (`.env`, `id_rsa`, `id_ed25519`, `credentials.json`, `*.pem`, `*.key`, `.netrc`, `secrets.yml`, `secrets.json`) and a secret-bearing value (`Bearer <token>`, `sk-...`, `ghp_...`, `github_pat_...`, `xox?-...`, `AKIA...`, a `-----BEGIN ... PRIVATE KEY-----` header, a JWT, or an `UPPER_CASE` assignment such as `HASS_TOKEN=...`).
- **Visible:** logging never blocks the caller, so a refusal exits `0` and prints one line on stderr: `medha: warning: not logged: text names a credential (.env); refusing to record "blocked · fix-login", nothing appended`.
- **Redacted:** a secret inside text that is recorded is replaced, so the receipt survives and the value does not. A long opaque token (20+ characters mixing letters and digits, not a hex hash, path or timestamp) becomes `[redacted]`; an `X=value` pair keeps the key (`api_key=7f3Kq9Pp` becomes `api_key=[redacted]`, `DB_HOST=localhost` stays). Each redaction prints one warning; archived blocks are redacted line by line and every other line stays verbatim.

Daily, status and index never read `logs/`; they are for history and audit.

---

## 9. Notes

`<vault>/medha/<slug>/notes/<topic>.md` holds what the project learned: decisions and their reasons, findings, measurements. The extension is lowercase `.md`; Obsidian derives the display title from the file name, so `notes/auth-token-lifecycle.md` is "auth-token-lifecycle". One note per subject: append to the note that already covers it instead of starting a second one. Link a note from the task or project when it matters.

A note is never a database: no index table, no schema, no generated file and nothing an agent has to keep in sync.

| Folder | Holds | Ordered by | Written by |
|---|---|---|---|
| `logs/YYYY-MM.md` | receipts: lifecycle events and archived tasks | date, append-only | `medha log` / `medha archive` |
| `notes/` | knowledge: decisions, findings, measurements | subject, one file each | `medha note`, or whoever learned it |

Use a log for "what happened and when" and a note for "what do we know about this". `medha init` creates an empty `notes/` directory, and `medha lint` warns (exit `0`) when a project folder has none.

---

## 10. Digest and Warnings

`medha index <project.md> [--now "YYYY-MM-DD HH:MM"] [--stale-hours 24] [--done-hint 20]` computes a deterministic, read-only digest of one project file (it never reads `logs/`), so clients read its output instead of the whole file. Human output is `key=value` lines; repeated keys carry one item per line with tab-separated fields:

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
| `archive_hint=yes` | Printed only when `done_count` is greater than `--done-hint`. |

`medha lint` prints non-fatal warnings as `file:line: warning: ...` without changing exit status `0`:

- a task description over 600 characters, continuation lines included;
- a project folder with no `notes/` (section 9);
- a `done` task without `**Baseline:**`, or a `review` task with no outcome;
- a `review` task with no verdict while another task is blocked by it;
- a numbered `**Acceptance:**` item on a `review` task that names no command;
- more than one `**Run:**` and no `**Rejected:**` line;
- where the project's `repo:` is a local git repository: a `review` task with no `verify.md` beside `project.md`, or an `owner::agent` `review` task whose `**Trace:**` has no checkable token (a 7+ digit hex sha, `#<number>`, an `https://` URL or a `.verify/` path).
---

## 11. Text safety

Obsidian's editor reads a bare `<word>` as an unclosed HTML tag and stops rendering Markdown below it. Free text (title, description, acceptance, note, reason, log text) must never contain a tag-like token outside backticks.

A **tag-like token** matches:

```text
</?[A-Za-z][A-Za-z0-9._:-]*(?:[ \t][^<>`]*)?/?>
```

Examples: `<branch-name>`, `</x>`, `<br/>`.
- **Rewritten:** every tag-like token outside inline code is wrapped in backticks: `<branch-name>` becomes `` `<branch-name>` ``. Inline code is the text between matching backticks; with an odd number of backticks the text after the last one is left as is. Applying the rule twice changes nothing more.
- **Left alone:** text already in backticks, `a < b`, `x <3` (a `<` followed by a space or digit), autolinks (`<https://example.com>`, `<user@example.com>`), Templater `<% x %>`, link destinations such as `](<notes/x y.md>)`, HTML comments, the frontmatter and fenced code blocks.
- **Enforced:** the writing verbs (`medha add`, `medha start`, `medha done`, `medha review back`, `medha log event`, `medha note`) apply the rule automatically. `medha lint` reports any remaining bare tag in the body of `project.md` as an error (not in frontmatter, fenced code blocks or inline code).
- **Verbatim copies:** `medha archive` and `medha log archive` copy task blocks without rewriting prose, except the line-by-line secret redaction of section 8, "Secrets in logs".

---

## 12. Commit Audit and Trace Links

A task says what was done; the commit says what changed. Nothing in the format ties them together, so `medha audit [--repo <path>] [--since "14 days ago"] [--strict]` checks it from the outside. For every commit in the range it requires either a `Medha-Task: <slug>` trailer in the message or that commit's short sha in some task's `**Trace:**`, across `project.md` and `logs/`.

```text
$ medha audit --repo /home/user/projects/sample --since "14 days ago"
0e4ed76   trace       feat(review): the morning queue, with the evidence in the line
3bd6c9e   NO TASK     fix(cli): emit exit 2 on invalid --now
```

**The audit reports; it does not block by default.** It is read-only and exits `0`; `medha audit --strict` exits `1` when any commit in range is unclaimed. It does not invent the missing task, because a task written after the fact by the process that forgot it is not evidence. No git hook is required: the claim that survives every setup is the sha written into `**Trace:**` when the task closes.

### Trace links

A `**Trace:**` line is prose, so it can carry Obsidian wikilinks and Obsidian puts the task and the note in the same graph:

```markdown
  **Trace:** commit 0c52004 · [[pr-29-ledger-audit]] · [[notes/lessons#fix-login]]
```

Nothing in the parser treats a wikilink specially: it is text on the line the receipt already lives on, which is why this needs no new field and no new tool.
