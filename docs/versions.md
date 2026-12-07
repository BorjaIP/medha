# Which build is where

Three rings, and the rule is that each one exists to catch what the previous one cannot.

| Ring | What runs | Version | How it gets there |
|---|---|---|---|
| **Your vault** | the plugin and scripts you actually click | `nightly` — the tip of `main` | `scripts/medha-nightly.sh install <vault>` |
| **CI** | `tests/run.sh` (24 suites), `vault-e2e.js` on a real vault, the plugin build | whatever the branch has | every push and every pull request |
| **Release** | the tag, the plugin assets and the PyPI package | a number someone chose | deliberate: `RELEASING.md`, by hand, never on a schedule |

## Why the vault runs the nightly

A tag is a claim that a thing was true once. The vault is where a bug is cheap to find: you
notice the board is wrong on Tuesday, not a stranger in a release. `nightly` moves with `main`
and is published as a prerelease, so installing it is a choice you make per vault and never
something a user gets by accident.

```bash
bash scripts/medha-nightly.sh install ~/pkm/pkm   # copies the three files, records the commit
bash scripts/medha-nightly.sh check   ~/pkm/pkm   # what you have against what the nightly is
```

`install` refuses a folder that is not a vault and verifies the files it downloads: a renamed
HTML error page has shipped as `main.js` in more than one plugin.

## Why CI is the ring before the release

`nightly.yml` runs at 03:17 every night and on demand; `tests.yml` runs on every push and pull
request. A release workflow only exists so that the thing you tag has already been built and
tested by the same code, which is why `pypi.yml` publishes from the tag instead of from a
laptop.

When a suite fails in CI the log has to say why. `tests/run.sh` prints the whole output of a
short suite and the head and tail of a long one: `tail -20` once cut the four `FAIL` lines of
`lock-test.sh` and left a count with nothing above it, which is a bug report that says "it
failed" and hides everything else.

## Why there is no automatic release

Versions are cheap to cut and expensive to mean. Cutting one every day teaches people to
ignore the number, and `0.6.3` on a Tuesday with eight untagged commits behind it is a
changelog nobody can audit. The rule: `main` accumulates, the nightly proves it, and a release
happens when someone decides the accumulated thing is a version.
