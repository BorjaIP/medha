---
title: Run digest
---

Run ID: night-1

Start: 2026-12-28 02:00

End: 2026-12-28 03:10

stopped: the batch is done

Command: claude

## Attempts

| Task | Outcome | Reason | Branch | PR | Baseline |
|---|---|---|---|---|---|
| fix-a | review | PR https://github.com/example/native/pull/9 | task/fix-a | https://github.com/example/native/pull/9 | green |
| fix-b | blocked | tests \| red | task/fix-b | - | green |

Spend: 10 tokens, 5s wall, 2 calls

## Discovered

discovered-capped: 0

## Needs you

- Review fix-a: PR https://github.com/example/native/pull/9
- fix-b: tests \| red. Fix the cause and retry.
