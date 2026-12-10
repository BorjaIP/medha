#!/usr/bin/env bash
case "${1:-}" in
  --review)
    shift
    exec "${MEDHA_BIN:?MEDHA_BIN is required}" review "${2:-}" --project "${1:-}"
    ;;
esac
exec "${MEDHA_BIN:?MEDHA_BIN is required}" queue "$@"
