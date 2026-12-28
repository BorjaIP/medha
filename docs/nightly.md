# Nightly preflight

The timer starts `medha run --preset night`, which runs preflight against the project
repository. With `verify: ci`, it skips the local baseline.
The first failed check stops preflight. Standalone `medha preflight --json` prints `checks`,
`warnings` and `verdict`.

The repository is `$MEDHA_REPO` or `repo:` in `config.md`. The project is the one whose
`repo:` names that repository, else the folder with the same name.

| Check | What it catches |
|---|---|
| tree clean | Modified or untracked files that would be mixed into the round. |
| baseline green | `bash tests/run.sh` (or `MEDHA_BASELINE`) already failing before any change. |
| config readable | A missing `config.md` or one that defines no vault. |
| lock free | Another writer holding the vault lock. Also no project (or several) for the repository. |
| host matches | A project whose `host::` names another machine than `hostname -s` or `MEDHA_HOST`. |
| KPI command | The `kpi:` command of the project's `loop.md`, exiting non-zero. |

| Exit | Meaning |
|---|---|
| 0 | Every check passed. |
| 2 | Usage error. |
| 8 | A check failed. |

Each failure and each full pass adds a timestamped line to `$MEDHA_PREFLIGHT_LOG`, by default
`${XDG_STATE_HOME:-$HOME/.local/state}/medha/preflight.log`.

A missing `host::` is a warning and not a failure. Projects written before the field existed
do not have it, so turning its absence into an error would make every old project unrunnable.
A warning goes to stderr and never changes the exit code.

Standalone preflight only warns about missing GitHub authentication. A live native run requires
`gh auth status` for the origin host unless `--no-pr` is set. It always requires `git fetch origin`,
even with `--no-pr`. Either failure stops the run before worktree creation (exit 6).

Where preflight sits in a night, and what the guard after it checks, is in
[overnight.md](overnight.md).

## When the night runs

The window is the project's, so it lives in that project's `loop.md` next to the `kpi:` and the
`boundary:` lines, and the decision lives in the binary: a scheduler only has to ask.

```
night: 22:00-06:00
night-days: mon-fri
night-tasks: 3
night-harness: hermes,codex
```

| Key | Reads | Left out |
|---|---|---|
| `night` | `HH:MM-HH:MM`, two digits each, in the machine's clock. The end may be earlier than the start: the window then crosses midnight. Opening and closing at the same minute is refused | no timer or round window for a manual run |
| `night-days` | a comma list (`mon,wed,sat`), a range (`mon-fri`, or `sat-mon` across the weekend) or both | every day |
| `night-tasks` | a whole number from 1 to 999 | 5 with the preset, 1 without |
| `task-wall` | per-launch deadline, including fallback drivers and goal iterations. A shorter task wall cap wins | 60 minutes |
| `max-fails` | blocked tasks before the runner stops admitting work (positive integer); a review resets the streak, a skip does not | 3 |
| `night-harness` | one [declared driver](configuration.md#declared-drivers) from `config.md` or a comma-separated list in priority order | supply `--harness` or a command after `--` |
| `night-merge` | the preset rejects `auto` as a contract error; remove this key | the runner requests squash auto-merge only when the requested and actual PR bases both match the repository default |

`night-days` applies to the day the window opens: with `night-days: mon-fri`, the Friday night that
runs past midnight into Saturday is allowed, and the Saturday night that runs into Sunday is not.

Here each task starts with `hermes`. If its command cannot start or exits nonzero with a
matching quota message, `codex` gets the same task and worktree without spending an attempt.
Each driver uses its own quota patterns. Only after exhausting the list does the runner
[pause and retry](loop.md#driver-quota). Other failures still block the task. The journal,
run report and `medha status --agents` identify the driver for each task.

Run the preset from the project's checkout. An explicit `--harness` or command after `--` replaces the whole list:

```sh
medha run --project atlas --preset night
medha run --project atlas --preset night --tasks 1 --harness codex --until 05:30
medha run --project atlas --preset night --resume
```

This is the [day runner](loop.md), not a separate queue. On a fresh run,
explicit options override the defaults. Without a driver or command the run refuses to start.
The timer supplies neither a model nor a fallback budget: choose a driver that needs no
`{model}` argument, give each task a budget and either approve `verify.md` or set `verify: ci`. `--no-digest` suppresses
the [run note](loop.md#the-morning-digest) and [resume](loop.md#resume-an-interrupted-run) keeps the original driver
and task limit. Repeat `--preset night` to apply the current window on resume.

Outside the allowed window, or when it ends, the runner reports `stop: window` (exit 0).
It checks before dispatch, not during a task. `--until HH:MM` replaces the window with the
next occurrence of that local time, stopping immediately in the named minute.

```sh
medha nightly due --project <slug>      # 0 inside the window, 7 outside it or with no window
medha nightly status --project <slug>   # window, days, next opening, last digest, lease
medha nightly timer --project <slug>    # writes the systemd user units
```

These three sit beside `nightly install`, `check` and `guard`: `install` still copies the plugin's
prerelease into a vault, and `timer` is the one that writes systemd units.

`due` reads the clock and `loop.md` and nothing else, so `--now "YYYY-MM-DD HH:MM"` pins it. It prints
the window, the day list and the next opening, then `due: inside the window` or why it is not. With no
`night:` line it prints `no night window declared` and exits 7. A `loop.md` that does not parse exits 4.

### The timer

`medha nightly timer --project <slug> --print` prints two units and writes nothing. Without `--print`
it writes `medha-night-<slug>.service` and `.timer` under `~/.config/systemd/user/` (or
`$XDG_CONFIG_HOME/systemd/user/`) and prints three commands for you to run:

```sh
systemctl --user daemon-reload
systemctl --user enable --now medha-night-<slug>.timer
systemctl --user list-timers medha-night-<slug>.timer
```

- The timer fires when the window opens, on the days `night-days` lists, with `Persistent=false`: a
  machine that was off at 22:00 skips that night and does not start one at 07:00.
- The service is `Type=oneshot`. `ExecCondition=` runs `medha nightly due` first, and systemd skips the
  service, without marking it failed, when that exits 1 to 254. `ExecStart=` is
  `medha run --project <slug> --preset night`. Both commands use the same binary and vault.
  The service starts in the project's checkout and reads the preset at launch.
- Regenerate the units and reload systemd when migrating from Bash or changing the opening
  time or days. Changing the driver, task limit or closing time alone needs no new unit.
- On WSL the distribution needs `systemd=true` in `/etc/wsl.conf`, and nothing runs while WSL is
  stopped.

### Running unattended

Day and night runs share the project lock at `.medha/run.lock`. A live holder blocks a
second run (exit 6). A dead PID lets the next run reclaim the lock. Schedule the project
on one machine. To stop new tasks, create `.medha/stop` in the project directory and
remove it before the next run.

At startup the runner reconciles pull requests with the board. Without `close: merged`,
the runner only previews which rows would close. With it, the runner closes proven
merges and saves each PR title as the lesson. See [the board loop](loop.md#the-board-loop-the-harness-iterates-medha-answers).

The runner opens the round before dispatch, checks the loop gates between tasks and
closes the round with the KPI. A task with neither a description nor acceptance criteria
is skipped, as is a task whose `base::` cannot be resolved to a commit. Skips neither
count toward the task limit nor reset the failure streak. A driver that succeeds without
a new commit blocks the task as `no-commit`. A driver that reaches its deadline blocks
it as `deadline`. Inspect the worktree for unfinished changes before retrying.

### The digest

The [run note](loop.md#the-morning-digest) lists outcomes, branches and PR links under
`## Attempts`, and review or retry actions under `## Needs you`. Check GitHub for live
check results and pending owner approvals.

If the runner finds the project but refuses to start, the note records the reason and exit
code, including a failed preflight or a busy project. `--dry-run` and `--no-digest` skip the note.

`medha nightly status` shows the runner, the project's latest `notes/run-*.md` by modification
time (day or night), and the contents of `.medha/run.lock` if present. It falls back to the last
legacy digest under `.medha/night` if there is no native note. The lease file alone does not
prove that the process is alive.
