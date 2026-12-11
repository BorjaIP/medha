# Contributing

Small project, short rules.

## Test

```bash
cargo build --release && bash tests/run.sh
```

It runs the linter against the fixtures, the trace and log scripts, the skill files and the
plugin's parsing functions with `node`. Needs Rust, `bash`, `python3` and Node 20+. No network, no vault of your
own: fixtures live in `tests/fixtures/` and are synthetic. CI runs the same command on push to
`main` and on every pull request, next to the lint, template and reviewer jobs; `docs/ci.md` is the
job-by-job page, with what each one refuses and how to run it here.

Run the suite before you open a pull request and paste its last lines in the
"How it was verified" section.

## Pull requests start from the template

`gh pr create --body "…"` does not load `.github/pull_request_template.md`; only the web UI
does. Render it instead:

```bash
medha pr --title "feat(x): what moved" \
  --what-file /tmp/what.md --why-file /tmp/why.md --verified-file /tmp/verified.txt
```

It then arms auto-merge (`gh pr merge --auto --squash --delete-branch`), so the required checks decide
the merge. `--draft` and `--no-auto` leave it unarmed.

`.github/scripts/check-pr-body.sh` runs in CI on every PR: a body without the four headings or with
the checklist unticked fails the `pr-template` workflow.

## Commits

[Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/):

```
feat(plugin): show stale runs in the review queue
fix(trace): keep the base commit when a branch is rebased
docs(protocol): name the field that holds the acceptance line
test(lint): reject a duplicate slug across two files
chore(ci): pin actions/checkout
```

`feat`, `fix`, `docs`, `test`, `refactor`, `chore`. One change per commit; the subject
says what moved, the body says why when it is not obvious.

## Pull requests do not touch anyone's vault

Medha's runtime target is a vault. A pull request never carries one: no
`medha/<project>/project.md` from your notes, no absolute path to a vault, no screenshot
with personal data, no secret in a fixture. Contributions change the binary, the skills,
the plugin, the templates and the docs.

## New mechanics need a test

A command, a flag, a field, an installer branch: each one arrives with a test that fails
without it. Put the case in `tests/run.sh` when it fits an existing suite; add
`tests/<area>-test.sh` and call it from `run.sh` when it does not. Keep tests offline and
independent of a real vault.
