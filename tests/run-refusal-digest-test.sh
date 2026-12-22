#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"

dir="${note%/*}"
task backlog high t-ok ' budget::5m' | proj 5
refused() {
  local id="$1" code="$2" reason="$3" digest="$dir/notes/run-$1.md"
  shift 3
  out="$(MEDHA_RUN="$id" in_repo run --project atlas "$@" -- "${driver[@]}")"; rc=$?
  [ "$rc" = "$code" ] && [[ "$out" == *"$reason"* ]] && [ ! -s "$LOG" ] &&
    [ -f "$digest" ] && grep -Fxq "Exit code: $code" "$digest" && grep -Fq "$reason" "$digest"
  check "$id refusal records its reason and preserves exit $code" "$?"
}

MEDHA_BASELINE=false refused preflight 8 "fail baseline green: 'false' exited 1"
cp "$tmp/bin/gh" "$tmp/gh"
printf '#!/usr/bin/env bash\nexit 1\n' > "$tmp/bin/gh"
refused login 6 "gh auth status failed"
mv "$tmp/gh" "$tmp/bin/gh"
mv "$tmp/origin.git" "$tmp/offline.git"
refused fetch 6 "git fetch origin failed"
mv "$tmp/offline.git" "$tmp/origin.git"
refused base 6 'the base branch `missing`' --base missing
mkdir -p "$dir/.medha"
printf 'pid %s · since 2026-01-01 00:00\n' "$$" > "$dir/.medha/run.lock"
refused busy 6 "another medha run holds this project"
mv "$dir/.medha/run.lock" "$tmp/lease"
mv "$dir/verify.md" "$tmp/verify"
printf 'written-by: agent\ncommand: true\n' > "$dir/verify.md"
refused trust 6 "the acceptance command is not trusted"
mv "$tmp/verify" "$dir/verify.md"

out="$(MEDHA_RUN=quiet in_repo run --project atlas --no-digest --base missing -- true)"
[ "$?" = 6 ] && [ ! -e "$dir/notes/run-quiet.md" ]
check "--no-digest suppresses the refusal note" "$?"
out="$(MEDHA_RUN=dry in_repo run --project atlas --dry-run --harness undeclared)"
[ "$?" != 0 ] && [ ! -e "$dir/notes/run-dry.md" ]
check "a refused dry run writes nothing" "$?"
out="$(MEDHA_RUN=unknown in_repo run --project unknown -- true)"
[ "$?" != 0 ] && [ ! -e "$MEDHA_VAULT/medha/unknown" ] && [ ! -e "$dir/notes/run-unknown.md" ]
check "an unknown project writes nothing" "$?"

printf 'personal\n' > "$dir/notes/run-owned.md"
(cd "$repo" && MEDHA_RUN=owned "$bin" run --project atlas --base missing -- true) 2>"$tmp/error"
[ "$?" = 6 ] && grep -Fq 'the base branch `missing`' "$tmp/error" &&
  grep -Fq 'cannot write run digest' "$tmp/error" && grep -Fxq personal "$dir/notes/run-owned.md"
check "a digest failure warns on stderr without masking the refusal" "$?"

digest="$dir/notes/run-normal.md"
out="$(MEDHA_RUN=normal in_repo run --project atlas --no-pr -- "${driver[@]}")"
[ "$?" = 0 ] && [ "${out##*$'\n'}" = "$digest" ] && grep -Fq '| t-ok | review |' "$digest" &&
  ! grep -Fq 'Refused:' "$digest"
check "a started run still reports attempts and prints its note path" "$?"
finish "all refusal digest checks passed"
