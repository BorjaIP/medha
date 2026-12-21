#!/usr/bin/env bash

cat > "$tmp/bin/medha" <<'STUB'
#!/usr/bin/env bash
d="${STUB_DIR:?}"; verb=${1:-}; shift || true
case "$verb" in
  ready)
    [ -n "${READY_RC:-}" ] && exit "$READY_RC"
    if [ -n "${READY_JSON:-}" ]; then printf '%s' "$READY_JSON"; exit 0; fi
    printf '%s' "$(cat "$d/queue.txt" 2>/dev/null || echo '')" | python3 -c '
import json,sys
rows=[r for r in sys.stdin.read().split() if r]
print(json.dumps([{"slug": rows[0], "description": "do it"}] if rows else []))'
    ;;
  start)
    echo "$*" >> "$d/started"
    [ -n "${START_RC:-}" ] && exit "$START_RC"
    [ "${STUB_KEEP:-0}" = 1 ] || sed -i '1d' "$d/queue.txt" ;;
  lock) shift 2; exec "$@" ;;
  queue) [ -n "${QUEUE_OUT:-}" ] && echo "$QUEUE_OUT"; [ -f "$d/merged-closed" ] || echo used >> "$d/accept-merged"; : ;;
  loop)
    echo "$*" >> "$d/loop-called"
    [ -n "${LOSE_LEASE:-}" ] && [ "$1" = check ] && printf 'pid=%s\nhost=%s\nstarted=1\nexpires=%s\n' "$LOSE_LEASE" "$(uname -n)" "$(( $(date +%s) + 600 ))" > "${OUT:?}/night.lease"
    [ "$1" = kpi ] && echo 42
    exit 0 ;;
  preflight) exit 0 ;;
  harness) printf 'claude-code\t1\ttrue\ncodex\t2\ttrue\nhermes\t3\tfalse\n' ;;
  cleanup|verify) : ;;
  pr)
    echo used >> "$d/pr-rendered"
    echo "$*" >> "$d/pr-args"
    case " $* " in *" --no-auto "*) ;; *) gh pr merge 7 --auto --squash --delete-branch ;; esac
    while [ $# -gt 0 ]; do
      [ "$1" = --verified-file ] && verified=$2
      shift
    done
    grep -qE '^(ok  |all tests passed)' "${verified:-/dev/null}" || echo missing >> "$d/pr-no-evidence"
    echo "https://example.invalid/pr/7"
    ;;
esac
STUB

cat > "$tmp/bin/claude" <<'STUB'
#!/usr/bin/env bash
[ "${1:-}" = "--help" ] && { echo "  --permission-mode <MODE>"; exit 0; }
echo called >> "$STUB_DIR/claude-called"
[ "${CLAUDE_MODE:-}" = nocommit ] && exit 0
[ "${CLAUDE_MODE:-}" = die ] && { echo partial > "partial-${PWD##*/}.txt"; exit 124; }
echo "what the agent verified" > "${PWD%/*/*}/logs/${PWD##*/}.status"
[ -f .git ] || [ -d .git ] || exit 1
echo "work for ${PWD##*/}" > "work-${PWD##*/}.txt"
git add -A && git -c user.name=t -c user.email=t@t commit -qm "do the task"
exit 0
STUB

cat > "$tmp/bin/codex" <<'STUB'
#!/usr/bin/env bash
[ "${2:-}" = "--help" ] && { echo "  --dangerously-bypass-approvals-and-sandbox"; exit 0; }
echo called >> "$STUB_DIR/codex-called"
exit 1
STUB

cat > "$tmp/bin/cargo" <<'STUB'
#!/usr/bin/env bash
echo "test result: ok. 1 passed"; exit 0
STUB

cat > "$tmp/bin/gh" <<'STUB'
#!/usr/bin/env bash
printf '%s\n' "$*" >> "${STUB_DIR:?}/gh-called"
case "$1 $2" in
  "auth status") exit 0 ;;
  "pr view")
    case "$*" in
      *--jq*) echo "7" ;;
      *) printf '%s\n' "${PR_JSON:-{\"state\":\"MERGED\",\"statusCheckRollup\":[]\}}" ;;
    esac ;;
  "pr create") echo "https://example.invalid/pr/7" ;;
  "pr merge") echo "MERGE WAS CALLED" >&2; exit 1 ;;
esac
exit 0
STUB

chmod +x "$tmp/bin/medha" "$tmp/bin/claude" "$tmp/bin/codex" "$tmp/bin/cargo" "$tmp/bin/gh"
