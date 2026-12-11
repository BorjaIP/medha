## plugin-catalog: Medha 0.5.6, the receipts line

Updates `plugin-catalog/medha.yaml` from 0.3.0 to 0.5.6 (`46f0861`, the tagged release).

- Leads with what the repository's README leads with: a task is closed with a receipt, not on the agent's word.
- Lists `medha_ready` and the `vaults:` allowlist, both in 0.5.6 and missing from the 0.3.0 entry.
- States what the receipt is today: `medha_done` refuses an empty trace; it does not verify the evidence. That limit is in `known_issues`.
- Pins `sha` and `docs_url` to the 0.5.6 commit.

Not described on purpose: the unreleased skills-only plugin (0.6.x, no tools). When it ships this entry changes again, to `provides_tools: []`.

Plugin: https://github.com/BorjaIP/medha
