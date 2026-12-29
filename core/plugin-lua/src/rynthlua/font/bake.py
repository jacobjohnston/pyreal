#!/usr/bin/env python3
"""Bakes `noto-sans.bin`, the letters of a RynthLua script's windows, from Horizon's glyph pages.

    python3 -I core/plugin-lua/src/rynthlua/font/bake.py

Noto Sans at three sizes, for a screen at 1, 1.5 and 2 pixels to the point, on one page of
coverage. Little-endian: the page's width and height and the count of sizes (u16 each); per size
its pixels, line height, ascent and count of glyphs (u16 each), then each glyph: its character,
left and top (u16 each), width and height (u8 each), and what to add to its width for the pen's
advance and to the pen's top (i8 each); then the page, a byte a pixel, its first cell solid.
"""

import json
import pathlib
import struct
import zlib

HERE = pathlib.Path(__file__).resolve().parent
PIECES = HERE.parents[4] / "pyreal/client/crates/horizon/pieces"
SIZES = (13, 20, 26)
WIDTH = 512


def gray(path):
    """The pixels of an 8-bit gray PNG, a row a `bytes`."""
    data = path.read_bytes()
    at, packed, head = 8, b"", None
    while at < len(data):
        size, kind = struct.unpack(">I4s", data[at : at + 8])
        body = data[at + 8 : at + 8 + size]
        if kind == b"IHDR":
            head = struct.unpack(">IIBBBBB", body)
        elif kind == b"IDAT":
            packed += body
        at += 12 + size
    width, height, depth, color, _, _, interlace = head
    assert (depth, color, interlace) == (8, 0, 0), head
    raw, rows, before = zlib.decompress(packed), [], bytes(width)
    for y in range(height):
        line = raw[y * (width + 1) : (y + 1) * (width + 1)]
        how, row = line[0], bytearray(line[1:])
        for x in range(width):
            a = row[x - 1] if x else 0
            b = before[x]
            c = before[x - 1] if x else 0
            if how == 1:
                add = a
            elif how == 2:
                add = b
            elif how == 3:
                add = (a + b) // 2
            elif how == 4:
                p = a + b - c
                add = min((abs(p - a), 0, a), (abs(p - b), 1, b), (abs(p - c), 2, c))[2]
            else:
                add = 0
            row[x] = (row[x] + add) & 255
        rows.append(bytes(row))
        before = row
    return rows


def main():
    font = json.loads((PIECES / "fonts.json").read_text())
    body = {s["size"]: s for s in font["families"]["Body"]["sizes"]}
    pages, page, sizes = {}, [bytearray(WIDTH) for _ in range(4)], b""
    for y in range(3):
        page[y][0:3] = b"\xff" * 3
    x, y, row = 4, 0, 4
    for px in SIZES:
        s = body[px]
        glyphs = b""
        for g in sorted(s["glyphs"]):
            code, on, left, top, w, h, adjust, down = g[:8]
            if on not in pages:
                pages[on] = gray(PIECES / f"font-{on}.png")
            if x + w + 1 > WIDTH:
                x, y, row = 0, y + row, 0
            while len(page) < y + h + 1:
                page.append(bytearray(WIDTH))
            for i in range(h):
                page[y + i][x : x + w] = pages[on][top + i][left : left + w]
            glyphs += struct.pack("<HHHBBbb", code, x, y, w, h, adjust, down)
            x, row = x + w + 1, max(row, h + 1)
        sizes += struct.pack("<HHHH", px, s["line_height"], s["ascent"], len(s["glyphs"])) + glyphs
    out = struct.pack("<HHH", WIDTH, len(page), len(SIZES)) + sizes + b"".join(page)
    (HERE / "noto-sans.bin").write_bytes(out)
    print(WIDTH, len(page), len(out))


main()
