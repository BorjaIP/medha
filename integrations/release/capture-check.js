const fs = require("fs");
const zlib = require("zlib");

function decode(buf) {
  if (buf.readUInt32BE(0) !== 0x89504e47) throw new Error("not a PNG");
  let pos = 8, w = 0, h = 0, type = 0, depth = 0;
  const idat = [];
  while (pos < buf.length) {
    const len = buf.readUInt32BE(pos), tag = buf.toString("latin1", pos + 4, pos + 8);
    const data = buf.subarray(pos + 8, pos + 8 + len);
    if (tag === "IHDR") { w = data.readUInt32BE(0); h = data.readUInt32BE(4); depth = data[8]; type = data[9]; }
    if (tag === "IDAT") idat.push(data);
    pos += 12 + len;
  }
  const bpp = { 2: 3, 6: 4 }[type];
  if (depth !== 8 || !bpp) throw new Error("only 8-bit RGB or RGBA PNGs are read");
  const raw = zlib.inflateSync(Buffer.concat(idat)), stride = w * bpp;
  const out = Buffer.alloc(h * stride);
  for (let y = 0; y < h; y++) {
    const f = raw[y * (stride + 1)], row = y * stride;
    for (let i = 0; i < stride; i++) {
      const x = raw[y * (stride + 1) + 1 + i];
      const a = i >= bpp ? out[row + i - bpp] : 0;
      const b = y ? out[row - stride + i] : 0;
      const c = y && i >= bpp ? out[row - stride + i - bpp] : 0;
      const p = a + b - c, pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
      const pred = [0, a, b, (a + b) >> 1, pa <= pb && pa <= pc ? a : pb <= pc ? b : c][f];
      out[row + i] = (x + pred) & 255;
    }
  }
  return { w, h, bpp, px: out };
}

function bannerPixels(img) {
  let n = 0;
  for (let i = 0; i < img.px.length; i += img.bpp) {
    const r = img.px[i], g = img.px[i + 1], b = img.px[i + 2];
    if (r > 200 && g < 110 && b < 120) n++;
  }
  return n;
}

const limit = Number(process.env.MEDHA_BANNER_PIXELS || 150);
const file = process.argv[2];
if (!file) { console.error("usage: capture-check.js <capture.png>"); process.exit(2); }
const n = bannerPixels(decode(fs.readFileSync(file)));
if (n > limit) { console.error(`error banner in the capture: ${n} red pixels (limit ${limit})`); process.exit(1); }
console.log(`no error banner: ${n} red pixels (limit ${limit})`);
