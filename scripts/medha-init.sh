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
# It also writes loop.md when there is none: the contract scripts/medha-loop.sh reads, at
# `round: 0` with `--direction up`. The KPI script it names is the project's own, so no
# round can start until a person has written one. An existing loop.md is never rewritten.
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

# Where the scaffolded caps come from. The only measured runs on record are five agent runs of
# 43, 54, 16, 6 and 21 turns (median 21, longest 54) and one run that cost $1.56 before a
# five-hour quota cut it. They record turns and cost, not tokens, so the calls cap is the one
# number the evidence sizes: 120c is about 2x the longest run (54), enough that a normal run is
# never stopped and a runaway still is. The token numbers below (plan 60k, apply 300k, verify
# 40k) are NOT measured: they are starting points. Replace them with the `spent N tokens` of
# the first real `**Budget:**` lines.
# A cap that is too small is not a safe default. Anthropic's benchmark: a 6k budget resolved
# 41% of the tickets that a 40k budget resolved at 100%. A cut run is `blocked` with work that
# was finishable, so err on the large side and tighten once there are measurements.
loop="${dir}/loop.md"
if [ ! -e "$loop" ]; then
  name="${dir##*/}"
  if ! printf '%s\n' \
    "---" \
    "project: ${name}" \
    "milestone: m1" \
    "round: 0" \
    "kpi: \"bash scripts/medha-kpi.sh --direction up\"" \
    "gates: [plan, review]" \
    "budget:" \
    "  tokens: 400k" \
    "  wall: 3h" \
    "  calls: 400" \
    "  attempts: 9" \
    "stages:" \
    "  plan:   {model: opus, tokens: 60k}" \
    "  apply:  {model: sonnet, tokens: 300k}" \
    "  verify: {model: none, tokens: 40k}" \
    "---" \
    "" \
    "# Loop" \
    "" \
    "Prose for humans only. The script never parses this body." > "$loop"; then
    echo "${0##*/}: cannot create ${loop}" >&2
    exit 1
  fi
  printf 'loop: %s (write the KPI command before the first round)\n' "$loop"
fi
