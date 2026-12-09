#!/usr/bin/env bash
# One reader for config.md: scripts/medha-config.sh, and hermes/board.py has to agree with it.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
export HOME="$tmp/home"; mkdir -p "$HOME"
cfg="$tmp/config.md"
fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }
get() { MEDHA_CONFIG="$cfg" bash "$root/scripts/medha-config.sh" get "$1"; }
list() { MEDHA_CONFIG="$cfg" bash "$root/scripts/medha-config.sh" list "$1" | paste -sd'|'; }
want() { [ "$2" = "$3" ] && ok "$1" || bad "$1: got '$2', wanted '$3'"; }

printf -- '---\nvault: /v/one\nrepo: "/r/atlas"   # the default\ndelivery: single PR\n---\n\nvault: /body\n' > "$cfg"
want "a plain value" "$(get vault)" "/v/one"
want "quotes and a trailing comment go" "$(get repo)" "/r/atlas"
want "free text is kept" "$(get delivery)" "single PR"
want "a key in the body is not read" "$(get missing)" ""

printf -- '---\r\nvault: /v/crlf\r\n---\r\n' > "$cfg"
want "CRLF is dropped" "$(get vault)" "/v/crlf"

printf 'vault: ~/notes\n' > "$cfg"
want "no frontmatter reads bare lines, ~/ is expanded" "$(get vault)" "$HOME/notes"

printf -- '---\nvault: /v/a\nvaults:\n  - /v/b\n  - "/v/c"  # third\ndelivery:\n---\n' > "$cfg"
want "a block list" "$(list vaults)" "/v/b|/v/c"
printf -- '---\nvault: /v/a\nvaults: [/v/b, /v/c]\n---\n' > "$cfg"
want "an inline list" "$(list vaults)" "/v/b|/v/c"
want "no list is empty" "$(list nothing)" ""

# hermes reads the same file in Python: same default, same allowlist.
for body in $'---\nvault: /v/a\nvaults:\n  - /v/b\n  - "/v/c"  # third\ndelivery:\n---\n' \
            $'---\nvault: "/v/a"\nvaults: [/v/b, /v/c]\n---\n' \
            $'vault: /v/a # main\nvaults: /v/b, /v/c\n'; do
  printf '%s' "$body" > "$cfg"
  sh_out="$(get vault)|$(list vaults)"
  py_out="$(python3 -I - "$root/hermes" "$cfg" <<'PY'
import importlib.util, sys
spec = importlib.util.spec_from_file_location("board", sys.argv[1] + "/board.py")
m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
from pathlib import Path
d, extra = m.config_vaults(Path(sys.argv[2]))
print(f"{d}|{'|'.join(str(p) for p in extra)}")
PY
)"
  [ "$sh_out" = "$py_out" ] && ok "shell and hermes agree: $sh_out" || bad "shell '$sh_out' vs hermes '$py_out'"
done

# no script keeps a parser of its own
own="$(grep -lE "\^vault\[\[:space:\]\]|sed -n 's/\^vault" "$root"/scripts/*.sh "$root/install.sh" | grep -v medha-config.sh)"
[ -z "$own" ] && ok "no script parses vault: by itself" || bad "own parser in: $own"

[ "$fails" -eq 0 ]
