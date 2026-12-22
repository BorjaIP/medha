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
| frontmatter | `verify: local\|ci` | Native runs use local acceptance by default. In CI mode GitHub required checks on the protected default branch decide the merge. Any other value exits 4. |
| frontmatter | `task-wall: 25m` | optional: shorten the 60-minute deadline for each driver launch. Use the same duration as `budget.wall` (e.g. `90s`, `25m`, `1h`). A shorter task budget wins. |
| frontmatter | `max-fails: <n>` | stop after this many blocked tasks in a row (positive integer, default 3). A review resets the count; a skip leaves it unchanged. |
| frontmatter | `night-harness: hermes,codex` | one declared driver or a comma-separated list in [fallback order](nightly.md#when-the-night-runs) |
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

## Goal mode

`medha run --project atlas --goal trim-latency --iterations 8 --budget 25m --harness hermes`
iterates one unblocked `owner::agent mode::goal` task. Its title and description state the goal.
Use a task cap or `--budget` per launch. Replace `--harness hermes` with `-- ./driver.sh '{brief}'`
for a custom driver. Do not combine `--goal` with `--tasks`, `--preset` or `--parallel` above 1.

Add `stop: bash tests/goal.sh` to the [round contract](protocol.md#the-loop). Medha reuses the open round
or starts one and leaves it open. It tests `stop:` in the task worktree before launching and after each
`loop iter-end` KPI reading. Exit 0 means `goal` (19), even at startup. A timeout means not met
(`MEDHA_LOOP_TIMEOUT`, default 300 seconds). A red round baseline prevents a launch (16).
Other [loop stops](protocol.md#the-loop-stops) include round budgets (including USD) and `plateau:`.
Medha also checks `--until`, the stop file and `--iterations` (default 10, maximum 100; `iterations`, exit 25).

Each launch gets fresh context in the same `task/<slug>` worktree. Read `{brief}` for the goal,
acceptance, iteration, remaining budget and state note path. Commit on the task branch, append **Did**,
**Learned** and **Next** to the note and file discoveries only via `medha add --discovered-by <slug>`.
Medha records the iteration number, time, KPI and spend. Two consecutive driver failures block the task.
A [quota hit](#driver-quota) counts as neither a failure nor an iteration. After the pause or a
`--resume` following exit 24, the driver retries the same iteration in the same worktree.

An orderly stop runs verification. Failure blocks the task; success leads to review with the PR URL
and stop reason. An unmet goal produces an unarmed draft. Meeting the goal alone never closes the task.

In the morning read the digest's **Goal** table and `notes/goal-<slug>.md`. For a killed run, edit
the goal or `stop:` and [resume](#resume-an-interrupted-run) with `medha run --project atlas --resume`.
Unlike ordinary runs, commits do not end iteration: resume checks the goal before the next unrecorded launch.

## Running the board

`medha run` launches the command the owner declared; what happens inside a launch is the harness's business.

```sh
medha run --project atlas --tasks 3 --budget 25m -- ./driver.sh {slug} {worktree} {brief}
```

Use `-- <command...>` or a [declared driver](configuration.md#declared-drivers) like `--harness hermes --model example`. Missing declarations or required models stop dispatch.
With `verify: local` or no key, preflight runs `bash tests/run.sh` unless `MEDHA_BASELINE` specifies another baseline. Missing or unapproved `verify.md` stops dispatch (exit 6).
With `verify: ci`, the worker skips local baselines and `verify.md`, but still runs a task’s `verify::<script>` before publishing. It must arm auto-merge. The receipt names the PR, not a local pass.
CI is only as strong as branch protection. Without required checks it guarantees nothing: the runner refuses missing or unreadable requirements (exit 4). Require `owner_merge` for sensitive or oversized changes and configure its owner reviewer; Medha does not audit that policy.

`medha run --project atlas --preset night` uses the [night settings](nightly.md#when-the-night-runs). The window end or `--until HH:MM` stops new tasks (`stop: window`, exit 0) without interrupting active workers.

With `--tasks 10 --parallel 3`, ten attempts share three slots (width 1–8). Admission reserves a worker and a review slot under the vault lock.
Slots refill on completion unless the round has a USD cap. Parallel runs report elapsed time and skip or block reasons, then summarize in launch order.
Workers serialize Git ref changes and retry preparation lock contention three times. A transient skip gets one more admission check; resumed tasks keep their original slots.
If any task declares `touch::`, parallel runs skip fresh tasks with missing or malformed scopes
and defer overlapping globs. Use `--parallel 1` for unscoped tasks in mixed projects.

`medha run` is the native runner. It takes the ready tasks one at a time by default, in `medha ready` order. Before dispatch it checks `gh auth status --hostname <host>` for the origin host (default `github.com`) and runs `git fetch origin`. `--no-pr` skips only login. Either failure, a missing base or a busy project exits 6 (pid in `<project>/.medha/run.lock`; stale leases are reclaimed).
Each review slot uses `<repo>/.medha/wt/<slug>` on `task/<slug>` from `origin/<base>` or local `<base>`, never the starting directory. The PR targets `--base` or the repository default (fallback `main`).
The last `base::<sha>` in the header, Description or Acceptance pins the checkout only. An unresolved commit is noted as `bad-base` and skipped. With both fields empty the task is skipped as `no-brief`.
A `.gitignore` of `*` in `<repo>/.medha/` keeps it out of commits. A competing start skips the task and removes the new worktree and branch.
In local mode the runner measures the baseline there, blocks on a skipped baseline, runs the command under `budget::`, blocks a successful driver without a new commit as `no-commit`, verifies, refuses uncommitted changes, pushes and opens a PR before moving to `review`. It arms `gh pr merge N --auto --squash --delete-branch` only when the requested and actual bases match the repository default. Otherwise the trace explains why: a clean PR could merge immediately into its parent. A `blocked_by` predecessor with a PR must land on `origin/main` before the child starts, even after a passing review.
Failures after start leave the task `blocked` with the reason and any branch or PR left behind. GitHub may delete the branch on merge. In local mode `--no-pr` skips publication and traces the commit.

Arguments expand `{slug}`, `{worktree}` and `{brief}` (title, description and acceptance under `<repo>/.medha/briefs/`).
The command receives `MEDHA_RUN`, `MEDHA_TASK` and `MEDHA_PROJECT`. Pass separate arguments after `--`: a single shell
string substitutes unquoted, so spaces or shell characters break paths. An invalid slug is blocked before a worktree path is built; tasks without
a wall or token cap in `budget::` (or `--budget` if absent) are skipped. USD, attempts, calls and turns alone do not qualify. `--dry-run` only prints the schedule.

With a valid `loop.md`, the first eligible task opens one round for the board run. The KPI and suite run in the project repository, not each task worktree. Before admitting more work after a task finishes, the runner records a KPI sample if `plateau:` is set and honors `loop check` with its named exit code. Active workers drain. The final KPI and suite result close the round even after task failure. An interrupt or unreadable final measurement leaves a closing entry with `kpi unreadable` rather than an open round. A manually opened round remains under its caller's control. Without a contract, no round is created.

In an open round, each launch reserves its token cap until the batch drains, then reported spend counts. Wall-only tasks reserve no tokens.
`budget::25m,12.5usd` adds a per-launch cost cap (0–10000 dollars, at most two decimals). [Drivers](configuration.md#declared-drivers) report cost only at exit.
With a USD round cap, the pool checks spend before admission and drains active workers before refilling. Concurrent launches can overshoot together.

The run ends on its first stop: `budget-tokens` (exit 10, the next cap does not fit), `budget-usd` (exit 23, before the next launch), `drained` (nothing ready), `tasks` (`--tasks` attempted, default 1),
`stop-file` (`<project>/.medha/stop` exists), `review-cap` (exit 22 at `review_wip_cap`; no `--override-wip`), or `failures` (exit 6 at `max-fails`).
Count blocked workers in completion order, including journaled outcomes on resume. Review resets the count; skips do not. Admitted workers drain.
SIGINT or SIGTERM stops admission, signals active driver groups and waits (`interrupted`, exit 130). The report lists task states, worktrees, branches and known pull requests.
If blocking fails, the task stays in progress (`block-failed`, exit 1). If all attempted tasks block, exit 6.

### Driver quota

Use the driver's `quota:` list or `--quota 'rate limit|usage limit' -- ./driver.sh`. Only nonzero exits can match. Successful output stays in the task log.
With a night driver list, a match or launch failure tries the next driver in the same worktree without spending an attempt. Quota hits add no round usage.
Only exhaustion pauses new launches, not running workers. The journal records `paused`, the reason and wake time before retrying.
Waits start at `--quota-wait` (15m) and double per hit up to `--quota-max-wait` (2h). Use positive durations like `90s`, `15m` or `2h`.
If a pause would exceed `--quota-total` (6h), or the window closes or the stop file appears while paused, `stop: quota` (exit 24)
leaves paused tasks in progress. Interrupts still exit 130. The digest's **Quota** section reports hits, paused time and whether quota stopped the run.
Test only: `MEDHA_QUOTA_SCALE=0.001` scales all three durations (15m becomes 0.9s).

### Resume an interrupted run

```sh
medha run --project atlas --list-runs
medha run --project atlas --resume
medha run --project atlas --resume -- ./driver.sh '{slug}' '{worktree}' '{brief}'
```

`--list-runs` reads `<project>/.medha/runs/<run-id>.md` without a lease, listing id, state (`running`, `dead` or `finished`) and last phase, newest first.
The journal stores pid, start, checkout, base, preset, limits and usage, not argv. `--abandon RUN_ID` marks a dead run finished as `abandoned` without killing drivers or changing tasks.

Run `--resume` from the original checkout. It leases the project and tries dead journals newest first, skipping incompatible runs and missing worktrees.
It matches driver group leaders by PID and `ps lstart`, even across an `exec`. A different start time means no signal.
Matching groups receive TERM, then KILL after 250 ms if still matched. An unidentified or unkillable live driver blocks its task rather than risking a second launch.
A failed resume preparation (including exhausted attempts) blocks the task with a reason. If blocking fails, the journal remains recoverable.

Reviewed and blocked tasks stay put. Paused tasks retry even with commits and get a fresh wait allowance.
Other committed work goes straight to verification, publication and review; check for an existing PR first. Without commits, `start --resume` spends another attempt.
The original task limit, base, preset, fallback budget, `--no-digest` and `--no-pr` carry over. Only width can be changed with `--parallel`.
Resume looks up the saved harness in the current `config.md`; repeat `--harness LABEL --model ID` if needed. For ad hoc relaunches repeat `--quota` and the command after `--`.
Verification alone needs neither. Resume keeps prior review and blocked rows and adds new spend to the same digest. Fresh runs may reuse only finished IDs.

### Known limits

Lease and journal liveness use PID alone. PID reuse can make a dead runner look active; simultaneous stale-lease takeovers can race.

Discovered ownership and budgets are defaults: a driver can pass `--owner` and `--budget` and change `MEDHA_RUN` to evade the per-run discovery cap.
The per-source-task cap and the runner's `--tasks` limit still apply.

## The morning digest

A run refused after project resolution writes the reason and exit code to
`notes/run-<run-id>.md` without changing the refusal message. Before resolution there is no note.
A run that starts prints its digest path last. Reusing the id
replaces that digest, never an unrelated note. Non-kebab or overlong ids use a hash in the
filename. The note reports the program without arguments, times, stop reason, attempts,
discoveries and cap refusals. Spend sums the figures behind the driver's `**Budget:**` records;
missing usage makes token and call totals unknown, not zero. **Needs you** lists work to review
or unblock. `--no-digest` and `--dry-run` skip the note. Write failures warn without changing the exit code.
The final journal entry and digest allow at least three seconds for the lock even with `--wait 0`. An interrupted digest never waits.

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

At the start of each live run, Medha checks review traces (`PR #N` or `PR <url>`) against GitHub and the fetched `origin/main`. With `close: merged` in the project’s `loop.md` frontmatter, it closes all proven merges through the queue and saves each PR title as a one-line lesson. Otherwise it only reports what would close.
A closed unmerged CI pull request or a failed required check blocks the task with the reason. Pending checks leave it in review. A local harness can also drive the loop itself:

```bash
while slug=$(medha ready --project p --json | jq -r '.[0].slug'); do
  medha start --project p "$slug" --no-baseline --worktree "$wt" "round $round"
  # the harness does the task its own way: a prompt, a skill, /goal, subagents.
  medha verify --project p "$slug"
  medha review --project p "$slug" --trace "PR #$pr"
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
instead of running somewhere else.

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
