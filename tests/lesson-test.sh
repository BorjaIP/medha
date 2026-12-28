#!/usr/bin/env bash
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/tests/shims}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
vault="$tmp/vault"
export XDG_CONFIG_HOME="$tmp/config"
export XDG_STATE_HOME="$tmp/state"
export MEDHA_REPOS="$tmp/repos"
export NO_COLOR=1
mkdir -p "$vault/medha/atlas" "$tmp/config/medha"
printf -- '---\nvault: %s\ndelivery:\n---\n' "$vault" > "$tmp/config/medha/config.md"

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }
review() { bash "$MEDHA_SCRIPTS/medha-review.sh" "$@"; }

board="$vault/medha/atlas/project.md"
lessons="$vault/medha/atlas/notes/lessons.md"
{
  printf -- '---\ntitle: atlas\nproject: atlas\nstatus: active\n---\n\n# atlas\n\n'
  for slug in add-export fix-login old-forgotten old-ruled; do
    printf -- '- [ ] #task owner::agent status::review priority::high type::feature slug::%s\n' "$slug"
    printf '  **Title:** Title of %s\n  **Trace:** commit abc1234\n' "$slug"
  done
} > "$board"

cp "$board" "$tmp/before.md"
out="$(review --accept atlas add-export 2>&1)"; rc=$?
want='closing a task needs a lesson: --lesson "<what you would want to know next time>"'
[ "$rc" = 9 ] && [ "${out#*: }" = "$want" ] && cmp -s "$board" "$tmp/before.md" && [ ! -e "$lessons" ] \
  && ok "done without --lesson exits 9 and the task stays in review" \
  || bad "expected 9 and an untouched board (rc=$rc): $out"

out="$(review --accept atlas add-export --lesson '   ' 2>&1)"; rc=$?
[ "$rc" = 9 ] && cmp -s "$board" "$tmp/before.md" \
  && ok "a blank lesson is no lesson" || bad "a blank lesson closed the task (rc=$rc): $out"

out="$(review --accept atlas add-export --lesson '  title of ADD-EXPORT. ' 2>&1)"; rc=$?
[ "$rc" = 9 ] && cmp -s "$board" "$tmp/before.md" && printf '%s' "$out" | grep -q "restates the title" \
  && ok "a lesson that restates the title is refused" || bad "the title passed as a lesson (rc=$rc): $out"

first='A fixture that asserts on the exit code must also assert on the message.'
out="$(MDN_NOW="2026-12-05 10:00" review --accept atlas add-export --lesson "$first" 2>&1)"; rc=$?
[ "$rc" = 0 ] && grep -qxF -- "- 2026-12-05 · \`add-export\` · $first" "$lessons" \
  && [ "$(head -n 1 "$lessons")" = "# Lessons" ] \
  && ok "the lesson is appended with date and slug under a header" \
  || bad "no lesson block (rc=$rc): $out $(cat "$lessons" 2>/dev/null)"
grep -qxF '  **Trace:** commit abc1234 · lesson: [[notes/lessons#add-export]]' "$board" \
  && ok "the Trace line links the lesson" || bad "no link on the Trace: $(grep -F 'Trace' "$board")"

cp "$lessons" "$tmp/lessons-before.md"
second='Read the <name> placeholder before closing a login fix.'
out="$(MDN_NOW="2026-12-07 10:00" review --accept atlas fix-login --lesson "$second" 2>&1)"; rc=$?
size="$(wc -c < "$tmp/lessons-before.md")"
[ "$rc" = 0 ] && head -c "$size" "$lessons" | cmp -s - "$tmp/lessons-before.md" \
  && [ "$(grep -c '^- ' "$lessons")" = 2 ] \
  && grep -qF -- "- 2026-12-07 · \`fix-login\` · Read the \`<name>\` placeholder" "$lessons" \
  && ok "a second close appends a second block without touching the first" \
  || bad "the file was rewritten (rc=$rc): $(cat "$lessons")"

forgotten='Never trust a cache that nobody can clear by hand.'
ruled='Always pin the clock in a test that compares dates.'
MDN_NOW="2026-11-27 10:00" review --accept atlas old-forgotten --lesson "$forgotten" >/dev/null 2>&1
MDN_NOW="2026-11-27 10:00" review --accept atlas old-ruled --lesson "$ruled" >/dev/null 2>&1

out="$(MDN_NOW="2026-12-07 12:00" review --weekly atlas 2>&1)"; rc=$?
week="$(printf '%s\n' "$out" | sed '/^candidates for a rule:$/,$d')"
rest="$(printf '%s\n' "$out" | sed -n '/^candidates for a rule:$/,$p')"
[ "$rc" = 0 ] && printf '%s' "$week" | grep -qF '2026-12-05 · add-export' \
  && ! printf '%s' "$week" | grep -qF 'old-forgotten' \
  && printf '%s' "$rest" | grep -qF '2026-11-27 · old-forgotten' \
  && ! printf '%s' "$rest" | grep -qF 'add-export' \
  && ok "a recent lesson is this week; an old one is a candidate for a rule" \
  || bad "wrong weekly view (rc=$rc): $out"

mkdir -p "$vault/medha/atlas/docs"
printf '# Protocol\n\nAlways pin the clock in a\ntest that compares dates.\n' > "$vault/medha/atlas/docs/protocol.md"
out="$(MDN_NOW="2026-12-07 12:00" review --weekly atlas 2>&1)"; rc=$?
rest="$(printf '%s\n' "$out" | sed -n '/^candidates for a rule:$/,$p')"
[ "$rc" = 0 ] && ! printf '%s' "$rest" | grep -qF 'old-ruled' && printf '%s' "$rest" | grep -qF 'old-forgotten' \
  && ok "a lesson quoted in docs/protocol.md is not a candidate" || bad "still a candidate (rc=$rc): $out"

repo="$tmp/repos/atlas"
mkdir -p "$repo"
git -C "$repo" init -q
printf 'Never trust a cache that nobody should rely on.\n' > "$repo/loop.md"
sed -i.bak "s|^status: active|status: active\\
repo: $repo|" "$board"
out="$(MDN_NOW="2026-12-07 12:00" review --weekly atlas 2>&1)"; rc=$?
[ "$rc" = 0 ] && ! printf '%s' "$out" | grep -qF 'old-forgotten' \
  && ok "the first six words in the repository's loop.md count too" || bad "still a candidate (rc=$rc): $out"

out="$(MDN_NOW="2027-03-01 12:00" review --weekly atlas 2>&1)"; rc=$?
[ "$rc" = 0 ] && printf '%s\n' "$out" | grep -qx 'no lessons this week' \
  && ok "a quiet week says so and exits 0" || bad "expected 'no lessons this week' (rc=$rc): $out"

quay="$vault/medha/harbor/project.md"
kept="$vault/medha/harbor/notes/lessons.md"
work="$tmp/repos/harbor"
mkdir -p "$vault/medha/harbor/notes" "$work"
git -C "$work" init -q
git -C "$work" -c user.name=t -c user.email=t@example.com commit -q --allow-empty -m base
git -C "$work" update-ref refs/remotes/origin/main HEAD
sha="$(git -C "$work" rev-parse --short HEAD)"
{
  printf -- '---\ntitle: harbor\nproject: harbor\nstatus: active\nrepo: %s\n---\n\n# harbor\n\n' "$work"
  for slug in by-done by-accept; do
    printf -- '- [ ] #task owner::agent status::review priority::high type::feature slug::%s\n' "$slug"
    printf '  **Title:** Title of %s\n  **Trace:** branch feat/open\n' "$slug"
  done
  printf -- '- [ ] #task owner::agent status::review priority::high type::feature slug::landed\n'
  printf '  **Title:** Title of landed\n  **Run:** verified 2026-12-07 08:00 · outcome passed · sha:%s\n' "$sha"
  printf '  **Trace:** feat(run): ship it in commit %s\n' "$sha"
} > "$quay"
printf '# Lessons\n\n- 2026-12-01 · `seed` · Keep this line as it is.\n' > "$kept"
cp "$quay" "$tmp/quay-before.md"
cp "$kept" "$tmp/kept-before.md"
untouched() { cmp -s "$quay" "$tmp/quay-before.md" && cmp -s "$kept" "$tmp/kept-before.md"; }
done_task() { "${MEDHA_BIN:?MEDHA_BIN is required}" done "$1" --project harbor --lesson "$2"; }

for subject in 'feat(run): add a runner' 'fix: typo' 'refactor(cli)!: drop the old flag'; do
  out="$(done_task by-done "$subject" 2>&1)"; rc=$?
  [ "$rc" = 9 ] && untouched && printf '%s' "$out" | grep -q "commit subject: say what you would want to know next time" \
    && ok "done refuses '$subject' as a lesson" || bad "done took '$subject' (rc=$rc): $out"
  out="$(review --accept harbor by-accept --lesson "$subject" 2>&1)"; rc=$?
  [ "$rc" = 9 ] && untouched && printf '%s' "$out" | grep -q "commit subject: say what you would want to know next time" \
    && ok "accept refuses '$subject' as a lesson" || bad "accept took '$subject' (rc=$rc): $out"
done

out="$(review --accept harbor landed 2>&1)"; rc=$?
[ "$rc" = 0 ] && grep -qF -- "\`landed\` · feat(run): ship it in commit $sha" "$kept" \
  && ok "a merged task closed without --lesson still records its Trace" \
  || bad "the merged close changed (rc=$rc): $out $(cat "$kept")"

sentence='Note: check the lock directory first'
out="$(done_task by-done "$sentence" 2>&1)"; rc=$?
[ "$rc" = 0 ] && grep -qF -- "\`by-done\` · $sentence" "$kept" \
  && ok "done takes a sentence with a colon" || bad "done refused a sentence (rc=$rc): $out"
out="$(review --accept harbor by-accept --lesson "$sentence" 2>&1)"; rc=$?
[ "$rc" = 0 ] && grep -qF -- "\`by-accept\` · $sentence" "$kept" \
  && ok "accept takes a sentence with a colon" || bad "accept refused a sentence (rc=$rc): $out"

if [ "$fails" -gt 0 ]; then echo "$fails check(s) failed"; exit 1; fi
echo "lesson-test.sh passes"
