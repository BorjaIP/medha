#!/usr/bin/env bash
# The capture check has to fail on the red banner and pass on a board without it, and the nightly
# installer has to print the three hashes. Both run offline: PNGs are written here and the
# "release" is a folder served through file://.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
screen="$root/scripts/medha-screen.py"
nightly="$root/scripts/medha-nightly.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

python3 -I - "$tmp" <<'PY'
import struct, sys, zlib
def png(path, color, box, alpha=False):
    w, h, bpp = 200, 100, 4 if alpha else 3
    rows = b""
    for y in range(h):
        row = b""
        for x in range(w):
            c = color if box and box[0] <= x < box[2] and box[1] <= y < box[3] else (32, 32, 32)
            row += bytes(c) + (b"\xff" if alpha else b"")
        rows += b"\x00" + row
    def ch(k, d): return struct.pack(">I", len(d)) + k + d + struct.pack(">I", zlib.crc32(k + d))
    open(path, "wb").write(b"\x89PNG\r\n\x1a\n" + ch(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6 if alpha else 2, 0, 0, 0)) + ch(b"IDAT", zlib.compress(rows)) + ch(b"IEND", b""))
t = sys.argv[1]
png(t + "/clean.png", None, None)
png(t + "/banner.png", (0xFB, 0x46, 0x4C), (10, 10, 190, 40))
png(t + "/banner-light.png", (0xE9, 0x31, 0x47), (10, 10, 190, 40), alpha=True)
png(t + "/speck.png", (0xFB, 0x46, 0x4C), (0, 0, 5, 5))
PY

python3 -I "$screen" check "$tmp/clean.png" >/dev/null 2>&1 && ok "a board without a banner passes" || bad "clean capture failed"
python3 -I "$screen" check "$tmp/banner.png" >/dev/null 2>&1 && bad "the dark red banner passed" || ok "the dark red banner fails"
python3 -I "$screen" check "$tmp/banner-light.png" >/dev/null 2>&1 && bad "the light red banner (RGBA) passed" || ok "the light red banner fails"
python3 -I "$screen" check "$tmp/speck.png" >/dev/null 2>&1 && ok "a few red pixels (a badge) pass" || bad "a speck of red failed the check"
printf 'not a png' > "$tmp/bad.png"
python3 -I "$screen" check "$tmp/bad.png" >/dev/null 2>&1; [ "$?" = 1 ] && ok "an unreadable capture fails" || bad "unreadable capture did not fail"
python3 -I "$screen" >/dev/null 2>&1; [ "$?" = 2 ] && ok "no arguments is a usage error" || bad "usage error expected"

# Nightly install prints the three hashes.
mkdir -p "$tmp/rel" "$tmp/vault/.obsidian"
echo 'console.log(1)' > "$tmp/rel/main.js"
echo '{"id":"medha","version":"0.0.1"}' > "$tmp/rel/manifest.json"
echo '.medha{}' > "$tmp/rel/styles.css"
out="$(MEDHA_NIGHTLY_BASE="file://$tmp/rel" bash "$nightly" install "$tmp/vault" 2>&1)"; rc=$?
[ "$rc" = 0 ] && ok "install from a local release succeeds" || bad "install gave $rc: $out"
want="$(sha256sum "$tmp/rel/main.js" | cut -d' ' -f1)"
n="$(printf '%s\n' "$out" | grep -c '^sha256 [0-9a-f]\{64\}  ')"
[ "$n" = 3 ] && ok "three hashes printed" || bad "expected 3 hash lines, got $n: $out"
case "$out" in *"$want  main.js"*) ok "the hash is the file's" ;; *) bad "main.js hash missing" ;; esac

if [ "$fails" -gt 0 ]; then echo "$fails check(s) failed"; exit 1; fi
echo "screen-test.sh passes"
