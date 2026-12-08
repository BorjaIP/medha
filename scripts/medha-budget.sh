#!/usr/bin/env bash
# medha-budget.sh - the grammar of `budget::`, shared by medha-lint.sh and medha-exec.sh.
#
# Sourced, never run. It defines MEDHA_BUDGET_AWK, awk functions to prepend to a program:
#
#   budget_of_line(task_line, out)  returns "" or the reason the field cannot be read.
#     out["declared"]               1 when the line has a budget:: field
#     out["tokens"|"wall"|"attempts"|"calls"]   the cap (wall in seconds)
#     out["raw_tokens"|"raw_wall"]              the cap as the person wrote it
#
# A dimension is one of: tokens `80k`, `1.5m` or a plain integer; wall `90s`, `25m`, `2h`;
# attempts `3a`; calls `120c`. `m` is both minutes and millions, so the decimal point
# decides: `25m` is minutes, `1.5m` (or `2.0m`) is tokens. Zero, a repeated dimension and
# anything else are errors: a cap that cannot be read is never replaced by a default.
#
# hermes/board.py has the same grammar in Python.

# shellcheck disable=SC2034
MEDHA_BUDGET_AWK='
  function budget_of_line(line, out,    n, tok, i, seen, value) {
    split("", out)
    n = split(line, tok, /[ \t\r]+/)
    for (i = 1; i <= n; i++)
      if (index(tok[i], "budget::") == 1) { seen++; value = substr(tok[i], 9) }
    if (!seen) return ""
    out["declared"] = 1
    if (seen > 1) return "budget:: is declared twice on one task"
    return budget_parse(value, out)
  }
  function budget_parse(value, out,    n, item, i, v, dim, unit, num) {
    if (value == "") return "budget:: is empty"
    n = split(value, item, ",")
    for (i = 1; i <= n; i++) {
      v = item[i]
      unit = substr(v, length(v))
      if (v ~ /^[0-9]+c$/) dim = "calls"
      else if (v ~ /^[0-9]+a$/) dim = "attempts"
      else if (v ~ /^[0-9]+[smh]$/) dim = "wall"
      else if (v ~ /^[0-9]+$/ || v ~ /^[0-9]+(\.[0-9]+)?k$/ || v ~ /^[0-9]+\.[0-9]+m$/) dim = "tokens"
      else return "budget:: cannot read \"" v "\" (tokens 80k|1.5m|80000, wall 90s|25m|2h, attempts 3a, calls 120c)"
      if (dim in out) return "budget:: declares " dim " twice"
      num = v + 0
      if (dim == "wall") num *= (unit == "h" ? 3600 : unit == "m" ? 60 : 1)
      if (dim == "tokens") num *= (unit == "m" ? 1000000 : unit == "k" ? 1000 : 1)
      if (length(v) > 15 || num < 1) return "budget:: \"" v "\" is out of range"
      out[dim] = sprintf("%.0f", int(num))
      if (dim == "wall" || dim == "tokens") out["raw_" dim] = v
    }
    return ""
  }
'
