#!/usr/bin/env bash
# End-to-end test of the whole first-run path, in a sandbox HOME and a fake vault:
#   install -> board reads a project -> status and lint agree -> uninstall leaves the vault alone.
# Never touches the real HOME, never uses the network.
# Usage: bash tests/install-e2e.sh
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
inst="$root/install.sh"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

home="$work/home"
vault="$work/vault"
cfg="$home/.config/medha"
mkdir -p "$home" "$vault/.obsidian" "$vault/medha/atlas/notes"

fail=0
pass() { printf 'ok   %s\n' "$1"; }
bad()  { printf 'FAIL %s\n' "$1"; fail=$((fail + 1)); }

run() { HOME="$home" HERMES_HOME= XDG_CONFIG_HOME= bash "$@" 2>&1; }

# ── Install ──────────────────────────────────────────────────────────────────

out="$(run "$inst" --source "$root" --tool all --obsidian "$vault")"; rc=$?
if [ "$rc" -eq 0 ]; then pass "install exits 0"; else bad "install exited $rc: $out"; fi

want_skills="$(find "$root/skills" -mindepth 1 -maxdepth 1 -type d | wc -l)"
for tool in claude codex hermes; do
  case "$tool" in
    claude) skills="$home/.claude/skills" ;;
    codex)  skills="$home/.codex/skills" ;;
    hermes) skills="$home/.hermes/skills" ;;
  esac
  got="$(find "$skills" -mindepth 1 -maxdepth 1 -type d -name 'medha-*' | wc -l)"
  if [ "$got" -eq "$want_skills" ]; then
    pass "$tool skills installed ($got)"
  else
    bad "$tool skills: expected $want_skills, found $got"
  fi
done

# The plugin is a manifest and the skills; no Python file is installed for any harness.
py="$(find "$home" -name '*.py' | wc -l)"
if [ "$py" -eq 0 ]; then pass "no Python file installed"; else bad "$py Python file(s) installed"; fi

# Runtime scripts only: scripts/check-pr-body.sh is CI tooling and is not installed.
want_scripts="$(find "$root/scripts" -maxdepth 1 -name 'medha-*.sh' | wc -l)"
got="$(find "$cfg/scripts" -maxdepth 1 -name '*.sh' | wc -l)"
if [ "$got" -eq "$want_scripts" ]; then pass "scripts installed ($got)"; else bad "scripts: expected $want_scripts, found $got"; fi

if [ ! -e "$cfg/scripts/check-pr-body.sh" ]; then pass "repository tooling is not installed"; else bad "check-pr-body.sh was installed: --uninstall would leave it behind"; fi
if [ -x "$cfg/scripts/medha-lint.sh" ]; then pass "scripts are executable"; else bad "medha-lint.sh is not executable"; fi

want_tpl="$(find "$root/templates" -maxdepth 1 -name '*.md' | wc -l)"
got="$(find "$cfg/templates" -maxdepth 1 -name '*.md' | wc -l)"
if [ "$got" -eq "$want_tpl" ]; then pass "templates installed ($got)"; else bad "templates: expected $want_tpl, found $got"; fi

for f in manifest.json main.js styles.css; do
  if [ -f "$vault/.obsidian/plugins/medha/$f" ]; then pass "plugin file $f in the vault"; else bad "plugin file $f missing"; fi
done

# ── The installed board works on a real project ───────────────────────────────

cp "$root/tests/fixtures/plugin/project.md" "$vault/medha/atlas/project.md"
printf 'vault: %s\n' "$vault" > "$cfg/config.md"

out="$(run "$cfg/scripts/medha-lint.sh" "$vault/medha/atlas/project.md")"; rc=$?
if [ "$rc" -eq 0 ] && [ -z "$out" ]; then pass "installed lint accepts the project"; else bad "installed lint: rc=$rc out=$out"; fi

out="$(run "$cfg/scripts/medha-status.sh" --no-color)"; rc=$?
if [ "$rc" -eq 0 ] && printf '%s' "$out" | grep -q 'atlas'; then
  pass "installed status reads the vault"
else
  bad "installed status: rc=$rc out=$out"
fi

# ── Idempotence ──────────────────────────────────────────────────────────────

before="$(find "$home" "$vault" -type f | sort | md5sum)"
out="$(run "$inst" --source "$root" --tool all --obsidian "$vault")"; rc=$?
after="$(find "$home" "$vault" -type f | sort | md5sum)"
if [ "$rc" -eq 0 ] && [ "$before" = "$after" ]; then
  pass "second install changes no file"
else
  bad "second install changed the tree or failed (rc=$rc)"
fi

# ── Dry run changes nothing ──────────────────────────────────────────────────

before="$after"
out="$(run "$inst" --uninstall --tool all --dry-run)"; rc=$?
after="$(find "$home" "$vault" -type f | sort | md5sum)"
if [ "$rc" -eq 0 ] && [ "$before" = "$after" ]; then
  pass "--uninstall --dry-run changes nothing"
else
  bad "dry-run uninstall changed the tree or failed (rc=$rc)"
fi

# ── Uninstall ────────────────────────────────────────────────────────────────

out="$(run "$inst" --uninstall --tool all)"; rc=$?
if [ "$rc" -eq 0 ]; then pass "uninstall exits 0"; else bad "uninstall exited $rc: $out"; fi

left="$(find "$home/.claude/skills" "$home/.codex/skills" "$home/.hermes/skills" -mindepth 1 -maxdepth 1 -name 'medha-*' 2>/dev/null | wc -l)"
if [ "$left" -eq 0 ]; then pass "no medha skill left behind"; else bad "$left medha skill(s) survived the uninstall"; fi

left="$(find "$cfg/scripts" -maxdepth 1 -name '*.sh' 2>/dev/null | wc -l)"
if [ "$left" -eq 0 ]; then pass "no medha script left behind"; else bad "$left script(s) survived the uninstall"; fi

if [ -f "$cfg/config.md" ]; then pass "config.md is kept"; else bad "config.md was deleted"; fi
if [ -f "$vault/medha/atlas/project.md" ]; then pass "the vault is untouched"; else bad "the vault lost the project"; fi
if [ -f "$vault/.obsidian/plugins/medha/main.js" ]; then pass "the plugin is left for the user to remove"; else bad "uninstall deleted the plugin"; fi

# ── Foreign skills are never touched ─────────────────────────────────────────

mkdir -p "$home/.claude/skills/someone-else"
echo "mine" > "$home/.claude/skills/someone-else/SKILL.md"
run "$inst" --source "$root" --tool claude >/dev/null
run "$inst" --uninstall --tool claude >/dev/null
if [ -f "$home/.claude/skills/someone-else/SKILL.md" ]; then
  pass "a foreign skill survives install and uninstall"
else
  bad "a foreign skill was removed"
fi

if [ "$fail" -eq 0 ]; then echo "install e2e passed"; else echo "$fail install e2e check(s) failed"; exit 1; fi
