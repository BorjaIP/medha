# `loop.md`: what a project optimises, and what that hides

`loop.md` lives next to `project.md` in `medha/<project>/`. It is where a project says what "better"
means, so that a nightly round can be judged instead of admired.

## Two readers, one file

The **frontmatter** is the contract of a round (`kpi:`, `budget:`, `stages:`), read only by
`medha loop` and described in [protocol.md, "The loop"](protocol.md#the-loop).
`medha init` scaffolds it. The `kpi::` lines below live in the **body**, which that
verb never parses: they are what lint, the weekly review and preflight read.

## A loop can be declared for a goal

`stop:` is one shell line in the frontmatter. `medha loop check` runs it at every check and stops
with `18 goal` when it exits 0, so a loop ends because the work it was declared for is done, not
because a clock ran out or a budget did.

```yaml
stop: bash tests/goal.sh          # exits 0 when the objective is met
```

Three declarations worth writing down, all of them the same line:

| You want | The line |
|---|---|
| **this task**, until its acceptance passes | `stop: bash tests/run.sh` |
| **these five tasks**, then stop | `stop: test "$(grep -c '^- \[x\] #task.*slug::\(a\|b\|c\|d\|e\)' medha/atlas/project.md)" -ge 5` |
| **the whole backlog**, until it is empty | `stop: test "$(grep -c '^- \[ \] #task.*owner::agent' medha/atlas/project.md)" -eq 0` |

Medha does not loop on its own: the line is a condition, and whatever runs the rounds (a person, a
harness's own loop, `/goal`) decides how the work inside a round happens. What Medha adds is that
the condition is written down, checked every round, and named in the receipt when it fires.

## A KPI carries three fields, not one

```
- kpi:: bash tests/run.sh direction:: up blind:: it cannot see a bug the suite never covered
- kpi:: python3 tools/coverage.py direction:: up blind:: abstentions look like caution and hide the gaps value:: 0.62
```

| Field | What it is |
|---|---|
| `kpi:: <command>` | the command whose exit code or last line is the number. It must be runnable by a machine, not a sentiment |
| `direction:: <up\|down>` | which way is better. Without it a number has no meaning |
| `blind:: <sentence>` | **what the number cannot see.** Six words minimum, because a placeholder is a decision not to answer |
| `value:: <last read>` | optional: what the last run recorded. It is written by whoever ran the command, never invented by a report |

## Why `blind::` is an error when it is missing

`medha lint` fails a `loop.md` whose KPI has no `blind::`, and fails one whose blind spot is under
six words. Two examples from the rule, both of them real habits:

- A project whose KPI is **"the suite passes"** cannot notice that the suite does not cover the bug.
  The number goes up the week the tests go quiet, which looks exactly like progress.
- A project whose KPI is **"no false coverage"** pays in abstentions. The safest way to never be
  wrong is to never answer, and the metric will reward it.

A metric without a blind spot is either trivial or misunderstood. Writing the line forces the second
case into the open, where the weekly review can act on it instead of trusting the graph.

## Where it is read

- `medha lint` — errors on a KPI that has no `blind::` or a placeholder one.
- `medha queue --weekly` — prints every KPI beside its blind spot, with the recorded
  value or `unknown`. **It never runs the command**: a weekly report that executes project code is a
  report nobody can run on a laptop they do not trust.
- `medha preflight` — runs the first KPI command before an unattended round, because
  there the command's exit code decides whether the round starts at all.
