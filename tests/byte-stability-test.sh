#!/usr/bin/env bash
# Byte stability: a verb that reads a ledger must leave it byte-identical. CRLF line endings,
# a UTF-8 BOM and a missing final newline are all part of the file; a round trip that
# "tidies" them rewrites a user's note behind their back.
#
# Runs only against the binary (MEDHA_BIN). The bash scripts are not under this contract.
# Usage: MEDHA_BIN=target/release/medha bash tests/byte-stability-test.sh
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
fx="$root/tests/fixtures/byte-stability"

if [ -z "${MEDHA_BIN:-}" ] || [ ! -f "$MEDHA_BIN" ] || [ ! -x "$MEDHA_BIN" ]; then
  echo "SKIP byte-stability (no MEDHA_BIN)"
  exit 0
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fail=0
pass() { printf 'ok   %s\n' "$1"; }
bad()  { printf 'FAIL %s\n' "$1"; fail=$((fail + 1)); }

# No verb rewrites a ledger yet, so the round trip is the one that reads it all: lint --json.
# Its exit status is not asserted here (lint may rightly flag the mixed file); the bytes are.
for name in crlf-project.md bom-project.md mixed-project.md; do
  if [ ! -f "$fx/$name" ]; then
    bad "$name: fixture is missing"
    continue
  fi
  mkdir -p "$tmp/$name.d"
  cp "$fx/$name" "$tmp/$name.d/$name"
  out="$("$MEDHA_BIN" lint --json "$tmp/$name.d/$name" 2>&1)"; rc=$?
  if cmp -s "$fx/$name" "$tmp/$name.d/$name"; then
    pass "$name is byte-identical after lint --json"
  else
    bad "$name changed after lint --json (rc=$rc): $out"
  fi
done

if [ "$fail" -eq 0 ]; then exit 0; else echo "$fail test(s) failed"; exit 1; fi
