#!/usr/bin/env bash
# medha-config.sh - the one reader of ${XDG_CONFIG_HOME:-$HOME/.config}/medha/config.md.
#
# Source it and call the functions, or run it:
#   medha-config.sh get <key>     print the value of a scalar key, nothing when absent
#   medha-config.sh list <key>    print one value per line (`- path` lines or an inline [a, b])
#
# Only the YAML frontmatter is read; a file with no frontmatter is read as bare `key: value` lines. A value loses its quotes, a trailing ` # comment`
# and a CR; a leading `~/` becomes $HOME. The documented keys are in docs/configuration.md:
# vault, vaults, repo, delivery. hermes/board.py reads the same file in Python and
# tests/config-test.sh checks that both agree.
#
# Exit status of the command line: 0, 2 usage.

MEDHA_CONFIG="${MEDHA_CONFIG:-${XDG_CONFIG_HOME:-${HOME}/.config}/medha/config.md}"

# medha_config_get <key> [file]: first top-level `key:` of the frontmatter.
medha_config_get() {
  local file="${2:-$MEDHA_CONFIG}"
  [ -r "$file" ] || return 0
  awk -v key="$1" '
    { sub(/\r$/, "") }
    NR == 1 && $0 != "---" { bare = 1 }
    /^---[[:space:]]*$/ && !bare { n++; if (n == 2) exit; next }
    index($0, key ":") == 1 {
      v = substr($0, length(key) + 2)
      sub(/(^|[[:space:]]+)#.*$/, "", v)
      gsub(/^[[:space:]]+|[[:space:]]+$/, "", v)
      gsub(/^["'"'"']|["'"'"']$/, "", v)
      print v
      exit
    }
  ' "$file" | medha_config_expand
}

# medha_config_list <key> [file]: the values of a list key, one per line.
medha_config_list() {
  local file="${2:-$MEDHA_CONFIG}"
  [ -r "$file" ] || return 0
  awk -v key="$1" '
    { sub(/\r$/, "") }
    NR == 1 && $0 != "---" { bare = 1 }
    /^---[[:space:]]*$/ && !bare { n++; if (n == 2) exit; next }
    function emit(v) {
      sub(/(^|[[:space:]]+)#.*$/, "", v)
      gsub(/^[[:space:]]+|[[:space:]]+$/, "", v)
      gsub(/^["'"'"']|["'"'"']$/, "", v)
      if (v != "") print v
    }
    index($0, key ":") == 1 {
      inlist = 1
      v = substr($0, length(key) + 2)
      gsub(/^[[:space:]]+|[[:space:]]+$/, "", v)
      if (v ~ /^\[.*\]$/) v = substr(v, 2, length(v) - 2)
      m = split(v, parts, ",")
      for (i = 1; i <= m; i++) emit(parts[i])
      next
    }
    inlist && /^[[:space:]]+-[[:space:]]/ { sub(/^[[:space:]]+-[[:space:]]+/, ""); emit($0); next }
    /^[[:space:]]*(#.*)?$/ { next }
    { inlist = 0 }
  ' "$file" | medha_config_expand
}

medha_config_expand() {
  local line
  while IFS= read -r line; do
    case "$line" in
      "~/"*) printf '%s\n' "$HOME/${line#"~/"}" ;;
      *) printf '%s\n' "$line" ;;
    esac
  done
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
  case "${1:-}:$#" in
    get:2)  medha_config_get "$2" ;;
    list:2) medha_config_list "$2" ;;
    *) echo "usage: ${0##*/} get|list <key>" >&2; exit 2 ;;
  esac
fi
