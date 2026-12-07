# The distill layer

The harvest produces an archive. This produces the handful of things in it worth keeping, and it
never writes one of them without a person saying so.

```text
transcripts → four deterministic rules → proposal queue → a person closes it
```

**No model in the extraction.** Every proposal comes from a rule you can read, run offline and
re-run to the same answer, and it carries the note and the line it came from. A model that
summarises 400 MB of transcript is a machine for producing confident nonsense; a model that
*phrases* a candidate somebody already justified is a convenience. This version has neither, and
that is deliberate: the queue has to be trustworthy before it is eloquent.

## The four signals

| Signal | Rule | Proposes | Confidence |
|---|---|---|---|
| **echo** | the same file touched in two different harnesses | link | high |
| **loose end** | `TODO` / `pendiente` / `lo dejo`, with no later session touching that file | task | high if a file is named, else medium |
| **decision** | `we chose` / `decidimos` / `descartamos` / `instead of` **next to a path, package or command** | note | high in a user turn, else medium |
| **command** | a tool invocation (docker, git, kubectl, python…) that appears in two or more sessions | snippet | medium |

Two rules exist because their absence was measured, not because they were hard:

- **`todo` in Spanish is not a TODO.** With a case-insensitive match, `todo mi PKM` produced 131
  "loose ends" out of 101 notes. The marker is now case-sensitive, and a loose end also needs a
  named file or a pending action in the sentence. Same corpus: 2.
- **A command like `cd pkm` is not reusable.** Only a whitelist of tool names counts, and the key
  stops at the first shell operator.

Contradictions are **not** implemented. Deciding that two sessions disagree is a judgement, and a
rule that guesses at it produces exactly the output this layer exists to prevent. It stays in the
design document until there is an eval that can show it earns its place.

## What it produced on a real archive

```text
103 transcript notes · 39 proposals  (echo=17, loose-end=2, decision=6, command=14)
```

Written to `medha/inbox/distill/`, one file per proposal:

```markdown
---
kind: proposal
signal: echo
proposes: link
confidence: high
id: 2628acbdd4
source: hermes/2026-11-01-compra.md (2026-11-01)
source: claude-code/2026-11-24-....md (2026-11-24)
---

# Two harnesses, one file: pkm/meridian/meridian/project.md
```

## Closing a proposal

```bash
medha distill --list                 # what is pending, with ids
medha distill --accept <id> --project medha   # task → written to the board
medha distill --drop <id>            # remembered, never proposed again
```

Accepted and dropped ids go to `medha/inbox/distill/.decisions.json`; the queue file is deleted. A
second run therefore proposes nothing new, which is the only way the queue stays readable.

Only `task` proposals write into a project. `note`, `snippet` and `link` are left in the queue for
a person to fold into the vault by hand — an automatic note is the one thing a proposal must never
become.

## The numbers this layer must publish

The archive is small, so these are counts, not rates. When there are labelled sessions the eval
is: **precision of accepted proposals**, **recall of decisions** (did it find what a person found
reading the same session) and **false proposals per session**. Forty items for ten sessions is
worse than useless even when each one is technically true, which is why every rule has a cap of
two per note.

What is known to be weak today, stated so nobody has to discover it:

- **decisions**: requires a strong marker plus an artifact in the same sentence. Recall is low; the
  `porque`/`because` variants are not used at all, because they matched too much prose.
- **echoes**: only fire when both harnesses record file paths. Hermes and Claude Code do now; a
  harness that records only tool names would be silent, and silence looks like agreement.
- **loose ends**: a `pendiente` in a report about work already finished reads as pending. Precision
  is better than recall, on purpose.
