#!/usr/bin/env bash
# The hidden-acceptance example: the stub fails, a real slugifier passes, a writable suite is refused.
set -u
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tmp="$(mktemp -d)"; trap 'chmod -R u+w "$tmp"; rm -rf "$tmp"' EXIT
cp -R "$root/examples/hidden-acceptance/." "$tmp/"
run="$tmp/medha/slugger/hidden/run.sh"
fail=0
check() { if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1 (got $2, want $3)"; fail=$((fail + 1)); fi; }

chmod -R a-w "$tmp/medha/slugger/hidden"
bash "$run" >/dev/null 2>&1; check "stub fails the hidden suite" "$?" "5"

cat > "$tmp/repo/slug.sh" <<'SH'
#!/usr/bin/env bash
printf '%s\n' "$1" | iconv -f utf-8 -t ascii//TRANSLIT | tr 'A-Z' 'a-z' | tr -cs 'a-z0-9' '-' | sed 's/^-*//; s/-*$//'
SH
bash "$run" >/dev/null 2>&1; check "real implementation passes" "$?" "0"

chmod -R u+w "$tmp/medha/slugger/hidden"
if [ "$(id -u)" -ne 0 ]; then
  bash "$run" >/dev/null 2>&1; check "writable suite is refused" "$?" "1"
fi
check "visible test fails on the stub" "$(bash "$root/examples/hidden-acceptance/repo/visible-test.sh" >/dev/null 2>&1; echo $?)" "1"
exit "$fail"
