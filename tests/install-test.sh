#!/usr/bin/env bash
# Tests install.sh against a temporary HOME using the local checkout as source.
# Never touches the real HOME and never uses the network.
# Usage: bash tests/install-test.sh
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
inst="$root/install.sh"
fail=0

pass() { printf 'ok   %s\n' "$1"; }
bad()  { printf 'FAIL %s\n' "$1"; fail=$((fail + 1)); }

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# run_install <home> [args...] -> sets $out and $rc
run_install() {
  local h="$1"; shift
  out="$(HOME="$h" HERMES_HOME= XDG_CONFIG_HOME= bash "$inst" --source "$root" "$@" 2>&1)"; rc=$?
}
newhome() { local h; h="$(mktemp -d "$work/home.XXXXXX")"; echo "$h"; }
sum() { (cd "$1" && find . -type f -o -type l | LC_ALL=C sort | xargs -r md5sum; find . | LC_ALL=C sort) | md5sum; }

skills=(medha-add medha-archive medha-daily medha-done medha-init medha-run medha-status)

# 1. Fresh claude install.
h="$(newhome)"; run_install "$h"
if [ "$rc" -eq 0 ]; then pass "fresh install exits 0"; else bad "fresh install exit $rc: $out"; fi
ok=1; for s in "${skills[@]}"; do [ -s "$h/.claude/skills/$s/SKILL.md" ] || ok=0; done
[ "$ok" -eq 1 ] && pass "7 skills installed for claude" || bad "missing skills under .claude/skills"
ok=1; for s in "$root"/scripts/medha-*.sh; do [ -x "$h/.config/medha/scripts/$(basename "$s")" ] || ok=0; done
want=$(ls "$root"/scripts/medha-*.sh | wc -l)
[ "$ok" -eq 1 ] && [ "$(ls "$h/.config/medha/scripts" | wc -l)" -eq "$want" ] && pass "$want scripts installed and executable" || bad "scripts missing or not executable"
[ -s "$h/.config/medha/templates/Project.md" ] && pass "template installed" || bad "template missing"
[ ! -e "$h/.codex" ] && pass "claude install does not touch .codex" || bad ".codex created by claude install"
if grep -q '^model: low' "$h/.claude/skills/medha-add/SKILL.md" \
   && grep -q '^model: medium' "$h/.claude/skills/medha-run/SKILL.md"; then
  pass "model hints left alone when no model is pinned"
else bad "installed skills carry a model name nobody asked for"; fi

# 1b. Pinning a model writes it; without the env var the hint stays neutral.
h2="$(newhome)"
out="$(HOME="$h2" XDG_CONFIG_HOME= MEDHA_MODEL_LOW=fast-one MEDHA_MODEL_MEDIUM=big-one bash "$inst" --source "$root" 2>&1)"; rc=$?
if [ "$rc" -eq 0 ] && grep -q '^model: fast-one' "$h2/.claude/skills/medha-add/SKILL.md" \
   && grep -q '^model: big-one' "$h2/.claude/skills/medha-run/SKILL.md"; then
  pass "a pinned model lands in the frontmatter"
else bad "pinned models not written (exit $rc): $out"; fi

# 2. Installed lint works from the installed path.
if bash "$h/.config/medha/scripts/medha-lint.sh" "$root/tests/fixtures/valid.md" >/dev/null 2>&1; then
  pass "installed medha-lint.sh validates valid.md"
else bad "installed medha-lint.sh failed on valid.md"; fi

# 3. Idempotent second run.
before="$(sum "$h")"; run_install "$h"; after="$(sum "$h")"
if [ "$rc" -eq 0 ] && [ "$before" = "$after" ]; then pass "second run is idempotent"
else bad "second run changed the tree or failed (rc=$rc)"; fi

# 4. Retired skills moved, differing skill backed up.
h="$(newhome)"
for r in medha-plan medha-approve medha-reviewer medha-checkpoint medha-generator medha-loop medha-load medha-sync; do
  mkdir -p "$h/.claude/skills/$r"; echo "old $r" > "$h/.claude/skills/$r/SKILL.md"
done
mkdir -p "$h/.claude/skills/other-skill"; echo keep > "$h/.claude/skills/other-skill/SKILL.md"
mkdir -p "$h/.claude/skills/medha-add"; echo "custom edit" > "$h/.claude/skills/medha-add/SKILL.md"
run_install "$h"
ok=1; for r in medha-plan medha-approve medha-reviewer medha-checkpoint medha-generator medha-loop medha-load medha-sync; do
  [ ! -e "$h/.claude/skills/$r" ] || ok=0
done
[ "$ok" -eq 1 ] && pass "retired skills absent from skills dir" || bad "retired skills still installed"
retired="$(ls -d "$h"/.config/medha/retired-skills-* 2>/dev/null | head -1)"
if [ -n "$retired" ] && [ -f "$retired/medha-plan/SKILL.md" ] && [ -f "$retired/medha-sync/SKILL.md" ]; then
  pass "retired skills moved to retired dir"
else bad "retired dir missing moved skills"; fi
[ -n "$retired" ] && grep -q "custom edit" "$retired/medha-add-backup-claude/SKILL.md" 2>/dev/null \
  && pass "differing existing skill backed up" || bad "differing skill not backed up"
grep -q keep "$h/.claude/skills/other-skill/SKILL.md" && pass "unrelated skill untouched" || bad "unrelated skill touched"
printf '%s' "$out" | grep -q "medha-plan" && pass "output lists moved skills" || bad "output does not list moved skills"
grep -q "^name: medha-add" "$h/.claude/skills/medha-add/SKILL.md" && pass "differing skill overwritten with new" || bad "skill not overwritten"

# 4b. Stale templates are moved into the retired dir, never deleted.
h="$(newhome)"; mkdir -p "$h/.config/medha/templates"
echo "old plan" > "$h/.config/medha/templates/Plan.md"; echo "old task" > "$h/.config/medha/templates/Task.md"
run_install "$h"
retired="$(ls -d "$h"/.config/medha/retired-skills-* 2>/dev/null | head -1)"
if [ ! -e "$h/.config/medha/templates/Plan.md" ] && [ ! -e "$h/.config/medha/templates/Task.md" ] \
   && [ -n "$retired" ] && grep -q "old plan" "$retired/templates/Plan.md" && grep -q "old task" "$retired/templates/Task.md"; then
  pass "stale Plan.md and Task.md moved to retired dir"
else bad "stale templates not moved"; fi
printf '%s' "$out" | grep -q "Plan.md" && pass "output lists moved templates" || bad "output does not list moved templates"
before="$(sum "$h")"; run_install "$h"; after="$(sum "$h")"
[ "$rc" -eq 0 ] && [ "$before" = "$after" ] && pass "second run after template retirement is idempotent" || bad "second run changed the tree"
h="$(newhome)"; mkdir -p "$h/.config/medha/templates"; echo "old plan" > "$h/.config/medha/templates/Plan.md"
before="$(sum "$h")"; run_install "$h" --dry-run; after="$(sum "$h")"
[ "$rc" -eq 0 ] && [ "$before" = "$after" ] && pass "--dry-run leaves stale templates in place" || bad "--dry-run touched stale templates"

# 5. Dry run changes nothing.
h="$(newhome)"; mkdir -p "$h/.claude/skills/medha-plan"; echo old > "$h/.claude/skills/medha-plan/SKILL.md"
before="$(sum "$h")"; run_install "$h" --dry-run; after="$(sum "$h")"
if [ "$rc" -eq 0 ] && [ "$before" = "$after" ]; then pass "--dry-run changes nothing"
else bad "--dry-run modified HOME or failed (rc=$rc)"; fi
printf '%s' "$out" | grep -qi "dry" && pass "--dry-run says so" || bad "--dry-run output unclear"

# 6. codex and all.
h="$(newhome)"; run_install "$h" --tool codex
ok=1; for s in "${skills[@]}"; do [ -s "$h/.codex/skills/$s/SKILL.md" ] || ok=0; done
[ "$rc" -eq 0 ] && [ "$ok" -eq 1 ] && [ ! -e "$h/.claude" ] && pass "--tool codex writes only ~/.codex/skills" || bad "--tool codex wrong (rc=$rc)"
h="$(newhome)"; run_install "$h" --tool all
[ "$rc" -eq 0 ] && [ -s "$h/.claude/skills/medha-run/SKILL.md" ] && [ -s "$h/.codex/skills/medha-run/SKILL.md" ] \
  && pass "--tool all installs both" || bad "--tool all wrong (rc=$rc)"

# 6b. hermes: the plugin is a manifest and nine skills, so nothing Python is copied.
h="$(newhome)"; run_install "$h" --tool hermes
ok=1; for s in "$root"/skills/*/; do [ -s "$h/.hermes/skills/$(basename "$s")/SKILL.md" ] || ok=0; done
[ "$rc" -eq 0 ] && [ "$ok" -eq 1 ] && [ ! -e "$h/.claude" ] && [ ! -e "$h/.codex" ] \
  && pass "--tool hermes writes the nine skills to ~/.hermes/skills" || bad "--tool hermes wrong (rc=$rc)"
[ "$(find "$h/.hermes" -name '*.py' | wc -l)" -eq 0 ] && pass "no Python is installed for hermes" || bad "a Python file landed under .hermes"
grep -q '^model: low' "$h/.hermes/skills/medha-add/SKILL.md" \
  && pass "hermes keeps the model hint as written" || bad "the hermes copy lost its model hint"
run_install "$h" --uninstall --tool hermes
[ "$rc" -eq 0 ] && [ -z "$(find "$h/.hermes/skills" -mindepth 1 -maxdepth 1 -name 'medha-*' 2>/dev/null)" ] \
  && pass "hermes uninstall leaves no medha skill" || bad "hermes uninstall left skills behind"
h="$(newhome)"; run_install "$h" --tool all
[ "$rc" -eq 0 ] && [ -s "$h/.hermes/skills/medha-run/SKILL.md" ] \
  && pass "--tool all includes hermes" || bad "--tool all does not include hermes (rc=$rc)"

# 7. Errors.
h="$(newhome)"; run_install "$h" --bogus
[ "$rc" -ne 0 ] && pass "unknown option fails" || bad "unknown option accepted"
run_install "$h" --tool nope
[ "$rc" -ne 0 ] && pass "unknown tool fails" || bad "unknown tool accepted"
run_install "$h" --source "$work/does-not-exist"
[ "$rc" -ne 0 ] && pass "missing source fails" || bad "missing source accepted"

# 8. Obsidian plugin (--obsidian).
h="$(newhome)"; run_install "$h"
[ ! -e "$h/.obsidian" ] && pass "plain install installs no plugin" || bad "plain install touched an Obsidian folder"
v="$work/vault"; mkdir -p "$v/.obsidian"
h="$(newhome)"; run_install "$h" --obsidian "$v"
ok=1; for f in manifest.json main.js styles.css; do [ -s "$v/.obsidian/plugins/medha/$f" ] || ok=0; done
[ "$rc" -eq 0 ] && [ "$ok" -eq 1 ] && pass "--obsidian <vault> installs the plugin files" || bad "--obsidian <vault> wrong (rc=$rc): $out"
cmp -s "$root/plugin/main.js" "$v/.obsidian/plugins/medha/main.js" && pass "installed main.js matches the checkout" || bad "installed main.js differs"
[ ! -e "$v/.obsidian/community-plugins.json" ] && pass "plugin is not enabled behind your back" || bad "community-plugins.json was written"
h="$(newhome)"; mkdir -p "$h/.config/medha"
v2="$work/vault2"; mkdir -p "$v2/.obsidian"; printf -- '---\nvault: %s\n---\n' "$v2" > "$h/.config/medha/config.md"
run_install "$h" --obsidian
[ "$rc" -eq 0 ] && [ -s "$v2/.obsidian/plugins/medha/manifest.json" ] && pass "--obsidian without a path uses the config vault" || bad "--obsidian from config wrong (rc=$rc): $out"
h="$(newhome)"; run_install "$h" --obsidian "$work/not-a-vault"
[ "$rc" -ne 0 ] && printf '%s' "$out" | grep -q "not an Obsidian vault" && pass "--obsidian refuses a folder without .obsidian" || bad "--obsidian accepted a non-vault"
h="$(newhome)"; run_install "$h" --obsidian
[ "$rc" -ne 0 ] && printf '%s' "$out" | grep -q "needs a vault path" && pass "--obsidian without any vault fails clearly" || bad "--obsidian without vault wrong (rc=$rc)"
v3="$work/vault3"; mkdir -p "$v3/.obsidian"
h="$(newhome)"; run_install "$h" --obsidian "$v3" --dry-run
[ ! -e "$v3/.obsidian/plugins" ] && pass "--obsidian --dry-run writes nothing" || bad "--obsidian --dry-run wrote files"


# The installer writes no git hook. `core.hooksPath` is the one place a hook could
# appear, so it stays untouched and .git/hooks stays as the user left it.
tmprepo="$work/hookrepo"
mkdir -p "$tmprepo"
git -C "$tmprepo" init -q
h1="$work/home-plain"; mkdir -p "$h1"
HOME="$h1" bash "$root/install.sh" --source "$root" --tool claude >/dev/null 2>&1
if [ -f "$tmprepo/.git/hooks/commit-msg" ]; then bad "a plain install wrote a git hook"; else pass "a plain install writes no git hook"; fi
if [ -n "$(git -C "$tmprepo" config --get core.hooksPath)" ]; then bad "the installer set core.hooksPath"; else pass "the installer leaves core.hooksPath alone"; fi

if [ "$fail" -eq 0 ]; then echo "all install tests passed"; else echo "$fail install test(s) failed"; exit 1; fi
