#!/usr/bin/env bash
# The budget runner: a task declares its caps with `budget::`, scripts/medha-exec.sh enforces
# them from outside the model, and a stop is `blocked`, never `review`. The harness here is a
# shell script that sleeps or prints JSONL.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/scripts}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

export XDG_CONFIG_HOME="$tmp/config"
export XDG_STATE_HOME="$tmp/state"
export MEDHA_LOCK_DIR="$tmp/locks"
mkdir -p "$XDG_CONFIG_HOME/medha" "$tmp/vault/medha/atlas"
printf -- '---\nvault: %s\ndelivery:\n---\n' "$tmp/vault" > "$XDG_CONFIG_HOME/medha/config.md"

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

dir="$tmp/vault/medha/atlas"
note="$dir/project.md"
exec_sh="$MEDHA_SCRIPTS/medha-exec.sh"
lint="$MEDHA_SCRIPTS/medha-lint.sh"

# board <budget-field> [extra block lines...]: one in-progress task, `slug::x`, plus a
# neighbour whose slug starts the same way and must never be touched.
board() {
  local field="$1"; shift
  {
    printf -- '---\ntitle: atlas\nproject: atlas\nstatus: active\n---\n\n# atlas\n\n## Tasks\n\n'
    printf -- '- [ ] #task owner::agent status::in-progress priority::high type::feature slug::x-neighbour\n'
    printf '  **Title:** neighbour\n  **Run:** started 2026-12-08 00:00 · ended\n\n'
    printf -- '- [ ] #task owner::agent status::in-progress priority::high type::feature slug::x %s\n' "$field"
    printf '  **Title:** x\n'
    if [ "$#" -gt 0 ]; then printf '  %s\n' "$@"; else printf '  **Run:** started 2026-12-08 00:00 · ended\n'; fi
  } > "$note"
  rm -rf "$dir/.verify" "$tmp"/pid* "$tmp/launched"
}

harness() { cat > "$tmp/harness.sh"; chmod +x "$tmp/harness.sh"; }
run() { bash "$exec_sh" "$note" "$@"; }
status_of() { grep -E "slug::$1( |$)" "$note" | grep -o 'status::[a-z-]*'; }
budget_line() { grep '\*\*Budget:\*\*' "$note"; }
alive() { local f; for f in "$@"; do kill -0 "$(cat "$f" 2>/dev/null)" 2>/dev/null && return 0; done; return 1; }

# ── 1. inside every cap ──────────────────────────────────────────────────────
harness <<'EOF'
#!/usr/bin/env bash
echo '{"type":"assistant","message":{"usage":{"input_tokens":100,"output_tokens":50},"content":[{"type":"tool_use","id":"t1"}]}}'
echo 'plain stdout'
echo 'plain stderr' >&2
EOF
board 'budget::80k,25m,3a,120c'
out="$(run x -- "$tmp/harness.sh" 2>&1)"; rc=$?
[ "$rc" = 0 ] && ok "a command inside every cap exits 0" || bad "expected 0, got $rc: $out"
budget_line | grep -qE '\*\*Budget:\*\* opened [0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2} · wall 25m · tokens 80k · attempts 1/3 · calls 120 · spent 150 tokens, 1 calls, [0-9]+s$' \
  && ok "the Budget line records the caps and what was spent" || bad "Budget line: $(budget_line)"
[ "$(status_of x)" = "status::in-progress" ] && ok "finishing leaves the status alone" || bad "status: $(status_of x)"
grep -q 'plain stdout' "$dir/.verify/x.runs.log" && grep -q 'plain stderr' "$dir/.verify/x.runs.log" \
  && ok "stdout and stderr both reach .verify/x.runs.log" || bad "runs log is incomplete"

out="$(run x -- "$tmp/harness.sh" 2>&1)"; rc=$?
[ "$rc" = 0 ] && [ "$(budget_line | wc -l)" = 1 ] && ok "a second run replaces the older Budget line" || bad "Budget lines: $(budget_line)"
budget_line | grep -q 'spent 150 tokens' && ok "only the current run is metered, not the whole log" || bad "Budget line: $(budget_line)"

board 'budget::1m'
out="$(run x -- 'exit 3' 2>&1)"; rc=$?
[ "$rc" = 0 ] && printf '%s\n' "$out" | grep -q 'command exited 3' \
  && ok "a failing command inside budget exits 0 and says how it ended" || bad "rc=$rc out=$out"
budget_line | grep -q 'spent unknown tokens' && ok "a harness that reports no usage is unknown, not zero" || bad "Budget line: $(budget_line)"

board ''  '**Budget:** 40k tokens · 20 min · 2 attempts'
out="$(run x -- true 2>&1)"; rc=$?
[ "$rc" = 0 ] && [ "$(budget_line)" = '  **Budget:** 40k tokens · 20 min · 2 attempts' ] \
  && ok "a task with no budget:: keeps a hand-written Budget line" || bad "rc=$rc line=$(budget_line)"

# ── 2. tokens ────────────────────────────────────────────────────────────────
harness <<EOF
#!/usr/bin/env bash
echo \$\$ > "$tmp/pid.main"
sleep 30 &
echo \$! > "$tmp/pid.child"
echo '{"usage":{"input_tokens":1500,"output_tokens":500}}'
wait
EOF
board 'budget::1k'
out="$(run x -- "$tmp/harness.sh" 2>&1)"; rc=$?
[ "$rc" = 8 ] && ok "crossing the token cap exits 8" || bad "expected 8, got $rc: $out"
budget_line | grep -q 'stop tokens · 2000/1000' && ok "the stop names tokens and 2000/1000" || bad "Budget line: $(budget_line)"
[ "$(status_of x)" = "status::blocked" ] && ok "a token stop is blocked" || bad "status: $(status_of x)"
[ "$(status_of x-neighbour)" = "status::in-progress" ] && ok "the neighbour task is untouched" || bad "neighbour: $(status_of x-neighbour)"
[ -s "$tmp/pid.main" ] && [ -s "$tmp/pid.child" ] && ! alive "$tmp/pid.main" "$tmp/pid.child" \
  && ok "the whole process group is gone" || bad "a process of the group is still alive"
[ "$out" = 'budget: x stopped on tokens at 2000/1000' ] && ok "one line says why it stopped" || bad "out: $out"

harness <<EOF
#!/usr/bin/env bash
trap '' TERM
echo \$\$ > "$tmp/pid.main"
echo '{"result":{"usage":{"input_tokens":1500,"output_tokens":500}}}'
sleep 30
EOF
board 'budget::1k'
SECONDS=0
out="$(run x -- "$tmp/harness.sh" 2>&1)"; rc=$?
[ "$rc" = 8 ] && [ "$SECONDS" -lt 20 ] && ! alive "$tmp/pid.main" \
  && ok "a command that ignores TERM is killed" || bad "rc=$rc after ${SECONDS}s"

# The same message printed once per content block is one usage, and the closing
# `result` event is the total of the run, not one more turn.
harness <<'EOF'
#!/usr/bin/env bash
echo '{"type":"assistant","message":{"id":"m1","usage":{"input_tokens":400,"output_tokens":200}}}'
echo '{"type":"assistant","message":{"id":"m1","usage":{"input_tokens":400,"output_tokens":200}}}'
echo '{"type":"result","usage":{"input_tokens":400,"output_tokens":200}}'
EOF
board 'budget::1k'
out="$(run x -- "$tmp/harness.sh" 2>&1)"; rc=$?
[ "$rc" = 0 ] && budget_line | grep -q 'spent 600 tokens' \
  && ok "repeated and cumulative usage is counted once" || bad "rc=$rc line=$(budget_line)"

harness <<'EOF'
#!/usr/bin/env bash
echo '{"message":{"content":[{"type":"tool_use","id":"a"},{"type":"tool_use","id":"b"},{"type":"tool_use","id":"c"}]}}'
EOF
board 'budget::2c'
out="$(run x -- "$tmp/harness.sh" 2>&1)"; rc=$?
[ "$rc" = 8 ] && budget_line | grep -q 'stop calls · 3/2' && [ "$(status_of x)" = "status::blocked" ] \
  && ok "tool calls over the cap stop the run, even after the command ended" || bad "rc=$rc line=$(budget_line)"

# ── 3. wall ──────────────────────────────────────────────────────────────────
harness <<EOF
#!/usr/bin/env bash
echo \$\$ > "$tmp/pid.main"
sleep 30
EOF
board 'budget::1s'
SECONDS=0
out="$(run x -- "$tmp/harness.sh" 2>&1)"; rc=$?
[ "$rc" = 8 ] && [ "$SECONDS" -lt 15 ] && ok "sleeping past the wall cap exits 8" || bad "rc=$rc after ${SECONDS}s: $out"
budget_line | grep -qE 'stop wall · [0-9]+s/1s' && [ "$(status_of x)" = "status::blocked" ] \
  && ok "the wall stop is recorded and blocked" || bad "line=$(budget_line) status=$(status_of x)"
! alive "$tmp/pid.main" && ok "the sleeping command is gone" || bad "the command is still alive"

board 'budget::1s'
out="$(run x -- "sed -i '/slug::x /s/status::in-progress/status::review/' '$note'; sleep 30" 2>&1)"; rc=$?
[ "$rc" = 8 ] && [ "$(status_of x)" = "status::blocked" ] \
  && ok "a stop never leaves the task in review" || bad "rc=$rc $(grep 'slug::x ' "$note")"

# ── 4. attempts ──────────────────────────────────────────────────────────────
board 'budget::1a' '**Run:** started 2026-12-08 00:00 · ended · back: not yet'
out="$(run x -- "touch '$tmp/launched'" 2>&1)"; rc=$?
[ "$rc" = 8 ] && [ "$out" = 'refused: attempt 2 of 1' ] && ok "an exhausted task is refused" || bad "rc=$rc out=$out"
[ ! -e "$tmp/launched" ] && [ ! -e "$dir/.verify" ] && ok "nothing was launched" || bad "the command ran"
[ "$(budget_line)" = '  **Budget:** stop attempts · 2/1' ] && [ "$(status_of x)" = "status::in-progress" ] \
  && ok "the refusal is written and the task stays in-progress" || bad "line=$(budget_line) status=$(status_of x)"

board 'budget::1a' '**Run:** started 2026-12-08 00:00 · ended' '**Rejected:** 1 · commit abc1234 · no'
out="$(run x -- true 2>&1)"; rc=$?
[ "$rc" = 8 ] && ok "a Rejected line is a spent attempt" || bad "rc=$rc out=$out"

# ── 5. unparsable ────────────────────────────────────────────────────────────
for field in 'budget::80x' 'budget::' 'budget::80k,' 'budget::1k,2k' 'budget::0s' 'budget::1.5h'; do
  board "$field"
  cp "$note" "$tmp/before.md"
  out="$(run x -- "touch '$tmp/launched'" 2>&1)"; rc=$?
  [ "$rc" = 4 ] && cmp -s "$note" "$tmp/before.md" && [ ! -e "$tmp/launched" ] && [ ! -e "$dir/.verify" ] \
    && ok "$field exits 4 and writes nothing" || bad "$field: rc=$rc out=$out"
  out="$(bash "$lint" "$note" 2>&1)"; rc=$?
  [ "$rc" = 1 ] && printf '%s\n' "$out" | grep -q ':[0-9]*: budget::' \
    && ok "medha-lint fails $field" || bad "lint $field: rc=$rc out=$out"
done
for field in 'budget::80k,25m,3a,120c' 'budget::1.5m' 'budget::120c,2h' 'budget::80000,90s'; do
  board "$field"
  out="$(bash "$lint" "$note" 2>&1)"
  printf '%s\n' "$out" | grep -q 'budget' && bad "lint $field: $out" || ok "medha-lint accepts $field"
done

# ── usage, missing task, wrong status ────────────────────────────────────────
board 'budget::1m'
out="$(bash "$exec_sh" "$note" x true 2>&1)"; rc=$?
[ "$rc" = 2 ] && ok "no -- is a usage error" || bad "expected 2, got $rc: $out"
out="$(run nope -- true 2>&1)"; rc=$?
[ "$rc" = 1 ] && ok "an unknown task exits 1" || bad "expected 1, got $rc: $out"
sed -i '/slug::x /s/status::in-progress/status::backlog/' "$note"
out="$(run x -- true 2>&1)"; rc=$?
[ "$rc" = 3 ] && ok "a task that is not in-progress exits 3" || bad "expected 3, got $rc: $out"

# ── 6. the board refuses too ─────────────────────────────────────────────────
board 'budget::80k,25m,1a,120c' '**Run:** started 2026-12-08 00:00 · ended · back: not yet'
out="$(python3 - "$root" "$tmp/vault" <<'EOF' 2>&1
import sys
sys.dont_write_bytecode = True
sys.path.insert(0, sys.argv[1] + "/hermes")
import board

path = sys.argv[2] + "/medha/atlas/project.md"
task = next(t for t in board.parse_tasks(open(path, encoding="utf-8").read()) if t["slug"] == "x")
assert task["budget"] == {"tokens": 80000, "wall": 1500, "attempts": 1, "calls": 120}, task["budget"]
before = open(path, "rb").read()
try:
    board.start_task("atlas", "x", vault=sys.argv[2])
except board.MedhaError as error:
    print(error)
assert open(path, "rb").read() == before, "a refused start wrote the note"
EOF
)"; rc=$?
[ "$rc" = 0 ] && [ "$out" = 'refused: attempt 2 of 1' ] \
  && ok "board.start_task() raises with the same reason" || bad "rc=$rc out=$out"

board 'budget::80k' '**Run:** started 2026-12-08 00:00 · ended' '**Trace:** commits abc1234' '**Budget:** opened 2026-12-08 00:00 · spent 2000000 tokens, 1 calls, 1s'
out="$(python3 - "$root" "$note" <<'EOF' 2>&1
import sys
sys.dont_write_bytecode = True
sys.path.insert(0, sys.argv[1] + "/hermes")
import board

task = next(t for t in board.parse_tasks(open(sys.argv[2], encoding="utf-8").read()) if t["slug"] == "x")
print(task["trace"])
EOF
)"
[ "$out" = 'commits abc1234' ] && ok "the Budget line is not read as part of the Trace" || bad "trace: $out"
cmp -s "$root/hermes/board.py" "$root/src/medha/board.py" && ok "the two board.py are byte-identical" || bad "board.py drifted"

# ── 7. the lock is free while the command runs ───────────────────────────────
board 'budget::1.0m,2000s'
run x -- "touch '$tmp/launched'; while [ -e '$tmp/launched' ]; do sleep 0.1; done" >"$tmp/run.out" 2>&1 &
runner=$!
for _ in $(seq 100); do [ -e "$tmp/launched" ] && break; sleep 0.1; done
out="$(MEDHA_LOCK_TIMEOUT=2 bash "$MEDHA_SCRIPTS/medha-lock.sh" run "$dir" -- \
  sed -i 's/\*\*Title:\*\* neighbour/**Title:** written mid-run/' "$note" 2>&1)"; rc=$?
rm -f "$tmp/launched"
wait "$runner"; run_rc=$?
[ "$rc" = 0 ] && ok "a second writer takes the lock mid-run" || bad "the second writer failed: $out"
[ "$run_rc" = 0 ] && grep -q 'written mid-run' "$note" && budget_line | grep -q ' spent ' \
  && ok "both writes survive" || bad "rc=$run_rc $(cat "$tmp/run.out")"

# ── an interrupted runner takes its command with it ──────────────────────────
board 'budget::1m'
bash "$exec_sh" "$note" x -- "echo \$\$ > '$tmp/pid.main'; sleep 30" >/dev/null 2>&1 &
runner=$!
for _ in $(seq 100); do [ -s "$tmp/pid.main" ] && break; sleep 0.1; done
kill -TERM "$runner"; wait "$runner"; rc=$?
[ "$rc" = 130 ] && ! alive "$tmp/pid.main" && ok "TERM on the runner kills the command" || bad "rc=$rc"

[ "$fails" = 0 ] || { echo "$fails failure(s)"; exit 1; }
echo "all budget tests passed"
