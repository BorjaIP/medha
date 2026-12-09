# Blocked: catalogue-copy

The task changes `plugin-catalog/medha.yaml` in NousResearch/hermes-agent and opens a
pull request there. Both are outside what this run may do.

## What is missing

- The file lives in another repository. This run may not touch another repository or
  write outside this worktree, and `plugin-catalog/` does not exist here.
- Acceptance 2 (a PR open against NousResearch/hermes-agent) needs a fork or push
  rights on that repository and `gh`, which this run may not use.
- Acceptance 1 and 3 need the current listing, which is not in this worktree. Without
  it the listing cannot be rewritten and checked line by line.

## What is known for the person who picks this up

- The released plugin version in this repository is 0.6.3 (`.claude-plugin/plugin.json`).
  The listing should pin that version, or whichever version is tagged when the PR opens.
- The receipts sentence should be copied from the current `README.md` lead, so the
  catalogue and the repository say the same thing.
- Before submitting, check every capability the listing names against the released
  plugin, and drop any it does not have.

## To unblock

Open the PR from a checkout of a fork of NousResearch/hermes-agent, then move this task
to review.
