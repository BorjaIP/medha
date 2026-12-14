#!/usr/bin/env bash

lease_take() {
  local file=$1 ttl=$2 pid=$3 host=$4 now holder="" held_host="" expires=0
  now=$(date +%s)
  if [ -f "$file" ]; then
    holder=$(sed -n 's/^pid=//p' "$file")
    held_host=$(sed -n 's/^host=//p' "$file")
    expires=$(sed -n 's/^expires=//p' "$file")
    if [ "${expires:-0}" -gt "$now" ] && [ "$holder" != "$pid" ] \
      && { [ "$held_host" != "$host" ] || kill -0 "$holder" 2>/dev/null; }; then
      echo "lease held by $holder"
      return 9
    fi
  fi
  printf 'pid=%s\nhost=%s\nstarted=%s\nexpires=%s\n' "$pid" "$host" "$now" "$((now + ttl))" >"$file.$pid" \
    && mv -f "$file.$pid" "$file"
}

lease() {
  local out rc
  out=$("$MEDHA" lock run "$VAULT" -- bash -c "$(declare -f lease_take); lease_take \"\$@\"" _ \
    "$LEASE" "$LEASE_SECONDS" "$$" "$(uname -n)" 2>>"$LOG/run.log")
  rc=$?
  [ -n "$out" ] && say "$out"
  return "$rc"
}

lease_drop() {
  [ "$(sed -n 's/^pid=//p' "$LEASE" 2>/dev/null)" = "$$" ] && rm -f "$LEASE"
}
