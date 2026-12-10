#!/usr/bin/env bash
# blind-spot-test.sh - a KPI must say what it makes invisible.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/tests/shims}"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
export XDG_CONFIG_HOME="$tmp/config" MEDHA_VAULT="$tmp/vault" MEDHA_HOST="$(hostname -s 2>/dev/null || echo test)"
mkdir -p "$XDG_CONFIG_HOME/medha" "$MEDHA_VAULT/medha/atlas"
printf 'vault: %s\n' "$MEDHA_VAULT" > "$XDG_CONFIG_HOME/medha/config.md"
note="$MEDHA_VAULT/medha/atlas/project.md"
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
ok()  { printf 'ok   %s\n' "$1"; }
bad() { printf 'FAIL %s\n' "$1"; fails=$((fails + 1)); }
lint() { bash "$MEDHA_SCRIPTS/medha-lint.sh" "$note" 2>&1; }

# 1. A KPI with no blind:: is an error that names the command.
cat > "$MEDHA_VAULT/medha/atlas/loop.md" <<'EOF'
---
project: atlas
kpi: "bash tests/run.sh --direction up"
---

# Loop
EOF
out="$(lint)"; rc=$?
[ "$rc" != 0 ] && printf '%s' "$out" | grep -q "has no blind::" \
  && ok "a KPI with no blind:: is an error (rc=$rc)" || bad "missing blind:: was accepted (rc=$rc): $out"
printf '%s' "$out" | grep -q "bash tests/run.sh" \
  && ok "the error names the command" || bad "the error did not name the command: $out"

# 2. A placeholder blind spot is the same error.
cat > "$MEDHA_VAULT/medha/atlas/loop.md" <<'EOF'
---
project: atlas
kpi: "bash tests/run.sh --direction up"
---

# Loop

- blind:: none
EOF
out="$(lint)"; rc=$?
[ "$rc" != 0 ] && printf '%s' "$out" | grep -q "placeholder is not a blind spot" \
  && ok "a placeholder blind:: is an error too" || bad "a three-word blind:: passed (rc=$rc): $out"

# 3. A full declaration passes, and a project with no loop.md is not affected.
cat > "$MEDHA_VAULT/medha/atlas/loop.md" <<'EOF'
---
project: atlas
kpi: "bash tests/run.sh --direction up"
---

# Loop

- blind:: it cannot see a bug the suite never covered
EOF
out="$(lint)"; rc=$?
[ "$rc" = 0 ] && ok "a full declaration passes lint" || bad "a valid declaration failed lint (rc=$rc): $out"
rm -f "$MEDHA_VAULT/medha/atlas/loop.md"
out="$(lint)"; rc=$?
[ "$rc" = 0 ] && ok "no loop.md is not a problem" || bad "a missing loop.md failed lint (rc=$rc): $out"

# 4. A loop.md that declares no KPI is named: the frontmatter is the one place it can live.
cat > "$MEDHA_VAULT/medha/atlas/loop.md" <<'EOF'
---
project: atlas
---

# Loop

- blind:: it cannot see a bug the suite never covered
EOF
out="$(lint)"; rc=$?
[ "$rc" != 0 ] && printf '%s' "$out" | grep -q "no kpi: in the frontmatter" \
  && ok "a loop.md without a KPI is an error" || bad "a missing KPI was accepted (rc=$rc): $out"

# 5. The weekly view prints the blind spot beside the value the last round recorded, and says
# unknown when no round recorded one.
cat > "$MEDHA_VAULT/medha/atlas/loop.md" <<'EOF'
---
project: atlas
kpi: "bash tests/run.sh --direction up"
---

# Loop

- blind:: it cannot see a bug the suite never covered
EOF
mkdir -p "$MEDHA_VAULT/medha/atlas/.medha"
out="$(bash "$MEDHA_SCRIPTS/medha-review.sh" --weekly 2>&1)"; rc=$?
[ "$rc" = 0 ] && printf '%s' "$out" | grep -q "kpi bash tests/run.sh: unknown · blind: it cannot see a bug the suite never covered" \
  && ok "a KPI with no recorded value still prints its blind spot" || bad "the blind spot line is missing (rc=$rc): $out"

cat > "$MEDHA_VAULT/medha/atlas/.medha/loop-log.md" <<'EOF'
**Round:** 1 · started 2026-12-08 09:00 · kpi 0.4
**Round-end:** 1 · ended 2026-12-08 10:00 · kpi 0.62 · delta +0.22
EOF
out="$(bash "$MEDHA_SCRIPTS/medha-review.sh" --weekly 2>&1)"; rc=$?
[ "$rc" = 0 ] && printf '%s' "$out" | grep -q "kpi bash tests/run.sh: 0.62 · blind: it cannot see a bug the suite never covered" \
  && ok "the value the last round recorded sits beside its blind spot" || bad "the recorded value is missing: $out"

if [ "$fails" -gt 0 ]; then printf '\n%d test(s) failed\n' "$fails"; exit 1; fi
echo "blind-spot-test.sh passes"
