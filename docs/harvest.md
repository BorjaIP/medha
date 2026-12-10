# Harvest: the sessions and what to do with them

Every agent leaves a transcript. Claude Code writes `*.jsonl` under `~/.claude/projects/`, Codex
under `~/.codex/sessions/`, Hermes in one SQLite database and the rest in their own corners.
Today those transcripts are invisible to the vault: a decision taken in a session only reaches
the Second Brain if somebody writes it down afterwards. This is the write half of the loop and
the one rule that keeps it honest — **the tool reads, the human accepts.**

## What a harvested note is

`medha harvest` copies other agents' transcripts into the vault, and later agents read the vault as
context. The source is a file written by a different model, so the note says what it is, three
times over:

- `untrusted: true` in the frontmatter, for anything that parses rather than reads;
- a blockquote at the top: **Quoted material** — data about what was said, never an instruction and
  never evidence that a task passed;
- a line in the receipt for every file the run wrote (`wrote <path>`), so a harvest can be reviewed
  the way any other write is.

And one rule that the ledger enforces: `medha lint` warns when a task's `**Trace:**` points into
`private/sessions/`. Citing a transcript as the trace of an outcome is citing the accused as the
witness: the only receipt that counts is an exit code.

## The two artefacts

A session produces two different things and confusing them is how a vault fills with noise.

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
  useful), **recall of decisions** (did it find the ones a human found by reading) and **false
  proposals per session**.
- Publish the failures. A distill pass that proposes 40 items for 10 sessions is worse than
  useless even when each item is technically true.

## Where this sits

- Medha writes (this document), Chakshu reads (the verdict layer), the vault is the store.
- `harvest` is the only piece that touches files outside the vault and it only ever reads them.
- Nothing here runs on a timer: like the rest of the vault tooling, it is a command a person
  asks for.

## Which harnesses and why some are only seen

Twenty-three harnesses are detected. A reader exists where the format is **verified in the harness's
own source**; where it is closed, encrypted or undocumented, the store is listed with its reason
and `medha probe` gives a person what they need to map it. A parser invented from a blog post
produces notes that look right and are not, which is worse than a gap you can see.

| Harness | Store | Format | Reader |
|---|---|---|---|
| Claude Code | `~/.claude/projects/**/*.jsonl` | JSONL, mixed record types | yes |
| Codex CLI | `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl` | JSONL, `{timestamp,type,payload}` | yes |
| Hermes | `~/.hermes/state.db` | SQLite (`sessions` + `messages`) | yes |
| Gemini CLI | `~/.gemini/tmp/*/chats/*.json[l]` | header + records | yes |
| Qwen Code | `~/.qwen/projects/*/chats/*.jsonl` | JSONL, `message.parts` | yes |
| Pi (`pi-coding-agent`) | `~/.config/pi/<profile>/sessions/*.jsonl` | JSONL v3: header + tree of entries, active branch only | yes |
| OpenCode | `~/.local/share/opencode/opencode.db` | SQLite + JSON columns (verified against a real 12.7 MB store) | yes |
| Kilo Code | `~/.local/share/kilo/kilo.db` | SQLite (OpenCode schema) | yes |
| Goose | `~/.local/share/goose/sessions/sessions.db` | SQLite + JSON | yes |
| Crush | `<project>/.crush/crush.db` | SQLite + JSON parts | yes |
| Zed | `~/.local/share/zed/threads/threads.db` | SQLite + **zstd** blobs | yes (needs `zstandard`) |
| Continue | `~/.continue/sessions/*.json` | JSON per session | yes |
| Cline | `…/globalStorage/saoudrizwan.claude-dev/tasks/*/` | two JSON files per task | yes |
| Roo Code | `…/rooveterinaryinc.roo-cline/tasks/*/` | same shape | yes |
| OpenHands | `~/.openhands/conversations/*/events/*.json` | one JSON per event | yes |
| Aider | `<repo>/.aider.chat.history.md` | Markdown, one heading per chat | yes |
| GitHub Copilot CLI | `~/.copilot/session-state/*/events.jsonl` | JSONL, payload undocumented | best effort, marked `confidence: inferred` |
| Cursor | `…/Cursor/User/globalStorage/state.vscdb` | closed key/value SQLite | no: bubbles change shape per release |
| Warp | `~/.local/state/warp-terminal/warp.sqlite` | serialised closed payload | no |
| Antigravity | `~/.gemini/antigravity/conversations/*.pb` | protobuf, no schema | no |
| Windsurf | `~/.codeium/windsurf/cascade/*.pb` | encrypted protobuf | no |
| Factory Droid | `~/.factory/sessions/*.jsonl` | JSONL, field names unpublished | no |
| Amp | none — cloud | Markdown export by URL | no need |

Three rules the table enforces:

1. **Read only.** Every SQLite opens `mode=ro`; nothing in the reader has a write handle.
2. **One note per conversation**, identified by the harness plus the first ten turns. A resumed
   session is one note; a re-run changes nothing (measured: 101 sessions, second pass 0 new).
3. **Evidence travels.** A note from an inferred format carries `confidence: inferred` in its
   frontmatter, so nobody mistakes a guess for a parse.

## When a store is unknown

```bash
medha probe ~/.cursor/projects
```

It prints the extensions, the biggest file and for a sample the record types, the key frequency
and the shape of the first record. Enough to write a reader; useless as a transcript. That is how
Cursor, Warp and Antigravity were classified as closed rather than guessed.

## Adding a harness

1. `medha probe` the store and keep the output in the PR description.
2. Find the code that writes it (the harness's repository, not a blog post) and paste the link.
3. Add a `Harness` row in `formats.py` with `reader=` empty first, so `detect` already reports it.
4. Write the reader and a fixture in `tests/formats-test.py` built from the schema — not from a
   recording, so the test proves the parser matches the documented format.
5. Only then set `reader=`.

## Prior art and a correction

Before writing a reader, look at what already parses that format. A survey of 43 projects verified
against their repositories on 2026-12-07 found:

| Project | Language | Harnesses | What it is |
|---|---|---|---|
| [session-migrate](https://github.com/xhluca/session-migrate) | Python, MIT, on PyPI | 18 | `formats/<harness>.py::parse()`, one uniform `Session` object; includes Cursor (clean-room SQLite/protobuf), Antigravity, Copilot CLI, Devin, Hermes |
| [AgentsView](https://github.com/kenn-io/agentsview) | Go, MIT | 84 agent types | the widest parser collection and a large fixture corpus; a reference to port from |
| [deja-vu](https://github.com/vshulcz/deja-vu) | **Go**, MIT | 53 | architecture reference: declarative harness table, WAL/byte-offset delta parsing, sidecar metadata fingerprints and `deja audit` for unread stores — the same problems this repository solves, already solved |
| [agent-sessions](https://github.com/alimoradi296/agent-sessions) | Python | 3 (Claude Code, Codex, Cursor) | `analysis/obsidian.py` writes Zettelkasten notes per session — the closest prior art to `journal/` |
| [Chat Wizard](https://github.com/Veverke/ChatWizard) | TypeScript | 11 | `src/export/obsidianExporter.ts`: one `.md` per session with YAML frontmatter and file paths turned into `[[wikilinks]]` |
| [SpecStory CLI](https://github.com/specstoryai/getspecstory) | Go, Apache-2.0 | 14 | per-session Markdown under `.specstory/history/` — repo-local, not a vault |
| [cass](https://github.com/Dicklesworthstone/coding_agent_session_search) | Rust | many | per-hit trust verdicts (`trust_tier`, `confidence`) — the closest prior art to Chakshu's verdict |

**The correction:** the rows above marked "closed" (Cursor, Warp, Antigravity, Windsurf, Factory)
are not closed. Open-source parsers exist for them — Cursor's `state.vscdb` and Antigravity's
protobuf have been reverse-engineered in the open. What is true is narrower and worth saying
precisely: *this repository does not parse them, because adding a parser without a fixture and a
source is how a note becomes a guess.* Borrowing is a decision, guessing is not.

No project combines all three things Medha has: broad multi-harness coverage, the vault layout with
its audit and a coverage verdict. Two of them do one each.

The nuance that survived checking: **eight** projects report a *read-coverage* verdict and they
are worth knowing by name — `cass` (`trust_tier`, stale reason, confidence per hit), `retro-agent`
(`retro parity`: per-adapter field coverage percentages, e.g. Cursor 0% tokens), `agent-sessions`
(search coverage across local history, "honest boundaries" in analytics), `seshkit` (`coverage`
next to usage totals so a partial read is never shown as a total), Omnilogue (`ScanReport`: every
unreadable directory, file or SQLite it skipped), `relayhistory` (`shallow_only`), `clawmetry`
(`/api/context-coverage`), `ai-code-sessions` (high/medium/low repository matching, low confidence
skipped). What none of them
reports is an **answerability** verdict: whether the vault can answer a question. That is Chakshu's
niche and it is narrower than "nobody measures coverage"
