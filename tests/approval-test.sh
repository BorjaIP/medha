#!/usr/bin/env bash
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
MEDHA_BIN="${MEDHA_BIN:-$root/target/release/medha}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

if ! command -v script >/dev/null 2>&1 || ! script -qec true /dev/null >/dev/null 2>&1; then
  echo "skip approval-test: no script(1) with -c to give medha a terminal"
  exit 0
fi

export XDG_CONFIG_HOME="$tmp/config"
mkdir -p "$XDG_CONFIG_HOME/medha" "$tmp/vault/medha/atlas"
printf -- '---\nvault: %s\n---\n' "$tmp/vault" > "$XDG_CONFIG_HOME/medha/config.md"
printf -- '---\nproject: atlas\nstatus: active\n---\n# atlas\n\n## Tasks\n\n' > "$tmp/vault/medha/atlas/project.md"
verify="$tmp/vault/medha/atlas/verify.md"

approve() {
  printf '%s\n' "$1" | SHELL=/bin/sh script -qec "env XDG_CONFIG_HOME='$XDG_CONFIG_HOME' '$MEDHA_BIN' --now '2026-12-09 10:00' acceptance atlas --approve ${2:-}" /dev/null
}

printf 'command: true\n' > "$verify"
out="$(approve n)"
grep -q 'approved-sha256' "$verify" && bad "an answer other than y approved: $out" || ok "n approves nothing"

out="$(approve y)"
want="$(printf 'true\nperson' | sha256sum | cut -d' ' -f1)"
{ grep -qx "approved-sha256: $want" "$verify" \
  && grep -qx 'approved-by: me · 2026-12-09 10:00 · tty' "$verify" \
  && grep -qx 'source: person' "$verify"; } \
  && ok "y at a terminal writes the approval and the hash of command and source" \
  || bad "y did not approve: $out / $(cat "$verify")"

out="$(approve y "--command 'echo hi'")"
want="$(printf 'echo hi\nperson' | sha256sum | cut -d' ' -f1)"
{ grep -qx 'command: echo hi' "$verify" && grep -qx "approved-sha256: $want" "$verify"; } \
  && ok "--command replaces the command and approves it in one gesture" \
  || bad "--command: $out / $(cat "$verify")"

echo "$fails failed"
[ "$fails" = 0 ]
