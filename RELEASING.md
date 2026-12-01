# Releasing Medha

Releases are tags on `main` plus a GitHub release built from them. Nothing is published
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
   git commit -m "release: vX.Y.Z"
   git tag -a vX.Y.Z -m "Medha vX.Y.Z"
   git push origin main
   git push origin vX.Y.Z
   ```

5. **Publish the release** with the changelog section as the body:

   ```bash
   gh release create vX.Y.Z --title "Medha vX.Y.Z" --notes-file <(sed -n '/^## \[X\.Y\.Z\]/,/^## \[/p' CHANGELOG.md | sed '$d')
   ```

   Leave the assets empty: the release is the repository at that tag. The Obsidian plugin
   is installed from the vault (`install.sh --obsidian`), not downloaded from the release.

6. **Verify** rather than assume:

   ```bash
   git tag --points-at HEAD
   gh release view vX.Y.Z --json tagName,url,isDraft,isPrerelease
   ```

   The tag must point at the release commit and `isDraft` must be `false`.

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
