#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
# Write the worn-ink texture date stamps are masked with, as a PNG served
# from the app itself: the content policy refuses images made at run time
# (`data:` URLs). Run from the repository root:
#   python3 scripts/ink-texture.py
# The texture is the same each run (a fixed seed).
import math
import struct
import zlib

WIDTH = 140
HEIGHT = 48
OUT = "app/static/ink.png"


def mulberry32(seed):
    """Numbers in [0, 1), as `seeded` in app/src/home/seeded.ts."""
    state = seed

    def imul(a, b):
        return (a * b) & 0xFFFFFFFF

    def next_value():
        nonlocal state
        state = (state + 0x6D2B79F5) & 0xFFFFFFFF
        t = imul(state ^ (state >> 15), 1 | state)
        t = ((t + imul(t ^ (t >> 7), 61 | t)) & 0xFFFFFFFF) ^ t
        return ((t ^ (t >> 14)) & 0xFFFFFFFF) / 4294967296

    return next_value


def alpha_rows():
    random = mulberry32(7)
    rows = []
    for y in range(HEIGHT):
        row = bytearray()
        for x in range(WIDTH):
            blot = math.sin(x * 0.21) * math.cos(y * 0.37) > 0.78
            alpha = 90 if blot else round(170 + random() * 85)
            row += bytes((0, 0, 0, min(255, alpha)))
        rows.append(bytes(row))
    return rows


def chunk(kind, data):
    body = kind + data
    return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)


def main():
    raw = b"".join(b"\x00" + row for row in alpha_rows())
    header = struct.pack(">IIBBBBB", WIDTH, HEIGHT, 8, 6, 0, 0, 0)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")
    with open(OUT, "wb") as f:
        f.write(png)
    print(f"{OUT}: {len(png)} bytes")


if __name__ == "__main__":
    main()
