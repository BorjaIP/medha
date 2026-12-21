#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"

config="$XDG_CONFIG_HOME/medha/config.md"
task backlog high t-first ' budget::5m' | proj 5
run() { in_repo run --project atlas --no-pr "$@"; }
run --dry-run -- "${driver[@]}" | grep -q 't-first ->'
check "a config without drivers still schedules an ad hoc command" "$?"
cp "$config" "$tmp/base"
declare_driver() {
  cp "$tmp/base" "$config"
  printf 'drivers:\n  %s:\n    command: %s\n' "$1" "$2" >> "$config"
}
declare_driver alien true
out="$(in_repo harness list)"
[ "$?" = 2 ] && [[ "$out" == *"config.md:3"* ]]
check "unknown harness identifies the line" "$?"
declare_driver hermes 'stub {bad}'
out="$(run --harness hermes)"
[ "$?" = 2 ] && [[ "$out" == *"config.md:4"* ]]
check "unknown placeholder refused" "$?"
declare_driver hermes 'stub --api-key private-value'
out="$(in_repo harness list)"
[ "$?" = 2 ] && [[ "$out" == *"secret"* && "$out" != *"private-value"* ]]
check "secret refused without echoing it" "$?"

cat > "$tmp/bin/hermes-stub" <<'STUB'
#!/usr/bin/env bash
[ "$#" = 5 ] && [ "$2" = "$(pwd -P)" ] && [ -f "$3" ] && [ "$4" = "two words" ] && [ "$5" = "model {slug}" ] || exit 1
exec "$DRIVER" "$1"
STUB
export DRIVER="$tmp/driver.sh"
chmod +x "$tmp/bin/hermes-stub"
declare_driver hermes 'hermes-stub {slug} {worktree} {brief} "two words" {model}'
echo '    quota: limit|quota' >> "$config"
out="$(in_repo harness list)"
[ "$?" = 0 ] && [[ "$out" == *'hermes'*'{model}'*'limit|quota'* ]]
check "harness list shows the command and quota" "$?"
out="$(run --harness hermes)"
[ "$?" = 2 ] && [[ "$out" == *"--model"* ]] && [ ! -e "$repo/.medha" ]
check "missing model refused before start" "$?"
out="$(run --harness hermes --model x -- true)"
[ "$?" = 2 ] && [ "$(status_of t-first)" = status::backlog ]
check "harness and ad hoc command conflict" "$?"
out="$(MEDHA_RUN=driver run --harness hermes --model 'model {slug}')"
[ "$?" = 0 ] && [ "$(status_of t-first)" = status::review ] && block t-first | grep -q 'harness hermes'
check "Hermes receives literal arguments and reaches review" "$?"
[[ "$out" == *"unknown"* ]] && block t-first | grep -q 'spent unknown tokens'
check "unknown usage produces a warning" "$?"
digest="${note%/*}/notes/run-driver.md"
grep -Fxq 'Command: hermes-stub' "$digest" && ! grep -Eq 'two words|model \{slug\}' "$digest"
check "the digest names the driver without its arguments" "$?"

task backlog high t-second ' budget::5m' | proj 5
cat > "$tmp/one word" <<'STUB'
#!/usr/bin/env bash
echo '{"usage":{"input_tokens":8,"output_tokens":5}}'
exec "$DRIVER" "$MEDHA_TASK"
STUB
chmod +x "$tmp/one word"
declare_driver hermes "'$tmp/one word'"
out="$(MEDHA_RUN=spaces run --harness hermes)"
[ "$?" = 0 ] && [[ "$out" != *"unknown"* ]] && block t-second | grep -q 'spent 13 tokens'
check "a single executable with spaces runs directly and reports usage" "$?"
grep -Fxq 'Command: one word' "${note%/*}/notes/run-spaces.md"
check "the digest keeps spaces in a driver basename" "$?"

printf "  codex:\n    command: '%s/one word'\n  cursor:\n    command: true\n" "$tmp" >> "$config"
runs="${note%/*}/.medha/runs"
sha="$(git -C "$repo" rev-parse HEAD)"
record() {
  printf '**Run:** {"id":"%s","started":"2026-10-01 09:00","created":1,"pid":%s,"repo":"repo","base":"main","tasks":2,"parallel":2,"no_pr":true,"harness":"%s"}\n' "$1" "$2" "$3"
}
{
  record wave "$$" hermes
  for slug in t-a t-b; do
    echo "**Worker:** $slug · started · pgid 0 · 2026-10-01 09:00 · base $sha"
  done
  echo "**Worker:** t-a · driver · pgid 42 · 2026-10-01 09:01 · identity x"
} > "$runs/wave.md"
{
  record sleeping 999999 codex
  echo "**Worker:** t-c · started · pgid 0 · 2026-10-01 09:00 · base $sha"
  echo "**Worker:** t-c · driver · pgid 42 · 2026-10-01 09:01 · identity x"
  echo "**Worker:** t-c · paused · pgid 0 · 2026-10-01 09:02 · quota · wake 1234"
} > "$runs/sleeping.md"
record orphan 999999 opencode > "$runs/orphan.md"
mkdir -p "$MEDHA_VAULT/medha/other/.medha/runs"
printf -- '---\nproject: other\n---\n' > "$MEDHA_VAULT/medha/other/project.md"
{
  echo '**Run:** {"id":"spaces","started":"2026-10-01 09:00","created":2,"pid":1,"repo":"repo","base":"main","tasks":1,"goal":{"slug":"t-goal","limit":2},"no_pr":true,"harness":"hermes"}'
  echo "**Stop:** 2026-10-01 09:01"
} > "$MEDHA_VAULT/medha/other/.medha/runs/spaces.md"
: > "$GHLOG"
cp -R "$MEDHA_VAULT" "$tmp/before"
out="$(in_repo status --agents)"
[ "$?" = 0 ] && [[ "$out" == *"atlas hermes"*"spaces"*"tasks"*"t-second"*"review"*"13 tokens"*"stop=tasks"*"needs-person=yes"* && "$out" != *"t-first"* ]]
check "last completed run joins its digest and usage, not older history" "$?"
[[ "$out" == *"atlas hermes"*"wave"*"t-a"*"driver"*"atlas hermes"*"wave"*"t-b"*"started"* ]]
check "parallel workers retain separate current phases" "$?"
[[ "$out" == *"atlas codex"*"sleeping"*"t-c"*"paused"* && "$out" == *"atlas cursor idle"* && "$out" == *"atlas opencode"*"orphan"*"interrupted"* ]]
check "shared executable labels, idle declarations and interrupted undeclared runs are distinct" "$?"
in_repo status --agents --json | python3 -c '
import json, sys
rows = json.load(sys.stdin)["agents"]
other = [row for row in rows if row["project"] == "other" and row["harness"] == "hermes"]
assert len(other) == 1
goal = other[0]
assert (goal["mode"], goal["slug"], goal["state"], goal["stop"]) == ("goal", "t-goal", "last", "unknown")
assert goal["evidence"].endswith("other/.medha/runs/spaces.md")
assert [r["slug"] for r in rows if r.get("id") == "wave" and r["state"] == "running"] == ["t-a", "t-b"]
'
check "JSON keeps identical IDs in different projects separate and reports goals before launch" "$?"
in_repo status --agents --check >/dev/null
[ "$?" != 0 ] && [ ! -s "$GHLOG" ] && diff -r "$tmp/before" "$MEDHA_VAULT"
check "agent status excludes check, writes nothing and never queries the forge" "$?"
mv "${note%/*}/notes/run-spaces.md" "$tmp/missing"
out="$(in_repo status --agents)"
echo "$out" | grep -q 'spaces.*13 tokens.*stop=unknown.*needs-person=unknown' && echo "$out" | grep -q 'sleeping.*spend=unknown'
check "missing digest preserves recorded usage and missing evidence is unknown" "$?"
finish "all driver checks passed"
