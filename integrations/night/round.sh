#!/usr/bin/env bash

round_open() {
  "$MEDHA" loop round-start --project "$PROJECT" --vault "$VAULT" >>"$LOG/run.log" 2>&1 \
    || { say "the round did not start, nothing started"; exit 3; }
  ROUND_OPEN=1
}

round_close() {
  local kpi
  kpi=$("$MEDHA" loop kpi --project "$PROJECT" --vault "$VAULT" 2>>"$LOG/run.log" | awk '{print $1}')
  [ -n "$kpi" ] || return 0
  "$MEDHA" loop round-end --project "$PROJECT" --vault "$VAULT" --kpi "$kpi" \
    >>"$LOG/run.log" 2>&1 && ROUND_OPEN=0 || true
}
