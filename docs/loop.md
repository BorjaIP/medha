# `loop.md`: what a project optimises, and what that hides

`loop.md` lives next to `project.md` in `medha/<project>/`. It is where a project says what "better"
means, so that a nightly round can be judged instead of admired.

## One declaration

The **frontmatter** is the contract of a round (`kpi:`, `budget:`, `stages:`), read only by
`medha loop` and described in [protocol.md, "The loop"](protocol.md#the-loop).
`medha init` scaffolds it. The KPI is declared there once.

```
---
kpi: "bash tests/run.sh --direction up"
---

# Loop

Prose for humans only.

- blind:: it cannot see a bug the suite never covered
```

| Where | Field | What it is |
|---|---|---|
| frontmatter | `kpi: <command> --direction <up\|down\|none>` | the command whose last line is the number, and which way is better. A number without a direction has no meaning |
| body | `- blind:: <sentence>` | **what the number cannot see.** Six words minimum, because a placeholder is a decision not to answer |

`medha loop`, `medha lint`, `medha queue --weekly` and `medha preflight` read the command from that
one place. The last value a round recorded is not written back into `loop.md`: it lives in
`.medha/loop-log.md`, which `medha loop round-start` and `round-end` write, and a report quotes it
or says `unknown`.

## Why `blind::` is an error when it is missing

`medha lint` fails a `loop.md` whose body has no `blind::`, and fails one whose blind spot is under
six words. Two examples from the rule, both of them real habits:

- A project whose KPI is **"the suite passes"** cannot notice that the suite does not cover the bug.
  The number goes up the week the tests go quiet, which looks exactly like progress.
- A project whose KPI is **"no false coverage"** pays in abstentions. The safest way to never be
  wrong is to never answer, and the metric will reward it.

A metric without a blind spot is either trivial or misunderstood. Writing the line forces the second
case into the open, where the weekly review can act on it instead of trusting the graph.

## Where it is read

- `medha loop` — the frontmatter, as the round's contract.
- `medha lint` — errors on a KPI with no `blind::` or a placeholder one.
- `medha queue --weekly` — prints the KPI beside its blind spot, with the value the last round
  recorded or `unknown`. **It never runs the command**: a weekly report that executes project code
  is a report nobody can run on a laptop they do not trust.
- `medha preflight` — runs the KPI command before an unattended round, because there the command's
  exit code decides whether the round starts at all.
