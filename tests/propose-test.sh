#!/usr/bin/env bash
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
MEDHA_BIN="${MEDHA_BIN:-$root/target/release/medha}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

export XDG_CONFIG_HOME="$tmp/config"
mkdir -p "$XDG_CONFIG_HOME/medha" "$tmp/vault/medha/atlas/.github/workflows"
printf -- '---\nvault: %s\n---\n' "$tmp/vault" > "$XDG_CONFIG_HOME/medha/config.md"
cat > "$tmp/vault/medha/atlas/project.md" <<EOF
---
title: atlas
---

# atlas

- [ ] #task owner::agent status::review priority::high type::feature slug::probe
  **Title:** probe it
EOF

dir="$tmp/vault/medha/atlas"
verify="$dir/verify.md"
run() { env MDN_NOW='2026-12-09 10:00' "$MEDHA_BIN" "$@"; }

cat > "$dir/.github/workflows/ci.yml" <<'EOF'
name: ci
on: push
jobs:
  lint:
    steps:
      - uses: actions/checkout@v4
      - name: Format
        run: cargo fmt --all --check
  suite:
    steps:
      - run: rustup toolchain install stable
      - run: npm ci
      - run: bash tests/run.sh
      - run: |
          cargo test
          cargo doc
EOF

out="$(run acceptance atlas --propose 2>&1)"; rc=$?
if [ "$rc" = 0 ]; then
  ok "a CI workflow is proposed"
else
  bad "expected 0 from --propose, got $rc: $out"
fi
for line in \
  'proposed-by: agent · 2026-12-09 10:00' \
  '- id: format · kind: command · run: cargo fmt --all --check' \
  '- id: suite-1 · kind: command · run: bash tests/run.sh' \
  '- id: suite-2 · kind: command · run: cargo test && cargo doc'; do
  grep -Fqx -- "$line" "$verify" && ok "the section holds: $line" || bad "missing: $line in $(cat "$verify")"
done
{ ! grep -q '^command:' "$verify" && ! grep -q 'rustup' "$verify" && ! grep -q 'npm ci' "$verify"; } \
  && ok "no command line and no setup step is proposed" \
  || bad "a command or a setup step reached verify.md: $(cat "$verify")"

out="$(run acceptance probe --project atlas 2>&1)"; rc=$?
if [ "$rc" = 0 ] \
  && printf '%s\n' "$out" | grep -q '3 proposed check(s)' \
  && printf '%s\n' "$out" | grep -Fq -- '- id: suite-2 · kind: command · run: cargo test && cargo doc'; then
  ok "the listing prints one line per check"
else
  bad "the listing missed the checks: $out"
fi

out="$(run acceptance probe --project atlas --json 2>&1)"
if printf '%s\n' "$out" | grep -q '"checks"' && printf '%s\n' "$out" | grep -q '"id": "format"'; then
  ok "--json carries the checks"
else
  bad "the json form missed the checks: $out"
fi

rm -rf "$dir/.github"
printf '[package]\nname = "x"\n' > "$dir/Cargo.toml"
out="$(run acceptance atlas --propose 2>&1)"; rc=$?
if [ "$rc" = 0 ] \
  && grep -Fqx -- '- id: clippy · kind: command · run: cargo clippy --all-targets -- -D warnings' "$verify" \
  && [ "$(grep -c '^## Checks$' "$verify")" = 1 ] \
  && ! grep -q 'suite-1' "$verify"; then
  ok "without CI the manifests are proposed and the old section is replaced"
else
  bad "the manifest fallback failed: $out / $(cat "$verify")"
fi

mkdir -p "$tmp/vault/medha/bare"
printf -- '---\ntitle: bare\n---\n\n# bare\n' > "$tmp/vault/medha/bare/project.md"
printf 'services: {}\n' > "$tmp/vault/medha/bare/docker-compose.yml"
out="$(run acceptance bare --propose 2>&1)"; rc=$?
if [ "$rc" = 2 ] && printf '%s\n' "$out" | grep -q 'docker-compose.yml'; then
  ok "a compose file alone is reported and proposes nothing"
else
  bad "expected 2 naming docker-compose.yml, got $rc: $out"
fi

echo "$fails failed"
[ "$fails" = 0 ]
