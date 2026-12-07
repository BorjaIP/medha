# Harvest: the sessions, and what to do with them

Every agent leaves a transcript. Claude Code writes `*.jsonl` under `~/.claude/projects/`, Codex
under `~/.codex/sessions/`, Hermes in one SQLite database, and the rest in their own corners.
Today those transcripts are invisible to the vault: a decision taken in a session only reaches
the Second Brain if somebody writes it down afterwards. This is the write half of the loop, and
the one rule that keeps it honest — **the tool reads, the human accepts.**

## The two artefacts

A session produces two different things, and confusing them is how a vault fills with noise.

| Artefact | Written by | Where | Purpose |
|---|---|---|---|
| **Transcript note** | `medha harvest`, automatically, complete, ugly | `pkm/private/sessions/<harness>/` | the archive of record: what was actually said, the commands that ran, the files touched |
| **Curated session note** | a person or an agent, afterwards | `pkm/private/claude-code/sessions/` (87 already live here) | what was asked, what was done, what is still open |

The curated format is not invented here: it already exists in the vault.

```yaml
---
date: 2026-12-07
node: hermes-BORJAPC-WSL
agent: Hermes (A2A, requested by borjapc)
project: medha
kind: session
---
# medha: branch and PR for the PyPI package (0.5.6)
## What was asked / ## What was done / ## Open items
```

`harvest import` writes the first kind. The second kind is what the distill pass *proposes*.

## Layer 1 — harvest (built)

```bash
medha harvest detect                    # what is on this machine, parsable or not
medha harvest import --out ~/pkm/pkm/private/sessions            # dry run, the default
medha harvest import --out ~/pkm/pkm/private/sessions --write    # writes notes
```

Measured on lilith, 2026-12-07: **101 sessions in 3.5 s** — 26 Claude Code transcripts (14.4 MB
of JSONL) and 75 Hermes sessions out of a 425 MB database — producing 756 KB of notes. A second
run writes zero notes and reports `0 new, 101 known`.

Rules the code enforces:

- **Read-only on the source.** SQLite is opened `mode=ro`; no harness file is ever written.
- **Nothing outside `--out`.** A transcript can hold a token, a client name or a private
  address; `pkm/notes/` is published, so a transcript never goes there.
- **Idempotent by conversation, not by file.** The identity is the hash of the harness plus the
  first ten messages, so a resumed session does not become a second note.
- **Report what it cannot read.** Antigravity, Cursor and OpenCode are detected and listed as
  unparsed, never guessed at.
- **Skips are counted.** Tool blobs and attachments are most of the bytes and none of the
  meaning; they are dropped on purpose and the report says how many sessions were read.

## Layer 2 — distill (the next task)

Dumping 14 MB into a vault produces an archive nobody reads. The value is in the second pass,
and it must not be "summarise everything with a model": that is expensive, unrepeatable and it
launders a guess into a note.

**Deterministic extraction first**, model second, human last.

| Signal | How it is found without a model | What it proposes |
|---|---|---|
| **Decisions** | phrases (`we chose`, `decidimos`, `instead of`, `because`) next to a file path or a package name | an ADR candidate, with the session and line as evidence |
| **Loose ends** | `TODO`, `FIXME`, `later`, `pendiente`, `lo dejo` with no later session touching the same file | a task candidate in Medha |
| **Cross-harness echo** | the same path, command or topic in two harnesses, ordered by date | a link candidate: "this was solved in Claude Code on the 3rd and asked again in Hermes on the 5th" |
| **Reusable commands** | a command that succeeded and appears in two or more sessions | a snippet candidate for `docs/` or a skill |
| **Contradictions** | the same question answered with different conclusions on different dates | a review item, never an automatic edit |

Everything a distill run produces lands in a **queue**, not in the notes:

```
pkm/private/inbox/distill/<date>-<slug>.md
---
kind: proposal
source: private/sessions/hermes/2026-12-05-....md#L42
confidence: high | medium
proposes: note | task | link | snippet
---
```

`medha review` already knows how to show a queue and close an item with a receipt; the distill
queue reuses it instead of inventing a second review surface. Accepting a proposal writes the
curated note or the task and records the `source:` back-link, which is what lets the next run
skip what a human has already decided.

**The gate is the point.** A tool that writes straight into `pkm/notes/` turns every model
hallucination into durable knowledge. A proposal queue is slower and it is the only version of
this that survives a year.

## The eval, because a claim without one is marketing

The same discipline as Chakshu's coverage eval:

- 30 hand-labelled sessions (10 with a decision, 10 with a real loose end, 10 with neither).
- Measure: **precision of accepted proposals** (of the items a human accepted, how many were
  useful), **recall of decisions** (did it find the ones a human found by reading), and **false
  proposals per session**.
- Publish the failures. A distill pass that proposes 40 items for 10 sessions is worse than
  useless even when each item is technically true.

## Where this sits

- Medha writes (this document), Chakshu reads (the verdict layer), the vault is the store.
- `harvest` is the only piece that touches files outside the vault, and it only ever reads them.
- Nothing here runs on a timer: like the rest of the vault tooling, it is a command a person
  asks for.
