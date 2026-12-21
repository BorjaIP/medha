#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"

for n in 0 9; do
  in_repo run --project atlas --parallel "$n" -- true > "$tmp/error"
  [ "$?" = 2 ]; check "parallel $n is a usage error" "$?"
done
task backlog high sequential ' budget::5m' | proj 5
in_repo run --project atlas --dry-run -- true > "$tmp/default"
in_repo run --project atlas --parallel 1 --dry-run -- true > "$tmp/one" && cmp "$tmp/default" "$tmp/one"
check "parallel 1 preserves the default schedule" "$?"
in_repo run --project atlas --parallel 5 --dry-run -- true > "$tmp/five" || { bad "parallel 5 accepted"; exit 1; }
export TIMING="$tmp/times"
mkdir "$TIMING"
mkdir -p "$repo/.medha/wt/occupied"
task backlog high occupied ' budget::2m' | proj 5
in_repo run --project atlas --parallel 2 --no-digest --tasks 1 -- "${driver[@]}" > "$tmp/skip"
grep -Eq '^occupied: skipped: worktree: .+ \([0-9]+s\)$' "$tmp/skip" || { cat "$tmp/skip"; false; }
check "completion reports the worktree skip reason" "$?"
mv "$tmp/bin/git" "$tmp/git-shim"
export GIT_SHIM="$tmp/git-shim"
cat > "$tmp/bin/git" <<'GIT'
#!/usr/bin/env bash
case " $* " in
  *" rev-parse --verify "*)
    if [ -n "${LOCK_RUN:-}" ] && grep -q '^\*\*Runner:' "$LOCK_RUN" && [ ! -e "$TIMING/held" ]; then
      "$MEDHA_SHIM_BIN" lock run "$MEDHA_VAULT" -- timeout 10 bash -ec '
        cd "$MEDHA_LOCK_HELD"
        mv started saved
        mkfifo started $LOCK_POLLS
        touch "$TIMING/held"
        for poll in $LOCK_POLLS saved; do
          exec 3>started
          mv "$poll" started
          exec 3>&-
        done
      ' >/dev/null 2>&1 &
      for i in {1..100}; do [ -e "$TIMING/held" ] && break; sleep 0.01; done
    fi ;;
  *" worktree add -B task/busy "*)
    echo add >> "$TIMING/busy"
    echo "error: could not lock config file .git/config: File exists" >&2
    echo "hint: repair tracking" >&2
    exit 255 ;;
  *" worktree add -B task/retry "*)
    echo add >> "$TIMING/tries"
    if [ "$(wc -l < "$TIMING/tries")" -le 4 ]; then
      echo "error: could not lock config file .git/config: File exists" >&2
      echo "hint: repair tracking" >&2
      exit 255
    fi ;;
esac
exec "$GIT_SHIM" "$@"
GIT
chmod +x "$tmp/bin/git"
journal="$(echo "${note%/*}"/.medha/runs/*.md)"
sed -i '/^\*\*Stop:/d; s/"no_digest":true/"no_digest":false/' "$journal"
LOCK_POLLS='admission digest poll1 poll2 poll3' LOCK_RUN="$journal" in_repo run --project atlas --resume --wait 0 -- true > "$tmp/timeout"
[ "$?" = 3 ] && grep -q 'lock timed out after 0s' "$tmp/timeout" && grep -q 'stop: admission-error' "$tmp/timeout" &&
! grep -q 'cannot write run digest' "$tmp/timeout" &&
grep -q 'stop: admission-error' "${note%/*}"/notes/run-*.md || { cat "$tmp/timeout"; false; }
check "parallel admission timeout preserves the summary, digest and error" "$?"
mv "${note%/*}"/notes/run-*.md "$tmp/timeout.md"
mv "$TIMING/held" "$TIMING/first"
sed -i '/^\*\*Runner:/d' "$journal"
proj 5 </dev/null
MEDHA_LOCK_TIMEOUT=0 LOCK_POLLS=finish LOCK_RUN="$journal" in_repo run --project atlas --resume --parallel 1 --no-digest -- true > "$tmp/finish" &&
grep -q '^\*\*Stop:' "$journal" && [ -f "$TIMING/held" ] || { cat "$tmp/finish"; false; }
check "journal finish waits through lock contention" "$?"

{
  task backlog high retry ' budget::2m'
  task backlog low spare ' budget::2m'
} | proj 5
in_repo run --project atlas --parallel 2 --no-digest --tasks 1 -- "${driver[@]}" > "$tmp/retry" &&
[ "$(status_of retry)" = status::review ] && [ "$(status_of spare)" = status::backlog ] &&
[ "$(wc -l < "$TIMING/tries")" = 5 ] && [ "$(grep -c '^retry|' "$LOG")" = 1 ] || { cat "$tmp/retry"; false; }
check "exhausted step retries return to the pool without spending an attempt" "$?"
{
  task backlog high busy ' budget::2m'
  task backlog low spare ' budget::2m'
} | proj 5
in_repo run --project atlas --parallel 2 --no-digest --tasks 1 -- "${driver[@]}" > "$tmp/busy" &&
grep -Eq '^busy: skipped: .*could not lock config file .* \([0-9]+s\)$' "$tmp/busy" &&
[ "$(wc -l < "$TIMING/busy")" = 8 ] && [ "$(status_of busy)" = status::backlog ] &&
[ "$(status_of spare)" = status::review ] || { cat "$tmp/busy"; false; }
check "persistent contention is bounded and leaves room for another task" "$?"
mv "$tmp/git-shim" "$tmp/bin/git"
cat > "$tmp/timed" <<'DRIVER'
#!/usr/bin/env bash
set -eu
slug="$1"
stamp() { python3 -c 'import time; print(time.monotonic())' > "$TIMING/$slug.$1"; }
await_start() {
  for _ in $(seq 1200); do
    [ -s "$TIMING/$1.start" ] && return
    sleep 0.05
  done
  exit 1
}
stamp start
case "$slug" in
  five-*)
    for i in 1 2 3 4 5; do await_start "five-$i"; done
    rc=0
    "$MEDHA_SHIM_BIN" add "Found $slug" --slug "found-$slug" --project atlas --discovered-by "$slug" || rc=$?
    echo "$rc" > "$TIMING/$slug.add"
    python3 - "$TIMING/before" <<'PYTIME'
import sys, time
with open(sys.argv[1]) as f:
    elapsed = time.monotonic() - float(f.read())
time.sleep(max(7, elapsed))
PYTIME
    ;;
  pair-1) await_start pair-3 ;;
  pair-2) await_start pair-1; stamp end; exit 4 ;;
  pause-*|crash-*)
    trap 'exit 0' TERM
    echo "$$ $MEDHA_RUN" > "$TIMING/$slug.pid"
    while (( SECONDS < 100 )); do sleep 0.1; done
    exit 1 ;;
  *) sleep 0.5 ;;
esac
echo done > done.txt
git add done.txt && git commit -qm "feat: $slug"
stamp end
DRIVER
chmod +x "$tmp/timed"
batch() {
  for i in $(seq "$2"); do task backlog high "$1-$i" ' budget::2m'; done
}
run_pool() {
  in_repo run --project atlas --parallel "$1" --tasks "$2" -- "$tmp/timed" '{slug}' > "$tmp/out"
}
overlap() {
  python3 - "$TIMING" "$@" <<'PY'
from pathlib import Path
import sys
import time
root, prefix, count, low, high = sys.argv[1:]
def stamp(n, phase):
    return float((Path(root) / f"{prefix}-{n}.{phase}").read_text())
times = [(stamp(i, "start"), stamp(i, "end")) for i in range(1, int(count)+1)]
peak = max(sum(a <= t < b for a,b in times) for t,_ in times)
print(prefix, "peak", peak)
assert int(low) <= peak <= int(high)
if prefix == "five":
    elapsed = time.monotonic() - float((Path(root)/"before").read_text())
    total = sum(b-a for a,b in times)
    print("wall", elapsed, "sum", total)
    assert elapsed < 0.8 * total
if prefix == "pair":
    assert times[0][0] < times[1][1] < times[2][0] < times[0][1]
PY
}
batch five 5 | proj 5
python3 -c 'import time; print(time.monotonic())' > "$TIMING/before"
run_pool 5 5 && overlap five 5 2 5 || { cat "$tmp/out"; false; }
check "five concurrent drivers beat serial wall time" "$?"
[ "$(grep -c 'slug::found-five-' "$note")" = 5 ] && [ "$(cat "$TIMING"/five-*.add | grep -cx 0)" = 5 ]
check "all five discovered writes succeed without lock timeouts" "$?"
[ "$(grep -c 'status::review.*slug::five-' "$note")" = 5 ] &&
[ "$(grep -c '^| five-.* | review |' "${note%/*}"/notes/run-*.md)" = 5 ] &&
[ "$(grep -c ' · review · five-' "${note%/*}"/logs/*.md)" = 5 ]
check "ledger, digest and event log include all five reviews" "$?"

batch pair 6 | proj 6
run_pool 2 6 && overlap pair 6 2 2
check "two rolling slots refill before the long task ends" "$?"
[ "$(status_of pair-2)" = status::blocked ] && [ "$(grep -c 'status::review.*slug::pair-' "$note")" = 5 ]
check "one failed driver blocks only its own task" "$?"
grep -Eq '^pair-2: blocked: driver .* \([0-9]+s\)$' "$tmp/out" || { cat "$tmp/out"; false; }
check "completion reports the driver failure" "$?"
if [ "$(grep -c 'status::review.*slug::pair-' "$note")" != 5 ]; then cat "$tmp/out"; fi
awk '/^pair-[12]:/ {print $1}' "$tmp/out" > "$tmp/order"
printf 'pair-2:\npair-1:\npair-1:\npair-2:\n' | cmp - "$tmp/order"
check "completion order precedes schedule order" "$?"

batch cap 4 | proj 2
run_pool 5 4; rc=$?
[ "$rc" = 22 ] && grep -q 'stop: review-cap' "$tmp/out" &&
[ "$(grep -c 'status::review.*slug::cap-' "$note")" = 2 ] &&
[ ! -e "$TIMING/cap-3.start" ] && [ ! -e "$TIMING/cap-4.start" ] &&
! grep -riq override "$note" "${note%/*}/logs" "$GHLOG" "$tmp/out"
check "in-flight tasks reserve review slots; exit 22 without overrides" "$?"

{
  task backlog high racing ' budget::2m'
  task backlog low held ''
} | proj 1
SHIM_FILL=held in_repo run --project atlas --parallel 2 --tasks 2 -- "${driver[@]}" > "$tmp/race"
[ "$?" = 22 ] && grep -q 'stop: review-cap' "$tmp/race" && [ "$(status_of racing)" = status::backlog ]
check "a slot lost between admission and start returns 22" "$?"

{
  task backlog high touch-1 ' budget::2m touch::src/**,d*.txt'
  task backlog high touch-2 ' budget::2m touch::?one.*'
  task backlog high missing ' budget::2m'
  task backlog high malformed ' budget::2m touch::,'
} | proj 5
run_pool 2 4 && overlap touch 2 1 1 && [ "$(grep -c 'status::review.*slug::touch-' "$note")" = 2 ]
check "intersecting touch globs serialize" "$?"
[ ! -e "$TIMING/missing.start" ] && [ ! -e "$TIMING/malformed.start" ]
check "mixed project skips undeclared and invalid scopes" "$?"

pause_pool() {
  local prefix=$1 n=$2
  batch "$prefix" "$n" | proj 5
  (cd "$repo" && exec "$bin" run --project atlas --parallel 2 --tasks "$n" -- "$tmp/timed" '{slug}') > "$tmp/$prefix.out" 2>&1 &
  runner=$!
  for _ in $(seq 1200); do
    if [ -s "$TIMING/$prefix-1.pid" ] && [ -s "$TIMING/$prefix-2.pid" ]; then
      read -r first id < "$TIMING/$prefix-1.pid"
      read -r second id < "$TIMING/$prefix-2.pid"
      state="${note%/*}/.medha/runs/$id.md"
      if grep -Fq "driver · pgid $first · " "$state" && grep -Fq "driver · pgid $second · " "$state"; then
        ok "$prefix journal recorded both groups"
        return
      fi
    fi
    kill -0 "$runner" 2>/dev/null || break
    sleep 0.05
  done
  kill -TERM "$runner" 2>/dev/null
  wait "$runner"
  cat "$tmp/$prefix.out"
  bad "both drivers started and journaled"
  exit 1
}
gone() {
  local pid
  for pid in "$first" "$second"; do
    for _ in $(seq 120); do kill -0 "$pid" 2>/dev/null || break; sleep 0.05; done
    if kill -0 "$pid" 2>/dev/null; then
      bad "$pid still alive"
      kill -KILL "$pid" 2>/dev/null
    else
      ok "driver $pid stopped"
    fi
  done
}
pause_pool pause 3
in_repo run --project atlas --parallel 2 -- true > "$tmp/lease"
[ "$?" = 6 ] && grep -q 'another medha run' "$tmp/lease"
check "a parallel run owns the project lease" "$?"
kill -TERM "$runner"
wait "$runner"; rc=$?
[ "$rc" = 130 ] && grep -q 'stop: interrupted' "$tmp/pause.out" && [ "$(status_of pause-3)" = status::backlog ]
check "TERM exits 130 without launching the third task" "$?"
gone
for slug in pause-1 pause-2; do
  case "$(status_of "$slug")" in
    status::blocked) grep -q "$slug: .*blocked" "$tmp/pause.out" ;;
    status::in-progress) grep -q "$slug: .*still in-progress" "$tmp/pause.out" && ! grep -q "$slug: blocked" "$tmp/pause.out" ;;
    *) false ;;
  esac
  check "$slug interruption reports the actual ledger state" "$?"
done

pause_pool crash 2
kill -KILL "$runner"
wait "$runner" 2>/dev/null
kill -0 "$first" && kill -0 "$second"
check "two orphans survive runner SIGKILL" "$?"
in_repo run --project atlas --resume -- "${driver[@]}" > "$tmp/resume" &&
grep -q "killed pgid $first" "$tmp/resume" && grep -q "killed pgid $second" "$tmp/resume" &&
[ "$(status_of crash-1)" = status::review ] && [ "$(status_of crash-2)" = status::review ] &&
[ "$(grep -c ' · reviewed · ' "$state")" = 2 ]
check "resume cleans both orphans and completes both journal entries" "$?"
if grep -q "skipped pgid" "$tmp/resume"; then cat "$tmp/resume"; fi
gone

task backlog high uncapped '' | proj 5
in_repo lock run "$MEDHA_VAULT" -- "$bin" run --project atlas --parallel 2 -- true > "$tmp/borrowed"
[ "$?" = 6 ] && grep -q "lock run" "$tmp/borrowed"
check "parallel workers cannot share an inherited vault lock" "$?"
in_repo run --project atlas --no-digest -- true > "$tmp/default"
in_repo run --project atlas --no-digest --parallel 1 -- true > "$tmp/one" && cmp "$tmp/default" "$tmp/one"
check "explicit parallel 1 leaves the sequential report unchanged" "$?"
finish "all parallel run checks passed"
