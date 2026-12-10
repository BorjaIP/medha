#!/usr/bin/env bash
case "${1:-}" in
  --review) shift; exec "${MEDHA_BIN:?MEDHA_BIN is required}" review "$@" ;;
esac
exec "${MEDHA_BIN:?MEDHA_BIN is required}" queue "$@"
