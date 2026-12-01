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
# Requires only bash and mkdir.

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
