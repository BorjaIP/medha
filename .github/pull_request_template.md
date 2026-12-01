## What changed

<!-- One paragraph. Name the files or the behaviour that moved, not the intention. -->

## Why

<!-- The problem this solves. `Closes #123` if there is an issue. -->

## How it was verified

<!-- Paste the command and its real output. A promise is not evidence. -->

```console
$ bash tests/run.sh
# last lines of the actual output
```

## Checklist

- [ ] `bash tests/run.sh` passes on this branch
- [ ] No personal paths, tokens, real ledger contents or vault paths in the diff (fixtures are synthetic)
- [ ] Docs updated when behaviour, the format or a setting changed (`README.md`, `docs/`)

## The vault is not touched from a PR

Medha reads and writes a user's vault at runtime. A pull request never carries one: no
`medha/<project>/project.md` from a real vault, no absolute path to anybody's notes, no
screenshot with personal data. Fixtures under `tests/fixtures/` stay synthetic.
