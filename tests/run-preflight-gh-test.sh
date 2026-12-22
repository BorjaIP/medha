#!/usr/bin/env bash
set -u
. "$(dirname "${BASH_SOURCE[0]}")/run-verb-env.sh"

export PROBES="$tmp/probes" PROJECT_REPO="$repo"
cat > "$tmp/bin/gh" <<'EOF'
#!/usr/bin/env bash
case "$1 $2" in
  "auth status")
    echo "$*" >> "$PROBES"
    exit "$AUTH_RC" ;;
  "pr create") echo https://github.com/o/r/pull/7 ;;
esac
EOF
cat > "$tmp/bin/git" <<'EOF'
#!/usr/bin/env bash
case " $* " in
  *" remote get-url origin ") echo "$REMOTE"; exit 0 ;;
  *" fetch origin ")
    git_dir="$PWD"
    if [ "$1" = -C ]; then git_dir="$2"; fi
    [ "$git_dir" = "$PROJECT_REPO" ] || exit 1
    echo "fetch origin" >> "$PROBES"
    [ "$FETCH_RC" = 0 ] || exit "$FETCH_RC" ;;
  *" worktree add "*) echo worktree >> "$PROBES" ;;
esac
exec "$REALGIT" "$@"
EOF

round() {
  local slug="$1"
  shift
  task backlog high "$slug" ' budget::5m' | proj 5
  cp "$note" "$tmp/before"
  : > "$PROBES"
  : > "$LOG"
  out="$(in_repo run --project atlas "$@" -- "${driver[@]}")"; rc=$?
}
refused() {
  [ "$rc" = 6 ] && [[ "$out" == *"$1"* ]] && cmp -s "$note" "$tmp/before" &&
    [ ! -s "$LOG" ] && ! grep -q '^worktree' "$PROBES"
}

export REMOTE=git@forge.example:o/r.git AUTH_RC=1 FETCH_RC=0
round t-login
refused 'gh auth status' && grep -Fxq 'auth status --hostname forge.example' "$PROBES"
check "a failed login for the SSH origin host refuses before dispatch" "$?"

export REMOTE=https://user:secret@code.example/o/r.git AUTH_RC=0 FETCH_RC=1
round t-fetch
refused 'git fetch origin' && [[ "$out" != *secret* ]] &&
  grep -Fxq 'auth status --hostname code.example' "$PROBES" && grep -Fxq 'fetch origin' "$PROBES"
check "a failed fetch refuses after checking the HTTPS host without credentials" "$?"

export AUTH_RC=1
round t-local-fetch --no-pr
refused 'git fetch origin' && [ "$(cat "$PROBES")" = 'fetch origin' ]
check "--no-pr still requires a successful origin fetch" "$?"

export FETCH_RC=0
round t-local --no-pr
[ "$rc" = 0 ] && [ "$(status_of t-local)" = status::review ] &&
  [ "$(head -2 "$PROBES")" = $'fetch origin\nworktree' ] && ! grep -q '^auth ' "$PROBES"
check "--no-pr skips login and fetches before cutting a worktree" "$?"

finish "all run preflight checks passed"
