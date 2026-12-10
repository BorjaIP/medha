#!/usr/bin/env bash
# Dependencies: a blocked_by that names nothing or points in a circle is a lint error rather
# than a silent pass.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/tests/shims}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

# Lint: unknown slug, self reference and a cycle are errors; the happy chain is not.
mk() {
  local dir="$tmp/$1"
  mkdir -p "$dir"
  printf -- '---\ntitle: X\nproject: x\nstatus: active\n---\n\n## Tasks\n\n%s\n' "$2" > "$dir/project.md"
  echo "$dir/project.md"
}
p_unknown="$(mk unknown '- [ ] #task owner::agent status::backlog priority::high type::feature slug::a blocked_by::nope
  **Title:** a')"
p_self="$(mk self '- [ ] #task owner::agent status::backlog priority::high type::feature slug::a blocked_by::a
  **Title:** a')"
p_cycle="$(mk cycle '- [ ] #task owner::agent status::backlog priority::high type::feature slug::a blocked_by::b
  **Title:** a
- [ ] #task owner::agent status::backlog priority::high type::feature slug::b blocked_by::a
  **Title:** b')"
p_good="$(mk good '- [ ] #task owner::agent status::backlog priority::high type::feature slug::a blocked_by::b
  **Title:** a
- [ ] #task owner::agent status::backlog priority::high type::feature slug::b
  **Title:** b')"

check_lint() {
  local name="$1" path="$2" want="$3"
  bash "$MEDHA_SCRIPTS/medha-lint.sh" "$path" > "$tmp/$name.out" 2>&1
  local rc=$?
  if [ "$want" = "fail" ] && [ "$rc" -ne 0 ] && grep -q "blocked_by\|dependency cycle" "$tmp/$name.out"; then
    ok "lint rejects $name"
  elif [ "$want" = "pass" ] && [ "$rc" -eq 0 ]; then
    ok "lint accepts $name"
  else
    bad "lint $name (rc=$rc)"
  fi
}
p_world="$(mk world '- [ ] #task owner::agent status::backlog priority::high type::feature slug::a blocked_by::external:contract
  **Title:** a')"
check_lint world "$p_world" pass
check_lint unknown "$p_unknown" fail
check_lint self "$p_self" fail
check_lint cycle "$p_cycle" fail
check_lint good "$p_good" pass

echo
if [ "$fails" -ne 0 ]; then
  echo "$fails check(s) failed"
  exit 1
fi
echo "dependencies-test.sh passed"
