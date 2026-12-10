#!/usr/bin/env bash
# The preflight is fail-closed: an unattended round starts only on an environment that can
# produce a result somebody can attribute.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/tests/shims}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

printf '#!/usr/bin/env bash\nexit 0\n' > "$tmp/green.sh"
printf '#!/usr/bin/env bash\nexit 1\n' > "$tmp/red.sh"

# setup <case>: a fresh repository, vault, config and log for one case.
setup() {
  local d="$tmp/$1"
  repo="$d/atlas"
  note="$d/vault/medha/atlas/project.md"
  mkdir -p "$repo" "$d/vault/medha/atlas" "$d/config/medha"
  git -C "$repo" init -q
  echo one > "$repo/file"
  git -C "$repo" add file
  git -C "$repo" -c user.name=t -c user.email=t@example.invalid -c core.hooksPath=/dev/null \
    -c commit.gpgsign=false commit -qm init
  printf -- '---\nvault: %s\n---\n' "$d/vault" > "$d/config/medha/config.md"
  printf -- '---\nproject: atlas\nstatus: active\nrepo: %s\n---\n\nhost::%s\n' \
    "$repo" "this-machine" > "$note"
  export XDG_CONFIG_HOME="$d/config" XDG_STATE_HOME="$d/state" MEDHA_VAULT="$d/vault"
  export MEDHA_REPO="$repo" MEDHA_HOST="this-machine" MEDHA_PREFLIGHT_LOG="$d/log/preflight.log"
  export MEDHA_BASELINE="bash $tmp/green.sh"
  unset MEDHA_LOCK_DIR MEDHA_LOCK_HELD MEDHA_LOCK_CHILD MEDHA_LOCK_PID MEDHA_LOCK_DATA
}

run() { out="$(bash "$MEDHA_SCRIPTS/medha-preflight.sh" 2>&1)"; rc=$?; }

setup dirty
echo two > "$repo/untracked"
run
[ "$rc" = 8 ] && printf '%s\n' "$out" | grep -q '^fail tree clean: ' \
  && grep -q 'fail tree clean: .*untracked' "$MEDHA_PREFLIGHT_LOG" \
  && ok "a dirty tree is refused (rc=8) and the reason is logged" \
  || bad "dirty tree (rc=$rc): $out"

setup red
export MEDHA_BASELINE="bash $tmp/red.sh"
run
[ "$rc" = 8 ] && printf '%s\n' "$out" | grep -q '^fail baseline green: ' \
  && ! printf '%s\n' "$out" | grep -q 'config readable' \
  && ok "a red baseline is refused (rc=8) and nothing runs after it" \
  || bad "red baseline (rc=$rc): $out"

# The field counts however the note writes it: a bare line, a list item or an indented one.
n=0
for form in 'host::other-machine' '- host:: other-machine' '  host:: other-machine'; do
  n=$((n + 1))
  setup "host$n"
  sed -i.bak "s/^host::.*/$form/" "$note" && rm -f "$note.bak"
  run
  [ "$rc" = 8 ] && printf '%s\n' "$out" | grep -q '^fail host matches: .*other-machine' \
    && ok "a wrong host is refused (rc=8): '$form'" || bad "wrong host '$form' (rc=$rc): $out"
done

setup clean
run
missing=""
for check in "tree clean" "baseline green" "config readable" "lock free" "host matches" "KPI command"; do
  printf '%s\n' "$out" | grep -qx "ok $check" || missing="$missing [$check]"
done
[ "$rc" = 0 ] && [ -z "$missing" ] && grep -q ' pass' "$MEDHA_PREFLIGHT_LOG" \
  && ok "a clean environment passes every check (rc=0)" \
  || bad "clean environment (rc=$rc, missing:$missing): $out"

# The KPI is one command declared in the frontmatter: `--direction` and the body's `blind::`
# are fields, not arguments. `sh -c 'exit $#'` is 0 with no argument and the argument count otherwise.
setup kpi
printf -- '---\nproject: atlas\nkpi: "sh -c '\''exit $#'\'' --direction up"\n---\n\n# Loop\n\n- blind:: the suite cannot see a bug it never covered\n' \
  > "$(dirname "$note")/loop.md"
run
[ "$rc" = 0 ] && printf '%s\n' "$out" | grep -qx 'ok KPI command' \
  && ok "the frontmatter KPI runs the command, not the blind:: sentence" \
  || bad "frontmatter KPI (rc=$rc): $out"

if [ "$fails" -eq 0 ]; then echo "preflight: all passed"; else echo "preflight: $fails failed"; exit 1; fi
