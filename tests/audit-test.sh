#!/usr/bin/env bash
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/tests/shims}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

export XDG_CONFIG_HOME="$tmp/config"
export XDG_STATE_HOME="$tmp/state"
mkdir -p "$XDG_CONFIG_HOME/medha" "$tmp/vault/medha/atlas" "$tmp/repo"
printf -- '---\nvault: %s\ndelivery:\n---\n' "$tmp/vault" > "$XDG_CONFIG_HOME/medha/config.md"

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

repo="$tmp/repo"
git -C "$repo" init -q
git -C "$repo" config user.email test@example.com
git -C "$repo" config user.name test
printf 'a\n' > "$repo/a.txt"
git -C "$repo" add -A && git -C "$repo" commit -qm "first commit"

note="$tmp/vault/medha/atlas/project.md"
cat > "$note" <<EOF
---
title: atlas
project: atlas
status: active
repo: $repo
---

# atlas

- [ ] #task owner::agent status::backlog priority::high type::fix slug::wire-it
  **Title:** wire it
- [ ] #task owner::agent status::done priority::high type::fix slug::claimed
  **Title:** claimed
  **Trace:** commit deadbee1
EOF

out="$(bash "$MEDHA_SCRIPTS/medha-audit.sh" --repo "$repo" --vault "$tmp/vault" --since '10 years ago' 2>&1)"; rc=$?
case "$out" in
  *"NO TASK"*) ok "a commit no task claims is reported" ;;
  *) bad "the unclaimed commit was not reported: $out" ;;
esac
[ "$rc" = 0 ] && ok "without --strict it only reports" || bad "expected 0 without --strict, got $rc"

out="$(bash "$MEDHA_SCRIPTS/medha-audit.sh" --repo "$repo" --vault "$tmp/vault" --since '10 years ago' --strict 2>&1)"; rc=$?
[ "$rc" = 1 ] && ok "--strict fails when something is unclaimed" || bad "expected 1 with --strict, got $rc"

printf -- '- [ ] #task owner::agent status::done priority::low type::chore slug::names-it\n  **Title:** names it\n  **Trace:** commit %s\n' "$(git -C "$repo" rev-parse --short HEAD)" >> "$note"
out="$(bash "$MEDHA_SCRIPTS/medha-audit.sh" --repo "$repo" --vault "$tmp/vault" --since '10 years ago' --strict 2>&1)"; rc=$?
[ "$rc" = 0 ] && ok "a Trace naming the sha claims it" || bad "a Trace did not claim the commit: $out"

printf 'second\n' > "$repo/b.txt"
git -C "$repo" add -A
git -C "$repo" commit -qm "second commit" --no-verify
sha="$(git -C "$repo" rev-parse --short HEAD)"

out="$(bash "$MEDHA_SCRIPTS/medha-audit.sh" --repo "$repo" --vault "$tmp/vault" --since '10 years ago' --strict 2>&1)"; rc=$?
[ "$rc" = 1 ] && ok "a commit no task claims is reported" || bad "expected 1 with --strict, got $rc"

printf -- '- [ ] #task owner::agent status::done priority::high type::fix slug::wire-it\n  **Title:** wire it\n  **Trace:** commit %s\n' "$sha" >> "$note"
out="$(bash "$MEDHA_SCRIPTS/medha-audit.sh" --repo "$repo" --vault "$tmp/vault" --since '10 years ago' --strict 2>&1)"; rc=$?
[ "$rc" = 0 ] && ok "the Trace alone claims the commit" || bad "the Trace did not claim it: $out"


git -C "$repo" commit -q --allow-empty --no-verify -m "chore: untracked change"
lone="$(git -C "$repo" rev-parse --short HEAD)"
printf -- '- [ ] #task owner::agent status::backlog priority::low type::chore slug::noise\n  **Title:** noise\n  **Note:** built at %s\n' "$lone" >> "$note"
out="$(bash "$MEDHA_SCRIPTS/medha-audit.sh" --repo "$repo" --vault "$tmp/vault" --since '10 years ago' 2>&1)"
case "$out" in
  *"$lone"*"NO TASK"*) ok "only Trace lines count as receipts" ;;
  *) bad "a sha in a Note was credited as a receipt: $out" ;;
esac

mkdir -p "$tmp/vault/medha/atlas/logs"
printf -- '- 2026-12-07 · done · archived-one · merged\n  **Trace:** commit %s\n' "$(git -C "$repo" rev-parse --short HEAD)" > "$tmp/vault/medha/atlas/logs/2026-12.md"
out="$(bash "$MEDHA_SCRIPTS/medha-audit.sh" --repo "$repo" --vault "$tmp/vault" --since '10 years ago' 2>&1)"
case "$out" in
  *"trace"*) ok "an archived task still claims its commit" ;;
  *) bad "archiving lost the receipt: $out" ;;
esac

if [ "$fails" -gt 0 ]; then
  echo "$fails check(s) failed"
  exit 1
fi
echo "audit-test.sh passes"
