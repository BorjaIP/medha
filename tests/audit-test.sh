#!/usr/bin/env bash
# The ledger only means something if it is checked against reality: every commit must be
# claimed by a task, either with a trailer the hook writes or with its sha in a Trace. The
# hook is what makes that true without anyone remembering to be disciplined.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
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

out="$(bash "$root/scripts/medha-audit.sh" --repo "$repo" --vault "$tmp/vault" --since '10 years ago' 2>&1)"; rc=$?
case "$out" in
  *"NO TASK"*) ok "a commit no task claims is reported" ;;
  *) bad "the unclaimed commit was not reported: $out" ;;
esac
[ "$rc" = 0 ] && ok "without --strict it only reports" || bad "expected 0 without --strict, got $rc"

out="$(bash "$root/scripts/medha-audit.sh" --repo "$repo" --vault "$tmp/vault" --since '10 years ago' --strict 2>&1)"; rc=$?
[ "$rc" = 1 ] && ok "--strict fails when something is unclaimed" || bad "expected 1 with --strict, got $rc"

# The same commit, once a task's Trace names it, is claimed.
printf -- '- [ ] #task owner::agent status::done priority::low type::chore slug::names-it\n  **Title:** names it\n  **Trace:** commit %s\n' "$(git -C "$repo" rev-parse --short HEAD)" >> "$note"
out="$(bash "$root/scripts/medha-audit.sh" --repo "$repo" --vault "$tmp/vault" --since '10 years ago' --strict 2>&1)"; rc=$?
[ "$rc" = 0 ] && ok "a Trace naming the sha claims it" || bad "a Trace did not claim the commit: $out"

# The hook: refused while nothing is in progress.
bash "$root/scripts/medha-hook.sh" install "$repo" >/dev/null 2>&1
printf 'second\n' > "$repo/b.txt"
git -C "$repo" add -A
if git -C "$repo" commit -qm "second commit" 2>"$tmp/err.txt"; then
  bad "the commit went through with no task in progress"
else
  grep -q "no task is in progress" "$tmp/err.txt" && ok "the commit is refused when no task is in progress" \
    || bad "the refusal does not say why: $(cat "$tmp/err.txt")"
fi

# And allowed, with the trailer, once the task says in-progress.
sed -i.bak 's/status::backlog priority::high type::fix slug::wire-it/status::in-progress priority::high type::fix slug::wire-it/' "$note"
rm -f "${note}.bak"
if git -C "$repo" commit -qm "second commit" 2>"$tmp/err2.txt"; then
  ok "the commit goes through once a task is in progress"
else
  bad "the commit was refused anyway: $(cat "$tmp/err2.txt")"
fi
git -C "$repo" log -1 --format=%B | grep -q "^Medha-Task: wire-it$" \
  && ok "the hook appended the trailer" || bad "no trailer in: $(git -C "$repo" log -1 --format=%B | tail -3)"

out="$(bash "$root/scripts/medha-audit.sh" --repo "$repo" --vault "$tmp/vault" --since '10 years ago' --strict 2>&1)"; rc=$?
[ "$rc" = 0 ] && ok "the trailer alone claims the commit" || bad "the trailer was not picked up: $out"

MEDHA_HOOK_ALLOW=1 git -C "$repo" commit -q --allow-empty -m "chore: no task" 2>/dev/null \
  && ok "MEDHA_HOOK_ALLOW is the way through" || bad "the escape hatch does not work"


# A hex string that is not a receipt must not count. The audit reads Trace lines and
# archived logs, nothing else: a build id in a Note is not a claim.
git -C "$repo" commit -q --allow-empty --no-verify -m "chore: untracked change"
lone="$(git -C "$repo" rev-parse --short HEAD)"
printf -- '- [ ] #task owner::agent status::backlog priority::low type::chore slug::noise\n  **Title:** noise\n  **Note:** built at %s\n' "$lone" >> "$note"
out="$(bash "$root/scripts/medha-audit.sh" --repo "$repo" --vault "$tmp/vault" --since '10 years ago' 2>&1)"
case "$out" in
  *"$lone"*"NO TASK"*) ok "only Trace lines count as receipts" ;;
  *) bad "a sha in a Note was credited as a receipt: $out" ;;
esac

# Archiving a task moves its block into logs/; the receipt has to keep counting or the
# release checklist turns red the moment the ledger is tidied.
mkdir -p "$tmp/vault/medha/atlas/logs"
printf -- '- 2026-12-07 · done · archived-one · merged\n  **Trace:** commit %s\n' "$(git -C "$repo" rev-parse --short HEAD)" > "$tmp/vault/medha/atlas/logs/2026-12.md"
out="$(bash "$root/scripts/medha-audit.sh" --repo "$repo" --vault "$tmp/vault" --since '10 years ago' 2>&1)"
case "$out" in
  *"trace"*) ok "an archived task still claims its commit" ;;
  *) bad "archiving lost the receipt: $out" ;;
esac

# MEDHA_HOOK_ALLOW=0 must read as "off", not as "present, therefore on". With the task
# back in backlog there is nothing to claim the commit, so only the flag can let it in.
sed -i.bak 's/status::in-progress priority::high type::fix slug::wire-it/status::backlog priority::high type::fix slug::wire-it/' "$note"
rm -f "${note}.bak"
printf 'third\n' > "$repo/c.txt"
git -C "$repo" add -A
if MEDHA_HOOK_ALLOW=0 git -C "$repo" commit -qm "third commit" 2>/dev/null; then
  bad "MEDHA_HOOK_ALLOW=0 let the commit through"
else
  ok "MEDHA_HOOK_ALLOW=0 is still a refusal"
fi
git -C "$repo" reset -q

# A worktree has a .git file, not a directory: the hook has to land in the shared hooks dir.
git -C "$repo" worktree add -q "$tmp/wt" -b side 2>/dev/null
if bash "$root/scripts/medha-hook.sh" install "$tmp/wt" >/dev/null 2>&1 \
   && [ -f "$(git -C "$tmp/wt" rev-parse --git-path hooks)/commit-msg" ]; then
  ok "a worktree gets a working hook"
else
  bad "the hook did not install in a worktree"
fi

if [ "$fails" -gt 0 ]; then
  echo "$fails check(s) failed"
  exit 1
fi
echo "audit-test.sh passes"
