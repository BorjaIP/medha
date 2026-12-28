#!/usr/bin/env bash
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/tests/shims}"
script="$MEDHA_SCRIPTS/medha-start.sh"
lint="$MEDHA_SCRIPTS/medha-lint.sh"
fixture="$root/tests/fixtures/plugin/project.md"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
export XDG_STATE_HOME="$tmp/state"

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }
check() { [ "$2" = 0 ] && ok "$1" || bad "$1"; }

cp "$fixture" "$tmp/project.md"

out="$(bash "$script" "$tmp/project.md" reminders "started 2026-12-01 09:00 · repo owner/name · branch main" 2>&1)"; rc=$?
[ "$rc" = 0 ]; check "start exits 0 on a backlog task" "$?"
grep -q '^\- \[ \] #task .*status::in-progress .*slug::reminders$' "$tmp/project.md"
check "the task is now in-progress" "$?"
grep -qE '^  \*\*Run:\*\* started 2026-12-01 09:00 · repo owner/name · branch main( · harness:[a-z-]+)?( · checkout:[^ ]+)?$' "$tmp/project.md"
check "the Run line carries the stamp, the repo and the branch" "$?"

[ "$(grep -c 'slug::reminders' "$tmp/project.md")" = 1 ]; check "the block is not duplicated" "$?"
[ "$(grep -c 'status::in-progress' "$tmp/project.md")" = 5 ]; check "only one task changed state" "$?"

address="$tmp/address"
mkdir -p "$address"
printf -- '---\ntitle: address\nproject: address\nstatus: active\n---\n\n- [ ] #task owner::agent status::backlog priority::high type::fix slug::body\n  **Title:** body\n' > "$address/project.md"
cp "$address/project.md" "$tmp/address-before.md"
out="$(bash "$script" "$address/project.md" body --run "error: the following required arguments were not provided" 2>&1)"; rc=$?
[ "$rc" = 2 ] && printf '%s\n' "$out" | grep -qF 'names no repo and no branch'
check "a --run body that is a command's error is refused with exit 2" "$?"
cmp -s "$address/project.md" "$tmp/address-before.md"; check "the refused body writes nothing" "$?"
out="$(bash "$script" "$address/project.md" body --run "started 2026-12-01 09:00 · repo owner/name" 2>&1)"; rc=$?
[ "$rc" = 2 ] && printf '%s\n' "$out" | grep -qF 'names no branch'
check "a --run body with no branch is refused and names the branch" "$?"
bash "$script" "$address/project.md" body --run "started 2026-12-01 09:00 · repo owner/name · branch main" >/dev/null 2>&1; rc=$?
[ "$rc" = 0 ] && grep -qF 'repo owner/name · branch main' "$address/project.md"
check "a body that names a repo and a branch starts" "$?"

cp "$tmp/project.md" "$tmp/before.md"
bash "$script" "$tmp/project.md" reminders --resume >/dev/null 2>&1
cmp -s "$tmp/project.md" "$tmp/before.md"; check "start --resume is idempotent" "$?"

grep 'slug::reminders$' "$tmp/project.md" > "$tmp/line-before"
out="$(bash "$script" "$tmp/project.md" reminders 2>&1 >/dev/null)"; rc=$?
[ "$rc" = 3 ]; check "a second start on an in-progress task exits 3" "$?"
printf '%s\n' "$out" | grep -qF 'reminders is already in progress (pass --resume to take it over)'
check "the refusal names --resume" "$?"
cmp -s "$tmp/project.md" "$tmp/before.md"; check "the refused second start writes nothing" "$?"
bash "$script" "$tmp/project.md" reminders --resume >/dev/null 2>&1; rc=$?
[ "$rc" = 0 ]; check "the same start with --resume exits 0" "$?"
grep 'slug::reminders$' "$tmp/project.md" | cmp -s - "$tmp/line-before"
check "--resume leaves the status line unchanged" "$?"
cmp -s "$tmp/project.md" "$tmp/before.md"; check "--resume leaves the task byte-identical" "$?"
[ ! -e "$tmp/logs" ]; check "--resume logs nothing" "$?"

race="$tmp/race"
mkdir -p "$race"
printf -- '---\ntitle: race\nproject: race\nstatus: active\n---\n\n- [ ] #task owner::agent status::backlog priority::high type::feature slug::contested\n  **Title:** contested\n' > "$race/project.md"
for n in 1 2 3 4 5; do
  ( bash "$script" "$race/project.md" contested >/dev/null 2>&1; echo "$?" > "$race/rc-$n" ) &
done
wait
[ "$(cat "$race"/rc-* | sort -n | tr '\n' ' ')" = "0 3 3 3 3 " ]
check "of five simultaneous starts exactly one wins" "$?"

cp "$tmp/project.md" "$tmp/before.md"
bash "$script" "$tmp/project.md" login-timeout >/dev/null 2>&1; rc=$?
[ "$rc" = 3 ]; check "a done task is refused with exit 3" "$?"
cmp -s "$tmp/project.md" "$tmp/before.md"; check "the refused call changes nothing" "$?"
bash "$script" "$tmp/project.md" login-timeout --resume >/dev/null 2>&1; rc=$?
[ "$rc" = 3 ]; check "--resume does not revive a done task" "$?"
cmp -s "$tmp/project.md" "$tmp/before.md"; check "the refused resume changes nothing" "$?"

bash "$script" "$tmp/project.md" no-such-task >/dev/null 2>&1; rc=$?
[ "$rc" = 1 ]; check "an unknown slug exits 1" "$?"
bash "$script" "$tmp/project.md" Not_A_Slug >/dev/null 2>&1; rc=$?
[ "$rc" = 2 ]; check "a non-kebab slug exits 2" "$?"
bash "$script" >/dev/null 2>&1; rc=$?
[ "$rc" = 2 ]; check "no arguments exits 2" "$?"

bash "$lint" "$tmp/project.md" >/dev/null 2>&1; rc=$?
[ "$rc" = 0 ]; check "the board still lints clean" "$?"

wip="$tmp/wip"
mkdir -p "$wip"
{
  printf -- '---\ntitle: wip\nproject: wip\nstatus: active\n---\n\n# wip\n\n'
  for n in one two three four five; do
    printf -- '- [ ] #task owner::agent status::review priority::low type::chore slug::rev-%s\n' "$n"
    printf '  **Title:** in review %s\n  **Trace:** commit abc1234\n' "$n"
  done
  printf -- '- [ ] #task owner::agent status::backlog priority::high type::feature slug::sixth\n  **Title:** sixth\n'
  printf -- '- [ ] #task owner::agent status::backlog priority::high type::feature slug::seventh\n  **Title:** seventh\n'
  printf -- '- [ ] #task owner::me status::backlog priority::high type::chore slug::mine\n  **Title:** mine\n'
} > "$wip/project.md"

cp "$wip/project.md" "$tmp/wip-before.md"
out="$(bash "$script" "$wip/project.md" sixth 2>&1)"; rc=$?
[ "$rc" = 7 ]; check "with five in review a sixth agent task exits 7" "$?"
cmp -s "$wip/project.md" "$tmp/wip-before.md"; check "the refused start changes nothing" "$?"
[ ! -e "$wip/logs" ]; check "the refused start logs nothing" "$?"
printf '%s\n' "$out" | grep -q 'rev-one, rev-two, rev-three, rev-four, rev-five'
check "the refusal lists the slugs in review" "$?"
printf '%s\n' "$out" | grep -q 'medha queue wip'
check "the refusal names the command that lists the queue" "$?"

bash "$script" "$wip/project.md" mine >/dev/null 2>&1; rc=$?
[ "$rc" = 0 ] && grep -q 'owner::me status::in-progress .*slug::mine$' "$wip/project.md"
check "a human task is never capped" "$?"

bash "$script" "$wip/project.md" sixth --override-wip "" >/dev/null 2>&1; rc=$?
[ "$rc" = 2 ]; check "an override without a reason is a usage error" "$?"

out="$(MDN_NOW="2026-12-07 10:00" bash "$script" "$wip/project.md" sixth --override-wip "hotfix" 2>&1)"; rc=$?
[ "$rc" = 0 ] && grep -q 'status::in-progress .*slug::sixth$' "$wip/project.md"
check "--override-wip starts the task" "$?"
grep -qx -- '- override-wip: sixth · hotfix · 2026-12-07' "$wip/logs/2026-12.md" 2>/dev/null
check "the override is in the month log with its reason" "$?"

bash "$script" "$wip/project.md" sixth --resume >/dev/null 2>&1; rc=$?
[ "$rc" = 0 ]; check "a resumed task is not held by the cap" "$?"

sed -i.bak 's/^status: active$/status: active\nreview_wip_cap: 6/' "$wip/project.md" && rm -f "$wip/project.md.bak"
bash "$script" "$wip/project.md" seventh >/dev/null 2>&1; rc=$?
[ "$rc" = 0 ] && grep -q 'status::in-progress .*slug::seventh$' "$wip/project.md"
check "review_wip_cap in the frontmatter raises the cap" "$?"
[ "$(grep -c 'override-wip' "$wip/logs/2026-12.md")" = 1 ]
check "a start under the cap logs no override" "$?"

guard="$tmp/guard"
mkdir -p "$guard"
{
  printf -- '---\ntitle: guard\nproject: guard\nstatus: active\n---\n\n# guard\n\n## Tasks\n\n'
  t='- [ ] #task owner::agent priority::high type::feature'
  printf -- '%s status::backlog slug::base\n  **Title:** base\n' "$t"
  printf -- '%s status::review slug::passed\n  **Title:** passed\n  **Run:** outcome passed\n' "$t"
  printf -- '%s status::backlog slug::waits blocked_by::base\n  **Title:** waits\n' "$t"
  printf -- '%s status::backlog slug::settled blocked_by::passed\n  **Title:** settled\n' "$t"
  printf -- '%s status::backlog slug::world blocked_by::external:legal\n  **Title:** world\n' "$t"
  printf -- '%s status::backlog slug::spent budget::2a\n  **Title:** spent\n  **Run:** one · back: no\n  **Rejected:** no\n' "$t"
  printf -- '%s status::backlog slug::last budget::2a\n  **Title:** last\n  **Run:** one · back: no\n' "$t"
  printf -- '%s status::backlog slug::garbled budget::lots\n  **Title:** garbled\n' "$t"
} > "$guard/project.md"
cp "$guard/project.md" "$tmp/guard-before.md"

refused() {
  local what="$1" want="$2" text="$3" out rc; shift 3
  out="$(bash "$script" "$guard/project.md" "$@" 2>&1)"; rc=$?
  [ "$rc" = "$want" ] && [[ $out == *"$text"* ]] && cmp -s "$guard/project.md" "$tmp/guard-before.md"
  check "$what is refused with exit $want and nothing is written" "$?"
}
refused "a blocked task" 3 "task 'waits' is waiting on: base (blocked_by)." waits
refused "a task waiting on the world" 3 "waiting on: external:legal" world
refused "a task with its attempts spent" 8 "refused: attempt 3 of 2" spent
refused "a spent task with --resume" 8 "refused: attempt 3 of 2" spent --resume
refused "an unreadable budget" 4 "task 'garbled': budget:: cannot read" garbled
for slug in settled last base; do
  bash "$script" "$guard/project.md" "$slug" >/dev/null 2>&1; rc=$?
  [ "$rc" = 0 ] && grep -q "status::in-progress slug::$slug" "$guard/project.md"
  check "$slug is neither blocked nor over budget and starts" "$?"
done
sed -i.bak '/slug::base$/s/in-progress/done/' "$guard/project.md"
bash "$script" "$guard/project.md" waits >/dev/null 2>&1; rc=$?
[ "$rc" = 0 ] && grep -q 'status::in-progress slug::waits' "$guard/project.md"
check "a task starts once its blocker is done" "$?"

tiers="$tmp/tiers"
mkdir -p "$tiers"
{
  printf -- '---\ntitle: tiers\nproject: tiers\nstatus: active\n---\n\n# tiers\n\n'
  t='- [ ] #task owner::agent priority::high type::feature'
  printf -- '%s status::backlog slug::sonnet-model model::sonnet\n  **Title:** sonnet ceiling\n' "$t"
  printf -- '%s status::backlog slug::sonnet-own model::sonnet\n  **Title:** sonnet own\n' "$t"
  printf -- '%s status::backlog slug::sonnet-blind model::sonnet\n  **Title:** sonnet blind\n' "$t"
  printf -- '%s status::backlog slug::earned model::sonnet\n  **Title:** earned\n  **Rejected:** 1 · commit abc1234 · resolved the conflict by deleting the test\n  **Rejected:** 2 · commit def5678 · edited the acceptance command\n' "$t"
  printf -- '%s status::backlog slug::garbled model::turbo\n  **Title:** garbled\n' "$t"
} > "$tiers/project.md"

out="$(bash "$script" "$tiers/project.md" sonnet-model --tier top 2>&1)"; rc=$?
[ "$rc" = 6 ] && printf '%s\n' "$out" | grep -qF 'the task allows model::sonnet and this run is top' \
  && printf '%s\n' "$out" | grep -qF 'pass --escalate'
check "a task with model::sonnet run on top is refused with exit 6" "$?"
grep -q 'status::backlog slug::sonnet-model' "$tiers/project.md"
check "the refused tier run writes nothing" "$?"

out="$(bash "$script" "$tiers/project.md" sonnet-model --tier opus --escalate "" 2>&1)"; rc=$?
[ "$rc" = 2 ] && printf '%s\n' "$out" | grep -qF -- '--escalate needs a reason'
check "--escalate without a one-line reason is a usage error" "$?"

out="$(bash "$script" "$tiers/project.md" sonnet-model --tier opus --escalate "just try it" 2>&1)"; rc=$?
[ "$rc" = 6 ] && printf '%s\n' "$out" | grep -qF '0 rejected attempt(s)'
check "an escalation with no failed fix behind it is refused" "$?"

out="$(bash "$script" "$tiers/project.md" sonnet-model --harness claude-code:opus 2>&1)"; rc=$?
[ "$rc" = 6 ] && printf '%s\n' "$out" | grep -qF 'this run is opus'
check "the model of --harness is the tier the run is on" "$?"

bash "$script" "$tiers/project.md" sonnet-own --tier sonnet >/dev/null 2>&1; rc=$?
[ "$rc" = 0 ] && grep -qF 'tier:sonnet>sonnet' "$tiers/project.md"
check "a run on the tier the task allows is written as a pair" "$?"

bash "$script" "$tiers/project.md" sonnet-blind >/dev/null 2>&1; rc=$?
[ "$rc" = 0 ] && grep -qF 'tier:sonnet>unknown' "$tiers/project.md"
check "a run whose tier nobody named records unknown, not a guess" "$?"

out="$(bash "$script" "$tiers/project.md" earned --tier opus --escalate "two fixes failed on sonnet" 2>&1)"; rc=$?
[ "$rc" = 0 ] && grep -qF 'tier:sonnet>opus' "$tiers/project.md" \
  && grep -qF 'escalate two fixes failed on sonnet' "$tiers/project.md"
check "two rejected attempts earn the escalation and its reason is recorded" "$?"

out="$(bash "$script" "$tiers/project.md" sonnet-model --tier turbo 2>&1)"; rc=$?
[ "$rc" = 2 ] && printf '%s\n' "$out" | grep -qF -- '--tier takes haiku|sonnet|opus|top'
check "a --tier that is not one of the four is a usage error" "$?"

out="$(bash "$script" "$tiers/project.md" garbled 2>&1)"; rc=$?
[ "$rc" = 4 ] && printf '%s\n' "$out" | grep -qF 'model:: cannot read "turbo"'
check "a model:: lint cannot read stops the launch with exit 4" "$?"

looped="$tmp/looped"
mkdir -p "$looped"
printf -- '---\ntitle: looped\nproject: looped\nstatus: active\n---\n\n# looped\n\n- [ ] #task owner::agent status::backlog priority::high type::chore slug::chore\n  **Title:** chore\n- [ ] #task owner::agent status::backlog priority::high type::chore slug::unset\n  **Title:** unset\n- [ ] #task owner::agent status::backlog priority::high type::chore slug::cheap model::haiku\n  **Title:** cheap\n' > "$looped/project.md"
printf -- '---\nproject: looped\nmodel: haiku\n---\n\n# Loop\n\n- blind:: it cannot see a bug the suite never covered\n' > "$looped/loop.md"
out="$(bash "$script" "$looped/project.md" chore --tier opus 2>&1)"; rc=$?
[ "$rc" = 6 ] && printf '%s\n' "$out" | grep -qF 'the task allows model::haiku'
check "a task with no model:: inherits the project default from loop.md" "$?"

printf -- '---\nproject: looped\nmodel: opus\n---\n\n# Loop\n\n- blind:: it cannot see a bug the suite never covered\n' > "$looped/loop.md"
bash "$script" "$looped/project.md" chore --tier opus >/dev/null 2>&1; rc=$?
[ "$rc" = 0 ] && grep -qF 'tier:opus>opus' "$looped/project.md"
check "the loop.md default is the ceiling a task without model:: is held to" "$?"

out="$(bash "$script" "$looped/project.md" cheap --tier sonnet 2>&1)"; rc=$?
[ "$rc" = 6 ] && printf '%s\n' "$out" | grep -qF 'the task allows model::haiku'
check "a task's own model:: wins over the project default" "$?"

printf -- '---\nproject: looped\nmodel: turbo\n---\n\n# Loop\n\n- blind:: it cannot see a bug the suite never covered\n' > "$looped/loop.md"
out="$(bash "$script" "$looped/project.md" unset --tier haiku 2>&1)"; rc=$?
[ "$rc" = 2 ] && printf '%s\n' "$out" | grep -qF 'model: cannot read "turbo"'
check "an unreadable default in loop.md stops the launch" "$?"

out="$(bash "$script" "$tiers/project.md" sonnet-model --tier sonnet --harness claude-code:opus 2>&1)"; rc=$?
[ "$rc" = 6 ] && printf '%s\n' "$out" | grep -qF -- '--tier says sonnet and --harness names opus'
check "a --tier that contradicts the model --harness names is refused" "$?"

printf -- '---\nproject: looped\nmodel: \xff\n---\n\n# Loop\n\n- blind:: no\n' > "$looped/loop.md"
out="$(bash "$script" "$looped/project.md" unset --tier haiku 2>&1)"; rc=$?
[ "$rc" = 6 ] && printf '%s\n' "$out" | grep -qF 'cannot read'
check "a loop.md that cannot be decoded stops the launch instead of dropping the ceiling" "$?"

echo
if [ "$fails" -ne 0 ]; then
  echo "$fails check(s) failed"
  exit 1
fi
echo "start-test.sh passed"
