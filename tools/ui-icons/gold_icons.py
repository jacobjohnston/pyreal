"""The interface's gold icons, drawn to match its painted menu icons, and packed into its atlases.

    python3 -I tools/ui-icons/gold_icons.py [--only coins,stamp] [--preview <file.png>] [--no-pack]

Each icon is a white shape and a set of engraved lines (SVG, 384 px). The recipe that makes it
gold, the one the menu icons were matched by:

1. Height: the shape blurred and levelled so its edges round over, the engravings cut into it.
2. Light: the height shaded from the upper left, falling off from top to bottom.
3. Tone: the light spread evenly over the shape (histogram matched), then coloured by a gradient
   taken from the menu icons themselves (`menu.*` pieces at scale 3, every opaque pixel sorted by
   brightness): near-black brown, deep amber, gold, pale yellow.
4. Grit: a slight, fine grain and faint mottling, added after the tone so it stays small.
5. A dark brown rim round the shape; then 96, 64 and 32 px with a light sharpen.

The Spellbook's numerals and filter marks are etched instead (`make_etched`): a pale
floor with shaded walls, a dark rim and a lit lip, for drawing over a picture.

An icon whose name ends in `-red` is for a step that cannot be taken back: the same light, coloured
from near-black up through the red of the interface's danger buttons.

With `--no-pack` the icons are only written to the work folder. Otherwise each is put in
`pyreal/client/crates/horizon/pieces/` at its manifest place (or below the last piece of each
atlas when it is new) as `icon.<name>`, 32 layout units square.

Needs ImageMagick 7 (`magick`). Run from the repository root.
"""

import argparse
import json
import math
import os
import subprocess
import sys

N = 384
PIECES = "pyreal/client/crates/horizon/pieces"
WORK = os.environ.get("UI_ICONS_WORK", "target/ui-icons")
W = 'fill="white"'
MENU = ["menu.character", "menu.journal", "menu.spellbook", "menu.inventory", "menu.allegiance",
        "menu.settings", "menu.map"]


def run(cmd):
    subprocess.run(cmd, shell=True, check=True)


def ellipse_arc(cx, cy, rx, ry, lo=0.0, hi=math.pi, width=5):
    pts = " ".join(f"{cx + rx * math.cos(t):.1f},{cy + ry * math.sin(t):.1f}"
                   for t in [lo + (hi - lo) * i / 40 for i in range(41)])
    return f'<polyline points="{pts}" fill="none" stroke="white" stroke-width="{width}"/>'


def rotated(pts, deg, cx=192, cy=192):
    t = math.radians(deg)
    c, s = math.cos(t), math.sin(t)
    return " ".join(f"{cx + (x - cx) * c - (y - cy) * s:.1f},{cy + (x - cx) * s + (y - cy) * c:.1f}"
                    for x, y in pts)


def star(cx, cy, n, outer, inner, turn=-math.pi / 2):
    return " ".join(f"{cx + (outer if i % 2 == 0 else inner) * math.cos(turn + math.pi * i / n):.1f},"
                    f"{cy + (outer if i % 2 == 0 else inner) * math.sin(turn + math.pi * i / n):.1f}"
                    for i in range(2 * n))


def coins():
    rx, ry, t = 82, 30, 20

    def coin(cx, cy, fill=W):
        return (f'<rect x="{cx - rx}" y="{cy}" width="{2 * rx}" height="{t}" {fill}/>'
                f'<ellipse cx="{cx}" cy="{cy + t}" rx="{rx}" ry="{ry}" {fill}/>'
                f'<ellipse cx="{cx}" cy="{cy}" rx="{rx}" ry="{ry}" {fill}/>')

    def face(cx, cy):
        return (f'<ellipse cx="{cx}" cy="{cy}" rx="{rx}" ry="{ry}" fill="none" stroke="white" stroke-width="5"/>'
                f'<ellipse cx="{cx}" cy="{cy}" rx="{rx - 18}" ry="{ry - 8}" fill="none" stroke="white" stroke-width="4"/>')

    back = [(150, 300 - i * 26) for i in range(6)]
    front = [(256, 320 - i * 26) for i in range(4)]
    body = "".join(coin(x, y) for x, y in front + back)
    # Each coin's lower edge is a seam that curves with the stack's tilt. The front stack's shape
    # hides the back stack's seams; then its own seams, its side, and the top coin's milled rim.
    detail = face(*back[-1]) + "".join(ellipse_arc(x, y + t, rx, ry) for x, y in back[1:])
    detail += "".join(coin(x, y, 'fill="black"') for x, y in front)
    detail += face(*front[-1]) + "".join(ellipse_arc(x, y + t, rx, ry) for x, y in front[1:])
    detail += (f'<polyline points="{front[0][0] - rx},{front[0][1] + t} {front[-1][0] - rx},{front[-1][1]}" '
               f'fill="none" stroke="white" stroke-width="5"/>')
    detail += ellipse_arc(front[0][0], front[0][1] + t, rx, ry, math.pi / 2, math.pi)
    x, y = front[-1]
    for i in range(1, 12):
        a = math.pi * i / 12
        px, py = x + rx * math.cos(a), y + ry * math.sin(a)
        detail += f'<line x1="{px:.1f}" y1="{py + 3:.1f}" x2="{px:.1f}" y2="{py + 17:.1f}" stroke="white" stroke-width="3"/>'
    return body, detail


def hourglass():
    body = (f'<rect x="92" y="40" width="200" height="34" rx="10" {W}/>'
            f'<rect x="92" y="310" width="200" height="34" rx="10" {W}/>'
            f'<rect x="104" y="70" width="18" height="244" {W}/><rect x="262" y="70" width="18" height="244" {W}/>'
            f'<path d="M128 74 L256 74 L256 104 Q256 150 204 192 Q256 234 256 280 L256 310 L128 310 L128 280 '
            f'Q128 234 180 192 Q128 150 128 104 Z" {W}/>')
    detail = ('<path d="M140 86 L244 86 Q244 140 192 186 Q140 140 140 86 Z" fill="none" stroke="white" stroke-width="5"/>'
              '<path d="M150 298 L234 298 Q228 250 192 232 Q156 250 150 298 Z" fill="white"/>'
              '<line x1="192" y1="192" x2="192" y2="236" stroke="white" stroke-width="5"/>'
              '<line x1="100" y1="57" x2="284" y2="57" stroke="white" stroke-width="4"/>'
              '<line x1="100" y1="327" x2="284" y2="327" stroke="white" stroke-width="4"/>')
    return body, detail


def luminance():
    pts = []
    for i in range(16):
        a = math.pi * 2 * i / 16 - math.pi / 2
        r = 170 if i % 2 == 0 else 78
        if i % 4 == 2:
            r = 128
        pts.append(f"{192 + r * math.cos(a):.1f},{192 + r * math.sin(a):.1f}")
    body = f'<polygon points="{" ".join(pts)}" {W}/><circle cx="192" cy="192" r="70" {W}/>'
    detail = ('<circle cx="192" cy="192" r="70" fill="none" stroke="white" stroke-width="6"/>'
              '<circle cx="192" cy="192" r="44" fill="none" stroke="white" stroke-width="4"/>')
    return body, detail


def stamp():
    edge = " ".join(f"{192 + (160 if i % 2 == 0 else 146) * math.cos(math.pi * 2 * i / 48):.1f},"
                    f"{192 + (160 if i % 2 == 0 else 146) * math.sin(math.pi * 2 * i / 48):.1f}" for i in range(48))
    return (f'<polygon points="{edge}" {W}/>',
            f'<circle cx="192" cy="192" r="118" fill="none" stroke="white" stroke-width="7"/>'
            f'<polygon points="{star(192, 192, 5, 78, 32)}" fill="white"/>')


def key():
    body = (f'<circle cx="112" cy="192" r="74" {W}/><rect x="170" y="176" width="180" height="32" rx="8" {W}/>'
            f'<rect x="300" y="200" width="24" height="56" {W}/><rect x="256" y="200" width="24" height="44" {W}/>')
    detail = ('<circle cx="112" cy="192" r="34" fill="white"/>'
              '<circle cx="112" cy="192" r="58" fill="none" stroke="white" stroke-width="5"/>'
              '<line x1="180" y1="192" x2="340" y2="192" stroke="white" stroke-width="4"/>')
    return body, detail


def note():
    body = (f'<rect x="60" y="96" width="264" height="190" rx="14" {W}/>'
            f'<rect x="40" y="80" width="40" height="222" rx="20" {W}/>'
            f'<rect x="304" y="80" width="40" height="222" rx="20" {W}/>')
    detail = ('<line x1="100" y1="140" x2="284" y2="140" stroke="white" stroke-width="6"/>'
              '<line x1="100" y1="176" x2="284" y2="176" stroke="white" stroke-width="6"/>'
              '<line x1="100" y1="212" x2="230" y2="212" stroke="white" stroke-width="6"/>'
              '<circle cx="262" cy="240" r="26" fill="white"/>')
    return body, detail


def swords():
    def rect(x, y, w, h):
        return [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]

    sword = [[(174, 44), (192, 8), (210, 44), (210, 262), (174, 262)], rect(118, 258, 148, 30),
             rect(180, 286, 24, 56), [(192, 334), (212, 354), (192, 374), (172, 354)]]
    body = detail = ""
    # ImageMagick's own SVG renderer ignores transforms: the swords are turned here.
    for d in (45, -45):
        body += "".join(f'<polygon points="{rotated(part, d)}" {W}/>' for part in sword)
        detail += f'<polyline points="{rotated([(192, 46), (192, 262)], d)}" fill="none" stroke="white" stroke-width="5"/>'
    return body, detail


def bar(x1, y1, x2, y2, w):
    """A straight bar `w` wide from one point to another, as polygon points."""
    dx, dy = x2 - x1, y2 - y1
    n = math.hypot(dx, dy) or 1.0
    ox, oy = -dy / n * w / 2, dx / n * w / 2
    return (f"{x1 + ox:.1f},{y1 + oy:.1f} {x2 + ox:.1f},{y2 + oy:.1f} "
            f"{x2 - ox:.1f},{y2 - oy:.1f} {x1 - ox:.1f},{y1 - oy:.1f}")


def line(x1, y1, x2, y2, w=5):
    return f'<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" stroke="white" stroke-width="{w}"/>'


def ring(cx, cy, r, w=5):
    return f'<circle cx="{cx}" cy="{cy}" r="{r}" fill="none" stroke="white" stroke-width="{w}"/>'


def wand():
    body = (f'<polygon points="{bar(70, 320, 236, 154, 34)}" {W}/>'
            f'<polygon points="{star(276, 112, 4, 96, 22)}" {W}/>'
            f'<polygon points="{star(132, 92, 4, 40, 10)}" {W}/>'
            f'<polygon points="{star(320, 250, 4, 36, 9)}" {W}/>')
    detail = (line(98, 268, 122, 292, 6) + line(190, 176, 214, 200, 6) + line(206, 160, 230, 184, 4)
              + line(276, 32, 276, 192, 4) + line(196, 112, 356, 112, 4))
    return body, detail


def players():
    def bust(cx, cy, r, sw, f):
        return (f'<circle cx="{cx}" cy="{cy}" r="{r}" {f}/>'
                f'<path d="M{cx - sw} 348 Q{cx - sw} {cy + r + 30} {cx} {cy + r + 24} '
                f'Q{cx + sw} {cy + r + 30} {cx + sw} 348 Z" {f}/>')
    body = bust(258, 96, 52, 92, W) + bust(142, 158, 62, 110, W)
    # The figure in front is cut round, so the one behind reads apart from it.
    detail = bust(142, 158, 62, 110, 'fill="none" stroke="white" stroke-width="18"')
    detail += bust(142, 158, 62, 110, 'fill="black"')
    return body, detail


def compass():
    body = (f'<polygon points="{star(192, 192, 4, 176, 46)}" {W}/>'
            f'<circle cx="192" cy="192" r="112" {W}/>')
    detail = ring(192, 192, 112, 6) + ring(192, 192, 92, 3)
    detail += f'<polygon points="{star(192, 192, 4, 86, 20, -math.pi / 4)}" fill="none" stroke="white" stroke-width="4"/>'
    for a in range(4):
        t = -math.pi / 2 + a * math.pi / 2
        detail += line(192, 192, round(192 + 172 * math.cos(t)), round(192 + 172 * math.sin(t)), 4)
    detail += '<circle cx="192" cy="192" r="14" fill="white"/>'
    return body, detail


def target():
    body = (f'<circle cx="192" cy="192" r="150" {W}/>'
            f'<rect x="180" y="16" width="24" height="352" {W}/><rect x="16" y="180" width="352" height="24" {W}/>')
    detail = ring(192, 192, 116, 7) + ring(192, 192, 70, 7) + '<circle cx="192" cy="192" r="26" fill="white"/>'
    return body, detail


def chest():
    body = (f'<rect x="58" y="176" width="268" height="150" rx="8" {W}/>'
            f'<path d="M58 176 L58 132 Q58 70 192 66 Q326 70 326 132 L326 176 Z" {W}/>')
    detail = (line(58, 178, 326, 178, 9) + line(108, 72, 108, 326, 7) + line(276, 72, 276, 326, 7)
              + '<rect x="168" y="162" width="48" height="62" rx="6" fill="none" stroke="white" stroke-width="5"/>'
              + '<circle cx="192" cy="186" r="9" fill="white"/><rect x="188" y="190" width="8" height="22" fill="white"/>')
    return body, detail


def globe():
    body = f'<circle cx="192" cy="192" r="160" {W}/>'
    detail = ring(192, 192, 160, 6)
    detail += f'<ellipse cx="192" cy="192" rx="62" ry="160" fill="none" stroke="white" stroke-width="5"/>'
    detail += f'<ellipse cx="192" cy="192" rx="120" ry="160" fill="none" stroke="white" stroke-width="4"/>'
    detail += line(192, 32, 192, 352, 5) + line(32, 192, 352, 192, 5)
    detail += ellipse_arc(192, 96, 132, 26, 0, math.pi, 4) + ellipse_arc(192, 288, 132, 26, math.pi, 2 * math.pi, 4)
    return body, detail


def scroll():
    body = (f'<rect x="96" y="80" width="192" height="226" {W}/>'
            f'<rect x="66" y="52" width="252" height="50" rx="25" {W}/>'
            f'<rect x="66" y="284" width="252" height="50" rx="25" {W}/>')
    detail = (line(80, 102, 304, 102, 6) + line(80, 284, 304, 284, 6)
              + ring(92, 77, 12, 5) + ring(292, 309, 12, 5)
              + "".join(line(124, y, 260 if i % 3 != 2 else 210, y, 6) for i, y in enumerate(range(138, 262, 30))))
    return body, detail


def portal():
    body = f'<circle cx="192" cy="192" r="160" {W}/>'
    pts = []
    for i in range(240):
        t = i / 240 * 3.2 * math.pi
        r = 14 + 128 * i / 240
        pts.append(f"{192 + r * math.cos(t):.1f},{192 + r * math.sin(t):.1f}")
    detail = ring(192, 192, 160, 7) + f'<polyline points="{" ".join(pts)}" fill="none" stroke="white" stroke-width="9"/>'
    return body, detail


def shield():
    edge = "M192 32 L322 82 L312 202 Q294 296 192 352 Q90 296 72 202 L62 82 Z"
    inner = "M192 64 L294 104 L286 200 Q272 276 192 320 Q112 276 98 200 L90 104 Z"
    body = f'<path d="{edge}" {W}/>'
    detail = (f'<path d="{inner}" fill="none" stroke="white" stroke-width="6"/>'
              + line(192, 66, 192, 318, 6) + line(94, 168, 290, 168, 6))
    return body, detail


def crown():
    body = (f'<polygon points="70,280 70,118 134,204 192,92 250,204 314,118 314,280" {W}/>'
            f'<rect x="62" y="266" width="260" height="56" rx="6" {W}/>'
            f'<circle cx="70" cy="104" r="22" {W}/><circle cx="192" cy="76" r="24" {W}/><circle cx="314" cy="104" r="22" {W}/>')
    detail = (line(62, 268, 322, 268, 6) + line(62, 320, 322, 320, 4)
              + '<circle cx="128" cy="294" r="10" fill="white"/><circle cx="192" cy="294" r="13" fill="white"/>'
              + '<circle cx="256" cy="294" r="10" fill="white"/>')
    return body, detail


def horn():
    body = (f'<polygon points="104,156 104,228 300,320 300,64" {W}/>'
            f'<ellipse cx="300" cy="192" rx="30" ry="128" {W}/>'
            f'<rect x="44" y="168" width="64" height="48" rx="10" {W}/>')
    detail = (f'<ellipse cx="300" cy="192" rx="18" ry="112" fill="none" stroke="white" stroke-width="6"/>'
              + line(104, 152, 104, 232, 7) + line(190, 116, 190, 268, 5) + line(240, 92, 240, 292, 4))
    return body, detail


def cloud():
    body = (f'<circle cx="126" cy="210" r="70" {W}/><circle cx="204" cy="160" r="94" {W}/>'
            f'<circle cx="280" cy="214" r="64" {W}/><rect x="126" y="200" width="154" height="78" {W}/>')
    detail = ('<polygon points="210,148 156,236 196,236 172,316 240,212 200,212 228,148" fill="white"/>'
              + ellipse_arc(204, 160, 94, 94, math.pi * 1.05, math.pi * 1.6, 4))
    return body, detail


def flag():
    body = (f'<rect x="76" y="44" width="24" height="306" rx="6" {W}/><circle cx="88" cy="40" r="22" {W}/>'
            f'<path d="M100 62 Q160 28 216 62 Q272 96 326 62 L326 214 Q272 248 216 214 Q160 180 100 214 Z" {W}/>')
    detail = ('<path d="M120 100 Q166 74 214 100 Q262 126 306 100" fill="none" stroke="white" stroke-width="5"/>'
              '<path d="M120 176 Q166 150 214 176 Q262 202 306 176" fill="none" stroke="white" stroke-width="5"/>'
              + line(100, 62, 100, 214, 6))
    return body, detail


def lens():
    body = (f'<circle cx="160" cy="160" r="118" {W}/>'
            f'<polygon points="{bar(236, 236, 340, 340, 52)}" {W}/>')
    detail = (ring(160, 160, 88, 8) + line(250, 250, 274, 274, 8)
              + ellipse_arc(160, 160, 62, 62, math.pi * 1.05, math.pi * 1.45, 6))
    return body, detail


def pin():
    edge = "M192 356 Q112 248 100 172 A92 92 0 1 1 284 172 Q272 248 192 356 Z"
    body = f'<path d="{edge}" {W}/>'
    detail = ring(192, 156, 42, 8) + '<circle cx="192" cy="156" r="18" fill="white"/>'
    return body, detail


def cuirass():
    edge = ("M128 52 Q160 92 192 92 Q224 92 256 52 L318 78 Q330 140 300 176 Q288 250 300 320 "
            "Q192 360 84 320 Q96 250 84 176 Q54 140 66 78 Z")
    body = f'<path d="{edge}" {W}/>'
    # The ridge down the middle, the chest's curve and the waist bands bow down as the front rounds.
    detail = (f'<path d="{edge}" fill="none" stroke="white" stroke-width="6"/>' + line(192, 96, 192, 334, 6)
              + '<path d="M96 168 Q144 214 192 200 Q240 214 288 168" fill="none" stroke="white" stroke-width="6"/>'
              + ellipse_arc(192, 252, 106, 26, 0, math.pi, 5) + ellipse_arc(192, 286, 108, 28, 0, math.pi, 5))
    return body, detail


def quill():
    # The feather from the upper right down to the nib at the lower left.
    vane = "M338 28 Q368 136 266 214 Q204 262 134 276 Q146 208 194 146 Q256 66 338 28 Z"
    body = (f'<path d="{vane}" {W}/>'
            f'<polygon points="{bar(80, 320, 170, 232, 30)}" {W}/>'
            '<polygon points="48,354 62,292 112,336" fill="white"/>')
    detail = (f'<path d="M326 46 Q266 150 150 262" fill="none" stroke="white" stroke-width="7"/>'
              + "".join(line(x, y, x - 40, y - 4, 4) for x, y in ((290, 104), (262, 140), (232, 176), (204, 208)))
              + "".join(line(x, y, x + 4, y + 40, 4) for x, y in ((290, 104), (262, 140), (232, 176)))
              + line(68, 330, 90, 308, 4))
    return body, detail


def waste_bin():
    body = (f'<path d="M86 112 L298 112 L272 348 L112 348 Z" {W}/>'
            f'<rect x="64" y="80" width="256" height="36" rx="10" {W}/>'
            f'<rect x="152" y="44" width="80" height="44" rx="12" {W}/>')
    # The ribs lean in toward the narrower foot.
    detail = (line(64, 118, 320, 118, 7)
              + '<rect x="168" y="58" width="48" height="22" rx="6" fill="black"/>'
              + "".join(line(192 + d, 146, 192 + d * 0.78, 322, 8) for d in (-64, 0, 64)))
    return body, detail


def plus():
    body = (f'<polygon points="152,40 232,40 232,152 344,152 344,232 232,232 232,344 152,344 152,232 40,232 '
            f'40,152 152,152" {W}/>')
    detail = ('<polygon points="174,62 210,62 210,174 322,174 322,210 210,210 210,322 174,322 174,210 62,210 '
              '62,174 174,174" fill="none" stroke="white" stroke-width="6"/>')
    return body, detail


def bag():
    # A drawstring sack: the flared mouth, the neck tied, and the body full and round below it.
    body = ('<path d="M150 70 Q192 92 234 70 L262 52 Q270 96 230 128 L226 140 Q330 190 324 272 '
            'Q318 346 192 350 Q66 346 60 272 Q54 190 158 140 L154 128 Q114 96 122 52 Z" fill="white"/>')
    # The cord bows round the neck, and the folds curve with the body's front.
    detail = (ellipse_arc(192, 134, 46, 12, 0, math.pi, 10)
              + '<circle cx="246" cy="150" r="11" fill="white"/>'
              + line(246, 158, 262, 196, 6)
              + '<path d="M150 178 Q120 236 132 300" fill="none" stroke="white" stroke-width="5"/>'
              + '<path d="M234 178 Q264 236 252 300" fill="none" stroke="white" stroke-width="5"/>'
              + ellipse_arc(192, 70, 42, 10, 0, math.pi, 5))
    return body, detail


# The corpse's loot icons: a tied sack, one with things in it and an empty one. An open sack's
# third part is the inside seen through its mouth, darkened after the tone.
SACK = ("M112 158 Q44 214 44 282 Q44 352 192 354 Q340 352 340 282 Q340 214 272 158 Z")
MOUTH = (192, 152, 104, 34)


def loot_tied():
    # The neck drawn tight under a flared mouth, a thick cord round it with its ends hanging.
    body = ('<path d="M124 40 Q158 62 192 44 Q226 62 260 40 Q268 84 224 118 L224 134 Q340 188 340 276 '
            'Q340 352 192 354 Q44 352 44 276 Q44 188 160 134 L160 118 Q116 84 124 40 Z" fill="white"/>'
            f'<rect x="142" y="110" width="100" height="34" rx="15" {W}/>')
    ends = "M232 138 Q262 160 256 206 M232 138 Q290 150 298 196"
    detail = (line(146, 110, 238, 110, 7) + line(146, 144, 238, 144, 7)
              + line(172, 60, 180, 104, 6) + line(212, 60, 204, 104, 6)
              + '<path d="M150 168 Q92 226 104 312" fill="none" stroke="white" stroke-width="7"/>'
              + '<path d="M192 160 Q182 240 194 312" fill="none" stroke="white" stroke-width="6"/>'
              + '<path d="M262 236 Q292 268 278 314" fill="none" stroke="white" stroke-width="7"/>'
              + f'<path d="{ends}" fill="none" stroke="white" stroke-width="26"/>'
              + f'<path d="{ends}" fill="none" stroke="black" stroke-width="13"/>')
    return body, detail


def loot_items():
    # A sword's hilt, a gem and a coin stand out of the mouth, its near lip in front of them.
    def turned(*pts):
        return rotated(pts, -20, 132, 180)

    hilt = (f'<polygon points="{turned((119, 40), (145, 40), (145, 190), (119, 190))}" {W}/>'
            f'<polygon points="{turned((78, 96), (186, 96), (186, 122), (78, 122))}" {W}/>')
    px, py = (float(v) for v in turned((132, 34)).split(","))
    hilt += f'<circle cx="{px}" cy="{py}" r="22" {W}/>'
    gem = f'<polygon points="182,44 230,44 260,82 206,170 152,82" {W}/>'
    coin = f'<circle cx="272" cy="136" r="46" {W}/>'
    x, y, w, h = MOUTH[0], MOUTH[1] + 20, MOUTH[2] + 16, MOUTH[3] + 10
    body = f'<path d="{SACK}" {W}/><ellipse cx="{x}" cy="{y}" rx="{w}" ry="{h}" {W}/>' + hilt + gem + coin
    # What the things hide of the mouth behind them, then the lip and the sack over their feet.
    rim = f'<ellipse cx="{x}" cy="{y}" rx="{w}" ry="{h}" fill="none" stroke="white" stroke-width="6"/>'
    black = 'fill="black"'
    edge = 'fill="none" stroke="white" stroke-width="7"'
    front = (f'<path d="M{x - w} {y} A{w} {h} 0 0 0 {x + w} {y} L{x + w} 384 L{x - w} 384 Z" {black}/>'
             f'<path d="M{x - w + 18} {y + 4} A{w - 18} {h - 14} 0 0 0 {x + w - 18} {y + 4} '
             f'L{x + w} {y} A{w} {h} 0 0 1 {x - w} {y} Z" {black}/>')
    detail = (rim + hilt.replace(W, black) + coin.replace(W, black) + coin.replace(W, edge)
              + '<circle cx="272" cy="136" r="28" fill="none" stroke="white" stroke-width="6"/>'
              + f'<polyline points="{turned((78, 124), (186, 124))}" {edge}/><polyline points="{turned((78, 94), (186, 94))}" {edge}/>'
              + f'<polyline points="{turned((119, 58), (145, 58))}" {edge}/>'
              + gem.replace(W, black) + gem.replace(W, edge)
              + line(152, 82, 260, 82, 6) + line(188, 82, 206, 164, 5) + line(224, 82, 206, 164, 5)
              + front + ellipse_arc(x, y, w - 14, h - 12, 0.1, math.pi - 0.1, 7) + ellipse_arc(x, y, w, h, 0, math.pi, 8)
              + '<path d="M104 236 Q88 272 106 322" fill="none" stroke="white" stroke-width="7"/>'
              + '<path d="M280 236 Q296 272 278 322" fill="none" stroke="white" stroke-width="7"/>'
              + '<path d="M192 244 Q184 280 194 316" fill="none" stroke="white" stroke-width="6"/>')
    hollow = (f'<ellipse cx="{x}" cy="{y}" rx="{w - 18}" ry="{h - 14}" {W}/>'
              + "".join(t.replace(W, f'{black} stroke="black" stroke-width="8"') for t in (hilt, gem, coin)))
    return body, detail, hollow


def loot_empty():
    # The mouth gapes on a dark inside, and the sides have sunk.
    body = ('<path d="M80 150 Q92 214 60 262 Q24 322 74 344 Q132 358 192 354 Q252 358 310 344 '
            'Q360 322 324 262 Q292 214 304 150 Z" fill="white"/>' + '<ellipse cx="192" cy="146" rx="122" ry="54" fill="white"/>')
    detail = (ellipse_arc(192, 150, 122, 54, 0, math.pi, 8)
              + '<path d="M112 216 Q134 262 94 316" fill="none" stroke="white" stroke-width="8"/>'
              + '<path d="M272 216 Q250 262 290 316" fill="none" stroke="white" stroke-width="8"/>'
              + '<path d="M150 236 Q196 276 236 244" fill="none" stroke="white" stroke-width="7"/>'
              + '<path d="M140 304 Q196 330 246 300" fill="none" stroke="white" stroke-width="7"/>')
    return body, detail, '<ellipse cx="192" cy="142" rx="100" ry="36" fill="white"/>'


# RynthSuite's R, from Barlow Semi Condensed Bold as its dashboard writes RYNTH (Copyright 2017
# The Barlow Project Authors, SIL Open Font License 1.1), scaled to the icon.
RYNTH_R = ("M231 348 L184 221 Q183 220 182 220 L153 220 Q151 220 151 222 L151 347 Q151 350 149 351 "
           "Q147 353 145 353 L91 353 Q89 353 87 351 Q86 350 86 347 L86 37 Q86 34 87 33 Q89 31 91 31 "
           "L204 31 Q231 31 252 43 Q273 55 284 77 Q296 100 296 128 Q296 158 283 179 Q270 201 247 211 "
           "Q244 212 245 215 L298 347 Q298 347 298 349 Q298 353 293 353 L237 353 Q232 353 231 348 Z "
           "M151 89 L151 168 Q151 170 153 170 L193 170 Q210 170 221 159 Q231 147 231 129 Q231 109 221 98 "
           "Q210 87 193 87 L153 87 Q151 87 151 89 Z")


def rynth():
    body = f'<path d="{RYNTH_R}" fill-rule="evenodd" {W}/>'
    # A groove just inside the letter's edge: a wide line with a narrower dark one over it.
    detail = (f'<path d="{RYNTH_R}" fill="none" stroke="white" stroke-width="30"/>'
              f'<path d="{RYNTH_R}" fill="none" stroke="black" stroke-width="18"/>')
    return body, detail


def house():
    body = (f'<polygon points="28,196 192,52 356,196 324,212 192,96 60,212" {W}/>'
            f'<polygon points="78,180 192,82 306,180 306,344 78,344" {W}/>'
            f'<rect x="256" y="58" width="40" height="96" {W}/>')
    detail = ('<polyline points="60,212 192,96 324,212" fill="none" stroke="white" stroke-width="8"/>'
              + line(256, 74, 296, 74, 5)
              + '<path d="M164 344 L164 266 Q192 236 220 266 L220 344" fill="none" stroke="white" stroke-width="7"/>'
              + '<circle cx="208" cy="304" r="6" fill="white"/>'
              + '<rect x="108" y="226" width="40" height="40" fill="none" stroke="white" stroke-width="6"/>'
              + line(128, 226, 128, 266, 4) + line(108, 246, 148, 246, 4)
              + '<rect x="236" y="226" width="40" height="40" fill="none" stroke="white" stroke-width="6"/>'
              + line(256, 226, 256, 266, 4) + line(236, 246, 276, 246, 4)
              + '<circle cx="192" cy="168" r="16" fill="none" stroke="white" stroke-width="5"/>')
    return body, detail


def layout():
    body = f'<rect x="36" y="60" width="312" height="264" rx="18" {W}/>'
    # The screen's parts: a bar along the top, a column down the left, a box in the lower right.
    detail = ('<rect x="36" y="60" width="312" height="264" rx="18" fill="none" stroke="white" stroke-width="7"/>'
              + line(56, 116, 328, 116, 7) + line(130, 116, 130, 304, 7)
              + '<rect x="236" y="222" width="80" height="64" rx="6" fill="none" stroke="white" stroke-width="6"/>'
              + '<circle cx="76" cy="88" r="8" fill="white"/><circle cx="104" cy="88" r="8" fill="white"/>'
              + line(60, 150, 106, 150, 5) + line(60, 178, 106, 178, 5) + line(60, 206, 106, 206, 5))
    return body, detail


def beetle():
    legs = ""
    for y0, y1, dx in ((180, 132, 150), (232, 232, 160), (282, 336, 150)):
        for s in (-1, 1):
            legs += f'<polygon points="{bar(192 + s * 70, y0, 192 + s * dx, y1, 18)}" {W}/>'
    body = (legs + f'<ellipse cx="192" cy="236" rx="96" ry="120" {W}/>'
            f'<ellipse cx="192" cy="122" rx="62" ry="40" {W}/><circle cx="192" cy="78" r="36" {W}/>'
            '<path d="M174 50 Q156 20 124 16" fill="none" stroke="white" stroke-width="12"/>'
            '<path d="M210 50 Q228 20 260 16" fill="none" stroke="white" stroke-width="12"/>')
    # The wing cases part down the middle and meet the shell behind the head in a curve.
    detail = (ellipse_arc(192, 140, 92, 30, 0, math.pi, 7) + line(192, 168, 192, 352, 7)
              + ellipse_arc(192, 108, 56, 16, 0, math.pi, 5)
              + '<path d="M148 200 Q138 260 156 318" fill="none" stroke="white" stroke-width="4"/>'
              + '<path d="M236 200 Q246 260 228 318" fill="none" stroke="white" stroke-width="4"/>')
    return body, detail


def power():
    arc = ellipse_arc(192, 206, 136, 136, -math.pi / 2 + 0.6, 3 * math.pi / 2 - 0.6, 52)
    body = arc + f'<rect x="166" y="28" width="52" height="176" rx="26" {W}/>'
    detail = (ellipse_arc(192, 206, 136, 136, -math.pi / 2 + 0.66, 3 * math.pi / 2 - 0.66, 6)
              + line(192, 52, 192, 180, 6))
    return body, detail


def update():
    # An arrow down into an open tray, seen from the front.
    body = (f'<rect x="160" y="28" width="64" height="150" rx="10" {W}/>'
            f'<polygon points="96,170 288,170 192,272" {W}/>'
            f'<rect x="36" y="300" width="312" height="52" rx="14" {W}/>'
            f'<rect x="36" y="216" width="52" height="136" rx="14" {W}/>'
            f'<rect x="296" y="216" width="52" height="136" rx="14" {W}/>')
    # A groove down the arrow into its head, and the tray's floor meeting its walls.
    detail = (line(192, 48, 192, 236, 7)
              + '<polyline points="122,184 192,256 262,184" fill="none" stroke="white" stroke-width="5"/>'
              + line(88, 304, 296, 304, 7) + line(62, 236, 62, 326, 4) + line(322, 236, 322, 326, 4))
    return body, detail


def numeral(text):
    """A Roman numeral of I and V: stems and a V with one thin stroke, joined by a thin bar along the
    top and the bottom. Upright edges are on multiples of 12, whole pixels at every size."""
    px = 12
    stem, thin, gap = 2 * px, 14, 2 * px
    vee = 8 * px if text == "V" else 7 * px
    top, foot = 10 * px, 22 * px
    left = x = 192 - (sum(vee if c == "V" else stem for c in text)
                      + sum(px if "V" in pair else gap for pair in zip(text, text[1:]))) / 2
    body = ""
    for i, c in enumerate(text):
        if c == "V":
            tip = x + vee / 2
            body += (f'<polygon points="{x},{top} {x + stem + 4},{top} {tip + 8},{foot} {tip - 8},{foot}" {W}/>'
                     f'<polygon points="{x + vee - thin - 2},{top} {x + vee},{top} {tip + 8},{foot} {tip - 4},{foot}" {W}/>')
            x += vee
        else:
            body += f'<rect x="{x}" y="{top}" width="{stem}" height="{foot - top}" {W}/>'
            x += stem
        x += px if "V" in text[i:i + 2] else gap
    right = x - (px if text[-1] == "V" else gap)
    for y in (top - px, foot):
        body += f'<rect x="{left - px}" y="{y}" width="{right - left + 2 * px}" height="{px}" {W}/>'
    return body, ""


def poly(*pts):
    return f'<polygon points="{" ".join(f"{x:.1f},{y:.1f}" for x, y in pts)}" {W}/>'


def path(d):
    return f'<path d="{d}" fill="white" fill-rule="evenodd"/>'


def bust(cx, top, r):
    """A head of radius `r` and shoulders under it."""
    y = top + 2 * r + 12
    return (f'<circle cx="{cx}" cy="{top + r}" r="{r}" {W}/>'
            + path(f"M{cx - 1.9 * r:.0f} {y + 2.1 * r:.0f} Q{cx - 1.9 * r:.0f} {y} {cx} {y} "
                   f"Q{cx + 1.9 * r:.0f} {y} {cx + 1.9 * r:.0f} {y + 2.1 * r:.0f} Z"))


def filter_slashing():
    return path("M298 78 Q318 214 146 266 L122 242 Q250 196 298 78 Z") + poly(
        (96, 224), (112, 208), (180, 276), (164, 292)) + f'<polygon points="{bar(130, 258, 88, 300, 26)}" {W}/>'


def filter_piercing():
    return (poly((304, 80), (272, 208), (236, 172), (176, 112))
            + f'<polygon points="{bar(228, 156, 92, 292, 26)}" {W}/>')


def filter_bludgeoning():
    """A war hammer."""
    return (f'<polygon points="{bar(166, 82, 302, 218, 84)}" {W}/>'
            f'<polygon points="{bar(214, 170, 88, 296, 32)}" {W}/>')


def filter_fire():
    return path("M204 66 Q216 124 262 164 Q300 200 290 246 Q276 314 192 316 Q108 314 94 246 "
                "Q86 200 124 162 Q130 198 156 206 Q148 130 204 66 Z "
                "M196 204 Q158 236 156 262 Q158 292 192 294 Q228 292 230 262 Q230 234 196 204 Z")


def filter_cold():
    body = ""
    for i in range(6):
        t = math.pi * i / 3 - math.pi / 2
        c, sn = math.cos(t), math.sin(t)
        body += f'<polygon points="{bar(192, 192, 192 + 122 * c, 192 + 122 * sn, 20)}" {W}/>'
        for side in (-1, 1):
            u = t + side * math.pi / 4
            x, y = 192 + 66 * c, 192 + 66 * sn
            body += f'<polygon points="{bar(x, y, x + 46 * math.cos(u), y + 46 * math.sin(u), 16)}" {W}/>'
    return body


def filter_acid():
    """A drop and a smaller one apart from it."""
    return path("M162 72 Q236 176 236 222 Q232 288 162 290 Q92 288 88 222 Q88 176 162 72 Z") + path(
        "M280 224 Q308 264 308 282 Q306 308 280 308 Q254 308 252 282 Q252 264 280 224 Z")


def filter_lightning():
    return poly((236, 66), (112, 212), (184, 212), (146, 318), (276, 164), (202, 164))


def filter_no_element():
    """A heart: most Life spells of no element heal or drain."""
    return path("M192 304 Q84 224 84 154 Q86 96 140 94 Q178 96 192 134 Q206 96 244 94 Q298 96 300 154 "
                "Q300 224 192 304 Z")


def filter_self():
    return bust(192, 78, 46)


def filter_other():
    """Two figures apart."""
    return bust(118, 106, 34) + bust(266, 106, 34)


def filter_attributes():
    """A flexed arm."""
    return path("M108 92 Q134 74 164 88 L170 122 L144 138 L150 190 Q196 142 246 166 Q300 196 290 262 "
                "Q240 312 152 296 Q104 286 98 236 Q92 160 108 92 Z")


def filter_skills():
    """An open book."""
    return (path("M180 122 Q136 92 78 104 L78 272 Q136 262 180 292 Z")
            + path("M204 122 Q248 92 306 104 L306 272 Q248 262 204 292 Z"))


def filter_weapons():
    return (f'<polygon points="{bar(274, 110, 148, 236, 34)}" {W}/>' + poly((300, 84), (286, 122), (262, 98))
            + f'<polygon points="{bar(108, 212, 172, 276, 24)}" {W}/>'
            + f'<polygon points="{bar(134, 250, 92, 292, 26)}" {W}/>')


def filter_armor():
    """A shield with a cross of straps cut out."""
    return path("M192 72 L294 108 L286 200 Q270 280 192 318 Q114 280 98 200 L90 108 Z "
                "M182 102 L118 124 L122 178 L182 178 Z M202 102 L266 124 L262 178 L202 178 Z "
                "M182 198 L125 198 Q138 254 182 286 Z M202 198 L259 198 Q246 254 202 286 Z")


def filter_portals():
    pts = []
    for i in range(121):
        t = i / 120 * 4.4 * math.pi
        r = 8 + 108 * i / 120
        pts.append(f"{192 + r * math.cos(t):.1f},{192 + r * math.sin(t):.1f}")
    return f'<polyline points="{" ".join(pts)}" fill="none" stroke="white" stroke-width="24"/>'


def filter_locks():
    return path("M104 176 L280 176 L280 302 L104 302 Z M180 208 A22 22 0 1 1 204 208 L210 270 L174 270 Z") + (
        '<path d="M136 178 L136 140 Q138 86 192 84 Q246 86 248 140 L248 178" fill="none" stroke="white" '
        'stroke-width="26"/>')


def filter_nether():
    """A bolt with its tail."""
    return (f'<circle cx="236" cy="148" r="60" {W}/>' + poly((186, 114), (270, 198), (84, 300))
            )


def filter_over_time():
    """An hourglass."""
    return (f'<rect x="108" y="74" width="168" height="26" {W}/><rect x="108" y="284" width="168" height="26" {W}/>'
            + poly((126, 108), (258, 108), (206, 192), (258, 276), (126, 276), (178, 192)))


def filter_weakening():
    """Two chevrons down."""
    return "".join(poly((92, y), (192, y + 72), (292, y), (292, y + 44), (192, y + 116), (92, y + 44))
                   for y in (88, 178))


ICONS = {"coins": coins, "hourglass": hourglass, "luminance": luminance, "stamp": stamp,
         "key": key, "note": note, "swords": swords,
         # The Admin window's pages and cards.
         "wand": wand, "players": players, "compass": compass, "target": target, "chest": chest,
         "globe": globe, "scroll": scroll, "portal": portal, "shield": shield, "crown": crown,
         "horn": horn, "cloud": cloud, "flag": flag, "lens": lens, "pin": pin,
         # The Character window's Sets tab.
         "cuirass": cuirass, "quill": quill, "bag": bag, "plus": plus,
         # The menu bar's sub-menus.
         "rynth": rynth, "house": house, "layout": layout, "beetle": beetle, "power": power,
         # The front door's notice of a newer release.
         "update": update,
         # In red, for a step that cannot be taken back.
         "bin-red": waste_bin,
         # A selected corpse's loot, on the target bar.
         "loot-tied": loot_tied, "loot-items": loot_items, "loot-empty": loot_empty}
# The Spellbook's level filters, etched into each level's spell background.
ETCHED = {f"numeral-{n.lower()}": (lambda n=n: numeral(n))
          for n in ("I", "II", "III", "IV", "V", "VI", "VII", "VIII")}
# The Spellbook's filters for one school, etched into an orb in the filter's colour.
ETCHED.update({f"filter-{f.replace('_', '-')}": (lambda f=f: (globals()[f"filter_{f}"](), ""))
               for f in ("slashing", "piercing", "bludgeoning", "fire", "cold", "acid", "lightning", "no_element",
                         "self", "other", "attributes", "skills", "weapons", "armor", "portals", "locks",
                         "nether", "over_time", "weakening")})
ICONS.update(ETCHED)


def gold_ramp(manifest, out):
    """The menu icons' own colours, darkest to lightest, as a 256-step gradient."""
    pixels = []
    for name in MENU:
        _, x, y, w, h = manifest["pieces"][name]["at"]["3"]
        raw = subprocess.run(["magick", f"{PIECES}/atlas-3-0.png", "-crop", f"{w}x{h}+{x}+{y}", "+repage",
                              "-depth", "8", "rgba:-"], capture_output=True, check=True).stdout
        for i in range(0, len(raw), 4):
            r, g, b, a = raw[i:i + 4]
            if a >= 240:
                pixels.append((0.299 * r + 0.587 * g + 0.114 * b, r, g, b))
    pixels.sort()
    n = len(pixels)
    ramp = []
    for q in range(256):
        seg = pixels[q * n // 256:max(q * n // 256 + 1, (q + 1) * n // 256)]
        ramp.append(tuple(round(sum(p[k] for p in seg) / len(seg)) for k in (1, 2, 3)))
    with open(out, "wb") as f:
        f.write(b"P6 256 1 255\n" + bytes(v for c in ramp for v in c))


def red_ramp(gold, out):
    """The gold ramp's light carried over to the danger buttons' red."""
    with open(gold, "rb") as f:
        raw = f.read()[len(b"P6 256 1 255\n"):]
    stops = [(0.0, (34, 8, 6)), (0.45, (0xA0, 0x30, 0x24)), (0.85, (0xFF, 0x80, 0x70)), (1.0, (255, 196, 182))]
    ramp = []
    for q in range(256):
        r, g, b = raw[q * 3:q * 3 + 3]
        t = (0.299 * r + 0.587 * g + 0.114 * b) / 255
        for (t0, c0), (t1, c1) in zip(stops, stops[1:]):
            if t <= t1:
                u = (t - t0) / (t1 - t0)
                ramp.append(tuple(round(a + (b2 - a) * u) for a, b2 in zip(c0, c1)))
                break
    with open(out, "wb") as f:
        f.write(b"P6 256 1 255\n" + bytes(v for c in ramp for v in c))


def equalize(light, mask, out):
    """`light` spread evenly over the shape in `mask`, as the menu icons' faces are."""
    lum = subprocess.run(["magick", light, "-colorspace", "gray", "-depth", "8", "gray:-"],
                         capture_output=True, check=True).stdout
    alpha = subprocess.run(["magick", mask, "-colorspace", "gray", "-depth", "8", "gray:-"],
                           capture_output=True, check=True).stdout
    values = sorted(lum[i] for i in range(len(lum)) if alpha[i] > 128)
    cdf, j = [0.0] * 256, 0
    for v in range(256):
        while j < len(values) and values[j] <= v:
            j += 1
        cdf[v] = j / max(1, len(values))
    with open(f"{WORK}/eq.gray", "wb") as f:
        f.write(bytes(min(255, int(cdf[v] * 255)) for v in lum))
    run(f"magick -size {N}x{N} -depth 8 gray:{WORK}/eq.gray {out}")


def make(name, ramp):
    body, detail, *hollow = ICONS[name]()
    w = f"{WORK}/{name}"
    with open(f"{w}.svg", "w") as f:
        f.write(f'<svg xmlns="http://www.w3.org/2000/svg" width="{N}" height="{N}">{body}</svg>')
    with open(f"{w}-d.svg", "w") as f:
        f.write(f'<svg xmlns="http://www.w3.org/2000/svg" width="{N}" height="{N}">'
                f'<rect width="{N}" height="{N}" fill="black"/>{detail}</svg>')
    seed = sum(map(ord, name))
    run(f"magick -background none {w}.svg -alpha extract {w}-a.png")
    run(f"magick {w}-d.svg -colorspace gray -alpha off {w}-dg.png")
    run(f"magick {w}-a.png -blur 0x9 -level 0,60% \\( {w}-dg.png -blur 0x2.5 \\) -compose minus_src -composite {w}-h.png")
    run(f"magick {w}-h.png -shade 125x40 -auto-level {w}-s.png")
    run(f'magick {w}-s.png \\( -size {N}x{N} gradient:"gray(100%)-gray(55%)" \\) -compose multiply -composite {w}-l.png')
    equalize(f"{w}-l.png", f"{w}-a.png", f"{w}-le.png")
    run(f"magick -size {N}x{N} xc:gray50 -seed {seed} -attenuate 0.3 +noise Gaussian -colorspace gray -blur 0x0.6 {w}-grit.png")
    run(f"magick -size {N}x{N} xc:gray50 -seed {seed + 1} -attenuate 0.5 +noise Gaussian -colorspace gray -blur 0x2 -level 40%,60% {w}-mot.png")
    run(f"magick {w}-le.png {w}-grit.png -compose overlay -define compose:args=14 -composite "
        f"{w}-mot.png -compose overlay -define compose:args=7 -composite {w}-lg.png")
    run(f"magick {w}-lg.png {ramp} -clut {w}-c.png")
    if hollow:
        with open(f"{w}-i.svg", "w") as f:
            f.write(f'<svg xmlns="http://www.w3.org/2000/svg" width="{N}" height="{N}">'
                    f'<rect width="{N}" height="{N}" fill="black"/>{hollow[0]}</svg>')
        run(f'magick {w}-c.png \\( -size {N}x{N} xc:"#1e0c03" \\( {w}-i.svg -colorspace gray -alpha off -blur 0x4 '
            f'-evaluate multiply 0.92 \\) -alpha off -compose copyopacity -composite \\) -compose over -composite {w}-c.png')
    run(f"magick {w}-a.png -morphology dilate disk:6 -blur 0x1.5 {w}-rim.png")
    run(f'magick -size {N}x{N} xc:"#1e0c03" {w}-rim.png -alpha off -compose copyopacity -composite {w}-rimc.png')
    run(f"magick {w}-c.png {w}-a.png -alpha off -compose copyopacity -composite {w}-face.png")
    run(f"magick {w}-rimc.png {w}-face.png -compose over -composite {w}-384.png")
    for size in (96, 64, 32):
        run(f"magick {w}-384.png -filter Lanczos -resize {size}x{size} -unsharp 0x0.6+0.4+0 {w}-{size}.png")


def centred(w, shrink):
    """`w`'s mask at `shrink` percent, moved so the middle of its bounds and of its mass, taken
    together, is the middle of the icon."""
    run(f"magick {w}-a.png -resize {shrink}% -gravity center -background black -extent {N}x{N} +repage {w}-a.png")
    small = 96
    raw = subprocess.run(["magick", f"{w}-a.png", "-resize", f"{small}x{small}", "-depth", "8", "gray:-"],
                         capture_output=True, check=True).stdout
    lit = [(i % small + 0.5, i // small + 0.5, v) for i, v in enumerate(raw) if v > 100]
    mass = sum(v for _, _, v in lit)
    move = []
    for axis in (0, 1):
        at = [p[axis] for p in lit]
        middle = ((min(at) + max(at)) / 2 + sum(p[axis] * p[2] for p in lit) / mass) / 2
        move.append(round((small / 2 - middle) * N / small))
    run(f"magick {w}-a.png -roll {move[0]:+d}{move[1]:+d} {w}-a.png")


def make_etched(name):
    """`name`'s shape cut into what it is drawn over: a pale, neutral floor shaded by its upper
    left walls, a dark rim that parts it from an orb of any colour, and a lit lower right lip."""
    body, _ = ICONS[name]()
    w = f"{WORK}/{name}"
    with open(f"{w}.svg", "w") as f:
        f.write(f'<svg xmlns="http://www.w3.org/2000/svg" width="{N}" height="{N}">{body}</svg>')
    run(f"magick -background none {w}.svg -alpha extract {w}-a.png")
    if not name.startswith("numeral-"):
        centred(w, 81)

    def layer(fill, mask):
        return (f"\\( -size {N}x{N} {fill} \\( {mask} \\) -alpha off -compose copyopacity -composite \\) "
                "-compose over -composite ")

    run(f"magick {w}-a.png -write mpr:shape -morphology Dilate Disk:12 -write mpr:rim -delete 0 "
        f"-size {N}x{N} xc:none "
        + layer("xc:white", "mpr:rim -roll +5+5 -blur 0x2 -evaluate multiply 0.4")
        + layer('xc:"#08080c"', "mpr:rim -blur 0x1 -evaluate multiply 0.9")
        + layer('-define gradient:angle=135 gradient:"#cfcdc7"-"#ffffff"', "mpr:shape")
        + layer("xc:black", "\\( mpr:shape -roll +6+6 -negate -blur 0x2 \\) mpr:shape -compose multiply "
                "-composite -evaluate multiply 0.6")
        + f"{w}-384.png")
    # Whole pixels averaged and nothing sharpened, so the numerals' edges stay on theirs.
    for size in (96, 64, 32):
        run(f"magick {w}-384.png -filter Box -resize {size}x{size} {w}-{size}.png")


def pack(names, manifest):
    """Each icon into the three atlases: in place when the manifest has it, else after the last piece,
    on a new row below it once the row reaches the atlas's edge."""
    size = {"1": 32, "2": 64, "3": 96}
    for scale in ("1", "2", "3"):
        bottom = max(p["at"][scale][2] + p["at"][scale][4] for p in manifest["pieces"].values() if scale in p["at"])
        x = 2
        for p in manifest["pieces"].values():
            at = p["at"].get(scale)
            if at and at[2] >= bottom - size[scale] - 4 and at[2] + at[4] == bottom:
                x = max(x, at[1] + at[3] + 4)
        atlas = f"{PIECES}/atlas-{scale}-0.png"
        width = int(subprocess.run(["magick", "identify", "-format", "%w", atlas],
                                   capture_output=True, check=True, text=True).stdout)
        y = bottom - size[scale] if x > 2 else bottom + 4
        cmd = ["magick", atlas]
        for name in names:
            piece = manifest["pieces"].setdefault(f"icon.{name}", {"size": [32.0, 32.0], "at": {}})
            if scale not in piece["at"]:
                # A new row below the last piece once the row reaches the atlas's edge.
                if x + size[scale] > width - 2:
                    x, y = 2, bottom + 4
                piece["at"][scale] = [0, x, y, size[scale], size[scale]]
                x += size[scale] + 4
                bottom = max(bottom, y + size[scale])
            _, px, py, w, _ = piece["at"][scale]
            cmd += [f"{WORK}/{name}-{w}.png", "-geometry", f"+{px}+{py}", "-compose", "copy", "-composite"]
        subprocess.run(cmd + [f"PNG32:{PIECES}/atlas-{scale}-0.png"], check=True)
    with open(f"{PIECES}/manifest.json", "w") as f:
        f.write(json.dumps(manifest, indent=1) + "\n")


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--only", help="comma list of icons, default all")
    ap.add_argument("--preview", help="write the icons beside the menu icons to this PNG")
    ap.add_argument("--no-pack", action="store_true")
    a = ap.parse_args()
    names = a.only.split(",") if a.only else list(ICONS)
    unknown = [n for n in names if n not in ICONS]
    if unknown:
        sys.exit(f"unknown icons: {', '.join(unknown)}")
    os.makedirs(WORK, exist_ok=True)
    with open(f"{PIECES}/manifest.json") as f:
        manifest = json.load(f)
    ramp = f"{WORK}/gold.ppm"
    gold_ramp(manifest, ramp)
    red = f"{WORK}/red.ppm"
    red_ramp(ramp, red)
    for name in names:
        if name in ETCHED:
            make_etched(name)
        else:
            make(name, red if name.endswith("-red") else ramp)
    if a.preview:
        menu = []
        for m in MENU:
            _, x, y, w, h = manifest["pieces"][m]["at"]["3"]
            menu.append(f"\\( {PIECES}/atlas-3-0.png -crop {w}x{h}+{x}+{y} +repage \\)")
        run(f'magick \\( {" ".join(menu)} +append \\) '
            f'\\( {" ".join(f"{WORK}/{n}-96.png" for n in names)} +append \\) '
            f'-background "#1b2228" -gravity west -append -alpha remove {a.preview}')
    if not a.no_pack:
        pack(names, manifest)


if __name__ == "__main__":
    main()
