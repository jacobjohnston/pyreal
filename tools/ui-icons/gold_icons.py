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


ICONS = {"coins": coins, "hourglass": hourglass, "luminance": luminance, "stamp": stamp,
         "key": key, "note": note, "swords": swords}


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
    body, detail = ICONS[name]()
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
    run(f"magick {w}-a.png -morphology dilate disk:6 -blur 0x1.5 {w}-rim.png")
    run(f'magick -size {N}x{N} xc:"#1e0c03" {w}-rim.png -alpha off -compose copyopacity -composite {w}-rimc.png')
    run(f"magick {w}-c.png {w}-a.png -alpha off -compose copyopacity -composite {w}-face.png")
    run(f"magick {w}-rimc.png {w}-face.png -compose over -composite {w}-384.png")
    for size in (96, 64, 32):
        run(f"magick {w}-384.png -filter Lanczos -resize {size}x{size} -unsharp 0x0.6+0.4+0 {w}-{size}.png")


def pack(names, manifest):
    """Each icon into the three atlases: in place when the manifest has it, else below the last piece."""
    size = {"1": 32, "2": 64, "3": 96}
    for scale in ("1", "2", "3"):
        bottom = max(p["at"][scale][2] + p["at"][scale][4] for p in manifest["pieces"].values() if scale in p["at"])
        x = 2
        for p in manifest["pieces"].values():
            at = p["at"].get(scale)
            if at and at[2] >= bottom - size[scale] - 4 and at[2] + at[4] == bottom:
                x = max(x, at[1] + at[3] + 4)
        cmd = ["magick", f"{PIECES}/atlas-{scale}-0.png"]
        for name in names:
            piece = manifest["pieces"].setdefault(f"icon.{name}", {"size": [32.0, 32.0], "at": {}})
            if scale not in piece["at"]:
                piece["at"][scale] = [0, x, bottom + 4 if x == 2 else bottom - size[scale], size[scale], size[scale]]
                x += size[scale] + 4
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
    for name in names:
        make(name, ramp)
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
