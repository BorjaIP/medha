#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"

runs="${note%/*}/.medha/runs"
task backlog high t-first ' budget::5m' | proj 5
in_repo run --project atlas --list-runs && [ ! -e "$runs" ]
check "--list-runs succeeds without creating the runs folder" "$?"

cat > "$tmp/pause" <<'EOF'
#!/bin/bash
dir=${LOG%/*}
slug=$1
echo "$slug" >> "$dir/calls"
if [ "$slug" != "$PAUSE" ] || [ -e "$dir/$slug.ready" ]; then
  exec "$dir/driver.sh" "$@"
fi
if [ "$slug" = t-committed ]; then
  "$dir/driver.sh" "$@" || exit 1
fi
case "$slug" in
  t-stubborn) trap 'touch "$dir/$slug.term"' TERM ;;
  *) trap 'touch "$dir/$slug.term"; exit 0' TERM ;;
esac
echo "$$ $MEDHA_RUN" > "$dir/$slug.pid"
touch "$dir/$slug.ready"
while (( SECONDS < 30 )); do
  if [ -e "$dir/$slug.replace" ]; then exec "$dir/replaced"; fi
  sleep 0.05
done
EOF
cat > "$tmp/replaced" <<'EOF'
#!/bin/bash
echo "$$" > "${LOG%/*}/new-pid"
while (( SECONDS < 30 )); do sleep 0.1; done
EOF
chmod +x "$tmp/pause" "$tmp/replaced"

alive() {
  kill -0 "$1" 2>/dev/null
}
cleanup_driver() {
  if [ -n "${orphan:-}" ] && alive "$orphan"; then
    kill -KILL "$orphan" 2>/dev/null
  fi
  orphan=
}
cleanup() {
  if [ -n "${runner:-}" ]; then kill -KILL "$runner" 2>/dev/null; fi
  cleanup_driver
  rm -rf "$tmp"
}
trap cleanup EXIT
crash() {
  export PAUSE="$1"
  local -a launch=(-- "$tmp/pause" '{slug}' '{worktree}')
  if [ "$#" -gt 2 ]; then launch=("${@:3}"); fi
  (cd "$repo" && exec "$bin" run --project atlas --tasks "$2" "${launch[@]}") > "$tmp/run" 2>&1 &
  runner=$!
  for _ in $(seq 1200); do
    [ -e "$tmp/$1.ready" ] && break
    kill -0 "$runner" 2>/dev/null || break
    sleep 0.05
  done
  if [ ! -e "$tmp/$1.ready" ]; then
    cat "$tmp/run"
    bad "driver never paused on $1"
    exit 1
  fi
  read -r orphan id < "$tmp/$1.pid"
  state="$runs/$id.md"
  for _ in $(seq 40); do
    grep -Fq "**Worker:** $1 · driver · pgid $orphan · " "$state" 2>/dev/null && break
    sleep 0.05
  done
  grep -Fq "**Worker:** $1 · driver · pgid $orphan · " "$state" 2>/dev/null
  check "$1: journal records the launched group" "$?"
  if [ "$1" = t-stubborn ]; then
    in_repo run --project atlas --list-runs | grep -F "$id" | grep -q 'running.*driver'
    check "--list-runs shows the live run and phase" "$?"
    in_repo run --project atlas --resume > "$tmp/live"
    [ "$?" = 6 ] && grep -q 'another medha run' "$tmp/live" && alive "$orphan"
    check "a live runner keeps the lease and driver" "$?"
  fi
  kill -9 "$runner"
  wait "$runner" 2>/dev/null
  runner=
  alive "$orphan"
  check "$1: driver survived SIGKILL of runner" "$?"
}
gone() {
  for _ in $(seq 40); do alive "$orphan" || break; sleep 0.05; done
  ! alive "$orphan"
  check "$PAUSE: orphan no longer running" "$?"
  cleanup_driver
}
calls() { grep -cx "$1" "$tmp/calls"; }

{
  task backlog high t-first ' budget::5m'
  task backlog high t-fail ' budget::5m'
  task backlog medium t-stubborn ' budget::5m'
  task backlog low t-extra ' budget::5m'
} | proj 5
crash t-stubborn 3 -- "$tmp/pause" '{slug}' '{worktree}' ad-hoc-secret
mkdir -p "$XDG_STATE_HOME"
grep -rF -e "$tmp/pause" -e ad-hoc-secret "$repo/.medha" "${runs%/*}" "$MEDHA_LOCK_DIR" "$XDG_STATE_HOME"
[ "$?" = 1 ] && [ -f "$state" ] && [ -z "$(find "$MEDHA_LOCK_DIR" -name '*.driver' -print)" ]
check "ad hoc launch arguments are never cached" "$?"
in_repo run --project atlas --list-runs | grep -F "$id" | grep -q 'dead.*driver'
check "--list-runs shows the interrupted run" "$?"
out="$(in_repo run --project atlas --resume --tasks 4 -- "$tmp/pause" '{slug}' '{worktree}')"
[ "$?" = 0 ] && [ "$(calls t-stubborn)" = 2 ] && [ "$(status_of t-stubborn)" = status::review ]
check "resume relaunches the unfinished task once" "$?"
[ -e "$tmp/t-stubborn.term" ]
check "the stubborn driver received TERM before KILL" "$?"
grep -Fq "killed pgid $orphan (KILL)" <<< "$out"
check "resume reports escalation to KILL for the stubborn group" "$?"
gone
[ "$(calls t-first)" = 1 ] && [ "$(calls t-fail)" = 1 ] && [ "$(status_of t-first)" = status::review ] && [ "$(status_of t-fail)" = status::blocked ]
check "reviewed and blocked tasks never relaunch" "$?"
[ "$(calls t-extra)" = 0 ] && [ "$(status_of t-extra)" = status::backlog ]
check "a larger --tasks cannot extend the original budget" "$?"
in_repo run --project atlas --list-runs | grep -F "$id" | grep -q finished
check "--list-runs shows the finished run" "$?"

task backlog high t-committed ' budget::5m' | proj 5
crash t-committed 1
in_repo run --project atlas --resume
[ "$?" = 0 ] && [ "$(calls t-committed)" = 1 ] && [ "$(status_of t-committed)" = status::review ] && block t-committed | grep -q 'outcome passed'
check "a committed task continues at verify without relaunching" "$?"
[ -e "$tmp/t-committed.term" ]
check "the ordinary orphan received TERM" "$?"
gone

task backlog high t-capped ' budget::1m,1a' | proj 5
crash t-capped 1
out="$(in_repo run --project atlas --resume -- "$tmp/pause" '{slug}' '{worktree}')"
gone
[ "$(calls t-capped)" = 1 ] && [ "$(status_of t-capped)" = status::blocked ] &&
  grep -q 'attempt .* of 1' <<< "$out" && block t-capped | grep -q 'blocked: .*attempt .* of 1'
check "resume cannot exceed the attempts cap" "$?"

task backlog high t-no-orphan ' budget::1m,1a' | proj 5
crash t-no-orphan 1
cleanup_driver
in_repo run --project atlas --resume -- "$tmp/pause" '{slug}' '{worktree}'
[ "$(calls t-no-orphan)" = 1 ] && [ "$(status_of t-no-orphan)" = status::blocked ] &&
  block t-no-orphan | grep -q 'blocked: .*attempt .* of 1'
check "resume blocks an exhausted attempt even after the driver has died" "$?"

task backlog high t-reused ' budget::5m' | proj 5
crash t-reused 1
touch "$tmp/t-reused.replace"
for _ in $(seq 40); do
  [ -s "$tmp/new-pid" ] && break
  sleep 0.05
done
[ "$(cat "$tmp/new-pid")" = "$orphan" ]
check "exec changed the command but retained the pid and start time" "$?"
in_repo run --project atlas --resume -- "$tmp/pause" '{slug}' '{worktree}'
[ "$?" = 0 ] && ! alive "$orphan" && [ "$(status_of t-reused)" = status::review ]
check "exec does not evade orphan cleanup" "$?"
gone

task backlog high t-newpid ' budget::5m' | proj 5
crash t-newpid 1
old="$(printf '%s' 'Mon Jan 12 12:00:00 2004' | shasum -a 256 | cut -d' ' -f1)"
sed -i "s/identity .*/identity lstart:$old/" "$state"
in_repo run --project atlas --resume -- "$tmp/pause" '{slug}' '{worktree}'
[ "$?" = 0 ] && alive "$orphan" && [ "$(status_of t-newpid)" = status::review ]
check "a different start time on the recorded pgid is not killed" "$?"
cleanup_driver

task backlog high t-unknown ' budget::5m' | proj 5
crash t-unknown 1
sed -i 's/identity .*/identity unknown/' "$state"
in_repo run --project atlas --resume -- "$tmp/pause" '{slug}' '{worktree}'
[ "$(calls t-unknown)" = 1 ] && alive "$orphan" && [ "$(status_of t-unknown)" = status::blocked ] &&
  block t-unknown | grep -q 'cannot identify driver'
check "an unidentifiable live driver blocks relaunch" "$?"
cleanup_driver
task backlog high t-adhoc ' budget::5m' | proj 5
crash t-adhoc 1 --no-digest -- "$tmp/pause" '{slug}' '{worktree}'
out="$(in_repo run --project atlas --resume)"
[ "$?" = 6 ] && [[ "$out" == *"after --"* ]] && [ "$(calls t-adhoc)" = 1 ]
check "resuming an ad hoc driver requires its command again" "$?"
cleanup_driver
in_repo run --project atlas --resume -- "$tmp/pause" '{slug}' '{worktree}' &&
  [ "$(status_of t-adhoc)" = status::review ] && [ ! -e "${note%/*}/notes/run-$id.md" ]
check "resuming honors the original --no-digest" "$?"

config="$XDG_CONFIG_HOME/medha/config.md"
cp "$config" "$tmp/original"
printf 'drivers:\n  hermes:\n    command: "%s/pause" {slug} {worktree} private-value\n' "$tmp" >> "$config"
task backlog high t-harness ' budget::5m' | proj 5
crash t-harness 1 --harness hermes
! grep -Eq 'pause|private-value|worktree}' "$state"
check "declared arguments never enter the journal" "$?"
cleanup_driver
cp "$tmp/original" "$config"
out="$(in_repo run --project atlas --resume)"
[ "$?" = 2 ] && [[ "$out" == *"config.md"*hermes* ]] && [ "$(calls t-harness)" = 1 ]
check "resume identifies a missing driver declaration" "$?"
printf 'drivers:\n  hermes:\n    command: "%s/driver.sh" {slug}\n' "$tmp" >> "$config"
digest="${note%/*}/notes/run-$id.md"
in_repo run --project atlas --resume && [ "$(status_of t-harness)" = status::review ] &&
  grep -Fxq "Run ID: $id" "$digest" && grep -Fxq 'Command: driver.sh' "$digest" &&
  [ "$(grep -c '^## Attempts' "$digest")" = 1 ]
check "resume resolves the original label from current config and writes one digest for that id" "$?"
finish "all run resume checks passed"
