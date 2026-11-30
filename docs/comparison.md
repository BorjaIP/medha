# Medha next to other agent-memory projects

Medha is often compared with projects that give an agent memory. They solve a different
problem, and the distinction is worth stating plainly.

| | Unit | Storage | Runs a service | Interface built for | Can an agent close work? |
|---|---|---|---|---|---|
| [Cognee](https://github.com/topoteretes/cognee) | a fact, in a knowledge graph | graph, local runtime or their cloud | yes | the agent | — |
| [Mnemosyne](https://github.com/mnemosyne-oss/mnemosyne) | a fact, in SQLite | SQLite | no | the agent | — |
| [ReMe](https://github.com/agentscope-ai/ReMe) | a fact, in Markdown | Markdown + BM25 index | yes (`:2333`) | the agent | — |
| **Medha** | **an action, with an owner and a receipt** | **Markdown, in your vault** | **no** | **you** | **no** |

## The difference in one line

A memory cannot be audited. A task with a start time, a branch, a base commit and an
acceptance criterion can.

- **Memory answers "what does the agent know".** Medha answers "what did the agent do, and
  who can prove it". Those are different questions, and only the second one survives a
  disagreement.
- **Their UI is for the agent.** Medha's board exists so the human does not lose sight of
  what is running. The agent never needs to read it.
- **They let the system write its own history.** In Medha, `done` is a human act, so the
  ledger cannot inflate itself.
- **They add a runtime.** Medha adds a folder. That is a deliberate limitation: a vault is
  a poor database and an excellent ledger.

## What Medha borrowed, and from where

| From | Idea | How it appears here |
|---|---|---|
| Cognee | deletion that asks first | archiving a task or a log entry is an explicit, confirmed act |
| Cognee | capture policy with secret redaction | the run never records paths that hold credentials |
| Mnemosyne | a one-line install | `install.sh`, idempotent, with `--dry-run` |
| Mnemosyne | publish a number, not a promise | the November recount in the blog post |
| ReMe | BM25 plus wikilink expansion | the retrieval adapters: `obsidian-cli`, BM25, ripgrep |
| ReMe | an integrations table per agent | the table in the README |
| ReMe | a status command | `/medha-daily` and `medha-lint.sh` |

## What Medha deliberately does not copy

- A service on a port, and a Python runtime to keep alive.
- A database of its own: SQLite inside a synced vault corrupts, and a graph is not
  readable by a human in ten years.
- A separate desktop app: it duplicates the place the human already looks.
- Automatic promotion of work to done. Ever.

## Where Medha is weaker, honestly

- No semantic search out of the box. Retrieval is lexical (BM25, ripgrep) until an
  adapter is configured.
- No cross-project queries. If you need SQL over your tasks, you want a database, and
  Medha is the wrong tool.
- Single writer per file. Two agents must not edit the same `project.md` at once.
