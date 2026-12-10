#!/usr/bin/env bash
# The baseline: the acceptance command is recorded before the work starts, so a pass can be
# told apart from a command that was already green. Throwaway vault and repositories only.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/scripts}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

export XDG_CONFIG_HOME="$tmp/config"
export XDG_STATE_HOME="$tmp/state"
export NO_COLOR=1
export MDN_NOW="2026-12-08 11:20"
mkdir -p "$XDG_CONFIG_HOME/medha" "$tmp/vault/medha"
printf -- '---\nvault: %s\ndelivery:\n---\n' "$tmp/vault" > "$XDG_CONFIG_HOME/medha/config.md"

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

start() { bash "$MEDHA_SCRIPTS/medha-start.sh" "$@"; }
review() { bash "$MEDHA_SCRIPTS/medha-review.sh" "$@"; }
verify() { bash "$MEDHA_SCRIPTS/medha-verify.sh" "$@"; }
lint() { bash "$MEDHA_SCRIPTS/medha-lint.sh" "$@"; }

# board <project> [command]: a project with one backlog task `one`, and a verify.md
# when a command is given.
board() {
  local dir="$tmp/vault/medha/$1"
  mkdir -p "$dir/notes"
  cat > "$dir/project.md" <<EOF
---
title: $1
project: $1
status: active
---

- [ ] #task owner::agent status::backlog priority::high type::feature slug::one
  **Title:** one
EOF
  [ -z "${2:-}" ] || printf 'written-by: me\ncommand: %s\n' "$2" > "$dir/verify.md"
  note="$dir/project.md"
}
baselines() { grep -c '^  \*\*Baseline:\*\*' "$note"; }
has_line() { grep -qxF "  $1" "$note"; }
shows() { grep -F 'Baseline' "$note" || echo none; }

# 1. A command that fails is a red baseline, and start still succeeds.
board red false
out="$(start "$note" one 2>&1)"; rc=$?
[ "$rc" = 0 ] && has_line '**Baseline:** red · exit 1 · no-git · 2026-12-08 11:20 · `false`' \
  && ok "a failing command writes red · exit 1 and start exits 0" || bad "red (rc=$rc): $(shows) $out"

# 2. The same project with a passing command is a green baseline.
board green true
start "$note" one >/dev/null 2>&1; rc=$?
[ "$rc" = 0 ] && has_line '**Baseline:** green · exit 0 · no-git · 2026-12-08 11:20 · `true`' \
  && ok "a passing command writes green · exit 0" || bad "green (rc=$rc): $(shows)"
lint "$note" >/dev/null 2>&1 && ok "a board with a baseline lints" || bad "the baseline broke the lint: $(lint "$note")"

# 3. A missing verify.md is recorded, not an error.
board nofile
start "$note" one >/dev/null 2>&1; rc=$?
[ "$rc" = 0 ] && has_line '**Baseline:** skipped · no verify.md · 2026-12-08 11:20' \
  && ok "no verify.md writes skipped and exits 0" || bad "no verify.md (rc=$rc): $(shows)"
board nocommand
printf 'written-by: me\n# command: nothing yet\n' > "$tmp/vault/medha/nocommand/verify.md"
start "$note" one >/dev/null 2>&1; rc=$?
[ "$rc" = 0 ] && has_line '**Baseline:** skipped · no command in verify.md · 2026-12-08 11:20' \
  && ok "a verify.md with no command is skipped too" || bad "no command (rc=$rc): $(shows)"

# 4. A waiver does not run the command and echoes its reason.
board waived "touch $tmp/ran"
out="$(start "$note" one --no-baseline "docs only" 2>/dev/null)"; rc=$?
[ "$rc" = 0 ] && has_line '**Baseline:** waived · docs only · 2026-12-08 11:20' && [ ! -e "$tmp/ran" ] \
  && ok "--no-baseline writes waived and runs nothing" || bad "waived (rc=$rc): $(shows)"
printf '%s\n' "$out" | grep -q 'docs only' && ok "the waiver reason is echoed" || bad "reason not echoed: $out"
out="$(start "$note" one --no-baseline "  " 2>&1)"; rc=$?
[ "$rc" = 2 ] && ok "an empty waiver reason is refused" || bad "empty reason (rc=$rc): $out"
board tagged
start "$note" one --no-baseline='only <name> docs' >/dev/null 2>&1
lint "$note" >/dev/null 2>&1 && has_line '**Baseline:** waived · only `<name>` docs · 2026-12-08 11:20' \
  && ok "a tag-like reason is wrapped in backticks" || bad "unsafe reason: $(shows)"

# A command that outlives the cap is skipped. The cap is 300s; tests shorten it.
board slow "sleep 5"
MEDHA_BASELINE_TIMEOUT=1 start "$note" one >/dev/null 2>&1; rc=$?
[ "$rc" = 0 ] && has_line '**Baseline:** skipped · command exceeded 1s · 2026-12-08 11:20' \
  && ok "a command over the cap is skipped" || bad "timeout (rc=$rc): $(shows)"

# The command runs outside the vault lock: a command that writes the vault is not blocked.
board unlocked "bash $MEDHA_SCRIPTS/medha-lock.sh run $tmp/vault/medha/unlocked -- true"
MEDHA_LOCK_TIMEOUT=2 start "$note" one >/dev/null 2>&1
grep -q '^  \*\*Baseline:\*\* green' "$note" \
  && ok "the vault is not locked while the baseline runs" || bad "the lock was held: $(shows)"

# 5. No baseline, no review, even with a passing receipt.
board gate
cat > "$note" <<'EOF'
---
title: gate
project: gate
status: active
---

- [ ] #task owner::agent status::in-progress priority::high type::feature slug::one
  **Title:** one
  **Run:** started 2026-12-08 10:00 · outcome passed
  **Trace:** commit abc1234
EOF
cp "$note" "$tmp/before.md"
out="$(review --review gate one 2>&1)"; rc=$?
[ "$rc" = 5 ] && printf '%s\n' "$out" | grep -qxF 'checks-fail-first: one has no baseline' \
  && cmp -s "$note" "$tmp/before.md" \
  && ok "review without a baseline exits 5 and moves nothing" || bad "no baseline (rc=$rc): $out"

# 6. A waiver closes the requirement, and the digest says why.
start "$note" one --resume --no-baseline "docs only" >/dev/null 2>&1
out="$(review --review gate one 2>&1)"; rc=$?
[ "$rc" = 0 ] && grep -q 'status::review .*slug::one' "$note" \
  && ok "after a waived baseline the same move succeeds" || bad "waived review (rc=$rc): $out"
out="$(review --digest gate 2>&1)"
printf '%s\n' "$out" | grep -q 'one .*waived: docs only' \
  && ok "the digest shows the waiver reason" || bad "digest: $out"

# 7. One baseline per task: a second start adds none, and a restart replaces it.
board twice false
start "$note" one >/dev/null 2>&1
start "$note" one --resume >/dev/null 2>&1
[ "$(baselines)" = 1 ] && ok "two starts leave one baseline" || bad "$(baselines) baselines: $(shows)"
printf 'written-by: me\ncommand: true\n' > "$tmp/vault/medha/twice/verify.md"
sed -i.bak 's/status::in-progress/status::backlog/' "$note"
start "$note" one >/dev/null 2>&1
[ "$(baselines)" = 1 ] && grep -q '^  \*\*Baseline:\*\* green' "$note" \
  && ok "a new start replaces the older baseline" || bad "not replaced: $(shows)"

# A resume is not a transition: the work has already begun, so nothing is measured.
board resume false
sed -i.bak 's/status::backlog/status::in-progress/' "$note"
start "$note" one --resume >/dev/null 2>&1
[ "$(baselines)" = 0 ] && ok "a resume writes no baseline" || bad "resume wrote one: $(shows)"

# A red baseline needs a pass given on another commit than the one that was red.
repo="$tmp/repo"
git init -q "$repo"
commit() { git -C "$repo" add -A && git -C "$repo" -c user.name=t -c user.email=t@t -c commit.gpgsign=false -c core.hooksPath=/dev/null commit -qm "$1"; }
echo base > "$repo/file"
commit base
base_sha="$(git -C "$repo" rev-parse --short HEAD)"
board work 'test -f done'
sed -i.bak "s|^project: work$|project: work\nrepo: $repo|" "$note"
start "$note" one >/dev/null 2>&1
has_line "**Baseline:** red · exit 1 · $base_sha · 2026-12-08 11:20 · \`test -f done\`" \
  && ok "the baseline names the head of the repo" || bad "sha: $(shows)"
touch "$repo/done"
verify "$note" one >/dev/null 2>&1
out="$(review --review work one 2>&1)"; rc=$?
[ "$rc" = 6 ] && printf '%s\n' "$out" | grep -q 'checks-fail-first: one' \
  && ok "a pass on the baseline commit does not satisfy a red baseline" || bad "same sha (rc=$rc): $out"
printf '%s\n' "$out" | grep -qF "scripts/medha-verify.sh $note one" \
  && ok "the refusal names a verify command that can be run" || bad "hint: $out"
commit work
verify "$note" one >/dev/null 2>&1
out="$(review --review work one 2>&1)"; rc=$?
[ "$rc" = 0 ] && ok "a pass on a new commit reaches review" || bad "new sha (rc=$rc): $out"

# Lint: review without a baseline is an error, done without one only a warning.
board linted
cat > "$note" <<'EOF'
---
title: linted
project: linted
status: active
---

- [ ] #task owner::agent status::review priority::high type::feature slug::in-review
  **Title:** in review
  **Trace:** commit abc1234
EOF
out="$(lint "$note" 2>&1)"; rc=$?
[ "$rc" = 1 ] && printf '%s\n' "$out" | grep -q 'status review requires \*\*Baseline:\*\*' \
  && ok "lint fails a review without a baseline" || bad "lint review (rc=$rc): $out"
sed -i.bak 's/^- \[ \] \(.*\)status::review/- [x] \1status::done/' "$note"
out="$(lint "$note" 2>&1)"; rc=$?
[ "$rc" = 0 ] && printf '%s\n' "$out" | grep -q 'warning: status done has no \*\*Baseline:\*\*' \
  && ok "lint only warns about a done task without one" || bad "lint done (rc=$rc): $out"

# The demo vault of the README is a board written under the rule.
for demo in "$root"/examples/demo/medha/*/project.md; do
  out="$(lint "$demo" 2>&1)"; rc=$?
  [ "$rc" = 0 ] && ! printf '%s\n' "$out" | grep -q 'Baseline' \
    && ok "demo $(basename "$(dirname "$demo")") lints with baselines" || bad "demo (rc=$rc): $out"
done

# The Python surfaces read the line as its own field, not as more of the one above it.
printf '  **Run:** started\n  **Baseline:** green · exit 0 · abc1234\n  **Trace:** t\n' > "$tmp/block"
for copy in src/medha; do
  python3 - "$root/$copy" "$tmp/block" <<'PY' \
    && ok "$copy/board.py keeps **Baseline:** apart" || bad "$copy/board.py folded the baseline into Run"
import sys
sys.dont_write_bytecode = True
sys.path.insert(0, sys.argv[1])
import board
fields = board._block_fields(open(sys.argv[2], encoding="utf-8").read().splitlines())
sys.exit(0 if fields["run"] == "started" and fields["trace"] == "t" else 1)
PY
done

if [ "$fails" -gt 0 ]; then echo "$fails check(s) failed"; exit 1; fi
echo "baseline-test.sh passes"
