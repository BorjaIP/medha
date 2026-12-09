---
title: Rejected History
project: rej-proj
status: active
repo: /demo/rej-proj
tags:
  - project
---
# Rejected History

> Task with multiple Rejected entries, Baseline, Budget, Plan, and extension tokens.

## Tasks

- [ ] #task owner::agent status::in-progress priority::high type::fix slug::retry-after-reject blocked_by::prep-step milestone::v1 touch::src/cli.rs budget::80k,25m,3a,120c
  **Title:** Retry after two rejections
  **Description:** Handle the null payload case cleanly.
  **Acceptance:** Regression test covers empty input.
  **Run:** started 2026-11-10 09:15 · ended 2026-11-10 11:40 · branch feat/retry · verified 2026-11-10 11:38 · outcome passed · sha:a1b2c3d · diff:2 files · back: fix branch handling
  **Baseline:** red · exit 1 · 1a2b3c4 · 2026-11-10 09:15 · `cargo test`
  **Rejected:** 2026-11-10 10:00 · missed empty-body edge case
  retry with explicit null guard
  **Rejected:** 2026-11-10 10:45 · still missing regression test
  **Budget:** 42k tokens · 12m · 2 attempts
  **Plan:** .medha/plans/retry-after-reject.md
  **Note:** Second pass after review feedback.

- [x] #task owner::agent status::done priority::low type::chore slug::prep-step
  **Title:** Prepare test harness
  **Run:** started 2026-11-09 08:00 · ended 2026-11-09 09:00 · branch chore/prep
  **Trace:** commits 99aa11b
