#!/usr/bin/env bash
# medha-nightly.sh has to refuse the wrong vault and the wrong arguments without touching the
# network. The download itself is exercised by hand, not here: a test that needs GitHub fails
# for reasons the test cannot explain.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/tests/shims}"
nightly="$MEDHA_SCRIPTS/medha-nightly.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

out="$(bash "$nightly" 2>&1)"; rc=$?
[ "$rc" = 2 ] && ok "no arguments is a usage error" || bad "no arguments gave $rc, expected 2"

out="$(bash "$nightly" install "$tmp" 2>&1)"; rc=$?
[ "$rc" = 1 ] && case "$out" in *"does not look like a vault"*) ok "a folder with no .obsidian is refused" ;; *) bad "the refusal does not say why: $out" ;; esac \
  || bad "a non-vault gave $rc, expected 1"

mkdir -p "$tmp/vault/.obsidian/plugins/medha"
printf '{"id":"medha","version":"0.6.3"}\n' > "$tmp/vault/.obsidian/plugins/medha/manifest.json"
out="$(bash "$nightly" check "$tmp/vault" 2>&1)"; rc=$?
case "$out" in *"vault:  0.6.3"*) ok "check reports the version in the vault" ;; *) bad "check did not report 0.6.3: $out" ;; esac
[ "$rc" = 0 ] || bad "check on an installed vault gave $rc"

if [ "$fails" -gt 0 ]; then echo "$fails check(s) failed"; exit 1; fi
echo "nightly-test.sh passes"
