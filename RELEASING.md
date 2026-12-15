# Releasing Medha

Releases are tags on `main` plus a GitHub release built from them. **The tag is the bare
version** (`0.4.0`, not `v0.4.0`): Obsidian fetches `releases/download/<version>/manifest.json`
and never rewrites the tag, so a `v` in the tag is a plugin nobody can install. Nothing is published
anywhere else: no package registry, no store listing.

`main` is protected: nothing lands on it without a pull request and a green run. A version reaches
a vault in three steps and the middle one exists so that a fix is tried on a real board before
anyone else installs it.

```
branch -> PR (tests + vault e2e) -> merge -> nightly (try it in the app) -> tag -> release
```

## 1. The pull request

Every change, including a one-line fix, arrives as a branch and a pull request:

```bash
git switch -c fix/<what-it-fixes>
# ... work ...
cargo build --release && bash tests/run.sh && node tests/vault-e2e.js
git push -u origin fix/<what-it-fixes>
gh pr create --fill
```

`.github/workflows/tests.yml` runs on the pull request: the shell suite, the plugin tests and
`tests/vault-e2e.js`, which loads the plugin bundle against a fake vault that mirrors Obsidian's
contract (`cachedRead` rejects a path string) and fails if the board cannot be built. That test
exists because 0.5.1 shipped a board that opened empty: `vault.read()` takes a `TFile` and a
fixture test that calls `parseProject(text)` never touches the API that broke.

Merge only when the check is green. Do not push to `main` directly; the protection rejects it.

Before tagging, read the ledger's report for the release:

```bash
medha audit --repo . --since "14 days ago"
```

It is a report, not a gate: a commit is claimed when a task's `**Trace:**` names its sha, and
colouring the release red over a missing line would only teach people to skip the step. Read
the `NO TASK` list, and if the work behind a commit was never a task, say so in the release
notes rather than inventing the task after the fact.

## 2. The nightly

Every push to `main` starts [`.github/workflows/nightly.yml`](.github/workflows/nightly.yml),
which moves the `nightly` tag to that commit and republishes a prerelease with the three assets.
It is the build of what `main` is right now and it is the only thing worth installing before a
version exists.

Try it in a real vault before tagging. The script downloads the three assets, installs them and
prints their hashes, so what you looked at is what the tag will be built from:

```bash
bash integrations/release/install-nightly.sh /path/to/vault
```

Then reload the app (`Ctrl+R`) and look at the board. Capture the window and let the check read it:

```bash
node integrations/release/capture-check.js board.png
```

It exits `1` when the capture holds the red error banner (the "board could not be read" card) and
`0` when it does not. It reads pixels, so it catches a banner and nothing else.

**The screen is the gate, not the test suite.** A plugin can pass every unit test and still render
nothing, which is exactly what happened. The script and the check are the part a machine can do;
the last look is yours. Before a tag, with the nightly installed, confirm on screen:

- the projects are listed and the counts are not zero when the vault has tasks;
- a tab opens and shows its tasks;
- a task opens and you can come back to the board;
- no banner, no empty pane.

If it looks wrong, the nightly is the build to fix: no version was spent.

## 3. The version

1. **Green nightly.** The `nightly` run for the commit you are about to tag is green and you have
   seen the board on screen (`integrations/release/install-nightly.sh` and `capture-check.js`, section 2).

2. **Bump the version.** The single source of truth is `plugin/manifest.json`; the gate compares it
   with `manifest.json`, `plugin.json`, `hermes/plugin.json`, `.claude-plugin/plugin.json`,
   `Cargo.toml` and `versions.json`:

   ```bash
   for f in manifest.json plugin.json plugin/manifest.json hermes/plugin.json .claude-plugin/plugin.json; do
     sed -i 's/"version": "[^"]*"/"version": "X.Y.Z"/' "$f"
   done
   sed -i '0,/^version = "[^"]*"/s//version = "X.Y.Z"/' Cargo.toml && cargo build --release
   node -e 'const f="versions.json",d=require("./"+f);d["X.Y.Z"]="1.4.0";require("fs").writeFileSync(f,JSON.stringify(d,null,2)+"\n")'
   bash tests/run.sh | tail -1
   ```

   `versions.json` maps the plugin version to the minimum Obsidian version; `1.4.0` is the floor
   this plugin has always declared.

3. **Write the changelog.** In `CHANGELOG.md`, under `## [Unreleased]`, add
   `## [X.Y.Z] - YYYY-MM-DD` with the real date (`date +%F`). Sections in order: Added, Changed,
   Deprecated, Removed, Fixed, Security. Only what actually landed; a changelog is not a plan.

4. **Land it through a pull request**, like everything else. Reviewers see the bump, the changelog
   and the code in the same diff.

5. **Tag the merge commit** and let the workflow publish:

   ```bash
   git switch main && git pull --ff-only
   git tag -a X.Y.Z -m "Medha X.Y.Z"
   git push origin X.Y.Z
   ```

   [`.github/workflows/release.yml`](.github/workflows/release.yml) refuses a tag whose commit is
   not on `main`, refuses mismatched manifests, runs the suite and the vault e2e and creates the
   release with `main.js`, `manifest.json` and `styles.css`. Do not upload assets by hand.

   The same tag is what the binary ships with:
   [`.github/workflows/release-cli.yml`](.github/workflows/release-cli.yml) builds the three
   archives on that tag and attaches them plus `SHA256SUMS` to the release `release.yml` created —
   whichever workflow gets there first creates it and the other attaches its assets. Before
   uploading it installs the linux archive through the real `install.sh` from a `file://` base and
   the windows zip through the real `install.ps1` from another, so an asset an installer cannot
   consume never ships. `workflow_dispatch` with the `tag` input
   re-runs the pipeline against a tag that already exists, without cutting a release.

6. **Verify** rather than assume:

   ```bash
   git tag --points-at HEAD
   gh release view X.Y.Z --json tagName,isDraft,assets
   ```

   The tag must point at the merge commit, `isDraft` must be `false` and the three plugin assets
   plus the four CLI ones (`SHA256SUMS` and the three archives) must be listed. The workflows
   download the plugin assets as their last step, so a green run is proof they are reachable
   without a token; `sh install.sh` and `powershell -File install.ps1` are the same proof for the
   binary.

## Versioning rules

- Semantic versioning on the release, not on the plugin alone: `MAJOR` for a change that
  breaks existing `project.md` files or the `/medha-*` command surface, `MINOR` for new
  skills, scripts or settings, `PATCH` for fixes that change no format.
- The plugin version is bumped in the same release as the repository. Two numbers, one
  release — never a plugin version that no tag points at.

## Why there is no automatic release

Versions are cheap to cut and expensive to mean. Cutting one every day teaches people to
ignore the number, and a version on a Tuesday with eight untagged commits behind it is a
changelog nobody can audit. The rule: `main` accumulates, the nightly proves it and a release
happens when someone decides the accumulated thing is a version.

Each ring exists to catch what the previous one cannot. The vault runs the nightly because a bug
is cheap to find there: you notice the board is wrong on Tuesday, not a stranger in a release.
CI runs before the release so the thing you tag has already been built and tested by the same
code, and when a suite fails in CI its log has to say why: `tests/run.sh` prints the whole output
of a short suite and the head and tail of a long one, because `tail -20` once cut the four `FAIL`
lines of `lock-test.sh` and left a count with nothing above it.

## What is not versioned

- **The vault.** `project.md` notes, logs, `plans/`, archives and anything else under the
  user's `medha/` folder belong to that user, live outside this repository and are never
  packaged, tagged or shipped.
- **Installed copies.** `~/.claude/skills/medha-*`, `~/.config/medha/` and the plugin folder
  inside someone's vault are outputs of `medha init --skills`; a release does not carry them.
- **Local agent scratch.** `odd/`, `reviews/`, `.atl/`, `.codegraph/` and `plans/` are
  git-ignored working notes. They are not release content and must not be added to one.
