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
finish "all driver checks passed"
