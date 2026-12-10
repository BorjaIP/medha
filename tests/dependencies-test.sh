#!/usr/bin/env bash
# Dependencies: a task starts only when its blockers are settled, and a blocked_by that names
# nothing or points in a circle is a lint error rather than a silent pass.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/scripts}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

export XDG_CONFIG_HOME="$tmp/config"
export XDG_STATE_HOME="$tmp/state"
mkdir -p "$XDG_CONFIG_HOME/medha" "$tmp/vault/medha/atlas/notes"
cp "$root/tests/fixtures/plugin/project.md" "$tmp/vault/medha/atlas/project.md"
printf -- '---\nvault: %s\ndelivery:\n---\n' "$tmp/vault" > "$XDG_CONFIG_HOME/medha/config.md"

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

note="$tmp/vault/medha/atlas/project.md"

# A chain: base -> mid -> top, all agent owned and in backlog.
cat >> "$note" <<'EOF'

- [ ] #task owner::agent status::backlog priority::high type::feature slug::dep-base
  **Title:** the base
- [ ] #task owner::agent status::backlog priority::high type::feature slug::dep-mid blocked_by::dep-base
  **Title:** the middle
- [ ] #task owner::agent status::backlog priority::low type::feature slug::dep-top blocked_by::dep-mid
  **Title:** the top
EOF

python3 - "$root/src/medha" "$tmp/vault" <<'PY'
import os, sys
sys.path.insert(0, sys.argv[1])
import board
vault = sys.argv[2]
fails = 0
def ok(m): print("ok   " + m)
def bad(m):
    global fails; fails += 1; print("FAIL " + m)

ready = [t["slug"] for t in board.ready_tasks(project="atlas", vault=vault)]
if "dep-base" in ready and "dep-mid" not in ready and "dep-top" not in ready:
    ok("only the root of the chain is ready")
else:
    bad("ready set is wrong: %s" % ready)

try:
    board.start_task(project="atlas", slug="dep-mid", vault=vault)
    bad("a blocked task started")
except board.MedhaError as err:
    ok("a blocked task cannot start") if "dep-base" in str(err) else bad("refusal does not name the blocker")

# A reviewer's pass on the base settles the edge, so the middle may start.
text = open(os.path.join(vault, "medha", "atlas", "project.md"), encoding="utf-8").read()
text = text.replace("status::backlog priority::high type::feature slug::dep-base",
                    "status::review priority::high type::feature slug::dep-base")
text = text.replace("**Title:** the base",
                    "**Title:** the base\n  **Run:** started 2026-12-05 22:00 · ended 2026-12-05 22:10 · outcome passed")
open(os.path.join(vault, "medha", "atlas", "project.md"), "w", encoding="utf-8").write(text)

ready = [t["slug"] for t in board.ready_tasks(project="atlas", vault=vault)]
ok("a reviewed blocker with a passing receipt unblocks the middle") if "dep-mid" in ready else bad("still blocked: %s" % ready)

# A blocker in review without the receipt is not settled.
text = open(os.path.join(vault, "medha", "atlas", "project.md"), encoding="utf-8").read()
text = text.replace(" · outcome passed", "")
open(os.path.join(vault, "medha", "atlas", "project.md"), "w", encoding="utf-8").write(text)
ready = [t["slug"] for t in board.ready_tasks(project="atlas", vault=vault)]
ok("a review without a receipt does not count as settled") if "dep-mid" not in ready else bad("advanced without a receipt")

# A blocker that is a fact about the world, not a task: never ready, never a lint error,
# and named in `status` so a high-priority task does not look abandoned.
text = open(os.path.join(vault, "medha", "atlas", "project.md"), encoding="utf-8").read()
text += "\n- [ ] #task owner::agent status::backlog priority::high type::feature slug::needs-credential blocked_by::external:pypi-trusted-publisher\n  **Title:** needs the owner\n"
open(os.path.join(vault, "medha", "atlas", "project.md"), "w", encoding="utf-8").write(text)

ready = [t["slug"] for t in board.ready_tasks(project="atlas", vault=vault)]
ok("an external blocker keeps the task out of ready") if "needs-credential" not in ready else bad("an external blocker was ignored")

report = board.status_report(vault)
waiting = {(w["project"], w["slug"]): w["blockers"] for w in report.get("waiting_on_world", [])}
if waiting.get(("atlas", "needs-credential")) == ["pypi-trusted-publisher"]:
    ok("status names the world blocker")
else:
    bad("status did not report the world blocker: %s" % waiting)

try:
    board.start_task(project="atlas", slug="needs-credential", vault=vault)
    bad("a task waiting on the world started")
except board.MedhaError:
    ok("a task waiting on the world cannot start")

sys.exit(1 if fails else 0)
PY
[ $? -eq 0 ] || fails=$((fails + 1))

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
