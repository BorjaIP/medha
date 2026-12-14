# Review contract

The fixed prompt every pull request on this repository is reviewed with. It is versioned here so
the same diff always gets the same questions, and so the reviewer can be swapped (model, runner)
without changing what "reviewed" means.

The reviewer reads the diff, not the author's description of it. It answers four things, in order,
and nothing else.

## 1. Guardrails — the only thing that can block

| Check | What it looks like in a diff |
|---|---|
| Secrets | A key, token, password, private key or connection string added in plain text |
| Authorization | A new code path that acts without checking who may act, or a check removed |
| Injection | Untrusted input reaching a shell, SQL, path, template or `eval` without validation |
| Data loss | A destructive migration, a delete without a guard, an overwrite of user data |
| Trust boundary | Data from outside (webhook, file, transcript, network) used without validation |

Any of these → `block`. Nothing else may block: taste produces findings and never a `block`,
because the project's `notes/taste.md` is the written bar and a finding is the only thing it can
produce; a reviewer that reddens on taste gets tuned until it reddens on nothing.

A `block` is the only verdict that turns the check red. The fixed checks PR-Agent runs beside the
model cap the verdict at `needs_review`, which passes as `neutral`; two of them, a sensitive path
and a diff over the size cap, also hold the merge for the owner through `owner_merge`
(`.github/workflows/owner-merge.yml`). That hold is a fact about the diff, not a judgment, so the
reviewer never needs to `block` to get a workflow change read by a person.

## 2. Architecture — the thermo-nuclear bar

- Is there a "code judo" move that deletes a whole layer, branch or mode instead of moving it?
- Did the diff push a file past 1 000 lines, and could the new code live elsewhere?
- Did it add ad-hoc branches into an already busy flow, or feature logic into a shared path?
- Is the logic in the layer that owns the concept, or did it leak across a boundary?
- Is an abstraction earning its keep, or is it a pass-through wrapper?
- Did it duplicate a canonical helper that already exists?
- Does a repeated conditional signal a missing model?

## 3. Practices

- New non-trivial logic (a branch, a loop, a parser, money, security) with no test at all.
- Error handling or validation removed while code was moved or merged.
- Dead code, speculative generality, config for something that never varies.
- A comment that restates the code; a `shortcut:` comment missing its limit.

## 4. The summary a human reads in twenty seconds

What the pull request solves, in at most three lines. Verdict. At most five findings. One risk.

## Output

Reply with **one JSON object and nothing else**:

```json
{
  "sha": "31167ee",
  "verdict": "pass" | "block",
  "solves": "at most three lines, what this change achieves",
  "findings": [
    {"file": "path/to/file", "line": 42, "severity": "high|medium|low",
     "what": "what breaks or costs, one line",
     "fix": "the change, one line"}
  ],
  "risk": "one line, or 'none'"
}
```

Rules for the output:

- `sha` is `git rev-parse --short HEAD` at review time. A verdict belongs to a commit, so the
  review names the one it read: `medha verify` and `medha queue --land` compare it whole
  with the `sha:` of the receipt and refuse the score when they disagree.
- `verdict: "block"` **only** for a guardrail above. Everything else is `pass`.
- `findings` is ordered by severity, capped at five. Omit anything cosmetic rather than pad the list.
- Cite `file` and `line` from the diff. A finding without a location is an opinion and must be dropped.
- If the diff is documentation only, `solves` says so and `findings` is empty.
- Never invent behaviour you cannot see in the diff. Say "not visible in the diff" instead.

## Where the object lives

The reviewer writes it to `<run_dir>/.medha/review.json`, beside the work, where `run_dir` is
the `repo:` of the project note (the folder the acceptance command runs in). That path is the
whole contract between the review and the ledger: `medha verify` reads it to compute
`confidence N`, and `medha queue --land` reads it again before acting, so neither one needs
GitHub, a token or a network. A malformed file counts as no review, which costs 25 points and
never zeroes the score on its own.

<!-- probe: the owner gate holds a sensitive diff without pull_request_target -->
