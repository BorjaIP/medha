---
title: Sample
project: sample
status: active
repo: /home/user/projects/sample
tags:
  - project
---
# Sample

## Tasks

- [ ] #task owner::agent status::in-progress priority::medium type::feature slug::add-export-csv
  **Title:** Add CSV export
  **Description:** Export tasks as CSV from the CLI.
  **Run:** started 2026-10-10 15:02 · ended · repo /home/user/projects/sample · branch feat/add-export-csv · base a1b2c3d

- [ ] #task owner::agent status::review priority::high type::fix slug::fix-login-loop
  **Title:** Fix login redirect loop
  **Description:** Redirect loops after logout.
  **Run:** started 2026-10-10 09:00 · ended 2026-10-10 09:42 · repo /home/user/projects/sample · branch fix/login-loop · base a1b2c3d
  **Baseline:** red · exit 1 · 1a2b3c4 · 2026-10-01 09:00 · `bash tests/run.sh`
  **Trace:** [docs/tasks/fix-login-loop.md](\\wsl.localhost\Arch\home\user\projects\sample\docs\tasks\fix-login-loop.md) · engram work/fix-login-loop/tasks · commits b2c3d4e, c3d4e5f · PR #12

- [ ] #task owner::agent status::review priority::low type::chore slug::tidy-readme
  **Title:** Tidy the README
  **Description:** Small task without a separate document.
  **Run:** started 2026-10-10 11:00 · ended 2026-10-10 11:05 · repo /home/user/projects/sample · branch main · base d4e5f6a
  **Baseline:** red · exit 1 · 1a2b3c4 · 2026-10-01 09:00 · `bash tests/run.sh`
  **Trace:** commits e5f6a7b · diffstat 1 file changed, 4 insertions(+), 2 deletions(-)

- [ ] #task owner::agent status::blocked priority::medium type::feature slug::pick-parser
  **Title:** Pick a parser
  **Description:** Work stopped on an open product question.
  **Run:** started 2026-10-10 12:00 · ended 2026-10-10 12:20 · repo /home/user/projects/sample · branch feat/pick-parser · base f6a7b8c
  **Trace:** [docs/tasks/pick-parser.md](\\wsl.localhost\Arch\home\user\projects\sample\docs\tasks\pick-parser.md) · engram work/pick-parser/tasks · commits
  **Note:** The agent asked which input format to support; waiting for the user.
