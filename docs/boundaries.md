# Boundaries

Medha is one part of a small system, and the system stays small because each part has exactly one owner. This page fixes that. If something does not fit here, it does not belong.

## The five parts

| Part | Owns | Lives in | Lifetime | Who writes |
|---|---|---|---|---|
| **Memory** | the context of the task in front of the agent | Engram | one session | the harness |
| **Store** | everything worth keeping, as plain markdown | the vault (any folder of `.md`) | forever | the human; agents propose |
| **Ledger** | what was asked, who ran it, the receipt that closes it | `project.md` and `logs/` | durable, per task | the agent writes, the human closes |
| **Chakshu** | which notes and which tasks answer a question, and whether they answer it at all | nothing — it only reads | per turn | nobody |
| **Surface** | where a human reads the state | the Obsidian board, the site | per view | nobody |

**Medha is the ledger. Chakshu is the eye.** It does not store knowledge, it does not hold working memory, and it does not index anything. It records work and points at the evidence.

## Where the centre is

Not in Medha. The vault is the centre, because it is the only part that survives every tool: Engram can be swapped, Medha can be replaced, Obsidian can be replaced by any editor. The markdown stays.

That is why the contract is files and text, and why every part is replaceable without a migration.

## The rules that keep it small

1. **One job, one command to install.** If a part cannot be installed with a single line, it is not part of this system.
2. **No part keeps a copy of another part's data.** One store, one ledger, one memory. A second copy is a second truth.
3. **Read paths may multiply, write paths may not.** Any number of tools can read the vault; only Engram and Medha write, and each writes into its own area.
4. **A new part must remove an old one.** The system does not grow by addition alone. If nothing can be removed, nothing is added.
5. **If it does not fit on this page, it does not belong.** This page is the size limit, not a summary of a larger design.

## Size budget

| Part | Budget | Check |
|---|---|---|
| Medha CLI | one binary, no runtime dependencies, a handful of subcommands | `medha --help` fits on one screen |
| Chakshu | one command, read-only, no index, no daemon | runs in under a second on a 500-page vault |
| Store | markdown, frontmatter, wikilinks | readable in any editor without this project |
| Memory | Engram's business, not ours | we call it, we do not reimplement it |

## What is missing

Exactly one part: **Chakshu**. It has a repository and a first implementation now: [BorjaIP/chakshu](https://github.com/BorjaIP/chakshu). It walks the store and the ledger, prints the hits and a verdict on whether the store can answer at all, and writes nothing. Everything else on the table above already exists.

## The names

Two words, one meaning each, and nothing that needs the mythology to be understood.

**Medha** (मेधा) is the Vedic goddess of retentive memory and the power to hold knowledge
([Medha Sūktam](https://en.wikipedia.org/wiki/Medha_S%C5%ABktam)). She keeps the record: what was asked, who ran it, the receipt.

**Chakshu** (चक्षु) is not the eye, it is the faculty of sight — seeing, and knowing what
cannot be seen. It reads what Medha kept, and says when the store cannot answer.

> Medha holds the record. Chakshu reads it.

The other parts keep the names they had: the **store** is the vault, **memory** is Engram,
the **surface** is the board and the site. Only the two parts this project owns get a name,
because only they are ours to name.
