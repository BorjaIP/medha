# Releasing Medha

Releases are tags on `main` plus a GitHub release built from them. **The tag is the bare
version** (`0.4.0`, not `v0.4.0`): Obsidian fetches `releases/download/<version>/manifest.json`
and never rewrites the tag, so a `v` in the tag is a plugin nobody can install. Nothing is published
anywhere else: no package registry, no store listing.

## Steps

1. **Green baseline.** On `main`, `bash tests/run.sh` ends with `all tests passed` and the
   working tree is clean.

2. **Bump the version.** The single source of truth is `plugin/manifest.json`:

   ```bash
   sed -i 's/"version": "[^"]*"/"version": "X.Y.Z"/' plugin/manifest.json
   grep '"version"' plugin/manifest.json
   ```

   Check nothing else pins a version by hand:

   ```bash
   grep -rn --exclude-dir=.git '0\.[0-9]\+\.[0-9]\+' . | grep -v CHANGELOG.md
   ```

   The only expected hit is the manifest (and the changelog's link, which is skipped
   above). If another file carries a literal version, fix that file instead of adding a
   second number to keep in sync.

3. **Write the changelog.** In `CHANGELOG.md`, under `## [Unreleased]` if it exists or as a
   new section, add `## [X.Y.Z] - YYYY-MM-DD` with the real date (`date +%F`). Sections in
   order: Added, Changed, Deprecated, Removed, Fixed, Security. Only what actually landed;
   a changelog is not a plan. Move the link reference at the bottom to the new tag.

4. **Commit and tag** (only after the tree passes the tests again):

   ```bash
   git add plugin/manifest.json CHANGELOG.md
   git commit -m "release: X.Y.Z"
   git tag -a X.Y.Z -m "Medha X.Y.Z"
   git push origin main
   git push origin X.Y.Z
   ```

5. **Let the tag publish itself.** Pushing `X.Y.Z` starts
   [`.github/workflows/release.yml`](.github/workflows/release.yml), which checks that the
   tag, `plugin/manifest.json` and `versions.json` agree, runs the suite, and creates the
   release with `main.js`, `manifest.json` and `styles.css` attached — the three files
   Obsidian downloads and the ones the community catalogue expects. Do not upload assets
   by hand and do not create the release before pushing the tag.

6. **Verify** rather than assume:

   ```bash
   git tag --points-at HEAD
   gh release view X.Y.Z --json tagName,isDraft,assets
   ```

   The tag must point at the release commit, `isDraft` must be `false` and the three assets
   must be listed. The last step of the workflow downloads them, so a green run is proof
   they are reachable without a token.

## Versioning rules

- Semantic versioning on the release, not on the plugin alone: `MAJOR` for a change that
  breaks existing `project.md` files or the `/medha-*` command surface, `MINOR` for new
  skills, scripts or settings, `PATCH` for fixes that change no format.
- The plugin version is bumped in the same release as the repository. Two numbers, one
  release — never a plugin version that no tag points at.

## What is not versioned

- **The vault.** `project.md` notes, logs, `plans/`, archives and anything else under the
  user's `medha/` folder belong to that user, live outside this repository and are never
  packaged, tagged or shipped.
- **Installed copies.** `~/.claude/skills/medha-*`, `~/.config/medha/` and the plugin folder
  inside someone's vault are outputs of `install.sh`; a release does not carry them.
- **Local agent scratch.** `odd/`, `reviews/`, `.atl/`, `.codegraph/` and `plans/` are
  git-ignored working notes. They are not release content and must not be added to one.
