root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
bin="${MEDHA_BIN:-$root/target/release/medha}"
realgit="$(command -v git)"
tmp="$(cd "$(mktemp -d)" && pwd -P)"
trap 'rm -rf "$tmp"' EXIT
export XDG_CONFIG_HOME="$tmp/config" XDG_STATE_HOME="$tmp/state" MEDHA_VAULT="$tmp/vault" NO_COLOR=1
export MEDHA_LOCK_DIR="$tmp/locks" MEDHA_HARNESS=codex PATH="$tmp/bin:$PATH" LOG="$tmp/driver.log" GHLOG="$tmp/gh.log"
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.invalid GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.invalid
export HUNG="$tmp/hung" SHIM_HIT="$tmp/shim.hit" REALGIT="$realgit" MEDHA_SHIM_BIN="$bin"
unset MEDHA_RUN MEDHA_TASK MEDHA_PROJECT
export MEDHA_BASELINE=true
mkdir -p "$XDG_CONFIG_HOME/medha" "$MEDHA_VAULT/medha/atlas/notes" "$tmp/bin"
printf 'vault: %s\n' "$MEDHA_VAULT" > "$XDG_CONFIG_HOME/medha/config.md"
note="$MEDHA_VAULT/medha/atlas/project.md"
export NOTE="$note"
printf 'written-by: me\ncommand: test -f done.txt\n' > "$MEDHA_VAULT/medha/atlas/verify.md"
git init -q --bare -b main "$tmp/origin.git"
git init -q -b main "$tmp/repo"
repo="$(cd "$tmp/repo" && pwd -P)"
echo base > "$repo/a.txt"
git -C "$repo" add -A && git -C "$repo" commit -qm "chore: base"
git -C "$repo" remote add origin "$tmp/origin.git"
git -C "$repo" push -q -u origin main
cat > "$tmp/driver.sh" <<'EOF'
#!/usr/bin/env bash
slug="$1"
printf '%s|%s|%s|%s|%s\n' "$slug" "$(pwd -P)" "${MEDHA_RUN:-}" "${MEDHA_TASK:-}" "${MEDHA_PROJECT:-}" >> "$LOG"
case "$slug" in
  t-fail) exit 3 ;;
  t-hang) : > "$HUNG"; sleep 60; exit 0 ;;
  t-slow) sleep 8; echo done > done.txt ;;
  t-red) echo x > other.txt ;;
  t-dirty)
    echo done > done.txt
    git add done.txt && git commit -qm "feat: $slug"
    echo leftover > leftover.txt
    exit 0 ;;
  *) echo done > done.txt ;;
esac
git add -A && git commit -qm "feat: $slug"
EOF
cat > "$tmp/bin/gh" <<'EOF'
#!/usr/bin/env bash
if [ "$1 $2" = "auth status" ]; then echo "$*" >> "$GHLOG.auth"; exit 0; fi
printf '%s\n' "$*" >> "$GHLOG"
case "$1 $2" in
  "pr create")
    echo "https://github.com/o/r/pull/7"
    if [ "${GH_INTERRUPT:-}" = "$PPID" ]; then
      kill -INT "$PPID"
      sleep 0.2
    fi
    if [ -n "${GH_AFTER_CREATE:-}" ]; then
      sed -i "s/status::in-progress\(.*slug::$GH_AFTER_CREATE\)/status::blocked\1/" "$NOTE"
    fi ;;
esac
EOF
cat > "$tmp/bin/git" <<'EOF'
#!/usr/bin/env bash
case " $* " in
  *" worktree add "*)
    if [ -n "${SHIM_START:-}" ]; then
      : > "$SHIM_HIT"
      slug="$SHIM_START"; unset SHIM_START
      "$MEDHA_SHIM_BIN" start "$slug" --project atlas > /dev/null 2>&1
    fi
    if [ -n "${SHIM_FILL:-}" ]; then
      : > "$SHIM_HIT"
      sed -i "s/status::backlog\(.*slug::$SHIM_FILL\)/status::review\1/" "$NOTE"
      unset SHIM_FILL
    fi ;;
esac
exec "$REALGIT" "$@"
EOF
chmod +x "$tmp/driver.sh" "$tmp/bin/gh" "$tmp/bin/git"
: > "$LOG"; : > "$GHLOG"

fails=0
ok()  { printf 'ok   %s\n' "$1"; }
bad() { printf 'FAIL %s\n' "$1"; fails=$((fails + 1)); }
check() { [ "$2" = 0 ] && ok "$1" || bad "$1"; }
task() { printf -- '- [ ] #task owner::agent status::%s priority::%s type::chore slug::%s%s\n  **Title:** %s\n  **Description:** Complete the task.\n' "$1" "$2" "$3" "$4" "$3"; }
proj() {
  {
    printf -- '---\ntitle: Atlas\nproject: atlas\nstatus: active\nrepo: %s\nreview_wip_cap: %s\n---\n\n' "$repo" "$1"
    printf -- '- [x] #task owner::agent status::done priority::low type::chore slug::old-done\n  **Title:** old\n  **Run:** started 2026-11-30 09:00 · ended 2026-11-30 10:00 · repo owner/atlas · branch main\n  **Trace:** commits abc1234\n'
    cat
  } > "$note"
}
block() { awk -v s="slug::$1" '/^- \[/ { on = ($0 ~ (s "( |$)")) } on' "$note"; }
status_of() { block "$1" | head -1 | grep -o 'status::[a-z-]*'; }
done_rows() { grep -E 'status::done' "$note"; }
in_repo() { (cd "$repo" && "$bin" "$@" 2>&1); }
driver=("$tmp/driver.sh" '{slug}' '{worktree}')
finish() { if [ "$fails" -eq 0 ]; then echo "$1"; else echo "$fails check(s) failed"; exit 1; fi; }
