# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this
project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.0] - 2026-11-30

### Added

- The Medha mark as a hand-drawn SVG (`assets/medha.svg`): an M built from three stylus
  strokes, the middle one ending in a dot at the baseline. Legible at 16 px, one ink, no
  gradient.
- CI (`.github/workflows/tests.yml`): runs `bash tests/run.sh` on every push to `main`
  and every pull request, then lints a generated fixture vault.
- A capture of the board (`docs/images/board.png`) in the README.
- Issue forms (bug, feature) and a pull request template under `.github/`, so reports
  carry the version and the reproduction instead of a paragraph of prose.

### Changed

- Renamed the project from Meridian to Medha everywhere it was written down: skills
  (`medha-add`, `medha-run`, `medha-done`, `medha-daily`, `medha-init`, `medha-status`,
  `medha-archive`), scripts (`medha-*.sh`), commands (`/medha-*`), documentation,
  installer, templates and the Obsidian plugin id (`meridian` → `medha`).
- Existing installs keep working: `install.sh` and `docs/configuration.md` still read the
  `MERIDIAN_*` environment variables when the new names are unset.
- Rebuilt the README around the product: what the ledger is for, the task and receipt
  format, install, the board and the agent integration table.
- Bumped the plugin manifest (`plugin/manifest.json`) to 0.2.0 so the plugin version
  matches the repository.

### Removed

- The Hermes illustrations and the comparison document, which were not part of the
  product.

[0.2.0]: https://github.com/BorjaIP/medha/releases/tag/v0.2.0
