#!/usr/bin/env bash
# medha-lock.sh - one write lock per Medha vault, built on mkdir.
#
# Usage:
#   medha-lock.sh run  <project-dir> -- <command> [args...]
#   medha-lock.sh path <project-dir>
#
# run   takes the lock of the vault that holds <project-dir>, runs the command
#       while holding it, and releases it on exit (including on failure or a
#       signal).
# path  prints the lock directory for <project-dir>.
#
# Sourced API (used by the other scripts):
#   medha_lock_acquire <project-dir>   sets MEDHA_LOCK_HELD, traps EXIT
#   medha_lock_release                 removes the lock if this process owns it
#
# mkdir is used as the primitive because creating a directory fails atomically
# when it exists on every local filesystem, with no flock, which macOS (no
# flock by default) and WSL agree on. One lock covers the whole vault, not one
# file, so an append to project.md and the log line for the same event are
# written under the same lock.
#
# The lock lives in the state directory, not in the vault: Syncthing replicates
# the vault, and a lock directory inside it would travel to the other machine
# and block a writer there for no reason. The directory name is the cksum of
# the absolute vault path, so every project of one vault shares a lock and two
# different vaults do not.
#
# Environment:
#   MEDHA_LOCK_TIMEOUT  seconds to wait for the lock before failing (default 10)
#   MEDHA_LOCK_DIR      directory that holds the lock dirs
#                       (default ${XDG_STATE_HOME:-$HOME/.local/state}/medha/locks)
#   MEDHA_LOCK_DEBUG=1  print acquire and release lines on stderr
#
# A lock older than 300 seconds whose owner pid is gone is stale: it is moved
# aside, removed, reported on stderr, and the wait continues. The move keeps a
# second waiter from deleting a fresh lock that replaced the stale one.
#
# Exit status: 0 ok, 2 usage or environment error, 3 lock timeout.
# Requires bash, mkdir, cksum, date, kill, mv, rm, sleep.

set -u

MEDHA_LOCK_STALE_SECONDS=300
# Superseded by MEDHA_LOCK_GRACE_SECONDS: a lock is stale as soon as its owner is
# provably gone (a couple of seconds), not after five minutes. Kept so an old
# config or script that still exports it keeps meaning "how long to wait".
# Keep an inherited lock (a child script called under `run`): it must see that
# the vault is already held instead of waiting on its parent.
MEDHA_LOCK_HELD="${MEDHA_LOCK_HELD:-}"
MEDHA_LOCK_OWNER=""
MEDHA_LOCK_AGE=0

medha_lock_msg() { echo "${0##*/}: $*" >&2; }

medha_lock_usage() {
  echo "usage: ${0##*/} run <project-dir> -- <command> [args...]" >&2
  echo "       ${0##*/} path <project-dir>" >&2
  exit 2
}

# Absolute path of the vault that owns <project-dir>. A project sits at
# <vault>/medha/<project>; anything else is its own vault, which keeps the
# helper usable on plain directories (tests) without a config file.
medha_lock_vault() {
  local d parent
  d="$(cd "$1" 2>/dev/null && pwd -P)" || return 1
  parent="$(dirname "$d")"
  # The last two components decide, not the first occurrence of the name: a
  # checkout at .../work/medha/medha/... would otherwise be read as the vault.
  case "$parent" in
    */medha) printf '%s\n' "$(dirname "$parent")" ;;
    *)       printf '%s\n' "$d" ;;
  esac
}

medha_lock_state_dir() {
  printf '%s\n' "${MEDHA_LOCK_DIR:-${XDG_STATE_HOME:-$HOME/.local/state}/medha/locks}"
}

# cksum is POSIX and stable across macOS and Linux, unlike a hash tool.
medha_lock_path() {
  local vault sum
  vault="$(medha_lock_vault "$1")" || return 1
  sum="$(printf '%s' "$vault" | cksum)"
  sum="${sum%% *}"
  printf '%s/%s.lock\n' "$(medha_lock_state_dir)" "$sum"
}

# mtime in epoch seconds; GNU stat first, then BSD/macOS stat.
medha_lock_mtime() {
  stat -c %Y "$1" 2>/dev/null || stat -f %m "$1" 2>/dev/null
}

# How long an ownerless lock is given before it is called stale. A writer takes
# the directory with mkdir and only then writes pid/started; in that window the
# lock looks ownerless to everyone else. Stealing it there is what produced
# "lost the lock immediately after taking it" on a slow CI runner, followed by a
# ten second timeout when the theft left both writers convinced they had failed.
MEDHA_LOCK_GRACE_SECONDS="${MEDHA_LOCK_GRACE_SECONDS:-${MEDHA_LOCK_STALE_SECONDS:-2}}"
# The 300s figure above is only the historical default of that name; the grace is
# what the reclaim actually honours, so a dead writer never blocks for minutes.
case "$MEDHA_LOCK_GRACE_SECONDS" in 300) MEDHA_LOCK_GRACE_SECONDS=2 ;; esac

# The directory that holds the lock's data. A new lock is a symlink to a uniquely named
# directory that was filled before the name appeared; an older lock is a plain directory.
medha_lock_data() {
  local lock="$1" target
  target="$(readlink "$lock" 2>/dev/null)"
  if [ -n "$target" ]; then printf '%s\n' "$target"; else printf '%s\n' "$lock"; fi
}

# set: MEDHA_LOCK_OWNER (pid, may be empty), MEDHA_LOCK_AGE and MEDHA_LOCK_DATA.
# True when the lock is provably abandoned: either the owner gate passed and no
# such process exists, or the directory has been sitting there with nobody in it
# for longer than the grace period.
# A pid that is still running is never stale, whatever its age: a long command
# under `run` is slow, not dead.
medha_lock_is_stale() {
  local lock="$1" data pid started now
  data="$(medha_lock_data "$lock")"
  pid="$(cat "$data/pid" 2>/dev/null)"
  case "$pid" in ''|*[!0-9]*) pid="" ;; esac
  started="$(cat "$data/started" 2>/dev/null)"
  case "$started" in ''|*[!0-9]*) started="$(medha_lock_mtime "$lock")" ;; esac
  case "$started" in ''|*[!0-9]*) return 1 ;; esac
  now="$(date +%s)"
  MEDHA_LOCK_OWNER="$pid"
  MEDHA_LOCK_DATA="$data"
  MEDHA_LOCK_AGE=$((now - started))
  if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then return 1; fi
  [ "$MEDHA_LOCK_AGE" -ge "$MEDHA_LOCK_GRACE_SECONDS" ] || return 1
  return 0
}

# Only reclaim what was inspected: re-read what the name points at and give up if it
# changed meanwhile, so a live writer is never moved aside. Removing the name is one
# atomic step (`rm -f` on a symlink), which is what stops a fresh lock from being
# deleted by a reclaimer that read the old one.
medha_lock_reclaim() {
  local lock="$1" data age aside
  data="$(medha_lock_data "$lock")"
  [ "$data" = "$MEDHA_LOCK_DATA" ] || return 1
  age="$MEDHA_LOCK_AGE"
  if [ -L "$lock" ]; then
    rm -f "$lock" 2>/dev/null || return 1
    rm -rf "$data" 2>/dev/null
  else
    aside="$lock.stale.$$.$RANDOM"
    mv "$lock" "$aside" 2>/dev/null || return 1
    rm -rf "$aside"
  fi
  medha_lock_msg "reclaimed stale lock $lock (pid ${MEDHA_LOCK_OWNER:-unknown} is gone, age ${age}s)"
  return 0
}

medha_lock_acquire() {
  local dir="$1" lock timeout start now token
  lock="$(medha_lock_path "$dir")" || { medha_lock_msg "not a directory: $dir"; return 2; }
  # A command started by `run` may call another medha script (append the task
  # block, then medha-log.sh event). That child inherits MEDHA_LOCK_HELD and must
  # not wait for the lock its parent already holds; release is pid-guarded, so
  # the child can never remove a lock it does not own.
  # A child may skip only the lock its own ancestor still owns: the pid is
  # exported alongside the path, so an inherited variable from a dead or
  # unrelated process cannot turn into a write without a lock.
  # `run` marks the command it starts with MEDHA_LOCK_CHILD=<its pid>, so a script
  # the command calls knows it is inside a lock instead of matching the pid file:
  # that file can be rewritten by a re-acquisition while the descendant is still
  # running, and the mismatch turned a reentrant call into a ten second timeout.
  # The marker only exists inside `run`'s own subtree, so nothing outside a lock
  # can inherit it.
  if [ "${MEDHA_LOCK_HELD:-}" = "$lock" ] && [ -d "$lock" ] \
     && [ -n "${MEDHA_LOCK_CHILD:-}" ]; then
    return 0
  fi
  if [ "${MEDHA_LOCK_HELD:-}" = "$lock" ] && [ -n "${MEDHA_LOCK_PID:-}" ] \
     && [ "$(cat "$lock/pid" 2>/dev/null)" = "$MEDHA_LOCK_PID" ]; then
    return 0
  fi
  timeout="${MEDHA_LOCK_TIMEOUT:-10}"
  case "$timeout" in ''|*[!0-9]*) medha_lock_msg "invalid MEDHA_LOCK_TIMEOUT: $timeout"; return 2 ;; esac
  mkdir -p "$(medha_lock_state_dir)" || { medha_lock_msg "cannot create $(medha_lock_state_dir)"; return 2; }

  start="$(date +%s)"
  while :; do
    # The name appears only when the directory behind it is complete: `ln -s` is atomic
    # and fails when the name exists, on every filesystem this project runs on. `mkdir`
    # followed by four writes left a window in which the lock looked ownerless, a second
    # writer reclaimed it, and the first one read "lost the lock immediately after taking
    # it" and waited out the timeout: the red nightly of 2026-12-07.
    token="$lock.$$.$RANDOM"
    if mkdir "$token" 2>/dev/null; then
      printf '%s\n' "$$" > "$token/pid" 2>/dev/null
      printf '%s\n' "$(date +%s)" > "$token/started" 2>/dev/null
      printf '%s\n' "$$.$RANDOM" > "$token/owner" 2>/dev/null
      medha_lock_vault "$dir" > "$token/vault" 2>/dev/null
      # Only try the name when it is free. `ln -s` into an existing directory would put
      # the link *inside* it, so a stale lock left as a plain directory would look held
      # forever: that is the reclaim path's job, not ours.
      if [ ! -e "$lock" ] && [ ! -L "$lock" ] && ln -s "$token" "$lock" 2>/dev/null; then
        if [ "$(cat "$lock/pid" 2>/dev/null)" = "$$" ]; then
          MEDHA_LOCK_HELD="$lock"
          MEDHA_LOCK_PID="$$"
          MEDHA_LOCK_DATA="$token"
          export MEDHA_LOCK_HELD MEDHA_LOCK_PID MEDHA_LOCK_DATA
          trap 'medha_lock_release' EXIT
          trap 'exit 130' INT TERM HUP
          [ "${MEDHA_LOCK_DEBUG:-0}" = 1 ] && medha_lock_msg "acquired $lock ($token)"
          return 0
        fi
        # A reclaimer inspected the previous lock a moment before the name appeared and
        # removed it: the name is not ours, so take it back out and try again.
        [ "$(readlink "$lock" 2>/dev/null)" = "$token" ] && rm -f "$lock"
      fi
      # Somebody else holds it: our fully written directory is garbage, not a lock.
      rm -rf "$token"
    fi
    if medha_lock_is_stale "$lock"; then
      medha_lock_reclaim "$lock"
    fi
    now="$(date +%s)"
    if [ $((now - start)) -ge "$timeout" ]; then
      medha_lock_msg "lock timed out after ${timeout}s: $lock (held by pid $(cat "$lock/pid" 2>/dev/null || echo unknown); remove the directory if that process is gone, or raise MEDHA_LOCK_TIMEOUT)"
      return 3
    fi
    sleep 0.1 2>/dev/null || sleep 1
  done
}

medha_lock_release() {
  local lock="${MEDHA_LOCK_HELD:-}" data="${MEDHA_LOCK_DATA:-}" aside
  [ -n "$lock" ] || return 0
  # Another writer may have reclaimed this lock and taken a new one at the same name;
  # only remove what this process created.
  if [ -n "$data" ]; then
    if [ "$(readlink "$lock" 2>/dev/null)" = "$data" ]; then
      rm -f "$lock" 2>/dev/null
    fi
    rm -rf "$data" 2>/dev/null
  elif [ "$(cat "$lock/pid" 2>/dev/null)" = "$$" ]; then
    aside="$lock.released.$$"
    mv "$lock" "$aside" 2>/dev/null && rm -rf "$aside"
  fi
  MEDHA_LOCK_HELD=""
  MEDHA_LOCK_PID=""
  MEDHA_LOCK_DATA=""
  [ "${MEDHA_LOCK_DEBUG:-0}" = 1 ] && medha_lock_msg "released $lock"
  return 0
}

medha_lock_run() {
  local dir rc
  [ "$#" -ge 2 ] || medha_lock_usage
  dir="$1"; shift
  [ "$1" = "--" ] && shift
  [ "$#" -ge 1 ] || medha_lock_usage
  medha_lock_acquire "$dir" || return $?
  # Belt and braces: the command only runs while the lock still names us.
  if [ -n "${MEDHA_LOCK_DATA:-}" ] \
     && [ "$(readlink "$MEDHA_LOCK_HELD" 2>/dev/null)" != "$MEDHA_LOCK_DATA" ]; then
    medha_lock_msg "refusing to run without a lock: ${MEDHA_LOCK_HELD} is owned by someone else"
    return 4
  fi
  MEDHA_LOCK_CHILD="$$" "$@"
  rc=$?
  medha_lock_release
  return "$rc"
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
  [ "$#" -ge 1 ] || medha_lock_usage
  cmd="$1"; shift
  case "$cmd" in
    path)   [ "$#" -eq 1 ] || medha_lock_usage; medha_lock_path "$1" ;;
    run)    medha_lock_run "$@" ;;
    *)      medha_lock_usage ;;
  esac
fi
