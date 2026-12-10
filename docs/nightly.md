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
