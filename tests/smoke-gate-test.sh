#!/usr/bin/env bash
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

png() {
  node -e '
    const z=require("zlib"),fs=require("fs");
    const [out,red]=process.argv.slice(1),w=100,h=60;
    const raw=Buffer.alloc(h*(w*3+1),0x30);
    for(let y=0;y<h;y++){raw[y*(w*3+1)]=0;if(red==="1"&&y>10&&y<40)for(let x=10;x<90;x++){const o=y*(w*3+1)+1+x*3;raw[o]=0xfb;raw[o+1]=0x46;raw[o+2]=0x4c}}
    const crc=(b)=>{let c,t=[];for(let n=0;n<256;n++){c=n;for(let k=0;k<8;k++)c=c&1?0xedb88320^(c>>>1):c>>>1;t[n]=c>>>0}let r=-1;for(const x of b)r=t[(r^x)&255]^(r>>>8);return(r^-1)>>>0};
    const ch=(t,d)=>{const l=Buffer.alloc(4);l.writeUInt32BE(d.length);const td=Buffer.concat([Buffer.from(t),d]),c=Buffer.alloc(4);c.writeUInt32BE(crc(td));return Buffer.concat([l,td,c])};
    const ih=Buffer.alloc(13);ih.writeUInt32BE(w,0);ih.writeUInt32BE(h,4);ih[8]=8;ih[9]=2;
    fs.writeFileSync(out,Buffer.concat([Buffer.from([0x89,0x50,0x4e,0x47,0x0d,0x0a,0x1a,0x0a]),ch("IHDR",ih),ch("IDAT",z.deflateSync(raw)),ch("IEND",Buffer.alloc(0))]));
  ' "$1" "$2"
}

png "$tmp/clean.png" 0
png "$tmp/banner.png" 1
check="$root/integrations/release/capture-check.js"

node "$check" "$tmp/clean.png" >/dev/null 2>&1 && ok "a capture with no banner passes" || bad "a clean capture failed"
node "$check" "$tmp/banner.png" >/dev/null 2>&1 && bad "a capture with the red banner passed" || ok "a capture with the red banner fails"

mkdir -p "$tmp/vault/.obsidian" "$tmp/base"
for f in main.js manifest.json styles.css; do echo "$f body" > "$tmp/base/$f"; done
out="$(bash "$root/integrations/release/install-nightly.sh" "$tmp/vault" "file://$tmp/base" 2>&1)"
[ "$(printf '%s\n' "$out" | grep -cE '^[0-9a-f]{64}  ')" = 3 ] && ok "the installer prints three hashes" || bad "installer output: $out"
[ -s "$tmp/vault/.obsidian/plugins/medha/main.js" ] && ok "the assets land in the plugin folder" || bad "main.js not installed"
bash "$root/integrations/release/install-nightly.sh" "$tmp/nope" "file://$tmp/base" >/dev/null 2>&1 && bad "a non-vault was accepted" || ok "a non-vault is refused"

if [ "$fails" -gt 0 ]; then echo "$fails check(s) failed"; exit 1; fi
echo "smoke-gate-test.sh passes"
