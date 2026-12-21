#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"

dir="${note%/*}"
export MEDHA_RUN=morning
digest="$dir/notes/run-morning.md"
{
  task backlog high t-ok ' budget::5m'
  task backlog medium t-fail ' budget::5m'
  task backlog low t-skip ''
} | proj 5
cat > "$tmp/meter.sh" <<'DRIVER'
#!/usr/bin/env bash
echo '{"type":"assistant","message":{"id":"m1","usage":{"input_tokens":11},"content":[{"type":"tool_use","id":"t1","name":"Read"}]}}'
if [ "$1" != t-fail ]; then
  for i in 1 2; do
    "$MEDHA_SHIM_BIN" add "Finding $i" --slug "$1-$i" --project atlas --discovered-by "$1"
  done
fi
exec "$(dirname "$0")/driver.sh" "$1"
DRIVER
chmod +x "$tmp/meter.sh"
run=(run --project atlas --tasks 3 -- "$tmp/meter.sh" '{slug}' private-argument)
lint_before="$("$bin" lint --all 2>&1)"
out="$(in_repo "${run[@]}")"
[ "$?" = 0 ] && [ "${out##*$'\n'}" = "$digest" ] && [ -f "$digest" ]
check "stdout ends with the run note path" "$?"
grep -Fq '| t-ok | review |' "$digest" && grep -Fq '| task/t-ok | https://github.com/o/r/pull/7 | red |' "$digest" &&
  grep -Fq '| t-fail | blocked | driver exited 3 | task/t-fail |' "$digest" &&
  grep -Fq '| t-skip | skipped | no budget |' "$digest"
check "attempts, traces, reasons and baselines" "$?"
grep -Eq '22 tokens, [0-9]+s wall, 2 calls' "$digest"; check "usage sums both drivers" "$?"
grep -q '^Run ID: morning$' "$digest" && grep -q '^Start: [0-9]' "$digest" && grep -q '^End: [0-9]' "$digest"
check "run id and timestamps" "$?"
grep -q 'meter.sh' "$digest" && grep -q 'drained' "$digest" && ! grep -Ei '^#.*(closed|done)|private-argument' "$digest"
check "stop and program only, no closure headings" "$?"
sed -n '/^## Discovered/,/^## Needs you/p' "$digest" | grep -cE 't-ok-[12].*Finding [12].*t-ok' | grep -qx 2
check "two findings with title and source" "$?"
sed -n '/^## Needs you/,$p' "$digest" | grep -q 't-ok' && sed -n '/^## Needs you/,$p' "$digest" | grep -q 't-fail.*driver exited 3.*retry'
check "review and blocked actions" "$?"
lint_after="$("$bin" lint --all 2>&1)" && [ "$lint_before" = "$lint_after" ]; check "vault lint" "$?"
in_repo run --project atlas -- true >/dev/null && [ "$(grep -c '^## Discovered' "$digest")" = 1 ] && ! grep -q 'meter.sh' "$digest"
check "same id replaces the digest" "$?"

printf -- '---\nproject: atlas\ndiscovered: 1/1\n---\n' > "$dir/loop.md"
task backlog high t-cap ' budget::5m' | proj 5
MEDHA_RUN=capped in_repo "${run[@]}" >/dev/null && grep -q 'discovered-capped: 1' "$dir/notes/run-capped.md"
check "1/1 cap refusal counted" "$?"
task backlog high t-quiet ' budget::5m' | proj 5
MEDHA_RUN=quiet in_repo run --project atlas --no-pr -- "${driver[@]}" >/dev/null &&
  grep -q 'unknown tokens, .*unknown calls' "$dir/notes/run-quiet.md" && grep -q 'discovered-capped: 0' "$dir/notes/run-quiet.md"
check "missing usage is unknown; other runs do not count" "$?"
task backlog high t-shell ' budget::5m' | proj 5
MEDHA_RUN=shell in_repo run --project atlas --no-pr -- "ARG=/private/private-argument '$tmp/driver.sh' {slug}" >/dev/null &&
  grep -q '^Command: shell$' "$dir/notes/run-shell.md" && ! grep -q 'private-argument' "$dir/notes/run-shell.md"
check "a shell assignment is not a program name" "$?"
for flag in --dry-run --no-digest; do
  MEDHA_RUN=omit in_repo run --project atlas "$flag" -- true >/dev/null && [ ! -e "$dir/notes/run-omit.md" ]
  check "$flag writes no digest" "$?"
done
printf "personal\n" > "$dir/notes/run-owned.md"
MEDHA_RUN=owned in_repo run --project atlas -- true >/dev/null && grep -qx personal "$dir/notes/run-owned.md"
check "unrelated notes are never overwritten" "$?"
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-recovery.sh"
finish "run digest checks passed"
