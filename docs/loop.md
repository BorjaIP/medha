# `loop.md`: what a project optimises, and what that hides

`loop.md` lives next to `project.md` in `medha/<project>/`. It is where a project says what "better"
means, so that a nightly round can be judged instead of admired.

## One declaration

The **frontmatter** is the contract of a round (`kpi:`, `budget:`, `stages:`), read by
`medha loop` and described in [protocol.md, "The loop"](protocol.md#the-loop).
`medha init` scaffolds it. The KPI is declared there once.

```
---
kpi: "bash tests/run.sh --direction up"
boundary: only src/** changes enforcement: touch
boundary: no new dependencies enforcement: wish
---

# Loop

Prose for humans only.

- blind:: it cannot see a bug the suite never covered
```

| Where | Field | What it is |
|---|---|---|
| frontmatter | `kpi: <command> --direction <up\|down\|none>` | the command whose last line is the number, and which way is better. A number without a direction has no meaning |
| frontmatter | `model: haiku\|sonnet\|opus\|top` | optional: the tier every task of the project that declares no `model::` may run on. Left out, every tier is allowed |
| frontmatter | `boundary: <text> enforcement: <check\|wish>` | one boundary, once per line. `check` is one of the six the runner has (`touch`, `denied`, `receipt`, `baseline`, `verify`, `lock`); `wish` says nothing mechanical holds the line |
| frontmatter | `night: <HH:MM>-<HH:MM>` | optional: the window the night loop may run in, in the machine's clock. `22:00-06:00` crosses midnight. See [nightly.md](nightly.md) |
| frontmatter | `night-days: <list or range>` | optional: the days a window may open on, `mon-fri` or `mon,wed,sat`. A window that crosses midnight belongs to the day it opens. Left out, every day |
| frontmatter | `night-tasks: <n>` | optional: at most this many tasks per night, 1 to 999 |
| frontmatter | `night-harness: <label>` | the night preset's declared driver, such as `hermes`; only the first label of a legacy list is used |
| frontmatter | `usd: 5usd` under `budget:` | optional: `medha loop check` and `medha run` stop with `23 budget-usd` when reported spend reaches the limit or a launch reports no cost. With `--parallel 2` and a $5 cap, two $3 launches can finish but no third starts in that open round. |
| frontmatter | `plateau: <n>` | optional: an integer of 2 or more. `medha loop iter-end` records one KPI reading per iteration, and `medha loop check` stops with `21 plateau` when the last `n` readings of the round show no improvement in the KPI's direction. An unreadable reading counts as no movement, but a window with fewer than two numeric readings is a plateau only when every reading in it is unreadable |
| frontmatter | `discovered: <per-task>/<per-run>` | optional: how many tasks `medha add --discovered-by` may file, per source task and per run. Two integers of 1 or more, `3/10` when left out |
| frontmatter | `discovered-owner: me\|agent` | optional: who owns a discovered task, `me` when left out. `agent` puts it on the ready queue; an explicit `--owner` wins |
| body | `- blind:: <sentence>` | **what the number cannot see.** Six words minimum, because a placeholder is a decision not to answer |

`medha loop`, `medha lint`, `medha queue --weekly` and `medha preflight` read the command from that
one place. The last value a round recorded is not written back into `loop.md`: it lives in
`.medha/loop-log.md`, which `medha loop round-start` and `round-end` write, and a report quotes it
or says `unknown`.

## A run cannot file work without end

An agent files what it finds with `medha add --discovered-by <slug>`. Two caps keep a loop from feeding itself:

```
discovered: 3/10
discovered-owner: me
```

`discovered:` is `<per-task>/<per-run>`. `add` counts the tasks whose `**Origin:**` names the same source, and, when the run id is known, the same run. At either cap it refuses with exit 6, names the cap and its value, writes nothing and logs one `discovered-capped` event. A repeat of a slug already filed stays a no-op, checked before the cap, so it never counts against it. Without the key the caps are `3/10`; without a `loop.md` the defaults apply. A value that is not two integers of 1 or more is a contract error (exit 4) for `medha loop` and for `add`.

`discovered-owner: agent` makes a discovered task `owner::agent` instead of `me`, still in `backlog` and never started by `add`, so `medha ready` lists it. `--owner` on the command line wins.

## A boundary is a wall or a wish

A boundary says what must not happen while the project moves: only the tests may be edited, no new
dependency, no write outside a directory. Written as prose it is read once and forgotten after
compaction, so each one declares its enforcement on the same frontmatter line:

```
boundary: the test that grades the work stays untouched enforcement: touch
boundary: no new dependency without a person enforcement: wish
```

`enforcement: <check>` says the runner holds it, and the check has to be one of the six the runner
actually has: `touch`, `denied`, `receipt`, `baseline`, `verify` or `lock`. `enforcement: wish` says
nothing mechanical holds it. A wish is a **preference, not a rule**: the next reader should not
count on it, and `medha lint` prints the split so a project can see how much of its loop is only a
preference. A line that names a check outside that set is an error naming its line and the unknown
check.

`medha loop` reads the lines and `medha loop contract` prints them; `medha round --dry-run` prints
them beside the KPI. `medha lint` prints one line per project that declares boundaries,
`N enforced, M wish`, and prints nothing when a `loop.md` has none.

## A loop can be declared for a goal

`stop:` is one shell line in the frontmatter. `medha loop check` runs it at every check and stops
with `19 goal` when it exits 0, so a loop ends because the work it was declared for is done, not
because a clock ran out or a budget did. It runs under a cap of `MEDHA_LOOP_TIMEOUT` seconds (300
by default), because a check sits between tasks: a line that hangs is killed at the cap, and a
timed-out line is the goal not met, never a refusal.

The same cap bounds the commands a round runs. `kpi`, `round-start` and `round-end` kill the KPI
command, or the suite, and its whole process group at `MEDHA_LOOP_TIMEOUT` seconds and refuse with
exit 4, naming the command and the cap. The suite is the `command:` line of the project's
`verify.md` when a person approved it (an unapproved one is refused, exit 4), and `bash tests/run.sh`
when the project has no such line.

```yaml
stop: bash tests/goal.sh          # exits 0 when the objective is met
```

Three declarations worth writing down, all of them the same line:

| You want | The line |
|---|---|
| **this task**, until its acceptance passes | `stop: bash tests/run.sh` |
| **these five tasks**, then stop | `stop: test "$(grep -c '^- \[x\] #task.*slug::\(a\|b\|c\|d\|e\)' medha/atlas/project.md)" -ge 5` |
| **the whole backlog**, until it is empty | `stop: test "$(grep -c '^- \[ \] #task.*owner::agent' medha/atlas/project.md)" -eq 0` |

`medha run` launches the command the owner declared; what happens inside a launch is the harness's business.

```sh
medha run --project atlas --tasks 3 --budget 25m -- ./driver.sh {slug} {worktree} {brief}
```

Instead of `-- <command...>`, use `medha run --project atlas --budget 25m --harness hermes --model example`
to select a [declared driver](configuration.md#declared-drivers). Supply exactly one command source.
Missing declarations or required models stop dispatch. Literal `quota` terms are validated but not enforced.

`medha run` is the native runner. It takes the ready tasks one at a time, in the order `medha ready`
lists them. It refuses to start, with exit 6, when `verify.md` is missing or its command is not
approved, when the base branch does not exist, or when another `medha run` already holds the
project (a lease file in `<project>/.medha/run.lock` with the holder's pid; a lease whose process is
gone is taken over). For each task it checks that a review slot is free, creates
`<repo>/.medha/wt/<slug>` on branch `task/<slug>`, cut from `origin/<base>` (else the local
`<base>`), where `<base>` is `--base` or the repository's default branch (`main` when it cannot be
read), and never from the directory the run was started in. A `.gitignore` of `*` in
`<repo>/.medha/` keeps all of it out of commits. It starts the task there with a baseline measured
in that worktree, and a task whose baseline was skipped is blocked before the command runs. The
selected command runs under the task's `budget::`, then the runner verifies, refuses a worktree
with uncommitted files, and pushes, opens the pull request against `<base>` with `--no-auto` and
moves the task to `review`. Any failure after the start, a push included, leaves the task `blocked`
with the reason, which names the branch or pull request left behind, and deletes nothing remote.
A task another writer started first is skipped, not blocked, and the worktree and branch the run
created for it are removed. `--no-pr` skips the push and the pull request and reviews with the
commit as the trace. `{slug}`, `{worktree}` and `{brief}` in the arguments are replaced, `{brief}`
being a file with the task's title, description and acceptance under `<repo>/.medha/briefs/`; the
command gets `MEDHA_RUN`, `MEDHA_TASK` and `MEDHA_PROJECT` in its environment. When the command after `--` is a
single shell string the placeholders are substituted unquoted, so a path with spaces or shell
characters breaks it: pass the command as separate arguments after `--`. A task with no `budget::`
wall or token cap and no `--budget` carrying one is reported `skipped: no budget` and never
launched. A task with an invalid slug is blocked before the run builds a worktree path.
`--dry-run` prints the schedule and touches nothing.

`medha run --project atlas --preset night` uses the [night settings](nightly.md#when-the-night-runs)
for the driver, window and total attempts across all workers (`night-tasks`). The window end or an explicit
`--until HH:MM` stops dispatch with `stop: window` (exit 0), without interrupting active workers.

With `--tasks 10 --parallel 3`, ten attempts share three slots (range 1–8). Before each launch it
checks under the vault lock that both a worker and a review slot are free. Each unfinished task
reserves one review slot. Slots refill on completion unless the open round has a USD cap.
Above width 1 it prints elapsed seconds and any skip or block reason, then summarizes in launch order.
Parallel workers serialize Git ref changes and retry preparation lock contention three times.
A transient skip gets another admission check without spending an attempt.
If any task declares `touch::`, parallel runs skip fresh tasks with missing or malformed scopes
and defer overlapping globs. Use `--parallel 1` for unscoped tasks in mixed projects.

`medha run` is the native runner. It takes the ready tasks one at a time by default, in `medha ready` order.
It exits 6 for missing or unapproved `verify.md`, a missing base, or a busy project (pid in `<project>/.medha/run.lock`; stale leases are reclaimed).
For each free review slot it creates `<repo>/.medha/wt/<slug>` on `task/<slug>` from `origin/<base>` or local `<base>`,
never the starting directory. The base is `--base` or the repository default (fallback `main`). A `.gitignore` of
`*` in `<repo>/.medha/` keeps it out of commits. A competing start skips the task and removes the new worktree and branch.
The runner measures the baseline there, blocks on a skipped baseline, runs the command under `budget::`, verifies,
refuses uncommitted changes, pushes and opens a pull request against the base with `--no-auto` before moving to `review`.
Failures after start, including push failures, leave the task `blocked` with the reason and any branch or pull request
left behind; nothing remote is deleted. `--no-pr` skips push and pull request and uses the commit as the review trace.

Arguments expand `{slug}`, `{worktree}` and `{brief}` (title, description and acceptance under `<repo>/.medha/briefs/`).
The command receives `MEDHA_RUN`, `MEDHA_TASK` and `MEDHA_PROJECT`. Pass separate arguments after `--`: a single shell
string substitutes unquoted, so spaces or shell characters break paths. Invalid slugs are skipped, as are tasks without
a wall, token or USD cap in `budget::` or `--budget` (`skipped: no budget`). `--dry-run` only prints the schedule.

`budget::12.5usd` or `--budget 12.5usd` caps one launch (0–10000 dollars, at most two decimals).
A [driver](configuration.md#declared-drivers) reports cost only at the end. Medha cannot price or stop a launch mid-flight.
For a capped round the pool checks recorded spend before each driver admission and waits for all active workers
before refilling slots. Already admitted launches may overshoot the cap together; the cap is not a spending guarantee.

The run ends on its first stop: `budget-usd` (exit 23, before the next launch), `drained` (nothing ready), `tasks` (`--tasks` attempted, default 1),
`stop-file` (`<project>/.medha/stop` exists), `review-cap` (exit 22: the project already holds
`review_wip_cap` tasks in review; the runner never passes `--override-wip`), `interrupted` (exit
130: SIGINT or SIGTERM stops admission, signals all active driver groups and waits for them).
The report names each interrupted task's actual state: blocked when possible, otherwise still
in progress if the lock was unavailable, and names the worktree, branch and any known pull request left behind. A failed worker blocks only its own task. Failure to block
stops the run with `block-failed` (exit 1). If every attempted task ended blocked, the run exits 6.

### Resume an interrupted run

```sh
medha run --project atlas --list-runs
medha run --project atlas --resume
medha run --project atlas --resume -- ./driver.sh '{slug}' '{worktree}' '{brief}'
```

The first command reads `<project>/.medha/runs/<run-id>.md` without a lease, listing id, state (`running`, `dead`
or `finished`) and last phase, newest first. The journal stores pid, start, checkout, base, preset and limits, not argv.
Each phase appends under the ledger lock. A terminal stop marks the run finished.

Run `--resume` from the original checkout. It takes the project lease and selects the newest run
whose runner is dead and whose journal has no terminal stop. Before touching tasks, it checks
each recorded driver group against a fingerprint of its leader's start time and command from
`ps`. The runner sends TERM to the matching group, waits 250 ms, then sends KILL only if
the leader still matches. Check skipped groups yourself: an
unidentified or changed leader is not safe to signal.

The report lists groups and tasks. Reviewed or blocked tasks stay put; in-progress tasks with new commits
go straight to verify, publication and review. If the run died during publication, check the remote for a pull
request before retrying. Without new commits, the driver starts again with `start --resume`
and spends another attempt. The original task limit minus tasks already attempted determines
how many new tasks may start. Passing `--tasks` again does not change it. The original base,
preset, fallback budget, `--no-digest` and `--no-pr` carry over, as does width unless you repeat `--parallel`.

For a declared driver, the journal stores only its harness label. Resume looks up that label
in the current `config.md` and refuses if it is missing. If the driver requires a model, repeat
`--harness LABEL --model ID`. An ad hoc command is never cached: pass it again after `--` for
a relaunch. Verification alone does not require the ad hoc command. Resume updates the same
digest under the original run id. A fresh run may reuse only a finished journal's id.

## The morning digest

A run writes `notes/run-<run-id>.md` in the project and prints its path last. Reusing the id
replaces that digest, never an unrelated note. Non-kebab or overlong ids use a hash in the
filename. The note reports the program without arguments, times, stop reason, attempts,
discoveries and cap refusals. Spend sums the figures behind the driver's `**Budget:**` records;
missing usage makes token and call totals unknown, not zero. **Needs you** lists work to review
or unblock. Use `--no-digest` to skip the note; `--dry-run` never writes it. A write failure
warns without changing the run's exit code. On interruption the digest does not wait for a lock.

## Why `blind::` is an error when it is missing

`medha lint` fails a `loop.md` whose body has no `blind::`, and fails one whose blind spot is under
six words. Two examples from the rule, both of them real habits:

- A project whose KPI is **"the suite passes"** cannot notice that the suite does not cover the bug.
  The number goes up the week the tests go quiet, which looks exactly like progress.
- A project whose KPI is **"no false coverage"** pays in abstentions. The safest way to never be
  wrong is to never answer, and the metric will reward it.

A metric without a blind spot is either trivial or misunderstood. Writing the line forces the second
case into the open, where the weekly review can act on it instead of trusting the graph.

The blind spot says what the number cannot see. `notes/anti-vision.md` says the opposite thing: which
Tuesday the number is not allowed to bring — three dated sentences such as "three weeks of green
checks and nobody read a diff". A KPI makes a project move; the anti-vision says which way it must
not move, and `medha review` prints it before the verdict so the person forming one reads it first.
`medha queue --weekly` lists the projects whose file gained a sentence that week, and `medha lint`
warns, without failing, when a project folder has none.

## Where it is read

- `medha loop` — the frontmatter, as the round's contract, including every `boundary:` line.
- `medha lint` — errors on a KPI with no `blind::` or a placeholder one, errors on a boundary whose
  enforcement is missing or outside the six checks, and prints `N enforced, M wish` for a project
  that declares boundaries.
- `medha queue --weekly` — prints the KPI beside its blind spot, with the value the last round
  recorded or `unknown`, and lists the projects whose `notes/anti-vision.md` carries a sentence dated
  that week. **It never runs the command**: a weekly report that executes project code
  is a report nobody can run on a laptop they do not trust.
- `medha preflight` — runs the KPI command before an unattended round, because there the command's
  exit code decides whether the round starts at all.

## The board loop: the harness iterates, Medha answers

A run never merges and never closes a task, and Medha does not decide how a harness loops
*inside* a task. It
answers the two questions a loop needs, and nothing else: **what may start now** (`ready`) and
**whether the loop should still be going** (`loop check`, `stop:`). Everything between those two is
the harness's business.

```bash
while slug=$(medha ready --project p --json | jq -r '.[0].slug'); do
  medha start --project p "$slug" --no-baseline --worktree "$wt" "round $round"
  # the harness does the task its own way: a prompt, a skill, /goal, subagents.
  medha verify --project p --slug "$slug"
  medha queue p --land
done
```

### The superseded Bash loop

`integrations/night/run.sh` is the old implementation, no longer started by the timer: `queue
--accept-merged` first, without `--yes`, so a pull request somebody else merged is listed in the
digest as a row a person can close instead of lingering in
review, one worktree per task cut from `origin/main` — or from the `base::<sha>` token the task
carries, so a trial runs at the commit it names and its commit count is measured from there —
recorded on the task with `start --worktree`, one receipt per task
carrying both exit codes, a pull request only after the loop re-runs both suites itself, and a stop
when the board empties, a cap is reached, `MAX_FAILS` tasks in a row come out red, or `<out>/stop`
exists. A `base::` that names no commit in the checkout is written down as `bad-base` and skipped
instead of running somewhere else. Only the script can arm auto-merge with `night-merge: auto`.

Four things are the binary's and are calls to it: `preflight` before the first task, `harness` for
the driver order, `cleanup` for the trees a finished task no longer needs, and `pr` for the pull
request — its body is the repository template, and its "How it was verified" section carries the
suite's own last lines, because `medha pr` refuses a promise. What is left in the script is the loop
and the receipts.

A `medha ready` that fails ends the night with exit 1 instead of reading as an empty board, and a
slug outside `[a-z0-9-]+` ends it with exit 2, because the slug names a directory the loop deletes.
A task with neither description nor acceptance is skipped. The brief, the agent's `<slug>.status`
and the loop's `<slug>.receipt` all live in `<out>/logs`, outside the worktree the agent commits.

Two outcomes that look like failure but are not: a driver that ends with no commit (the task was
already delivered) is written down as `no-commit` and is never handed to the next driver, and the
slug is skipped for the rest of the run so the loop does not pick it again. The drivers come from
`medha harness` — the one `harnesses:` line in `config.md` — with `codex` appended when it is
installed but unlisted and a name the loop cannot drive dropped; `ORDER` overrides the order for one
run, and only a non-zero exit moves down the chain. The first of them is handed to `medha start` as
`--harness`, so the **Run:** line names the driver the loop launched and not whatever the checkout
happened to detect; `claude` in `ORDER` is written `claude-code`. When that driver fails and the
next one runs, the `say` line names the failed one and `driver:` in the receipt names the one that
ran.

A `medha start` that refuses a task (the review cap at exit 7, a blocker, the attempts spent) is
obeyed: the receipt reads `verdict: refused-<exit>`, the slug is skipped for the run and no driver
starts. The brief names the task's own worktree, so a driver that follows it edits the branch the
loop pushes and not the project checkout.

The run holds `<out>/night.lease` from its start to its end, taken under the vault lock and renewed
before every task: `pid`, `host`, `started` and `expires` (`LEASE_SECONDS`, three hours). A second
`run.sh` that finds a lease held by a live pid, or by another host before it expires, prints `lease
held by <pid>`, dispatches nothing and exits 0; a lease whose pid is gone on this host, or whose
expiry passed, is taken over. A driver that exits non-zero with a dirty tree has that tree
committed as `wip(<slug>): driver exited <rc>` and pushed, and a worktree whose commits are not on
the remote, or the next night's old tree for the same slug (`verdict: tree-kept`), is never
deleted.

A task may produce another task, or a bug worth its own line. The loop does not need to know: it
reads the board again on every round, so whatever the agent added is simply the next one.
