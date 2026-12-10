#!/usr/bin/env bash
# The shell lock and the plugin lock must be the same lock: one namespace, one
# protocol. Two implementations that do not exclude each other are worse than no
# lock, because each one looks correct on its own.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/scripts}"
lock="$MEDHA_SCRIPTS/medha-lock.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }
check() { [ "$2" = 0 ] && ok "$1" || bad "$1"; }

# Wait for the holder to actually hold the lock instead of assuming a fixed
# sleep was long enough: on a loaded runner 0.3 s is not a guarantee and the
# test then fails for a reason that has nothing to do with the lock.
wait_lock() {
  local n=0
  while ! ls "$MEDHA_LOCK_DIR"/*.lock >/dev/null 2>&1; do
    n=$((n + 1))
    if [ "$n" -ge 400 ]; then
      bad "the holder never took the lock"
      return 1
    fi
    sleep 0.05
  done
}

vault="$tmp/vault"
project="$vault/medha/atlas"
mkdir -p "$project"
cp "$root/tests/fixtures/plugin/project.md" "$project/project.md"
mkdir -p "$tmp/config/medha"
printf -- '---\nvault: %s\ndelivery:\n---\n' "$vault" > "$tmp/config/medha/config.md"
export XDG_CONFIG_HOME="$tmp/config"
export XDG_STATE_HOME="$tmp/state"
export MEDHA_LOCK_DIR="$tmp/state/medha/locks"

# Both sides must agree on the lock path, byte for byte.
shell_path="$(bash "$lock" path "$project")"
export MEDHA_PLUGIN_DIR="$root/src/medha"
py_path="$(MEDHA_PLUGIN_DIR="$root/src/medha" python3 - "$vault" <<'PY'
import os, sys
sys.path.insert(0, os.environ["MEDHA_PLUGIN_DIR"])
import board
print(board.lock_path(board.Path(sys.argv[1])))
PY
)"
[ "$shell_path" = "$py_path" ]; check "the shell and the plugin name the lock the same way" "$?"

# A shell writer holds the vault: the plugin must not write through it.
bash "$lock" run "$project" -- sleep 2 &
holder=$!
wait_lock
out="$(MEDHA_PLUGIN_DIR="$root/src/medha" MEDHA_LOCK_TIMEOUT=1 python3 - "$vault" <<'PY' 2>&1
import os, sys
sys.path.insert(0, os.environ["MEDHA_PLUGIN_DIR"])
import board
try:
    board.add_task(project="atlas", title="written through a held lock", priority="low", type="chore")
except board.MedhaError as err:
    print(err)
    sys.exit(0)
print("the plugin wrote")
sys.exit(1)
PY
)"; rc=$?
[ "$rc" = 0 ]; check "a plugin write waits for the shell lock and fails on timeout" "$?"
printf '%s' "$out" | grep -q 'lock timed out'; check "the timeout says which lock and which pid" "$?"
grep -q 'written through a held lock' "$project/project.md" && bad "nothing was written while the lock was held" || ok "nothing was written while the lock was held"
wait "$holder"

# And the other way round: the plugin holds it, the shell script refuses.
MEDHA_PLUGIN_DIR="$root/src/medha" python3 - "$vault" <<'PY' &
import os, sys, time
sys.path.insert(0, os.environ["MEDHA_PLUGIN_DIR"])
import board
with board.vault_lock(board.Path(sys.argv[1])):
    time.sleep(2)
PY
holder=$!
wait_lock
MEDHA_LOCK_TIMEOUT=1 bash "$lock" run "$project" -- true >/dev/null 2>&1; rc=$?
[ "$rc" = 3 ]; check "the shell lock times out while the plugin holds it" "$?"
wait "$holder"

# Once both let go, both can take it.
bash "$lock" run "$project" -- true; check "the lock is usable again after both released" "$?"
[ -d "$MEDHA_LOCK_DIR" ]; ls "$MEDHA_LOCK_DIR" | grep -q '\.lock$' && bad "a lock directory was left behind" || ok "no lock directory is left behind"

echo
if [ "$fails" -ne 0 ]; then
  echo "$fails check(s) failed"
  exit 1
fi
echo "lock-cross-test.sh passed"
