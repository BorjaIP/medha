#!/usr/bin/env bash
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
export MEDHA_BIN="${MEDHA_BIN:-$root/target/release/medha}"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/tests/shims}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
export XDG_CONFIG_HOME="$tmp/config" MEDHA_VAULT="$tmp/vault"
mkdir -p "$XDG_CONFIG_HOME/medha" "$MEDHA_VAULT/medha/atlas"
printf 'vault: %s\n' "$MEDHA_VAULT" > "$XDG_CONFIG_HOME/medha/config.md"
note="$MEDHA_VAULT/medha/atlas/project.md"
loop_md="$MEDHA_VAULT/medha/atlas/loop.md"
cat > "$note" <<'EOF'
---
title: Atlas
project: atlas
status: active
repo: /nonexistent/atlas
---

- [ ] #task owner::agent status::backlog priority::high type::feature slug::one
  **Title:** one
EOF
fails=0
ok() { printf 'ok   %s\n' "$1"; }
bad() { printf 'FAIL %s\n' "$1"; fails=$((fails + 1)); }
lint() { bash "$MEDHA_SCRIPTS/medha-lint.sh" "$note" 2>&1; }

cat > "$loop_md" <<'EOF'
---
project: atlas
kpi: "bash tests/run.sh --direction up"
boundary: only src/** changes enforcement: touch
boundary: scripts stay untouched enforcement: lock
boundary: no new dependencies enforcement: wish
---

# Loop

- blind:: it cannot see a bug the suite never covered
EOF
out="$(lint)"; rc=$?
if [ "$rc" = 0 ] && printf '%s' "$out" | grep -q "2 enforced, 1 wish"; then
  ok "lint prints the split for a loop with boundaries"
else
  bad "the split is missing (rc=$rc): $out"
fi

cat > "$loop_md" <<'EOF'
---
project: atlas
kpi: "bash tests/run.sh --direction up"
---

# Loop

- blind:: it cannot see a bug the suite never covered
EOF
out="$(lint)"; rc=$?
if [ "$rc" = 0 ] && ! printf '%s' "$out" | grep -q "enforced,"; then
  ok "lint is silent when loop.md has no boundaries"
else
  bad "a loop without boundaries printed a split (rc=$rc): $out"
fi

cat > "$loop_md" <<'EOF'
---
project: atlas
kpi: "bash tests/run.sh --direction up"
boundary: no audit log enforcement: audit
---

# Loop

- blind:: it cannot see a bug the suite never covered
EOF
out="$(lint)"; rc=$?
if [ "$rc" = 1 ] && printf '%s' "$out" | grep -q ":4: error: boundary enforcement \"audit\""; then
  ok "an unknown enforcement is an error naming its line and the check"
else
  bad "an unknown enforcement was not reported at its line (rc=$rc): $out"
fi

cat > "$loop_md" <<'EOF'
---
project: atlas
kpi: "bash tests/run.sh --direction up"
boundary: no new dependencies
---

# Loop

- blind:: it cannot see a bug the suite never covered
EOF
out="$(lint)"; rc=$?
if [ "$rc" = 1 ] && printf '%s' "$out" | grep -q ":4: error: boundary: expected <text> enforcement: <check|wish>"; then
  ok "an entry without enforcement is an error at its line"
else
  bad "a boundary without enforcement was not reported at its line (rc=$rc): $out"
fi

if [ "$fails" -gt 0 ]; then printf '\n%d check(s) failed\n' "$fails"; exit 1; fi
printf 'loop-boundary-test.sh passes\n'
