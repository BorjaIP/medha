---
title: Trace PR and Commits
project: trace-pr
status: active
repo: /demo/trace-pr
tags:
  - project
---
# Trace PR and Commits

> Verifies commit hashes, pull request numbers, engram keys, and lesson links.

## Tasks

- [ ] #task owner::agent status::review priority::high type::feature slug::pr-single-commit
  **Title:** Emit trace with singular commit and PR URL
  **Run:** started 2026-11-12 09:00 · ended 2026-11-12 10:15 · branch feat/pr-trace
  **Trace:** commit a1b2c3d · PR #42 https://github.com/org/repo/pull/42 · engram odd/pr-single-commit/tasks

- [x] #task owner::agent status::done priority::medium type::fix slug::pr-multi-commit
  **Title:** Close task with two commits, PR and lesson link
  **Run:** started 2026-11-11 14:00 · ended 2026-11-11 15:30 · branch fix/multi
  **Trace:** commits 0f1e2d3, 4c5b6a7 · PR #108 · lesson: [[notes/lessons#pr-multi-commit]]
