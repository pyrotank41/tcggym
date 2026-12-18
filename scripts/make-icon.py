#!/usr/bin/env python3
"""Draws the app icon (a small cairn of three stones) as a 1024x1024 PNG, with no libraries.
Our own simple artwork. Usage: scripts/make-icon.py apps/desktop/app-icon.png"""
import struct, sys, zlib

N = 1024

def inside_round_rect(x, y, r):
    cx = min(max(x, r), N - 1 - r)
    cy = min(max(y, r), N - 1 - r)
    return (x - cx) ** 2 + (y - cy) ** 2 <= r * r

def ellipse(x, y, cx, cy, rx, ry):
    return ((x - cx) / rx) ** 2 + ((y - cy) / ry) ** 2 <= 1.0

stones = [  # (cx, cy, rx, ry, colour) bottom to top
    (512, 735, 290, 120, (203, 196, 214)),
    (512, 560, 220, 100, (222, 216, 232)),
    (512, 410, 150, 84, (240, 236, 246)),
]
rows = []
for y in range(N):
    row = bytearray([0])
    for x in range(N):
        if not inside_round_rect(x, y, 200):
            row += bytes((0, 0, 0, 0))
            continue
        t = y / N
        px = (int(52 + 20 * t), int(56 + 20 * t), int(78 + 24 * t), 255)  # calm slate background
        for cx, cy, rx, ry, col in stones:
            if ellipse(x, y, cx, cy, rx, ry):
                shade = 1.0 - 0.18 * ((y - (cy - ry)) / (2 * ry))
                px = (int(col[0] * shade), int(col[1] * shade), int(col[2] * shade), 255)
        row += bytes(px)
    rows.append(bytes(row))
raw = b"".join(rows)

def chunk(tag, data):
    c = struct.pack(">I", len(data)) + tag + data
    return c + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", N, N, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")
open(sys.argv[1], "wb").write(png)
