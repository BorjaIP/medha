#!/usr/bin/env bash
# medha-init.sh - create the folder layout of a Medha project.
#
# Usage: medha-init.sh <project-dir>
#
# Creates <project-dir>/ and its empty notes/ folder: the durable notes of the
# project, one file per subject (docs/protocol.md section 9). project.md itself
# is written by /medha-init, which knows the title, the description and the
# repository; this script only makes sure the folder exists. Idempotent: an
# existing folder or notes/ is left untouched.
#
# It also writes verify.md when there is none, with the acceptance command commented
# out: scripts/medha-verify.sh refuses a file with no `command:` line, so a fresh
# project cannot look verified before a person has said what verification means. An
# existing verify.md is never rewritten.
#
# Requires only bash, mkdir and printf.

set -u

if [ "$#" -ne 1 ]; then
  echo "usage: ${0##*/} <project-dir>" >&2
  exit 2
fi

dir="${1%/}"
[ -n "$dir" ] || dir="/"

if ! mkdir -p "${dir}/notes"; then
  echo "${0##*/}: cannot create ${dir}/notes" >&2
  exit 1
fi

printf 'notes: %s/notes\n' "$dir"

verify="${dir}/verify.md"
if [ ! -e "$verify" ]; then
  name="${dir##*/}"
  if ! printf '%s\n' \
    "# medha/${name}/verify.md" \
    "# The acceptance command for this project. Uncomment and edit; the agent cannot pass one in." \
    "# command: bash tests/run.sh" > "$verify"; then
    echo "${0##*/}: cannot create ${verify}" >&2
    exit 1
  fi
  printf 'verify: %s (the command is commented out; a person writes it)\n' "$verify"
fi
