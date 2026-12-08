#!/usr/bin/env bash
# The plugin's entry point for the ledger server. It runs the copy of the code the plugin
# shipped with, not whatever `medha` happens to be on PATH — an installed plugin that silently
# talks to a different version's board is the kind of drift the receipts are meant to stop.
set -eu

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
exec python3 "$root/src/medha/mcp.py" "$@"
