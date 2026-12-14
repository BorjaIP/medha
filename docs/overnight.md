# Firing a night

A night is three commands in this order, then a harness session that does the work.
`medha` starts no agent: it refuses a night it cannot see through, records the round,
and stops. The pieces are [preflight](nightly.md), `medha nightly guard` and
[`medha loop`](loop.md).

## The three commands

```
medha preflight                                  # tree clean, baseline green, lock free, host, KPI
medha nightly guard --until 06:00                # the executor answers, and there is a window
medha loop round-start --project <slug>          # records the baseline KPI and opens the round
```

Run `preflight` first: it is fail-closed on the machine the night runs on (dirty tree, red
baseline, held lock, wrong host, broken KPI command) and exits 8 on the first failure. The
guard covers what preflight cannot see — the other machine. `round-start` is the ledger's
first write of the night; after it, the harness session runs `/medha-run` per task
(`harnesses.md`), and `medha loop round-end --kpi <value>` closes each round.

## The guard

```
medha nightly guard [--peer HOST:PORT] [--until HH:MM] [--retry SECONDS]
```

The peer is `--peer`, else `MEDHA_PEER`, else `192.168.1.105:9990`. The check is a TCP
connect with a three second timeout per resolved address, not a ping and not a read of a
config file: the night that died had a healthy config and a suspended peer, and only the
handshake tells those apart. Nothing is created before the guard passes — no branch, no
worktree, no round.

| Exit | Message | What happened |
|---|---|---|
| 1 | `executor peer <addr>: No route to host` | The peer is off, suspended, or off the network. Wake it; do not retry blindly. |
| 1 | `executor peer <addr>: Connection refused` | The machine is up and the A2A endpoint on that port is not. Wrong port, or the service stopped. |
| 1 | `executor peer <addr>: ... timed out` | Filtered port or a handshake that never completes. A suspended Windows box can also look like this. |
| 1 | `executor peer <host:port>: <name resolution error>` | `--peer` or `MEDHA_PEER` does not name a host the orchestrator can resolve. |
| 2 | `usage: medha nightly ...` | Bad `--until` (`06:00`, not `6:00`), or a guard flag given to `install`/`check`. |
| 6 | `<window> left before HH:MM; a night needs at least 30m` | The launch is too late. Nothing was started. |
| 0 | `peer <addr> awake` / `window 7h 00m until 06:00` | Proceed to `round-start`. |

`--retry SECONDS` keeps trying with a five second pause until first contact or the budget runs
out, then reports the same failure. The guard holds no state, so a retry is always safe: there
is no branch or worktree of its own to pick up or collide with.

`--until HH:MM` is the next time the clock reads that, so `23:00` to `06:00` is a seven hour
window and not minus seventeen. Without `--until` the guard reports the peer and says nothing
about the window; the minimum it enforces is 30 minutes, fixed.

## The morning report

Written by the owner or by whatever reads the ledger in the morning, from the ledger. It says,
per item:

- **ran** — task slug, branch or worktree, commit range, the round it belongs to.
- **skipped, and why** — the window ran out, the guard never passed, the peer died mid-run,
  the budget stopped it (`medha loop status`, the eight stop reasons), the plan stamp was
  stale (`plan-verify` exit 6), or the item was never queued.
- **the KPI** — the value `loop round-end` recorded, beside the `blind::` line of the project,
  because a number without its blind spot is the report the loop exists to prevent.
- **what it could not read** — the runs whose `**Trace:**` block never closed, named as
  unknown rather than omitted.

It claims nothing it did not read. `medha status` and `.medha/loop-log.md` are the sources;
`medha queue --weekly` runs no project code, so it can be read on a laptop you do not trust.

## What is not built yet

`medha nightly` does not launch a night. It installs the plugin (`install`, `check`) and now
guards the launch (`guard`); there is no branch, no worktree and no list of items anywhere in
the verb, so there is no morning report section to print from it and no existing branch for a
retry to pick up. The guard is a function the launcher will call first. Until that launcher
exists, the branch is created by hand, the report is written by hand from the ledger, and
`guard` is run by hand as the second of the three commands.

## The first night

**The first night is fired by the owner, not by the code.** `medha night install` can write a
timer ([nightly.md](nightly.md)), and nothing installs it for you: a person checks the executor is awake, reads the window the guard prints,
runs the three commands, and stays reachable for the morning report. Automation of the
launch is a later decision that the first night's report informs, not something this verb
does on its own.
