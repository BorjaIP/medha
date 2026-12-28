---
title: Board
project: board
status: active
repo: example/board
---

# Board

## Tasks

- [ ] #task owner::agent status::in-progress priority::high type::fix slug::merged-pr
  **Title:** Task merged-pr
  **Run:** started 2026-12-27 10:00 · branch task/merged-pr · harness claude-code:sonnet
  **Trace:** PR #101 merged into main as abc1234

- [ ] #task owner::agent status::in-progress priority::high type::fix slug::closed-pr
  **Title:** Task closed-pr
  **Run:** started 2026-12-27 11:00 · branch task/closed-pr · harness claude-code:sonnet
  **Trace:** PR [#102](https://github.com/example/board/pull/102) closed without merging

- [ ] #task owner::agent status::review priority::medium type::feature slug::stale-review
  **Title:** Task stale-review
  **Run:** started 2026-12-25 20:00 · ended 2026-12-25 22:00 · branch task/stale-review · harness claude-code:sonnet
  **Trace:** commit abc1234

- [ ] #task owner::agent status::in-progress priority::medium type::chore slug::stale-no-branch
  **Title:** Task stale-no-branch
  **Run:** started 2026-12-25 22:00 · harness claude-code:sonnet

- [ ] #task owner::agent status::in-progress priority::medium type::chore slug::stale-branch
  **Title:** Task stale-branch
  **Run:** started 2026-12-25 22:00 · branch task/stale-branch · harness claude-code:sonnet
  **Worktree:** /tmp/stale-branch
  **Note:** earlier note
  **Budget:** 3 turns

- [ ] #task owner::agent status::in-progress priority::medium type::chore slug::fresh
  **Title:** Task fresh
  **Run:** started 2026-12-28 20:00 · branch task/fresh · harness claude-code:sonnet

- [x] #task owner::agent status::done priority::low type::chore slug::finished
  **Title:** Task finished
  **Run:** started 2026-12-20 10:00 · ended 2026-12-20 11:00 · branch task/finished
  **Trace:** PR #90 merged into main as def5678
