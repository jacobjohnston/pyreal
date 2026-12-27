"""The medallions over DreamWeave's quest givers and their lights, packed into the interface's atlases.

    python3 -I tools/ui-icons/quest_marks.py [--preview <file.png>] [--no-pack]

A gold ! over teal enamel (`quest.available`), a silver ? over dark (`quest.doing`) and a gold check
over green (`quest.complete`), each in a rim with the compass's four points. The metal is
`gold_icons.py`'s recipe and the enamel is the title plate's own stone. The lights are white, tinted as they are drawn: `quest.glow`, `quest.rays`, `quest.sparkle` and the metal alone
(`quest.shine-available`, `quest.shine-complete`) for the glint.

Needs ImageMagick 7 (`magick`). Run from the repository root.
"""

import argparse
import json
import math
import os
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gold_icons as gold  # noqa: E402

N, W, PIECES, WORK, run = gold.N, gold.W, gold.PIECES, gold.WORK, gold.run
MARK = 48  # A medallion's side, in layout units.


def shape(points):
    return f'<polygon points="{points}" {W}/>'


def engraved(points):
    return f'<polygon points="{points}" fill="none" stroke="white" stroke-width="5"/>'


def ribbon(line):
    """The outline of `line`: points with the half width at each."""
    left, right = [], []
    for i, (x, y, w) in enumerate(line):
        a, b = line[max(i - 1, 0)], line[min(i + 1, len(line) - 1)]
        dx, dy = b[0] - a[0], b[1] - a[1]
        long = math.hypot(dx, dy) or 1
        left.append((x - dy / long * w, y + dx / long * w))
        right.append((x + dy / long * w, y - dx / long * w))
    return " ".join(f"{x:.1f},{y:.1f}" for x, y in left + right[::-1])


def diamond(x, y, r):
    return f"{x},{y - r * 1.12:.1f} {x + r},{y} {x},{y + r * 1.12:.1f} {x - r},{y}"


def blade():
    return [(192, 14, 1), (192, 58, 66), (192, 64, 67), (192, 150, 50), (192, 226, 29), (192, 262, 1)]


def hook():
    line = []
    for i in range(41):
        t = i / 40
        a = math.radians(188 + 222 * t)
        w = 18 + 33 * math.sin(math.pi * min(1, t * 0.92 + 0.06)) ** 1.2
        line.append((190 + 74 * math.cos(a), 128 + 68 * math.sin(a), w))
    x, y, w = line[-1]
    for i in range(1, 17):
        t = i / 16
        a, b, c = (1 - t) ** 2, 2 * t * (1 - t), t * t
        line.append((a * x + b * 190 + c * 192, a * y + b * 200 + c * 264, w * (1 - t) + 5 * t))
    return line


def sign(line, start=""):
    """`line` over a diamond, with a line engraved inside its edge as the target marker has."""
    inner = [(x, y, w - 17) for x, y, w in line if w > 20]
    dot = (192, 322)
    return (shape(ribbon(line)) + start + shape(diamond(*dot, 48)),
            engraved(ribbon(inner)) + engraved(diamond(*dot, 26)))


def check():
    return (shape("66,196 118,150 164,204 296,50 330,112 168,322"),
            engraved("92,198 116,177 165,234 292,86 306,112 167,293"))


def medallion(face, scale, middle):
    """`face`, its `middle` in the rim's."""
    body, lines = face
    place = f'<g transform="translate({N / 2 - middle[0] * scale},{N / 2 - middle[1] * scale}) scale({scale})">'
    rim = '<circle cx="192" cy="192" r="152" fill="none" stroke="white" stroke-width="{}"/>'
    points = "".join(shape(gold.rotated([(192, 4), (216, 46), (192, 70), (168, 46)], a)) for a in (0, 90, 180, 270))
    return (rim.format(20) + points + place + body + "</g>", rim.format(4) + place + lines + "</g>")


def available():
    return medallion(sign(blade()), 0.70, (192, 190))


def doing():
    line = hook()
    return medallion(sign(line, shape(diamond(round(line[0][0]) - 2, round(line[0][1]) + 6, 30))), 0.70, (192, 190))


def complete():
    return medallion(check(), 0.74, (196, 190))


# Each medallion, and how its enamel is made from the title plate's stone: brightness, saturation, hue.
MARKS = {"available": (available, "130,120,100"), "doing": (doing, "75,25,100"), "complete": (complete, "150,190,72")}


def paint(manifest):
    """Every picture at every size it is packed at: name to (side in layout units, its file by side in pixels)."""
    os.makedirs(WORK, exist_ok=True)
    ramp, silver, stone = f"{WORK}/gold.ppm", f"{WORK}/silver.png", f"{WORK}/quest-stone.png"
    gold.gold_ramp(manifest, ramp)
    run(f'magick {ramp} -colorspace gray +level-colors "#0d1118","#eef4fb" {silver}')
    _, x, y, _, _ = manifest["pieces"]["title.plate.left"]["at"]["3"]
    run(f"magick {PIECES}/atlas-3-0.png -crop 380x380+{x + 300}+{y + 300} +repage -resize {N}x{N}! {stone}")
    out = {}

    def sized(name, units, source, light="-unsharp 0x0.6+0.4+0"):
        files = {}
        for scale in (1, 2, 3):
            side = units * scale
            files[side] = f"{WORK}/{name}-{side}.png"
            run(f"magick {source} -filter Lanczos -resize {side}x{side} {light} PNG32:{files[side]}")
        out[name] = (units, files)

    def white(name, units, alpha):
        """A white picture as strong as `alpha`, white where it is clear too."""
        run(f"magick {alpha} -colorspace gray -alpha off {WORK}/{name}-a.png")
        files = {}
        for scale in (1, 2, 3):
            side = units * scale
            files[side] = f"{WORK}/{name}-{side}.png"
            run(f"magick -size {side}x{side} xc:white \\( {WORK}/{name}-a.png -resize {side}x{side}! \\) -alpha off "
                f"-compose copyopacity -composite PNG32:{files[side]}")
        out[name] = (units, files)

    for name, (draw, tint) in MARKS.items():
        gold.ICONS[f"quest-{name}"] = draw
        gold.make(f"quest-{name}", silver if name == "doing" else ramp)
        metal, whole = f"{WORK}/quest-{name}-384.png", f"{WORK}/quest-{name}-whole.png"
        run(f"magick {stone} -modulate {tint} \\( -size {N}x{N} radial-gradient:white-gray45 \\) -compose multiply "
            f'-composite \\( -size {N}x{N} xc:black -fill white -draw "circle 192,192 192,42" \\) -alpha off '
            f"-compose copyopacity -composite {metal} -compose over -composite {whole}")
        sized(f"quest.{name}", MARK, whole)
        if name != "doing":
            white(f"quest.shine-{name}", MARK, f"{WORK}/quest-{name}-a.png")
    # The glow round a medallion, 5/3 its side.
    run(f"magick {WORK}/quest-available-whole.png -background none -gravity center -extent 640x640 -alpha extract "
        f"-blur 0x34 -level 0,62% {WORK}/quest-glow.png")
    white("quest.glow", MARK, f"{WORK}/quest-glow.png")
    # Long and short rays in turn, strongest at the middle, and a star of four points.
    out_ = "xx=2*(i+0.5)/w-1; yy=2*(j+0.5)/h-1; rr=min(1,hypot(xx,yy)); aa=atan2(yy,xx);"
    run(f"magick -size 288x288 xc:black -fx '{out_} min(1, 0.75*pow(0.5+0.5*cos(6*aa),7)*pow(1-rr,1.3) "
        f"+ 0.45*pow(0.5+0.5*cos(10*aa),5)*pow(1-rr,2.6) + 0.5*pow(1-rr,3))' {WORK}/quest-rays.png")
    white("quest.rays", 96, f"{WORK}/quest-rays.png")
    run(f"magick -size 96x96 xc:black -fx '{out_} min(1, 2.2*max(0,1-sqrt(abs(xx))-sqrt(abs(yy))) "
        f"+ pow(1-rr,5))' {WORK}/quest-sparkle.png")
    white("quest.sparkle", 16, f"{WORK}/quest-sparkle.png")
    return out


def pack(pictures, manifest):
    """Each picture into the three atlases: in place when the manifest has it, else in rows below the last piece."""
    pieces = manifest["pieces"]
    for scale in (1, 2, 3):
        key, atlas = str(scale), f"{PIECES}/atlas-{scale}-0.png"
        width, height = map(int, subprocess.run(["magick", "identify", "-format", "%w %h", atlas],
                                                capture_output=True, check=True, text=True).stdout.split())
        x, y = 2, max(p["at"][key][2] + p["at"][key][4] for p in pieces.values() if key in p["at"]) + 4
        row, cmd = 0, ["magick", atlas]
        for name, (units, files) in sorted(pictures.items(), key=lambda p: -p[1][0]):
            side = units * scale
            piece = pieces.setdefault(name, {"size": [float(units)] * 2, "at": {}})
            if key not in piece["at"]:
                if x + side > width - 2:
                    x, y, row = 2, y + row + 4, 0
                piece["at"][key] = [0, x, y, side, side]
                x, row = x + side + 4, max(row, side)
            _, px, py, _, _ = piece["at"][key]
            if py + side > height:
                sys.exit(f"{name} does not fit {atlas}")
            cmd += [files[side], "-geometry", f"+{px}+{py}", "-compose", "copy", "-composite"]
        subprocess.run(cmd + [f"PNG32:{atlas}"], check=True)
    with open(f"{PIECES}/manifest.json", "w") as f:
        f.write(json.dumps(manifest, indent=1) + "\n")


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--preview", help="write the pictures side by side to this PNG")
    ap.add_argument("--no-pack", action="store_true")
    a = ap.parse_args()
    with open(f"{PIECES}/manifest.json") as f:
        manifest = json.load(f)
    pictures = paint(manifest)
    if a.preview:
        run(f'magick {" ".join(files[units * 3] for units, files in pictures.values())} -background "#2b3340" '
            f"-gravity center +append -alpha remove {a.preview}")
    if not a.no_pack:
        pack(pictures, manifest)


if __name__ == "__main__":
    main()
