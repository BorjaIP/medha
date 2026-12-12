#!/usr/bin/env bash
# docs/guardrails.md is the index of what refuses what. This keeps it true: every row names
# a file (or a verb, whose file is src/verbs/<verb>.rs) and a signal found on its code lines, and
# every refusal of a verb is in a row or in the allowlist below. Offline, reads only the repository.
# Usage: bash tests/guardrail-map-test.sh
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
fail=0
pass() { printf 'ok   %s\n' "$1"; }
bad()  { printf 'FAIL %s\n' "$1"; fail=$((fail + 1)); }

header='| Guardrail | Scope | Enforced by | Signals | May be overridden by | Does not cover |'

# Refusals that are not a guardrail row: <verb> <code> <how many> <why>. The count is exact, so
# a new refusal that reuses an allowlisted code still has to be looked at. Exits 0, 1, 2 and 130
# are not listed: success, failure, usage and an interrupt refuse nothing by policy.
allow='
acceptance 4 2 the task line or the Baseline line cannot be read
acceptance 5 4 the baseline has no red half: the report says so and changes nothing
add        4 1 the budget:: it was given cannot be read
archive    3 2 task not found, or not done
archive    4 1 already in the month log
block      4 2 the task line has no status field, or the task is done
done       3 1 task not found
done       5 1 the refusal `medha queue` documents, on the one-task verb
done       6 2 the refusal `medha queue` documents, on the one-task verb
done       9 3 the refusal `medha queue` documents, on the one-task verb
findings   4 2 no repository to ask about, or no comment carries the marker
log        3 4 task not found, not done, or the vault is locked
log        4 1 already in the month log
loop       6 1 the plan gate, named in the blind spot of the contract row
migrate    4 1 the old note cannot be read as text
migrate    5 1 the migrated note does not lint
note       3 1 task not found
note       4 2 the note already exists, or the text names a credential
pr         4 1 the template drifted from what the verb fills in
queue      3 3 task not found in the queue loop and in the land loop, or origin cannot be fetched
review     4 2 the task is not in progress
round      4 8 no loop.md or repository to close a round in
round      5 2 the end-to-end command failed
start      4 2 the task line has no status field, or its budget:: cannot be read (lint names both)
track      4 1 the task waits on another one
verify     4 1 the task line has no status field (lint names it)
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

# code <file>: its lines without comments or unit tests. A signal that survives only in a comment
# is a refusal somebody deleted.
code() { sed '/^#\[cfg(test)\]/,$d' "$1" | grep -vE '^[[:space:]]*(#|//)'; }

# codes <file>: every exit code its code lines can end with, one per line.
codes() {
  if [[ $1 != *.rs ]]; then
    code "$1" | grep -oE '(^|[^A-Za-z0-9_.-])exit [0-9]+' | grep -oE '[0-9]+$'
    return
  fi
  code "$1" | tr -s ' \n' ' ' \
    | grep -oE 'VerbOutput::new|MedhaError::[A-Za-z]+|exit_code: u8::from|(exit_code: |refuse\( ?|else \{ )([0-9]+|exit::BUDGET)' \
    | sed -E 's/^VerbOutput::new$/0/; s/^exit_code: u8::from$/1/
        s/^MedhaError::Failure$/1/; s/^MedhaError::Usage$/2/; s/^MedhaError::Conflict$/3/
        s/^MedhaError::Contract$/4/; s/^MedhaError::Verification$/5/; s/^MedhaError::Refusal$/6/
        s/^MedhaError::ReviewCap$/7/; s/^(MedhaError::Budget|.*exit::BUDGET)$/8/
        s/^MedhaError::Lesson$/9/; s/^MedhaError::Untrusted$/18/; s/^MedhaError::Findings$/20/;
        s/^.*[^0-9]([0-9]+)$/\1/' \
    | grep -E '^[0-9]+$'
}

# enforcer_file <cell>: the source of a verb, or the cell itself when it is a path.
enforcer_file() {
  case "$1" in
    "medha "*) echo "src/verbs/${1#medha }.rs" ;;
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
        codes "$repo/$path" | grep -qx "${token#exit }" \
          || problem "$name: $path never says \"$token\""
        documented="$documented$path:${token#exit } "
      else
        has_check "$repo" "$token" \
          || problem "$name: check \"$token\" is in no workflow"
      fi
    done
    [[ $rest =~ ^[,\ ]*$ ]] || problem "$name: Signals has text outside backticks: $rest"
  done < <(rows "$doc")
  [ "$seen" != $'\n' ] || problem "the table has no rows"

  # Coverage: every refusal a verb can end with.
  local file verb code count want used=" "
  for file in "$repo"/src/verbs/*.rs; do
    verb="$(basename "$file" .rs)"
    while read -r count code; do
      case "$code" in ''|0|1|2|130) continue ;; esac
      case "$documented" in *" src/verbs/$verb.rs:$code "*) continue ;; esac
      want="$(awk -v s="$verb" -v c="$code" '$1 == s && $2 == c { print $3 }' <<<"$allow")"
      if [ -z "$want" ]; then
        problem "src/verbs/$verb.rs: exit $code is in no guardrail row and not allowlisted"
      elif [ "$want" != "$count" ]; then
        problem "src/verbs/$verb.rs: exit $code appears $count time(s), the allowlist says $want"
      fi
      used="$used$verb:$code "
    done < <(codes "$file" | sort -n | uniq -c)
  done
  while read -r verb code _; do
    [ -n "$verb" ] || continue
    case "$used" in
      *" $verb:$code "*) ;;
      *) problem "allowlist entry matches nothing or is now documented: $verb exit $code" ;;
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
  cp -R "$root/docs" "$root/src" "$root/tests" "$root/.github" "$root/.pr_agent.toml" "$tmp/repo/"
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
ok_path='`medha lint`'

breaks "a missing file" "Probe row: Enforced by names a missing file: src/gone.rs" \
  'add_row "Probe row" task "\`src/gone.rs\`" "\`exit 1\`" nobody "Something."'
breaks "an exit code the file never says" 'never says "exit 42"' \
  'add_row "Probe row" task "$ok_path" "\`exit 42\`" nobody "Something."'
breaks "a check no workflow has" 'check "no-such-check" is in no workflow' \
  'add_row "Probe row" task "$ok_path" "\`no-such-check\`" nobody "Something."'
breaks "a signal left only in a comment" 'start.rs never says "exit 7"' \
  'sed -i.bak "s|MedhaError::ReviewCap|\n// &|" src/verbs/start.rs'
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
breaks "an undocumented refusal" "src/verbs/lint.rs: exit 9 is in no guardrail row" \
  'printf "MedhaError::Lesson(\n" >> src/verbs/lint.rs'
breaks "a new use of an allowlisted exit" "exit 4 appears 2 time(s), the allowlist says 1" \
  'printf "MedhaError::Contract(\n" >> src/verbs/add.rs'

if [ "$fail" -eq 0 ]; then echo "all guardrail map checks passed"; else echo "$fail check(s) failed"; exit 1; fi
