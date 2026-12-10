#!/usr/bin/env bash
# The `vault` argument the model can pass must stay inside what the owner allowed.
# A verb driven by an agent must not be able to name any folder on disk and have
# medha/*/project.md notes written there; that is the whole point of the allowlist.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

export XDG_CONFIG_HOME="$tmp/config"
export XDG_STATE_HOME="$tmp/state"
medha="${MEDHA_BIN:-$root/target/release/medha}"

vault_a="$tmp/vault-a"
vault_b="$tmp/vault-b"
outside="$tmp/outside"
mkdir -p "$vault_a/medha/atlas" "$vault_b/medha/beta" "$outside/medha/x"
for pair in "$vault_a/medha/atlas" "$vault_b/medha/beta" "$outside/medha/x"; do
  cp "$root/tests/fixtures/plugin/project.md" "$pair/project.md"
done
mkdir -p "$XDG_CONFIG_HOME/medha"
config="$XDG_CONFIG_HOME/medha/config.md"

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

write_config() { printf '%s\n' "$@" > "$config"; }

# A helper that runs one call and prints OK, or the error message.
probe() { # probe <vault or empty> <call>
  local out args=(list)
  [ "$2" = list ] || args=(add "written through the argument" --project "$PROBE_PROJECT")
  if out="$("$medha" "${args[@]}" ${1:+--vault "$1"} 2>&1)"; then echo "OK $out"; else echo "ERR $out"; fi
}

# ── Only the configured vault ────────────────────────────────────────────────
write_config "---" "vault: $vault_a" "delivery:" "---"
out="$(probe "" list)";               case "$out" in OK*) ok "the configured vault is read without an argument" ;; *) bad "default vault: $out" ;; esac
out="$(probe "$vault_a" list)";       case "$out" in OK*) ok "the configured vault is accepted when named" ;; *) bad "configured vault named: $out" ;; esac
out="$(probe "$vault_b" list)";       case "$out" in ERR*vault\ not\ allowed*) ok "another vault is refused" ;; *) bad "second vault should be refused: $out" ;; esac
out="$(probe "$outside" list)";       case "$out" in ERR*vault\ not\ allowed*) ok "a folder outside the vault is refused" ;; *) bad "outside folder should be refused: $out" ;; esac
out="$(probe "$tmp/nope" list)";      case "$out" in ERR*vault\ not\ found*) ok "a missing path says it is missing" ;; *) bad "missing path: $out" ;; esac

# A write must not land either, not just the read.
PROBE_PROJECT=x
export PROBE_PROJECT
out="$(probe "$outside" write)";      case "$out" in ERR*vault\ not\ allowed*) ok "a write outside the vault is refused" ;; *) bad "write outside: $out" ;; esac
grep -q 'written through the argument' "$outside/medha/x/project.md" && bad "the refused write touched the file" || ok "the refused write left the file alone"
unset PROBE_PROJECT

# ── A symlink must not walk out of the allowlist either ──────────────────────
ln -s "$outside" "$tmp/link-outside"
out="$(probe "$tmp/link-outside" list)"; case "$out" in ERR*vault\ not\ allowed*) ok "a symlink to an outside folder is refused" ;; *) bad "symlink escape: $out" ;; esac
ln -s "$vault_a" "$tmp/link-inside"
out="$(probe "$tmp/link-inside" list)";  case "$out" in OK*) ok "a symlink to the allowed vault is accepted" ;; *) bad "symlink inside: $out" ;; esac

# ── The owner can allow a second vault, one path per line ────────────────────
write_config "---" "vault: $vault_a" "vaults:" "  - $vault_b" "delivery:" "---"
out="$(probe "$vault_b" list)";       case "$out" in OK*) ok "a vault listed under vaults: is accepted" ;; *) bad "listed vault: $out" ;; esac
out="$(probe "$outside" list)";       case "$out" in ERR*vault\ not\ allowed*) ok "a folder that is not listed is still refused" ;; *) bad "unlisted folder: $out" ;; esac

# ── And inline, for a config written by hand ─────────────────────────────────
write_config "---" "vault: $vault_a" "vaults: [$vault_b]" "delivery:" "---"
out="$(probe "$vault_b" list)";       case "$out" in OK*) ok "an inline vaults: list is read" ;; *) bad "inline list: $out" ;; esac

# ── No config at all: nothing may be named ───────────────────────────────────
rm -f "$config"
out="$(probe "$vault_a" list)";       case "$out" in ERR*vault\ not\ allowed*) ok "without a config even the vault is refused" ;; *) bad "no config: $out" ;; esac
out="$(probe "" list)";               case "$out" in ERR*no\ Medha\ config*) ok "without a config the error says how to fix it" ;; *) bad "no config default: $out" ;; esac

echo
if [ "$fails" -ne 0 ]; then
  echo "$fails check(s) failed"
  exit 1
fi
echo "vault-scope-test.sh passed"
