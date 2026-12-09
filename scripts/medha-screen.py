#!/usr/bin/env python3
"""medha-screen.py - the screen check of the release gate.

Usage:
  medha-screen.py capture <out.png>
  medha-screen.py check <capture.png> [--min-pixels N]

`capture` takes a screenshot of the desktop with whichever tool is installed (grim, scrot,
import or screencapture). `check` fails when the capture holds the red of Obsidian's error text,
which is what the board paints when it cannot be read (`.medha-error`, `--text-error`).

It is a tripwire, not a judge: it cannot tell a good board from a bad one, only that the
banner is on screen. The last look stays human (RELEASING.md). Standard library only; reads
non-interlaced 8-bit RGB and RGBA PNGs, which is what the capture tools write.

Exit status: 0 no banner, 1 banner found or capture unreadable, 2 usage.
"""
import shutil
import struct
import subprocess
import sys
import zlib

# --text-error in the two default themes of Obsidian: dark #fb464c, light #e93147.
REDS = [(0xFB, 0x46, 0x4C), (0xE9, 0x31, 0x47)]
TOLERANCE = 24
DEFAULT_MIN = 150  # the heading and the message of the banner are a few hundred pixels at least


def read_png(path):
    with open(path, "rb") as fh:
        data = fh.read()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("not a PNG file")
    pos, idat, hdr = 8, [], None
    while pos + 8 <= len(data):
        n, kind = struct.unpack(">I4s", data[pos:pos + 8])
        body = data[pos + 8:pos + 8 + n]
        pos += 12 + n
        if kind == b"IHDR":
            hdr = struct.unpack(">IIBBBBB", body)
        elif kind == b"IDAT":
            idat.append(body)
        elif kind == b"IEND":
            break
    if hdr is None or not idat:
        raise ValueError("PNG has no header or no image data")
    w, h, depth, ctype, _, _, interlace = hdr
    if depth != 8 or ctype not in (2, 6) or interlace:
        raise ValueError("only 8-bit RGB/RGBA non-interlaced PNG is supported")
    bpp = 3 if ctype == 2 else 4
    raw = zlib.decompress(b"".join(idat))
    stride = w * bpp
    rows, prev = [], bytearray(stride)
    for y in range(h):
        off = y * (stride + 1)
        ft, line = raw[off], bytearray(raw[off + 1:off + 1 + stride])
        if len(line) != stride:
            raise ValueError("PNG data is truncated")
        for i in range(stride):
            a = line[i - bpp] if i >= bpp else 0
            b = prev[i]
            c = prev[i - bpp] if i >= bpp else 0
            if ft == 1:
                line[i] = (line[i] + a) & 255
            elif ft == 2:
                line[i] = (line[i] + b) & 255
            elif ft == 3:
                line[i] = (line[i] + ((a + b) >> 1)) & 255
            elif ft == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pred = a if pa <= pb and pa <= pc else (b if pb <= pc else c)
                line[i] = (line[i] + pred) & 255
            elif ft != 0:
                raise ValueError("bad PNG filter")
        rows.append(line)
        prev = line
    return w, h, bpp, rows


def count_red(path):
    w, h, bpp, rows = read_png(path)
    n = 0
    for line in rows:
        for x in range(0, w * bpp, bpp):
            r, g, b = line[x], line[x + 1], line[x + 2]
            for rr, gg, bb in REDS:
                if abs(r - rr) <= TOLERANCE and abs(g - gg) <= TOLERANCE and abs(b - bb) <= TOLERANCE:
                    n += 1
                    break
    return n


def usage():
    sys.stderr.write(__doc__.split("Exit status")[0])
    sys.exit(2)


def main(argv):
    if len(argv) < 2:
        usage()
    cmd = argv[0]
    if cmd == "capture" and len(argv) == 2:
        out = argv[1]
        for tool, args in (("grim", ["grim", out]), ("scrot", ["scrot", "-o", out]),
                           ("import", ["import", "-window", "root", out]),
                           ("screencapture", ["screencapture", "-x", out])):
            if shutil.which(tool):
                if subprocess.call(args) == 0:
                    print("captured %s with %s" % (out, tool))
                    return 0
                sys.stderr.write("medha-screen: %s failed\n" % tool)
                return 1
        sys.stderr.write("medha-screen: no capture tool (grim, scrot, import, screencapture)\n")
        return 1
    if cmd == "check":
        minimum = DEFAULT_MIN
        rest = argv[1:]
        if len(rest) == 3 and rest[1] == "--min-pixels":
            minimum, rest = int(rest[2]), rest[:1]
        if len(rest) != 1:
            usage()
        try:
            n = count_red(rest[0])
        except (OSError, ValueError, zlib.error) as e:
            sys.stderr.write("medha-screen: cannot read %s: %s\n" % (rest[0], e))
            return 1
        if n >= minimum:
            sys.stderr.write("medha-screen: FAIL, %d error-red pixels in %s: the board shows an error banner\n" % (n, rest[0]))
            return 1
        print("medha-screen: ok, no error banner (%d red pixels)" % n)
        return 0
    usage()


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
