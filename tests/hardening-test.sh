#!/usr/bin/env bash
# Regressions for the hardening audit: a symlink inside the vault must not carry a write
# outside it, a NUL byte must be a clean error, the note keeps its mode, and one malformed
# date in a log must not break the health report.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

export XDG_CONFIG_HOME="$tmp/config"
export XDG_STATE_HOME="$tmp/state"
export MEDHA_PLUGIN_DIR="$root/src/medha"
mkdir -p "$XDG_CONFIG_HOME/medha" "$tmp/vault/medha/atlas" "$tmp/outside/medha/x"
cp "$root/tests/fixtures/plugin/project.md" "$tmp/vault/medha/atlas/project.md"
cp "$root/tests/fixtures/plugin/project.md" "$tmp/outside/medha/x/project.md"
printf -- '---\nvault: %s\ndelivery:\n---\n' "$tmp/vault" > "$XDG_CONFIG_HOME/medha/config.md"

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

python3 - "$tmp" <<'PY'
import os, stat, sys
sys.path.insert(0, os.environ["MEDHA_PLUGIN_DIR"])
import board

tmp = sys.argv[1]
vault = os.path.join(tmp, "vault")
outside = os.path.join(tmp, "outside")
fails = 0
def ok(m): print("ok   " + m)
def bad(m):
    global fails; fails += 1; print("FAIL " + m)

# 1. medha/<project> is a symlink to a folder outside the vault: no write may follow it.
os.rename(os.path.join(vault, "medha", "atlas"), os.path.join(tmp, "moved-atlas"))
os.symlink(os.path.join(outside, "medha", "x"), os.path.join(vault, "medha", "atlas"))
before = open(os.path.join(outside, "medha", "x", "project.md")).read()
try:
    board.add_task(project="atlas", title="escaped through a symlink", priority="low",
                   type="chore")
    bad("a symlinked project folder accepted the write")
except board.MedhaError:
    ok("a symlinked project folder is refused")
after = open(os.path.join(outside, "medha", "x", "project.md")).read()
ok("the file outside the vault is untouched") if after == before else bad("the write escaped")

# 2. medha/ itself is a symlink: nothing is read through it either.
os.rename(os.path.join(vault, "medha"), os.path.join(tmp, "moved-medha"))
os.symlink(os.path.join(outside, "medha"), os.path.join(vault, "medha"))
try:
    tasks = board.list_tasks()
    ok("a symlinked medha/ folder lists nothing") if tasks == [] else bad("read through the symlink")
except board.MedhaError:
    ok("a symlinked medha/ folder is refused")
os.unlink(os.path.join(vault, "medha"))
os.rename(os.path.join(tmp, "moved-medha"), os.path.join(vault, "medha"))
os.unlink(os.path.join(vault, "medha", "atlas"))
os.rename(os.path.join(tmp, "moved-atlas"), os.path.join(vault, "medha", "atlas"))

# 3. A NUL byte in the argument is a MedhaError, not a traceback out of the tool handler.
try:
    board.vault_root(vault + "\u0000")
    bad("a NUL byte was accepted")
except board.MedhaError:
    ok("a NUL byte in the vault argument is a clean error")
except ValueError:
    bad("a NUL byte raised ValueError (escapes the tool handler)")

# 4. The note keeps its mode after an agent write.
note = os.path.join(vault, "medha", "atlas", "project.md")
os.chmod(note, 0o664)
board.add_task(project="atlas", title="mode is preserved", priority="low", type="chore")
mode = stat.S_IMODE(os.stat(note).st_mode)
ok("the note keeps its mode (%o)" % mode) if mode == 0o664 else bad("mode changed to %o" % mode)

# 5. One malformed date in a log does not break the health report.
logs = os.path.join(vault, "medha", "atlas", "logs")
os.makedirs(logs, exist_ok=True)
with open(os.path.join(logs, "2026-12.md"), "w") as fh:
    fh.write("- 2026-99-99 · done · written by hand\n")
try:
    board.status_report(vault=vault)
    ok("a malformed log date is skipped")
except ValueError:
    bad("status_report raised on a malformed date")

sys.exit(1 if fails else 0)
PY
[ $? -eq 0 ] || fails=$((fails + 1))

echo
if [ "$fails" -ne 0 ]; then
  echo "$fails check(s) failed"
  exit 1
fi
echo "hardening-test.sh passed"
