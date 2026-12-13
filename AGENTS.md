# AGENTS.md

The rules for changing code here. [`FOR-AGENTS.md`](FOR-AGENTS.md) is the other half: install Rust and
`gh`, wire the repository, prove the loop on one task, step by step.

This file is the short one on purpose. A rule a check can enforce lives in the check, and the last
section holds only the few nobody can automate. Read it before the first edit, not after it.

## Commands

Every one runs from the repository root, and every one is green before you push.

| What | Command |
|---|---|
| Build | `cargo build --release` |
| Unit and integration tests | `cargo test --locked` |
| The shell suite, which drives the built binary | `bash tests/run.sh` |
| Formatting | `cargo fmt --all --check` |
| Lints, warnings as errors | `cargo clippy --all-targets --all-features -- -D warnings` |
| File size and comment lines | `cargo xtask check-repo` |
| The generated plugin bundle matches its pieces | `cargo xtask plugin bundle --check` |

CI runs the same commands in its `suite` and `lint` jobs, so a green local run and a green pull request
are the same statement.

## Structure

| Path | It holds |
|---|---|
| `src/verbs/<verb>.rs` | one CLI verb, and its refusal to do the wrong thing |
| `src/verbs/<verb>/` | the parts of a verb that outgrew one file |
| `src/cli.rs`, `src/cli/` | the `clap` surface: what a flag is called and what help says |
| `src/ledger/`, `src/atomic/`, `src/lock/` | the vault: parse it, write it safely, one writer at a time |
| `src/repo_standards/` | the ratchet that enforces the rules below |
| `tests/*.rs`, `tests/verbs/` | the Rust suites, one module per verb |
| `tests/*-test.sh` | the shell suites, one file per area, and `tests/run.sh` runs them all |
| `plugin/src/` | the Obsidian plugin sources; `plugin/main.js` is generated from them |
| `docs/` | everything a person reads, and the only place prose belongs |

## Rules a check enforces

Do not argue with these. Look at what failed.

- **No comments** in `src/`, `tests/`, `plugin/src/`, the workflows or `Cargo.toml`. Not `//`, not
  `///`, not `//!`, not a trailing note at the end of a line. `cargo xtask check-repo` counts every
  flavour, and text a macro renders is an attribute: `#[command(about = "…")]`, `#[arg(help = "…")]`.
  What a person needs to read is a paragraph in `docs/`.
- **300 lines per file, with no exception list.** The same check fails a file over the cap, a file
  that gains a comment, and a shrink that leaves a stale line behind. Past the cap, split by
  responsibility and re-export the moved names with `pub use` so every importer keeps resolving.
- **Every exit code has a row** in [`docs/guardrails.md`](docs/guardrails.md) or an entry in the
  allowlist that test reads; `tests/guardrail-map-test.sh` fails on a new one.
- **Every workflow and job is named** in [`docs/ci.md`](docs/ci.md), and every `medha <verb>` this
  file prints has to exist in `--help`: `tests/docs-truth-test.sh` fails either way.
- **`plugin/main.js` is generated.** Edit `plugin/src/*.js` and run `cargo xtask plugin bundle`; the
  `--check` form fails when the two disagree.
- **The version lives in five manifests.** `tests/pins-test.sh` pins 25 actions by sha and the version
  check keeps `Cargo.toml`, `plugin/manifest.json` and `versions.json` equal.

## What no check can see

- A split moves the body, not the interface. Rename nothing and change no signature in the same pull
  request. If reaching the cap would need an interface change, that is its own pull request.
- One subject per commit, Conventional Commit subject, and no attribution trailer of any kind: the
  commits are the owner's.
- The pull request body answers what changed, why it changed and how it was verified. `medha pr`
  writes the three headings and ticks the checklist.
- A behaviour change never travels with a move. After the merge nobody can tell the two apart.
- Prose is English. The code is English too, including names and file names; only what a person reads
  on screen is Spanish.

## Boundaries

- Never edit `plugin/main.js`. Never commit a vault, a credential or a token: `docs/` is published.
- Never merge with `--admin` and never force-push a branch somebody else is pushing to.
- Never delete or weaken a test to turn a pull request green. Fix the code, or say in the body which
  check could not run and why.
