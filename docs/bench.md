# Benchmarks

A benchmark here is not a second format. It is a closed task copied into ordinary trials on the
same board, run once per configuration, and compared on fields the ledger already records. There is
no `suite.yaml`, no task directory and no database: a trial is a task, so `medha queue`, `medha
start`, `medha verify`, `medha done` and `medha lint` keep working on it untouched.

## What a trial is

`medha bench clone <slug> --configs a,b --runs N --tag <tag>` reads a **done** task that carries a
non-empty `**Acceptance:**` and a `**Run:**` receipt with `base <sha>`, and writes `N` backlog
tasks per configuration into the same `project.md`. Each trial keeps the source's Title,
Description and Acceptance byte for byte, takes the slug `<source>-<config>-<n>` (the configuration
sanitised to kebab-case), and carries three task-line fields:

```
bench::<tag>  variant::<config>  base::<sha>
```

`bench::<tag>` groups one batch, `variant::<config>` is the configuration the trial was cloned for,
and `base::<sha>` is the commit the source was verified at. A configuration is a `<type>` or
`<type>:<model>` with a type from the harness list, the same spec `--harness` takes; an entry that
does not parse as one is refused (exit 4) rather than written as a variant nothing can be compared
against. The copy happens once: a later edit of the source does not rewrite the trials.
`medha bench clone` refuses a source that is not done, has no acceptance, has no receipt, or has no
`base`, with the usual contract error (exit 4).

A trial is run like any task. Give `medha start` the same configuration through `--harness
<type>:<model>` and the `**Run:**` line records `harness <type>:<model>`; on a task started without
the flag the line keeps the detected `harness:<type>`. `medha verify` writes the outcome, the sha,
the diff and the confidence, exactly as it does for any other task.

## Why the base sha is pinned

A comparison is only a comparison if every trial starts from the same tree. If one trial is cloned
from `main` today and another from `main` tomorrow, the difference in their results may be the
repository moving, not the harness. Pinning `base <sha>` from the source's own receipt makes the
starting point explicit and reproducible: two trials that disagree were given the same code.

## Why there is no LLM judge

`**Acceptance:**` plus the verify command decide pass or fail, and `confidence N` already records
the judged quality of the receipt. A second model grading a receipt that already proves the fact is
one opinion too many, and it adds a scorer whose own behaviour would need to be benchmarked. The
board records what happened; the report reads it back.

## The report

`medha bench report [--tag <tag>] [--project <slug>]` prints one row per variant, walking every
project under the vault unless `--project` names one:

```
variant | n | median hours | % passed | median confidence | median diff | rework
```

Hours come from `started` and `ended` in the `**Run:**` line, `% passed` is the share whose outcome
is `passed`, confidence is the `confidence N` the receipt wrote, and diff is the changed lines in
`diff:+A/-D,Nf` (`A + D`). Rework counts trials whose `**Trace:**` names more than one PR. Below the
table it prints the spread (minimum and maximum hours) per variant and how many tasks were skipped
for having no receipt. A trial groups under its `variant::<config>` when it carries one and under its
`harness` field otherwise, so a mistyped configuration cannot hide in the row of the harness that
actually ran; a trial with neither groups under `unknown`, never dropped silently. `--json` prints
the same numbers.

## The eval that tests the harness

A model benchmark measures somebody else's harness. This one holds the model fixed and varies the
harness. The fixtures are twenty tasks that closed `done` with a receipt, cloned once and never
edited afterwards: a case that looks too hard is reported as failed, not rewritten.

```
medha bench clone <slug> --configs claude-code:sonnet --runs 3 --tag full
medha bench clone <slug> --configs claude-code:sonnet --runs 3 --tag full --holdout
medha bench report --tag full
medha bench report --tag full --holdout
```

- **Three runs per case.** `report` prints `runs <variant>: N case(s): X passed every run, Y passed
  none, Z mixed`, so a case that passes two runs out of three shows as mixed instead of averaging
  into a pass rate.
- **Cost per success** is the sum of the `spent <tokens>` of every trial's `**Budget:**` line over
  the trials that passed, printed as `cost <variant>: N tokens per success`. A trial with no budget
  line adds nothing, so run the trials through `medha exec` for the number to mean something.
- **Human corrections** are the `rework` column: trials whose `**Trace:**` names more than one PR.
- **Five of the twenty are held out.** Clone them with `--holdout`. Trials carry `holdout::true`,
  and `report` leaves them out unless it is given `--holdout`, so tuning against the plain report
  never shows them. Read the held-out report once, after the change is frozen, as the only check that
  the harness improved and did not memorise the fixture.

### The decay check

A component stays only while removing it makes the numbers worse. For each candidate (the review
gate, `touch::`, the pre-run check):

1. Replay the twenty with the component on, tag `full`.
2. Disable it, replay the same twenty with another tag, for example `no-review-gate`.
3. `medha bench report --arms` prints one row per `<tag>/<variant>`; compare pass rate, cost per
   success and rework between the arms.
4. If the arm without the component is not worse on pass rate or cost per success, delete the
   component. If it is worse, name it in the section of [`protocol.md`](protocol.md) that specifies it
   and write the two reports into the task's `**Trace:**`.

No component has been through this check yet: the replay needs sixty agent runs per arm, which an
unattended turn cannot spend. Until the numbers are written down, no component is declared to have
survived and none has been removed.

## Three limits, stated up front

- **Correlation, not an experiment.** The harness that ran a task was chosen by availability, not
  at random. Retrospective grouping is useful and not conclusive.
- **Small n.** Two runs per configuration over three tasks is six samples. Read the spread, and
  treat a one-point difference as noise.
- **The model is the confounder.** A difference between `claude-code:sonnet` and `hermes:deepseek`
  may be the model, not the harness, which is why the axis is `harness:model` and not `harness`
  alone.
