#!/usr/bin/env bash
# medha-hook.sh - make the commit carry the task, instead of trusting anyone to remember.
#
# Usage:
#   medha-hook.sh install [<repo>] [--force]   write .git/hooks/commit-msg
#   medha-hook.sh status  [<repo>]             is it installed?
#   medha-hook.sh check   [<repo>] <msg-file>  what the hook calls
#
# A ledger nobody writes is a diary. The work this project was built for went through
# six merges with two of them recorded nowhere, because the person doing it (me) was
# faster editing the note than calling the tool. This is the mechanical answer: the
# commit is refused unless the repository has an in-progress task, and its slug is
# appended as a `Medha-Task:` trailer so `medha-audit.sh` has something to match.
#
# The project is found by its `repo:` frontmatter, so one vault can hold many
# repositories and each one answers for its own commits.
#
# Exit status: 0 ok, 1 the commit should not happen (no in-progress task),
#              2 usage or a missing repository.
# Set MEDHA_HOOK_ALLOW=1 to commit anyway: a gate with no way through gets uninstalled.

set -u

usage() {
  cat >&2 <<'EOF'
usage: medha-hook.sh install [<repo>] [--force]
       medha-hook.sh status  [<repo>]
       medha-hook.sh check   [<repo>] <msg-file>

install writes <repo>/.git/hooks/commit-msg. The hook appends `Medha-Task: <slug>`
from the in-progress task of the project whose `repo:` matches, and refuses the commit
when there is none. MEDHA_HOOK_ALLOW=1 lets it through.
EOF
  exit 2
}

die() { echo "${0##*/}: $*" >&2; exit 2; }

CONFIG_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/medha"
CONFIG="${CONFIG_DIR}/config.md"
SELF="$0"

vault_root() {
  [ -f "$CONFIG" ] || die "no $CONFIG: run install.sh or write 'vault: <path>' there"
  local v
  v="$(awk '
    NR == 1 && $0 != "---" { exit }
    /^---[[:space:]]*$/ { n++; if (n == 2) exit; next }
    /^vault[[:space:]]*:/ { sub(/^vault[[:space:]]*:[[:space:]]*/, ""); gsub(/^["'"'"']|["'"'"']$/, ""); print; exit }
  ' "$CONFIG")"
  [ -n "$v" ] || die "$CONFIG has no vault: line"
  printf '%s' "$v"
}

repo_of() {
  local r="${1:-}"
  [ -n "$r" ] || r="$PWD"
  git -C "$r" rev-parse --show-toplevel 2>/dev/null || die "not a git repository: $r"
}

# slug_for <repo>: the slug of the in-progress task whose project declares this repo.
slug_for() {
  local repo="$1" vault note project declared slug status
  vault="$(vault_root)"
  for note in "$vault"/medha/*/project.md; do
    [ -f "$note" ] || continue
    project="$(basename "$(dirname "$note")")"
    declared="$(awk '
      NR == 1 && $0 != "---" { exit }
      /^---[[:space:]]*$/ { n++; if (n == 2) exit; next }
      /^repo[[:space:]]*:/ { sub(/^repo[[:space:]]*:[[:space:]]*/, ""); gsub(/^["'"'"']|["'"'"']$/, ""); print; exit }
    ' "$note")"
    [ -n "$declared" ] || continue
    # Either an absolute path or a path relative to the project folder.
    case "$declared" in
      /*) ;;
      *) declared="$(dirname "$note")/$declared" ;;
    esac
    [ "$(cd "$declared" 2>/dev/null && pwd -P)" = "$repo" ] || continue
    slug="$(awk '
      /^- \[[ xX]\] #task/ {
        st = ""
        if (match($0, /status::[a-z-]+/)) st = substr($0, RSTART + 8, RLENGTH - 8)
        if (st == "in-progress" && match($0, /slug::[a-z0-9-]+/)) {
          print substr($0, RSTART + 6, RLENGTH - 6); exit
        }
      }
    ' "$note")"
    [ -n "$slug" ] && { printf '%s' "$slug"; return 0; }
    return 1
  done
  return 1
}

cmd_install() {
  local repo force=0
  while [ "$#" -gt 0 ]; do
    case "$1" in
      --force) force=1; shift ;;
      *) repo="$1"; shift ;;
    esac
  done
  repo="$(repo_of "$repo")"
  local hooks hook
  # `--git-path hooks` resolves a worktree to the shared .git of the main checkout,
  # where a hook written to `.git/hooks` would silently do nothing.
  hooks="$(git -C "$repo" rev-parse --git-path hooks)"
  case "$hooks" in /*) ;; *) hooks="$repo/$hooks" ;; esac
  hook="$hooks/commit-msg"
  if [ -f "$hook" ] && [ "$force" = 0 ] && ! grep -q 'medha-hook' "$hook" 2>/dev/null; then
    die "$hook already exists and is not ours; pass --force to replace it"
  fi
  mkdir -p "$hooks" || die "cannot create $hooks"
  cat > "$hook" <<EOF
#!/usr/bin/env bash
# Installed by medha-hook.sh: the commit carries the task that claims it.
exec "$(cd "$(dirname "$SELF")" && pwd)/$(basename "$SELF")" check "$repo" "\$1"
EOF
  chmod 0755 "$hook" || die "cannot make $hook executable"
  [ -f "$hook" ] || die "the hook was not written: $hook"
  echo "installed: $hook"
  echo "remove with: rm '$hook'"
}

cmd_status() {
  local repo
  repo="$(repo_of "${1:-}")"
  local hook
  hook="$(git -C "$repo" rev-parse --git-path hooks)"
  case "$hook" in /*) ;; *) hook="$repo/$hook" ;; esac
  hook="$hook/commit-msg"
  if [ -f "$hook" ] && grep -q 'medha-hook' "$hook" 2>/dev/null; then
    echo "installed: $hook"
    exit 0
  fi
  echo "not installed: $hook"
  exit 1
}

cmd_check() {
  local repo msg
  [ "$#" -ge 2 ] || usage
  repo="$(repo_of "$1")"
  msg="$2"
  [ -f "$msg" ] || die "no such message file: $msg"

  if grep -qE '^Medha-Task: ' "$msg"; then
    exit 0
  fi
  local slug
  if slug="$(slug_for "$repo")" && [ -n "$slug" ]; then
    printf '\nMedha-Task: %s\n' "$slug" >> "$msg"
    echo "medha: $slug claimed this commit" >&2
    exit 0
  fi
  # Only a deliberate yes opens this: MEDHA_HOOK_ALLOW=0 reads as "off" and must not
  # behave as "on", which is how an escape hatch quietly becomes the rule.
  case "${MEDHA_HOOK_ALLOW:-}" in
    1|true|yes|TRUE|YES)
      echo "medha: no in-progress task, allowed by MEDHA_HOOK_ALLOW" >&2
      exit 0
      ;;
  esac
  cat >&2 <<EOF
medha: no task is in progress for $repo, so this commit would not appear in the ledger.

Start one first:
  scripts/medha-start.sh <vault>/medha/<project>/project.md <slug>

Or commit anyway with MEDHA_HOOK_ALLOW=1. Whatever you choose, someone should be able
to answer "why did this change" from the vault alone.
EOF
  exit 1
}

[ "$#" -ge 1 ] || usage
cmd="$1"; shift
case "$cmd" in
  install) cmd_install "$@" ;;
  status)  cmd_status "$@" ;;
  check)   cmd_check "$@" ;;
  -h|--help) usage ;;
  *) usage ;;
esac
