#!/usr/bin/env bash
# medha-pr.sh - open a pull request whose body is .github/pull_request_template.md, filled in.
#
# `gh pr create --body "..."` never loads the template: only the GitHub web UI does. This
# renders it from three files and hands the result to `gh pr create --body-file`.
#
# Usage:
#   medha-pr.sh --title "feat(x): what moved" --what-file F --why-file F --verified-file F
#               [--closes N] [--base main] [--draft] [--dry-run]
#
# --what-file      replaces the comment under "## What changed".
# --why-file       replaces the comment under "## Why"; --closes N appends `Closes #N`.
# --verified-file  replaces the comment and the placeholder console block under
#                  "## How it was verified". Plain output is wrapped in a console block; a
#                  file that brings its own fenced block is inserted as it is.
# --dry-run        prints the rendered body and exits 0. No temp file, no `gh`, no network.
#
# Every heading, the checklist text and the closing "The vault is not touched from a PR"
# section come from the template verbatim. The three checklist boxes are ticked only after
# --verified-file passed the evidence check.
#
# Refuses with exit 2 and a named reason when:
#   - a file is missing, or empty once whitespace and HTML comments are stripped;
#   - --title has none of the Conventional Commit prefixes from CONTRIBUTING.md
#     (feat, fix, docs, test, refactor, chore);
#   - --verified-file carries no evidence line: `all tests passed`, a line starting with
#     `ok  `, or an https://github.com/<owner>/<repo>/actions/runs/<id> URL. A promise is
#     not evidence.
#
# Exit status: 0 ok, 2 refused or usage error, otherwise the status of `gh pr create`.
# Requires bash, awk, grep, mktemp, git and gh (git and gh only without --dry-run).

set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
template="$root/.github/pull_request_template.md"

refuse() { printf 'medha-pr: %s\n' "$1" >&2; exit 2; }

title="" what="" why="" verified="" closes="" base="main" draft=0 dry=0
while [ $# -gt 0 ]; do
  case "$1" in
    --title|--what-file|--why-file|--verified-file|--closes|--base)
      [ $# -ge 2 ] || refuse "$1 needs a value"
      case "$1" in
        --title) title="$2" ;;
        --what-file) what="$2" ;;
        --why-file) why="$2" ;;
        --verified-file) verified="$2" ;;
        --closes) closes="$2" ;;
        --base) base="$2" ;;
      esac
      shift 2 ;;
    --draft) draft=1; shift ;;
    --dry-run) dry=1; shift ;;
    -h|--help) sed -n '2,31p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) refuse "unknown argument: $1" ;;
  esac
done

[ -n "$title" ] || refuse "--title is required"
if ! printf '%s\n' "$title" | grep -qE '^(feat|fix|docs|test|refactor|chore)(\([^()]+\))?!?: [^ ]'; then
  refuse "--title is not a Conventional Commit subject (feat|fix|docs|test|refactor|chore, then \"(scope): what moved\")"
fi
[ -n "$base" ] || refuse "--base needs a value"
if [ -n "$closes" ] && ! printf '%s\n' "$closes" | grep -qE '^[0-9]+$'; then
  refuse "--closes takes an issue number, got \"$closes\""
fi

# A section file must say something: blank lines and HTML comments are what the template
# already has, and a body made of them fails scripts/check-pr-body.sh in CI.
has_content() {
  awk '
    { line = $0; out = ""
      while (line != "") {
        if (incomment) {
          i = index(line, "-->"); if (!i) { line = ""; break }
          line = substr(line, i + 3); incomment = 0
        } else {
          i = index(line, "<!--"); if (!i) { out = out line; break }
          out = out substr(line, 1, i - 1); line = substr(line, i + 4); incomment = 1
        }
      }
      if (out ~ /[^[:space:]]/) found = 1 }
    END { exit !found }' "$1"
}
for pair in "--what-file|$what" "--why-file|$why" "--verified-file|$verified"; do
  flag="${pair%%|*}"; file="${pair#*|}"
  [ -n "$file" ] || refuse "$flag is required"
  [ -f "$file" ] || refuse "$flag: no such file: $file"
  has_content "$file" || refuse "$flag is empty once whitespace and comments are stripped: $file"
done

if ! grep -qE 'all tests passed|^ok  |https://github\.com/[^/[:space:]]+/[^/[:space:]]+/actions/runs/[0-9]+' "$verified"; then
  refuse "--verified-file carries no evidence (need \"all tests passed\", a line starting with \"ok  \", or an actions/runs/<id> URL); a promise is not evidence"
fi

[ -f "$template" ] || refuse "template not found: $template"

# The template is the source of truth: only the three comments, the placeholder console
# block and the three boxes change. A template that lost one of them is a drift this
# script must not paper over, so the render fails instead of guessing.
render() {
  awk -v what="$what" -v why="$why" -v verified="$verified" -v closes="$closes" '
    # Prints a file without its leading and trailing blank lines.
    function emit(file,    line, n, i, last, lines) {
      n = 0
      while ((getline line < file) > 0) { sub(/\r$/, "", line); lines[++n] = line }
      close(file)
      for (i = 1; i <= n && lines[i] ~ /^[[:space:]]*$/; i++) ;
      for (last = n; last >= i && lines[last] ~ /^[[:space:]]*$/; last--) ;
      for (; i <= last; i++) print lines[i]
    }
    function fenced(file,    line, has) {
      has = 0
      while ((getline line < file) > 0) if (line ~ /^[[:space:]]*(```|~~~)/) has = 1
      close(file)
      return has
    }
    /^## / { section = $0 }
    # After the verified comment: skip the blank lines and the placeholder console block.
    placeholder == 2 { if ($0 ~ /^```/) placeholder = 0; next }
    placeholder == 1 && /^[[:space:]]*$/ { next }
    placeholder == 1 && /^```/ { placeholder = 2; dropped = 1; next }
    placeholder == 1 { placeholder = 0 }
    /^<!--.*-->[[:space:]]*$/ {
      if (section == "## What changed") { emit(what); filled++; next }
      if (section == "## Why") {
        emit(why)
        if (closes != "") printf "\nCloses #%s\n", closes
        filled++; next
      }
      if (section == "## How it was verified") {
        if (fenced(verified)) emit(verified)
        else { print "```console"; emit(verified); print "```" }
        filled++; placeholder = 1; next
      }
    }
    section == "## Checklist" && /^- \[ \] / { sub(/^- \[ \] /, "- [x] "); ticked++ }
    { print }
    END { if (filled != 3 || ticked != 3 || !dropped || placeholder) exit 3 }
  ' "$template"
}
drift="the template no longer has the three comments, the console block and the three boxes this script fills: $template"

if [ "$dry" -eq 1 ]; then
  body="$(render)" || refuse "$drift"
  printf '%s\n' "$body"
  exit 0
fi

command -v gh >/dev/null 2>&1 || refuse "gh is not on PATH (use --dry-run to print the body)"
head="$(git branch --show-current 2>/dev/null)"
[ -n "$head" ] || refuse "not on a branch: check out the branch the pull request is for"

tmpfile="$(mktemp "${TMPDIR:-/tmp}/medha-pr.XXXXXX")" || refuse "cannot create a temp file"
trap 'rm -f "$tmpfile"' EXIT
render > "$tmpfile" || refuse "$drift"

args=(pr create --body-file "$tmpfile" --title "$title" --base "$base" --head "$head")
[ "$draft" -eq 1 ] && args+=(--draft)
gh "${args[@]}"
