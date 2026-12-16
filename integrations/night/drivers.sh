#!/usr/bin/env bash

drivers() {
  local names
  if [ -n "${ORDER:-}" ]; then
    names=${ORDER//,/ }
  else
    names=$("$MEDHA" harness --vault "$VAULT" 2>/dev/null \
      | awk '$3 == "true" { print $1 }' | sed 's/^claude-code$/claude/')
    have codex && ! printf '%s\n' "$names" | grep -qx codex && names="$names codex"
  fi
  printf '%s\n' $names | grep -xE 'claude|codex'
}

harness_name() {
  case "$1" in
    claude) printf '%s\n' claude-code ;;
    codex) printf '%s\n' codex ;;
  esac
}
