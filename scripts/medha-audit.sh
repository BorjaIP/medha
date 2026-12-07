#!/usr/bin/env bash
# medha-audit.sh - does every commit have a task that claims it?
#
# Usage: medha-audit.sh [--repo <path>] [--vault <path>] [--since <date>] [--json] [--strict]
#
# A ledger is only auditable if something compares it against what actually happened.
# This walks the commits in a repository and, for each one, looks for the link back:
#
#   1. a `Medha-Task: <slug>` trailer in the commit message, or
#   2. the commit's short sha written in some task's **Trace:** line.
#
# A commit with neither is reported as unledgered. It does not mean the work was bad;
# it means the record of it is missing, which is the thing this project exists to
# prevent. Exit status: 0 every commit is accounted for, 1 some are not (only with
# --strict), 2 usage or a missing repository/vault.
#
# Requires bash and git. The vault is read, never written.

set -u

usage() {
  cat >&2 <<'EOF'
usage: medha-audit.sh [--repo <path>] [--vault <path>] [--since <date>] [--json] [--strict]

Reports commits that no task claims, either with a `Medha-Task: <slug>` trailer or
with their short sha in a task's Trace. --since defaults to "14 days ago".
--strict exits 1 when something is unledgered. Exit 0 otherwise.
EOF
  exit 2
}

die() { echo "${0##*/}: $*" >&2; exit 2; }

CONFIG_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/medha"
CONFIG="${CONFIG_DIR}/config.md"

repo=""
vault=""
since="14 days ago"
json=0
strict=0

while [ "$#" -gt 0 ]; do
  case "$1" in
    --repo)  [ "$#" -ge 2 ] || usage; repo="$2"; shift 2 ;;
    --vault) [ "$#" -ge 2 ] || usage; vault="$2"; shift 2 ;;
    --since) [ "$#" -ge 2 ] || usage; since="$2"; shift 2 ;;
    --json)  json=1; shift ;;
    --strict) strict=1; shift ;;
    -h|--help) usage ;;
    *) usage ;;
  esac
done

if [ -z "$repo" ]; then
  repo="$(git rev-parse --show-toplevel 2>/dev/null)" || die "not in a git repository; pass --repo"
fi
git -C "$repo" rev-parse --git-dir >/dev/null 2>&1 || die "not a git repository: $repo"

if [ -z "$vault" ] && [ -f "$CONFIG" ]; then
  vault="$(awk '
    NR == 1 && $0 != "---" { exit }
    /^---[[:space:]]*$/ { n++; if (n == 2) exit; next }
    /^vault[[:space:]]*:/ {
      sub(/^vault[[:space:]]*:[[:space:]]*/, "")
      gsub(/^["'"'"']|["'"'"']$/, "")
      print
      exit
    }
  ' "$CONFIG")"
fi
[ -n "$vault" ] || die "no vault: pass --vault or write 'vault: <path>' in $CONFIG"
[ -d "$vault" ] || die "no such vault: $vault"

# Every sha the ledger claims, once. Only two places count: the **Trace:** line of a
# live task, and the archived block in logs/, where a task goes when it is done. Any
# other hex in a note (a build number, an id in prose) is not a receipt, and crediting
# it would make the audit say "claimed" about something nobody claimed.
ledger="$(
  {
    grep -rhE '^[[:space:]]*\*\*Trace:\*\*' "$vault"/medha/*/project.md 2>/dev/null
    cat "$vault"/medha/*/logs/*.md 2>/dev/null
  } | grep -oE '\b[0-9a-f]{7,40}\b' | sort -u
)"

ledgered() {
  local short="$1" full="$2"
  case " $(printf '%s' "$ledger" | tr '\n' ' ') " in
    *" $short "*) return 0 ;;
    *" $full "*)  return 0 ;;
  esac
  return 1
}

total=0
missing=0
rows=""
while IFS=$'\t' read -r full subject; do
  [ -n "$full" ] || continue
  short="$(printf '%s' "$full" | cut -c1-7)"
  trailer="$(git -C "$repo" log -1 --format='%(trailers:key=Medha-Task,valueonly)' "$full" 2>/dev/null | tr -d '[:space:]')"
  total=$((total + 1))
  if [ -n "$trailer" ]; then
    rows="$rows$short"$'\t'"ok"$'\t'"trailer:$trailer"$'\t'"$subject"$'\n'
  elif ledgered "$short" "$full"; then
    rows="$rows$short"$'\t'"ok"$'\t'"trace"$'\t'"$subject"$'\n'
  else
    missing=$((missing + 1))
    rows="$rows$short"$'\t'"UNLEDGERED"$'\t'"-"$'\t'"$subject"$'\n'
  fi
done <<EOF
$(git -C "$repo" log --since="$since" --format='%H%x09%s' 2>/dev/null)
EOF

if [ "$json" = 1 ]; then
  printf '%s' "$rows" | awk -F'\t' -v total="$total" -v missing="$missing" '
    BEGIN { printf "{\"total\":%d,\"unledgered\":%d,\"commits\":[", total, missing; first = 1 }
    NF >= 4 {
      if (!first) printf ","
      first = 0
      gsub(/"/, "\\\"", $4)
      printf "{\"sha\":\"%s\",\"verdict\":\"%s\",\"via\":\"%s\",\"subject\":\"%s\"}", $1, $2, $3, $4
    }
    END { printf "]}\n" }
  '
else
  printf '%s' "$rows" | awk -F'\t' -v total="$total" -v missing="$missing" -v since="$since" '
    /^$/ { next }
    {
      if ($2 == "UNLEDGERED") printf "%-9s %-11s %s\n", $1, "NO TASK", $4
      else printf "%-9s %-11s %s\n", $1, $3, $4
    }
    END {
      printf "\n%d commit(s) since %s, %d with no task claiming them\n", total, since, missing
    }
  '
fi

[ "$total" -eq 0 ] && { echo "no commits in range" >&2; exit 0; }
if [ "$missing" -gt 0 ] && [ "$strict" = 1 ]; then
  exit 1
fi
exit 0
