#!/usr/bin/env bash
# The model tier of a task: `model::` on the task line or `model:` in loop.md says the dearest
# tier that may run it, medha-exec.sh refuses a dearer one without --escalate "<reason>", and
# the **Tier:** receipt records requested against actual.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
export MEDHA_LOCK_DIR="$tmp/locks"
fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

dir="$tmp/atlas"; mkdir -p "$dir"
note="$dir/project.md"
exec_sh="$root/scripts/medha-exec.sh"

board() { # <task fields> [extra block line]
  {
    printf -- '---\ntitle: atlas\nproject: atlas\nstatus: active\n---\n\n# atlas\n\n## Tasks\n\n'
    printf -- '- [ ] #task owner::agent status::in-progress priority::high type::feature slug::x %s\n' "$1"
    printf '  **Title:** x\n  **Run:** started 2026-12-08 00:00 · ended\n'
    [ -z "${2:-}" ] || printf '  %s\n' "$2"
  } > "$note"
  rm -f "$tmp/ran" "$dir/loop.md"
}
run() { bash "$exec_sh" "$note" x "$@" -- touch "$tmp/ran" 2>"$tmp/err"; }

board 'model::sonnet'
run --tier top; rc=$?
[ "$rc" = 9 ] && [ ! -e "$tmp/ran" ]; [ $? = 0 ] && ok "sonnet task on top is refused with exit 9" || bad "sonnet task on top is refused with exit 9"
grep -q 'escalate' "$tmp/err" && ok "the refusal names --escalate" || bad "the refusal names --escalate"
grep -q '\*\*Tier:\*\*' "$note" && bad "a refusal writes no receipt" || ok "a refusal writes no receipt"

run --tier top --escalate ""; rc=$?
[ "$rc" = 2 ] && [ ! -e "$tmp/ran" ] && ok "--escalate with an empty reason is a usage error" || bad "--escalate with an empty reason is a usage error"

run --tier top --escalate "two fixes failed on opus"; rc=$?
[ "$rc" = 0 ] && [ -e "$tmp/ran" ] && ok "--escalate with a reason runs" || bad "--escalate with a reason runs"
tier="$(grep '\*\*Tier:\*\*' "$note")"
case "$tier" in *"requested sonnet · actual top · escalated: two fixes failed on opus"*) ok "the receipt records requested, actual and the reason" ;; *) bad "the receipt records requested, actual and the reason: $tier" ;; esac
case "$tier" in *"before two failed fixes (0 on record)"*) ok "an escalation with no failed fixes on record is flagged" ;; *) bad "flag for escalation without failed fixes: $tier" ;; esac

board 'model::sonnet' '**Rejected:** 1 · a · b
  **Rejected:** 2 · c · d'
run --tier top --escalate "two failed"
grep '\*\*Tier:\*\*' "$note" | grep -q 'before two' && bad "two rejections make the escalation legitimate" || ok "two rejections make the escalation legitimate"

board 'model::sonnet'
run --tier haiku; rc=$?
[ "$rc" = 0 ] && grep -q 'requested sonnet · actual haiku' "$note" && ok "a cheaper tier runs and is recorded" || bad "a cheaper tier runs and is recorded"
MEDHA_TIER=sonnet run; grep -q 'actual sonnet' "$note" && ok "MEDHA_TIER names the tier" || bad "MEDHA_TIER names the tier"
run; grep -q 'actual unknown' "$note" && ok "no tier named is recorded as unknown" || bad "no tier named is recorded as unknown"

board ''
printf -- '---\nmodel: opus\n---\n' > "$dir/loop.md"
run --tier top; [ $? = 9 ] && ok "the loop.md default applies" || bad "the loop.md default applies"
board 'model::top'
printf -- '---\nmodel: haiku\n---\n' > "$dir/loop.md"
run --tier top; [ $? = 0 ] && ok "model:: on the task beats the default" || bad "model:: on the task beats the default"

board ''
run --tier top; rc=$?
[ "$rc" = 0 ] && grep -q 'requested none · actual top' "$note" && ok "no limit: no refusal, requested is none" || bad "no limit: no refusal, requested is none"
board ''
run; [ $? = 0 ] && ! grep -q '\*\*Tier:\*\*' "$note" && ok "no limit and no tier named: no receipt line" || bad "no limit and no tier named: no receipt line"

board 'model::gpt'
run --tier top; [ $? = 4 ] && ok "a model:: that is not a tier exits 4" || bad "a model:: that is not a tier exits 4"
bash "$root/scripts/medha-lint.sh" "$note" 2>&1 | grep -q 'not a tier' && ok "lint rejects model::gpt" || bad "lint rejects model::gpt"
board 'model::sonnet'
bash "$root/scripts/medha-lint.sh" "$note" >/dev/null 2>&1; [ $? = 0 ] && ok "lint accepts model::sonnet" || bad "lint accepts model::sonnet"
board 'model::sonnet'
run --tier mega; [ $? = 2 ] && ok "an unknown --tier is a usage error" || bad "an unknown --tier is a usage error"

[ "$fails" = 0 ] && echo "all tier tests passed" || { echo "$fails failed"; exit 1; }
