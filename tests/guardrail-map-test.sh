#!/usr/bin/env bash
# docs/guardrails.md is the index of what refuses what. This keeps it true: every row names
# a file (or a verb that resolves to one) and a signal found on its code lines, and every exit
# in scripts/medha-*.sh is in a row or in the allowlist below. Offline, reads only the repository.
# Usage: bash tests/guardrail-map-test.sh
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
fail=0
pass() { printf 'ok   %s\n' "$1"; }
bad()  { printf 'FAIL %s\n' "$1"; fail=$((fail + 1)); }

header='| Guardrail | Scope | Enforced by | Signals | May be overridden by | Does not cover |'

# Exits that are not a guardrail: <script> <code> <how many> <why>. The count is exact, so
# a new exit that reuses an allowlisted code still has to be looked at. `exit 0` is not
# listed: success refuses nothing.
allow='
medha-audit.sh      2  2  usage, or no repository or vault to read
medha-exec.sh       1  3  task not found, and the awk statuses that report it
medha-exec.sh       2  3  usage, setup or lock failure
medha-exec.sh     130  1  the runner was interrupted
medha-index.sh      2  4  usage or an unreadable argument
medha-init.sh       1  3  the folder, verify.md or loop.md cannot be created
medha-init.sh       2  1  usage
medha-lint.sh       2  1  usage
medha-lock.sh       2  1  usage
medha-lock.sh     130  1  interrupted while holding the lock
medha-log.sh        2  2  usage
medha-log.sh       10  1  awk status: task not found, reported through die
medha-log.sh       11  1  awk status: task not done, reported through die
medha-loop.sh       1  1  awk status: the proposal is not exactly one heading, reported through die 6
medha-loop.sh       2  4  usage, or no project, vault or round to act on
medha-migrate.sh    2  2  usage
medha-nightly.sh    1  2  the download or the vault failed
medha-nightly.sh    2  1  usage
medha-pr.sh         3  1  awk status: template drift, reported as exit 2
medha-preflight.sh  2  1  usage
medha-review.sh     1  9  nothing to do, or a write failed
medha-review.sh     2  2  usage
medha-review.sh     3  4  project or task not found
medha-start.sh      1  4  task not found, or a write failed
medha-start.sh      2  5  usage or a missing file
medha-start.sh      4  1  the task line has no status field (lint names it)
medha-status.sh     1  4  a health report: it refuses nothing
medha-status.sh     2  1  usage
medha-trace.sh      2  4  usage or an unreadable argument
medha-verify.sh     1  1  task not found
medha-verify.sh     4  1  the task line has no status field (lint names it)
'

# rows <file>: the table, one row per line, cells separated by \037 so an empty cell stays.
rows() {
  awk -v header="$header" '
    $0 == header { intable = 1; getline; next }
    intable && !/^\|/ { exit }
    intable {
      n = split($0, cell, "|")
      if (n != 8) { print "MALFORMED\037" $0; next }
      out = ""
      for (i = 2; i <= 7; i++) {
        gsub(/^[ \t]+|[ \t]+$/, "", cell[i])
        out = out (i > 2 ? "\037" : "") cell[i]
      }
      print out
    }
  ' "$1"
}

# code <file>: its lines without the comment ones. A signal that survives only in a comment is
# a refusal somebody deleted.
code() { grep -vE '^[[:space:]]*#' "$1"; }

# enforcer_file <cell>: the script a verb replaced, or the cell itself when it is a path.
enforcer_file() {
  case "$1" in
    "medha pr") echo scripts/medha-pr.sh ;;
    "medha audit") echo scripts/medha-audit.sh ;;
    "medha preflight") echo scripts/medha-preflight.sh ;;
    "medha lint") echo scripts/medha-lint.sh ;;
    "medha start") echo scripts/medha-start.sh ;;
    "medha review") echo scripts/medha-review.sh ;;
    "medha queue") echo scripts/medha-review.sh ;;
    "medha log") echo scripts/medha-log.sh ;;
    "medha migrate") echo scripts/medha-migrate.sh ;;
    "medha verify") echo scripts/medha-verify.sh ;;
    "medha exec") echo scripts/medha-exec.sh ;;
    "medha loop") echo scripts/medha-loop.sh ;;
    *) echo "$1" ;;
  esac
}

# has_check <repo> <name>: a job of that name in a workflow. PR-Agent publishes its check
# itself, so for that one the action, its status setting and the name must all be there.
has_check() {
  if [ "$2" = "PR Agent - Review" ]; then
    grep -qF -- "$2" "$1/.github/workflows/pr-agent.yml" \
      && code "$1/.github/workflows/pr-agent.yml" | grep -qF 'uses: the-pr-agent/pr-agent@' \
      && grep -qE '^publish_merge_recommendation_status[[:space:]]*=[[:space:]]*true' "$1/.pr_agent.toml"
  else
    grep -qE "^  $2:[[:space:]]*$" "$1"/.github/workflows/*.yml
  fi
}

# check <repo>: prints one line per problem and returns non-zero when there is any.
check() {
  local repo="$1" doc="$1/docs/guardrails.md" problems=0
  local name scope path signals override blind token rest seen=$'\n' documented=" "
  problem() { printf '%s\n' "$1"; problems=$((problems + 1)); }

  [ -f "$doc" ] || { echo "docs/guardrails.md is missing"; return 1; }
  grep -qxF "$header" "$doc" || { echo "the table header is not: $header"; return 1; }

  while IFS=$'\037' read -r name scope path signals override blind; do
    if [ "$name" = MALFORMED ]; then problem "row does not have six cells: $scope"; continue; fi
    case "$seen" in *$'\n'"$name"$'\n'*) problem "guardrail listed twice: $name" ;; esac
    seen="$seen$name"$'\n'
    case "$scope" in
      repository|vault|task) ;;
      *) problem "$name: scope \"$scope\" is not repository, vault or task" ;;
    esac
    [ -n "$override" ] || problem "$name: May be overridden by is empty (a human path, or nobody)"
    [[ $blind == *[A-Za-z]* ]] || problem "$name: Does not cover is empty"

    if [[ $path =~ ^\`([^\`]+)\`$ ]]; then
      path="$(enforcer_file "${BASH_REMATCH[1]}")"
      [ -f "$repo/$path" ] || { problem "$name: Enforced by names a missing file: $path"; continue; }
    else
      problem "$name: Enforced by is not one file or verb in backticks: $path"
      continue
    fi

    rest="$signals"
    [[ $rest == *\`*\`* ]] || problem "$name: no signal"
    while [[ $rest =~ \`([^\`]+)\` ]]; do
      token="${BASH_REMATCH[1]}"
      rest="${rest/"\`$token\`"/}"
      if [[ $token =~ ^exit\ ([0-9]+)$ ]]; then
        code "$repo/$path" | grep -qE "(^|[^A-Za-z0-9_.-])(exit|refuse) ${token#exit }([^0-9]|$)" \
          || problem "$name: $path never says \"$token\""
        documented="$documented${path#scripts/}:${token#exit } "
      else
        has_check "$repo" "$token" \
          || problem "$name: check \"$token\" is in no workflow"
      fi
    done
    [[ $rest =~ ^[,\ ]*$ ]] || problem "$name: Signals has text outside backticks: $rest"
  done < <(rows "$doc")
  [ "$seen" != $'\n' ] || problem "the table has no rows"

  # Coverage: every exit on a code line, and `refuse N`, which ends as exit N.
  local file script code count want used=" "
  for file in "$repo"/scripts/medha-*.sh; do
    script="${file##*/}"
    while read -r count code; do
      [ -n "$code" ] && [ "$code" != 0 ] || continue
      case "$documented" in *" $script:$code "*) continue ;; esac
      want="$(awk -v s="$script" -v c="$code" '$1 == s && $2 == c { print $3 }' <<<"$allow")"
      if [ -z "$want" ]; then
        problem "scripts/$script: exit $code is in no guardrail row and not allowlisted"
      elif [ "$want" != "$count" ]; then
        problem "scripts/$script: exit $code appears $count time(s), the allowlist says $want"
      fi
      used="$used$script:$code "
    done < <(code "$file" \
      | grep -oE '(^|[^A-Za-z0-9_.-])(exit|refuse) [0-9]+' | grep -oE '[0-9]+$' | sort -n | uniq -c)
  done
  while read -r script code _; do
    [ -n "$script" ] || continue
    case "$used" in
      *" $script:$code "*) ;;
      *) problem "allowlist entry matches nothing or is now documented: $script exit $code" ;;
    esac
  done <<<"$allow"

  [ "$problems" -eq 0 ]
}

if out="$(check "$root")"; then
  pass "docs/guardrails.md matches the repository ($(rows "$root/docs/guardrails.md" | wc -l | tr -d ' ') guardrails)"
else
  bad "docs/guardrails.md does not match the repository:"
  printf '%s\n' "$out" | sed 's/^/     /'
  echo "$fail check(s) failed"
  exit 1
fi

# A check that cannot fail proves nothing: break a copy once per rule.
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# breaks <what> <expected fragment> <command run inside the copy>
breaks() {
  local what="$1" expect="$2" out
  rm -rf "$tmp/repo"
  mkdir -p "$tmp/repo"
  cp -R "$root/docs" "$root/scripts" "$root/tests" "$root/.github" "$root/.pr_agent.toml" "$tmp/repo/"
  (cd "$tmp/repo" && eval "$3")
  if out="$(check "$tmp/repo")"; then
    bad "$what: accepted"
  elif [[ $out == *"$expect"* ]]; then
    pass "$what is rejected"
  else
    bad "$what: expected \"$expect\", got: $out"
  fi
}

# add_row <cells...>: appends one row at the end of the table of the copy.
add_row() {
  awk -v header="$header" -v row="| $1 | $2 | $3 | $4 | $5 | $6 |" '
    $0 == header { intable = 1 }
    intable && !/^\|/ { print row; intable = 0 }
    { print }
    END { if (intable) print row }
  ' docs/guardrails.md > doc.new && mv doc.new docs/guardrails.md
}
ok_path='`scripts/medha-lint.sh`'

breaks "a missing file" "Probe row: Enforced by names a missing file: scripts/gone.sh" \
  'add_row "Probe row" task "\`scripts/gone.sh\`" "\`exit 1\`" nobody "Something."'
breaks "an exit code the file never says" 'never says "exit 42"' \
  'add_row "Probe row" task "$ok_path" "\`exit 42\`" nobody "Something."'
breaks "a check no workflow has" 'check "no-such-check" is in no workflow' \
  'add_row "Probe row" task "$ok_path" "\`no-such-check\`" nobody "Something."'
breaks "a signal left only in a comment" 'medha-start.sh never says "exit 7"' \
  'sed -i.bak "s/^\( *\)exit 7$/\1return 7/" scripts/medha-start.sh'
breaks "a renamed job" 'check "suite" is in no workflow' \
  'sed -i.bak "s/^  suite:$/  tests:/" .github/workflows/tests.yml'
breaks "a review check nobody publishes" 'check "PR Agent - Review" is in no workflow' \
  'sed -i.bak "s/^publish_merge_recommendation_status = true/publish_merge_recommendation_status = false/" .pr_agent.toml'
breaks "a row without a signal" "Probe row: no signal" \
  'add_row "Probe row" task "$ok_path" "" nobody "Something."'
breaks "a repeated name" "guardrail listed twice: Probe row" \
  'for i in 1 2; do add_row "Probe row" task "$ok_path" "\`exit 1\`" nobody "Something."; done'
breaks "a fourth scope" 'scope "harness"' \
  'add_row "Probe row" harness "$ok_path" "\`exit 1\`" nobody "Something."'
breaks "an empty blind spot" "Probe row: Does not cover is empty" \
  'add_row "Probe row" task "$ok_path" "\`exit 1\`" nobody ""'
breaks "an undocumented script exit" "scripts/medha-lint.sh: exit 42 is in no guardrail row" \
  'printf "exit 42\n" >> scripts/medha-lint.sh'
breaks "a new use of an allowlisted exit" "exit 2 appears 2 time(s), the allowlist says 1" \
  'printf "exit 2\n" >> scripts/medha-lint.sh'

if [ "$fail" -eq 0 ]; then echo "all guardrail map checks passed"; else echo "$fail check(s) failed"; exit 1; fi
