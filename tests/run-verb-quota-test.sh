#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"

export MEDHA_QUOTA_SCALE=0.001
dir="${note%/*}"
runs="$dir/.medha/runs"
run() { in_repo run --project atlas --no-pr "$@"; }
cat >> "$XDG_CONFIG_HOME/medha/config.md" <<'CONFIG'
drivers:
  hermes:
    command: quota-stub
    quota: 429|usage [limit]
  codex:
    command: quota-stub
CONFIG
cat > "$tmp/bin/quota-stub" <<'STUB'
#!/usr/bin/env bash
dir=${LOG%/*}
slug=$MEDHA_TASK
stamp() { python3 -c 'import time; print(time.monotonic())' >> "$dir/$1.times"; }
await_file() {
  for _ in $(seq 300); do
    [ -s "$dir/$1.times" ] && return
    sleep 0.05
  done
  exit 1
}
case "$slug" in
  pool-1)
    stamp "$slug"
    await_file pool-2
    await_file pool-3
    if [ ! -e "$dir/hit.times" ]; then
      stamp hit
      echo 429
      exit 7
    fi ;;
  pool-2|pool-3) stamp "$slug"; await_file hit; sleep 0.3 ;;
  pool-*) stamp "$slug" ;;
  t-success) echo 'example: 429' ;;
  t-tail) printf '429%65536s' ' '; exit 7 ;;
  t-backoff)
    stamp "$slug"
    if [ "$(wc -l < "$dir/$slug.times")" -le 3 ]; then
      echo 429
      exit 7
    fi ;;
  t-cap)
    if [ ! -e partial ]; then
      echo partial > partial
      git add partial && git commit -qm "feat: partial progress" || exit 1
      echo 429
      exit 7
    fi ;;
  *)
    if [ ! -e "$dir/$slug.first" ]; then
      touch "$dir/$slug.first"
      echo 'Usage [LIMIT] reached private-value' >&2
      exit 7
    fi ;;
esac
exec "$dir/driver.sh" "$slug"
STUB
chmod +x "$tmp/bin/quota-stub"

task backlog high t-hit ' budget::1m,1a' | proj 5
mkdir -p "$dir/.medha"
touch "$dir/.medha/loop-log.md"
out="$(MEDHA_RUN=hit run --harness hermes)"
[ "$?" = 0 ] && [ "$(status_of t-hit)" = status::review ] && block t-hit | grep -q 'attempts 1/1' &&
  [ "$(grep -Fc '**Attempt:** t-hit ·' "$dir/.medha/loop-log.md")" = 1 ]
check "mixed-case literal stderr match retries within one attempt" "$?"
grep -q 't-hit · paused .*quota .*wake [0-9]' "$runs/hit.md" &&
  [ "$(grep -c 't-hit · driver' "$runs/hit.md")" = 2 ]
check "the journal records a quota wake time between two launches" "$?"
digest="$dir/notes/run-hit.md"
raw="$dir/.verify/t-hit.runs.log"
grep -q '^## Quota$' "$digest" && grep -Eq 'hits: 1 .*paused: [0-9.]+s .*ended on quota: no' "$digest" &&
  [[ "$out" != *private-value* ]] && [ -s "$raw" ] && ! grep -q 'private-value' "$runs/hit.md" "$digest" "$note" "$raw"
check "the digest reports quota usage without exposing driver output" "$?"

task backlog high t-success ' budget::1m' | proj 5
out="$(MEDHA_RUN=success run --harness hermes --quota-total 1s)"
[ "$?" = 0 ] && [ "$(status_of t-success)" = status::review ] &&
  [ "$(grep -c 't-success · driver' "$runs/success.md")" = 1 ] &&
  grep -q 'example: 429' "$dir/.verify/t-success.runs.log"
check "successful output matching a quota term is logged without retry" "$?"

task backlog high t-plain ' budget::1m' | proj 5
out="$(MEDHA_RUN=plain run --harness codex)"
[ "$?" = 6 ] && [ "$(status_of t-plain)" = status::blocked ] && ! grep -q ' · paused ' "$runs/plain.md"
check "the same failure still blocks with no configured quota" "$?"

task backlog high t-tail ' budget::1m' | proj 5
out="$(MEDHA_RUN=tail run --quota 429 --quota-total 1s -- quota-stub)"
[ "$?" = 6 ] && [ "$(status_of t-tail)" = status::blocked ] && ! grep -q ' · paused ' "$runs/tail.md"
check "the last 64 KiB exclude earlier output" "$?"

task backlog high t-cap ' budget::1m,1a' | proj 5
out="$(MEDHA_RUN=cap run --quota 'limit|429' --quota-wait 90s --quota-max-wait 2h --quota-total 1s -- quota-stub)"
[ "$?" = 24 ] && [[ "$out" == *'stop: quota'* ]] && [ "$(status_of t-cap)" = status::in-progress ] &&
  [ -f "$repo/.medha/wt/t-cap/partial" ] && ! grep -q '^\*\*Stop:' "$runs/cap.md"
check "the total cap stops with exit 24 and preserves the in-progress checkout" "$?"
grep -q '| t-cap | in-progress |' "$dir/notes/run-cap.md" && grep -q 'ended on quota: yes' "$dir/notes/run-cap.md"
check "the quota digest identifies unfinished work" "$?"
out="$(run --resume --quota 'limit|429' -- quota-stub)"
[ "$?" = 0 ] && [ "$(status_of t-cap)" = status::review ] &&
  [ "$(grep -c 't-cap · driver' "$runs/cap.md")" = 2 ] && block t-cap | grep -q 'attempts 1/1'
check "resume relaunches despite partial commits without charging the paused attempt" "$?"

task backlog high t-backoff ' budget::1m,1a' | proj 5
out="$(MEDHA_RUN=backoff run --quota 429 --quota-wait 5m --quota-max-wait 10m --quota-total 26m -- quota-stub)"
[ "$?" = 0 ] && [ "$(status_of t-backoff)" = status::review ] &&
  python3 - "$tmp/t-backoff.times" <<'PY'
import sys
with open(sys.argv[1]) as launches:
    a, b, c, d = map(float, launches)
assert b - a >= 0.3 and c - b >= 0.6 and d - c >= 0.6
PY
check "successive waits double up to the per-pause maximum" "$?"

for i in 1 2 3 4 5; do task backlog high "pool-$i" ' budget::1m,1a'; done | proj 5
out="$(MEDHA_RUN=pool run --harness hermes --parallel 3 --tasks 5 --quota-wait 50m)"
[ "$?" = 0 ] && [ "$(grep -c 'status::review.*slug::pool-' "$note")" = 5 ] &&
  python3 - "$tmp" <<'PY'
from pathlib import Path
import sys
def times(name):
    return list(map(float, (Path(sys.argv[1]) / (name + ".times")).read_text().split()))
hit, = times("hit")
first, retry = times("pool-1")
assert first <= hit and retry >= hit + 3
for i in (2, 3):
    started, = times(f"pool-{i}")
    assert started <= hit
for i in (4, 5):
    started, = times(f"pool-{i}")
    assert started >= hit + 3
PY
check "one hit on nonzero exit pauses new launches and the retry, not running peers" "$?"

paused() {
  task backlog high "$1" ' budget::1m,1a' | proj 5
  (cd "$repo" && export MEDHA_RUN="$1" && exec "$bin" run --project atlas --no-pr --harness hermes --quota-wait 2h) > "$tmp/$1.out" 2>&1 &
  runner=$!
  for _ in $(seq 300); do
    grep -q ' · paused ' "$runs/$1.md" 2>/dev/null && return
    kill -0 "$runner" 2>/dev/null || break
    sleep 0.05
  done
  kill -TERM "$runner" 2>/dev/null
  wait "$runner"
  cat "$tmp/$1.out"
  bad "$1 did not pause"
  exit 1
}
paused t-stop
touch "$dir/.medha/stop"
wait "$runner"
[ "$?" = 24 ] && grep -q 'stop: quota' "$tmp/t-stop.out" && [ "$(status_of t-stop)" = status::in-progress ]
check "a stop file during the pause ends the run on quota" "$?"
rm "$dir/.medha/stop"

paused t-int
kill -INT "$runner"
wait "$runner"
[ "$?" = 130 ] && grep -q 'stop: interrupted' "$tmp/t-int.out" && [ "$(status_of t-int)" = status::in-progress ]
check "interrupt while paused returns 130 without blocking" "$?"
finish "all quota pause checks passed"
