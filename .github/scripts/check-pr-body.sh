#!/usr/bin/env bash
# check-pr-body.sh - does a pull request body follow .github/pull_request_template.md?
#
# Usage:
#   BODY="$(gh pr view 12 --json body -q .body)" check-pr-body.sh
#   check-pr-body.sh < body.md
#
# The body is read from $BODY when the variable is set (even to the empty string, which is
# what CI passes for a pull request with no description) and from stdin otherwise.
#
# Rules:
#   - the four headings are present: "## What changed", "## Why", "## How it was verified",
#     "## Checklist";
#   - each of the first three sections has at least one non-empty line that is not an HTML
#     comment, so the untouched template does not pass;
#   - the three checklist items are ticked (`- [x]`) and none is left unticked.
#
# Prints one line per missing thing. The body itself is never printed: it may carry
# something private, and a CI log is public.
#
# Exit status: 0 the body follows the template, 1 it does not.
# Requires bash and awk.

set -u

if [ "${BODY+set}" = set ]; then
  printf '%s\n' "$BODY"
else
  cat
fi | awk '
  BEGIN {
    n = split("## What changed|## Why|## How it was verified|## Checklist", want, "|")
  }
  { sub(/\r$/, "") }
  # A heading inside a fenced block is pasted output, not a section.
  /^[[:space:]]*(```|~~~)/ { infence = !infence; if (section != "") content[section]++; next }
  !infence && /^## / {
    section = $0; sub(/[[:space:]]+$/, "", section); seen[section] = 1; next
  }
  section == "" { next }
  infence { if ($0 ~ /[^[:space:]]/) content[section]++; next }
  {
    # Drop HTML comments, including one that spans lines, and look at what is left.
    line = $0; rest = ""
    while (line != "") {
      if (incomment) {
        i = index(line, "-->"); if (!i) break
        line = substr(line, i + 3); incomment = 0
      } else {
        i = index(line, "<!--"); if (!i) { rest = rest line; break }
        rest = rest substr(line, 1, i - 1); line = substr(line, i + 4); incomment = 1
      }
    }
    if (rest !~ /[^[:space:]]/) next
    content[section]++
    if (section == "## Checklist") {
      if (rest ~ /^[[:space:]]*[-*] \[[xX]\]/) ticked++
      else if (rest ~ /^[[:space:]]*[-*] \[ ?\]/) unticked++
    }
  }
  END {
    bad = 0
    for (k = 1; k <= n; k++) {
      h = want[k]
      if (!seen[h]) { printf "missing heading: %s\n", h; bad = 1; continue }
      if (h == "## Checklist") {
        if (unticked > 0)
          { printf "%s has %d unticked item(s): tick every box or say why in the section\n", h, unticked; bad = 1 }
        else if (ticked < 3)
          { printf "%s has %d ticked item(s), the template has 3\n", h, ticked + 0; bad = 1 }
      } else if (!content[h]) {
        printf "empty section: %s has no line besides the template comment\n", h; bad = 1
      }
    }
    exit bad
  }'
