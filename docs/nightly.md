# Nightly preflight

`medha preflight` runs before any unattended round. It is fail-closed: a run that
starts on a dirty tree or a red baseline produces work nobody can attribute, so the first
failed check stops it. `--json` prints `checks`, `warnings` and `verdict`.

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

Where preflight sits in a night, and what the guard after it checks, is in
[overnight.md](overnight.md).

## When the night runs

The window is the project's, so it lives in that project's `loop.md` next to the `kpi:` and the
`boundary:` lines, and the decision lives in the binary: a scheduler only has to ask.

```
night: 22:00-06:00
night-days: mon-fri
night-tasks: 3
night-harness: claude-code,codex
```

| Key | Reads | Left out |
|---|---|---|
| `night` | `HH:MM-HH:MM`, two digits each, in the machine's clock. The end may be earlier than the start: the window then crosses midnight. Opening and closing at the same minute is refused | no window: the night never runs |
| `night-days` | a comma list (`mon,wed,sat`), a range (`mon-fri`, or `sat-mon` across the weekend) or both | every day |
| `night-tasks` | a whole number from 1 to 999 | the runner's own default, 5 |
| `night-harness` | a comma list of harness names | the order `medha harness` prints |
| `night-merge` | `auto` lets the night arm auto-merge on the pull requests it opens; any other value is the same as leaving it out | the night opens pull requests with `--no-auto` and never merges |

`night-days` applies to the day the window opens: with `night-days: mon-fri`, the Friday night that
runs past midnight into Saturday is allowed, and the Saturday night that runs into Sunday is not.

An unreadable value is a contract error naming the line, and `medha loop contract` prints what was
declared.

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
  `integrations/night/run.sh` of the project's checkout.
- The unit sets `MAX_MINUTES` to the length of the window, `MAX_TASKS` from `night-tasks`, `ORDER` from
  `night-harness` and `OUT` to `<project>/.medha/night`, where the digests go.
- One project, one pair of units: each window is its own `OnCalendar` line. A project that changes its
  window needs `timer` again, and the services of two projects do not coordinate with each other.
- On WSL the distribution needs `systemd=true` in `/etc/wsl.conf`, and nothing runs while WSL is
  stopped.

### The digest

`integrations/night/run.sh` writes `digest-<YYYY-MM-DD>.md` in `OUT` (`<project>/.medha/night`) when
a run ends, whatever ended it: an empty board, a cap, the lease lost, a gate stop or a refused
preflight. It lists the date, the attempts, each task's verdict, its pull request and that pull
request's state, and, under `## Rows a person can close`, the plan `medha queue --accept-merged`
printed. The night runs it without `--yes`, so it applies nothing and closes no row: a person
closes them. `## What waits on you` holds only
what a person must do: a pull request whose `owner_merge` is pending, a red check, a task that ended
red with no pull request, a round left open. A night with none of those prints `nothing waits on you`.
A run that finds the lease held by another writes nothing, so it cannot overwrite that night's digest.
`medha nightly status` prints the path of the latest one.

### What the loop still cannot check

`due` answers one question, whether the clock allows a night. It does not know:

- a pull request whose branch went `BEHIND` `main`, which `strict` protection leaves waiting;
- a red required check on a pull request an earlier night opened;
- a merge that landed and needs `medha queue --accept-merged --yes` before the board is true; `run.sh`
  only prints that plan first, it closes nothing, and `due` does not wait for it;
- who else is working on the board: `run.sh` holds `night.lease` inside its own `OUT` folder, so it
  stops a second start that shares that `OUT`; two runs with different `OUT` share no lock, and
  `status` always prints `lease: none` because it does not read the file;
- a window that closes under a task: `MAX_MINUTES` is read between tasks, and one task can still run
  past it for up to the driver's own timeout;
- a `loop.md` that fails the contract: `due` exits 4, systemd skips the night, and the reason is
  only in the journal.
