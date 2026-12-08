#!/usr/bin/env bash
# Session opener: the board in a few lines, in the shape each harness expects.
#   medha-session.sh claude   plain text on stdout, which SessionStart adds to the context
#   medha-session.sh codex    {"additionalContext": "..."} on stdout, which Codex adds as well
# A vault that is not configured prints one line and exits 0: a harness must open anyway.
set -eu

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
hook="${1:-claude}"

if ! PYTHONPATH="$root/src" python3 -m medha.cli digest --hook "$hook" 2>/dev/null; then
  if [ "$hook" = "codex" ]; then
    printf '{"additionalContext": "medha: no vault configured (run `medha init <project>`)"}\n'
  else
    printf 'medha: no vault configured (run `medha init <project>`)\n'
  fi
fi
