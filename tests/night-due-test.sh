#!/usr/bin/env bash
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
medha="${MEDHA_BIN:-$root/target/release/medha}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

export XDG_CONFIG_HOME="$tmp/config"
export MEDHA_LOCK_DIR="$tmp/locks"
export HOME="$tmp/home"
unset MEDHA_VAULT MEDHA_REPO MEDHA_PROJECT MDN_NOW PROJECT ORDER MAX_TASKS MAX_MINUTES OUT REPO
mkdir -p "$XDG_CONFIG_HOME/medha" "$tmp/vault/medha/atlas" "$tmp/vault/medha/plain" "$tmp/repo" "$HOME"
printf -- '---\nvault: %s\ndelivery:\n---\n' "$tmp/vault" > "$XDG_CONFIG_HOME/medha/config.md"
for name in atlas plain; do
  printf -- '---\ntitle: %s\nproject: %s\nstatus: active\nrepo: %s\n---\n\n## Tasks\n' \
    "$name" "$name" "$tmp/repo" > "$tmp/vault/medha/$name/project.md"
done

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

contract() {
  local project="$1"; shift
  {
    printf -- '---\nproject: %s\nmilestone: m1\nround: 0\n' "$project"
    printf 'kpi: "cat kpi.txt --direction up"\n'
    [ "$#" -eq 0 ] || printf '%s\n' "$@"
    printf 'gates: [plan, review]\nbudget:\n  tokens: 400k\n  wall: 3h\n  calls: 400\n  attempts: 9\n'
    printf 'stages:\n  plan:   {model: opus, tokens: 60k}\n  apply:  {model: sonnet, tokens: 300k}\n'
    printf '  verify: {model: none, tokens: 40k}\n---\n\n# Loop\n'
  } > "$tmp/vault/medha/$project/loop.md"
}

due() { "$medha" nightly due --project "${night_project:-atlas}" --now "$1" 2>&1; }
expect() {
  local label="$1" want="$2" text="$3" out rc
  out="$(due "$4")"; rc=$?
  if [ "$rc" = "$want" ] && printf '%s\n' "$out" | grep -qF -- "$text"; then ok "$label"; else bad "$label: rc=$rc out=$out"; fi
}

contract atlas "night: 01:00-05:00"
expect "inside a window of one day" 0 "due: inside the window" "2026-12-14 03:00"
expect "outside it, before the opening" 7 "due: outside the window" "2026-12-14 00:59"
expect "outside it, at the closing minute" 7 "due: outside the window" "2026-12-14 05:00"

contract atlas "night: 22:00-06:00" "night-days: mon-fri"
expect "inside, before midnight" 0 "window: 22:00-06:00" "2026-12-14 23:00"
expect "inside, after midnight, on the day it opened" 0 "due: inside the window" "2026-12-15 03:00"
expect "the day list is printed" 0 "days: mon,tue,wed,thu,fri" "2026-12-14 23:00"
expect "the next opening is printed" 0 "next: 2026-12-15 22:00" "2026-12-14 23:00"
expect "a Friday night runs into Saturday" 0 "due: inside the window" "2026-12-19 03:00"
expect "a Saturday night does not run into Sunday" 7 "a day night-days leaves out" "2026-12-20 03:00"
expect "a Saturday evening is outside by day" 7 "next: 2026-12-21 22:00" "2026-12-19 23:00"

contract atlas "night: 22:00-06:00"
expect "no night-days means every day" 0 "due: inside the window" "2026-12-20 03:00"

contract plain
night_project=plain expect "no night key" 7 "no night window declared" "2026-12-14 23:00"
rm "$tmp/vault/medha/plain/loop.md"
night_project=plain expect "no loop.md at all" 7 "no night window declared" "2026-12-14 23:00"

contract atlas "night: 22:00-06:00" "night-days: mon-fri" "night-tasks: 3" "night-harness: claude-code,codex"
out="$("$medha" loop contract --project atlas 2>&1)"
for line in "night: 22:00-06:00" "night-days: mon,tue,wed,thu,fri" "night-tasks: 3" "night-harness: claude-code,codex"; do
  printf '%s\n' "$out" | grep -qxF "$line" && ok "loop contract prints $line" || bad "loop contract lacks $line: $out"
done

check_bad() {
  local label="$1" line="$2" want="$3" out rc
  contract atlas "$line"
  out="$("$medha" loop contract --project atlas 2>&1)"; rc=$?
  if [ "$rc" = 4 ] && printf '%s\n' "$out" | grep -qE "loop.md:6: $want"; then ok "$label"; else bad "$label: rc=$rc out=$out"; fi
}
check_bad "a window with one end is a contract error" "night: 22:00" "night: expected HH:MM-HH:MM"
check_bad "an empty window is a contract error" "night: 22:00-22:00" "night: .* same minute"
check_bad "a day that does not exist is a contract error" "night-days: monday" "night-days: expected"
check_bad "zero tasks is a contract error" "night-tasks: 0" "night-tasks: expected 1 to 999"
check_bad "an unknown harness is a contract error" "night-harness: nobody" "night-harness: unknown harness"

contract atlas "night: 22:00-06:00" "night-days: mon,wed" "night-tasks: 2" "night-harness: claude-code"
out="$("$medha" nightly timer --print --project atlas 2>&1)"; rc=$?
timer="$(printf '%s\n' "$out" | sed -n '/\.timer <==/,$p')"
service="$(printf '%s\n' "$out" | sed -n '1,/\.timer <==/p')"
[ "$rc" = 0 ] && ok "timer --print exits 0" || bad "timer --print gave $rc: $out"
printf '%s\n' "$timer" | grep -qx "Persistent=false" && ok "the timer does not catch up a missed night" || bad "no Persistent=false: $timer"
printf '%s\n' "$timer" | grep -qx "OnCalendar=Mon,Wed \*-\*-\* 22:00:00" && ok "the timer fires when the window opens, on the days listed" || bad "OnCalendar: $timer"
printf '%s\n' "$service" | grep -q '^ExecCondition=".*/medha" nightly due --project atlas --vault ".*"$' \
  && ok "the service asks medha nightly due first" || bad "ExecCondition: $service"
printf '%s\n' "$service" | grep -q '^ExecStart=".*/medha" run --project atlas --preset night --vault ".*"$' \
  && ok "the service runs the native night preset" || bad "ExecStart: $service"
printf '%s\n' "$service" | grep -qxF "WorkingDirectory=$tmp/repo" \
  && ok "the service starts in the project repository" || bad "WorkingDirectory: $service"
for key in MAX_MINUTES MAX_TASKS ORDER PROJECT; do
  printf '%s\n' "$service" | grep -qF "$key=" && bad "stale $key: $service" || ok "the service no longer embeds $key"
done

out="$("$medha" nightly timer --project atlas 2>&1)"; rc=$?
units="$XDG_CONFIG_HOME/systemd/user"
if [ "$rc" = 0 ] && [ -f "$units/medha-night-atlas.service" ] && [ -f "$units/medha-night-atlas.timer" ]; then
  ok "timer writes both units under $XDG_CONFIG_HOME/systemd/user"
else
  bad "timer wrote nothing: rc=$rc out=$out"
fi
for cmd in "systemctl --user daemon-reload" "systemctl --user enable --now medha-night-atlas.timer" "systemctl --user list-timers medha-night-atlas.timer"; do
  printf '%s\n' "$out" | grep -qxF "$cmd" && ok "timer prints: $cmd" || bad "timer does not print: $cmd"
done

contract atlas
"$medha" nightly timer --print --project atlas >/dev/null 2>&1; rc=$?
[ "$rc" = 2 ] && ok "timer refuses a project with no window" || bad "timer without a window gave $rc"

contract atlas "night: 22:00-06:00"
mkdir -p "$tmp/vault/medha/atlas/.medha/night"
: > "$tmp/vault/medha/atlas/.medha/night/digest-2026-12-13.md"
: > "$tmp/vault/medha/atlas/.medha/night/digest-2026-12-14.md"
out="$("$medha" nightly status --project atlas --now "2026-12-14 12:00" 2>&1)"
for line in "window: 22:00-06:00" "next: 2026-12-14 22:00" "lease: none"; do
  printf '%s\n' "$out" | grep -qxF "$line" && ok "status prints $line" || bad "status lacks $line: $out"
done
printf '%s\n' "$out" | grep -q "^digest: .*/\.medha/night/digest-2026-12-14\.md$" && ok "status names the last digest" || bad "status digest: $out"

mkdir -p "$tmp/vault/medha/atlas/notes"
: > "$tmp/vault/medha/atlas/notes/run-native.md"
echo "pid 123 · since 2026-12-14 22:00" > "$tmp/vault/medha/atlas/.medha/run.lock"
out="$("$medha" nightly status --project atlas 2>&1)"
for line in "runner: medha run --preset night" "lease: pid 123 · since 2026-12-14 22:00"; do
  printf '%s\n' "$out" | grep -qxF "$line" && ok "status prints $line" || bad "status lacks $line: $out"
done
printf '%s\n' "$out" | grep -q '^digest: .*/notes/run-native.md$' && ok "status prefers a native digest" || bad "status digest: $out"

"$medha" nightly due --project atlas --retry 30 >/dev/null 2>&1; rc=$?
[ "$rc" = 2 ] && ok "due refuses the guard-only --retry" || bad "due accepted --retry, exit $rc"

chmod 000 "$tmp/vault/medha/atlas/loop.md"
out=$("$medha" nightly due --project atlas --now "2026-12-14 23:00" 2>&1); rc=$?
chmod 644 "$tmp/vault/medha/atlas/loop.md"
if [ "$rc" != 0 ] && [ "$rc" != 7 ] && ! printf '%s' "$out" | grep -q "no night window declared"; then
  ok "a loop.md that cannot be read surfaces the error, not a missing window"
else
  bad "an unreadable loop.md read as no window: rc=$rc out=$out"
fi

[ "$fails" -eq 0 ] && echo "all night due tests passed" || { echo "$fails failure(s)"; exit 1; }
