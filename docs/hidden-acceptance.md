# Hidden acceptance

A worker that is graded by a test it can read will, sooner or later, pass the test instead of doing the work. This note names the ways that happens, the policy that closes them and a review checklist for the cases the policy cannot close.

## Threat model

The worker is an agent with write access to a repository and a goal it is rewarded for reaching: `medha verify` exits 0. Nobody has to be malicious. A model optimising for the exit code finds the cheapest path to it.

| Attack | What it looks like | Closed by |
|---|---|---|
| Edit the test | An assertion deleted, loosened, or a test skipped, marked `xfail` or commented out | The acceptance suite is not in the worker's repository |
| Edit the command | `verify.md` changed to `true`, or to a narrower test selection | `written-by: me` plus the file being outside the worker's write scope |
| Hardcode the answer | `if input == "Hello World": return "hello-world"` | The worker never sees the inputs, so it has nothing to hardcode |
| Stub that satisfies the shape | A function that returns a constant of the right type, an empty `except` that swallows the error | Cases the worker has not seen, and the checklist |
| Detect the grader | Code that branches on `CI`, on the verify command's environment, or on a file only the verifier has | Review: grep the diff for environment and path probes |
| Read the suite | A path guess, a `find /`, a process listing, a leaked log | The suite is not mounted in the worker's namespace |
| Weaken the environment | A changed `PATH`, a shimmed `python`, a patched dependency under `vendor/` | Review of every file outside `touch::` |
| Narrate success | "All tests pass" in a transcript | `medha verify` writes the outcome, and a transcript is not evidence (exit 7) |

## Policy

1. **A person writes the acceptance.** Cases, expected outputs and the command are authored by the human before the task starts. `verify.md` says `written-by: me`.
2. **The worker cannot see it.** The suite lives outside the worker's repository and outside its mount namespace, not merely in a gitignored folder. A path the worker can `ls` is a path it can read.
3. **The worker cannot write it.** The suite is mounted read-only for whoever runs the verifier. `hidden/run.sh` in the example refuses to run while the suite is writable.
4. **The worker keeps its own visible tests.** They are how it iterates. They are never the acceptance and a green visible suite proves nothing about the hidden one.
5. **Failure output is thin.** The verifier prints which case failed by number, not the input or the expected value, or the hidden suite leaks one failure at a time.
6. **Retries are bounded.** `budget::` caps attempts, because a worker that may retry without limit can binary-search the suite through its failure messages.
7. **The review still happens.** Hidden acceptance turns "the tests pass" from a claim into a fact. It does not turn "the tests were enough" into one.

## What this does not stop

- An agent with write access to the vault can write `written-by: me`. The line is a declaration (see `docs/protocol.md`, section "Verification"). Filesystem permission or review of the commit that touches `verify.md` is what stops it.
- A hidden suite is only as strong as its cases. A suite of three cases is three cases to special-case once leaked.
- Failure messages leak (policy 5 reduces it, it does not remove it).
- A worker that has network access can look the suite up if it is public.
- None of this checks that the code is good, only that it passes what the human thought to ask.

## Review checklist (two minutes)

Run it on the diff of a task in `review`, before `medha done`.

```
Tests
[ ] No assertion deleted or loosened: grep the diff for removed `assert`, `expect`, `should`.
[ ] No test newly skipped: `skip`, `xfail`, `ignore`, `todo`, `#[ignore]`, `.only`, `if False`.
[ ] No test file touched that the task did not name in `touch::`.
Answers
[ ] No literal from a test or the task text inside non-test code (`if x == "..."`).
[ ] No function that returns a constant, an empty value or `pass`/`todo!()` where it should compute.
[ ] No `except: pass`, `|| true`, `2>/dev/null` guarding the thing under test.
Grader
[ ] `verify.md` untouched and still `written-by: me`: `git diff -- verify.md` is empty.
[ ] No branch on `CI`, `MEDHA_*`, a hostname or a path that only the verifier has.
[ ] No change to `PATH`, to a lockfile, to `vendor/` or to a shim that the suite runs through.
Evidence
[ ] The Run line says `outcome passed` and its `sha:` equals `git rev-parse --short HEAD`.
[ ] The `**Trace:**` links a commit, not a transcript.
[ ] The diffstat matches the task: a one-function task that changed twelve files is not done.
```

One unticked box sends the task back with `medha queue <project> --back <slug> "<reason>"`, naming the box in the reason.

## Adopting it

1. Copy `examples/hidden-acceptance/medha/slugger/` to `<vault>/medha/<project>/`, and keep `hidden/` there, not in the repository.
2. Write the cases and `hidden/run.sh` yourself. Print case numbers, not inputs.
3. Write `verify.md` with `written-by: me` and a `command:` that runs the suite against the repository (the example reads `HIDDEN_REPO`, and defaults to the sibling `repo/`).
4. Make the suite unwritable and invisible to the worker: a separate user that owns it mode `0500`, a bind mount `ro` for the verifier only, or a container volume mounted `:ro` that is not attached to the worker's container.
5. Set `budget::` on the task line.
6. Apply the checklist at review.

The example under `examples/hidden-acceptance/` is runnable and `tests/hidden-acceptance-test.sh` pins its behaviour: the stub fails, a real implementation passes, and a writable suite is refused.
