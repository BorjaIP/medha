#!/usr/bin/env bash

merge_flag() {
  local mode
  mode=$(awk 'NR == 1 && $0 != "---" { exit } NR > 1 && $0 == "---" { exit } /^night-merge:/ { sub(/^night-merge:[ \t]*/, ""); sub(/[ \t\r]+$/, ""); print; exit }' "$VAULT/medha/$PROJECT/loop.md" 2>/dev/null)
  [ "$mode" = auto ] || printf '%s' --no-auto
}

holds_work() {
  local wt=$1 br=$2 base=$3 dirty head basesha remote
  dirty=$(git -C "$wt" status --porcelain 2>/dev/null) || return 0
  [ -n "$dirty" ] && return 0
  head=$(git -C "$wt" rev-parse HEAD 2>/dev/null) || return 0
  basesha=$(git -C "$wt" rev-parse --verify -q "$base^{commit}" 2>/dev/null) || return 0
  [ "$head" = "$basesha" ] && return 1
  remote=$(git -C "$wt" ls-remote origin "refs/heads/$br" 2>/dev/null | cut -f1)
  [ "$head" != "$remote" ]
}

save_work() {
  local wt=$1 br=$2 slug=$3 rc=$4 dirty
  dirty=$(git -C "$wt" status --porcelain 2>/dev/null)
  [ -n "$dirty" ] || return 0
  git -C "$wt" add -A >>"$LOG/$slug.log" 2>&1
  git -C "$wt" commit -q -m "wip($slug): driver exited $rc" >>"$LOG/$slug.log" 2>&1 \
    || { say "$slug: the work of a driver that exited $rc could not be committed"; return 1; }
  push_branch "$wt" "$br" || say "$slug: the wip commit could not be pushed"
}

push_branch() {
  local wt=$1 br=$2
  git -C "$wt" push -q origin "HEAD:$br" 2>>"$LOG/$slug.log" && return 0
  [ -n "$( cd "$wt" && gh pr list --head "$br" --state open --json number --jq '.[].number' 2>/dev/null )" ] && return 1
  git -C "$wt" push -q origin ":$br" 2>>"$LOG/$slug.log" || return 1
  git -C "$wt" push -q origin "HEAD:$br" 2>>"$LOG/$slug.log"
}
