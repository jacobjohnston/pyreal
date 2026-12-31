#!/usr/bin/env python3
"""What share of the frame each part of the game takes at one place, from one short run.

    frame_cost.py "<report line>"      a place, from the line `@report` copies in chat
    frame_cost.py report.txt           the same, from a file
    frame_cost.py perf-capture-X.csv   a capture saved in the game (`@perfcapture 5` in chat):
                                       what it says, then its place drawn as above

One client process draws the place with no window, at the line's own settings and size. It times
the frame as it plays, then with one feature left out at a time for a few frames, which is what each
one saves, then with each GPU pass finished before the next starts, which gives each pass its own
time (a Mac's GPU overlaps them, and their times in play hold each other's). Features that share a
pass are left out once more there, to split it. Nothing waits for the display. A line under dynamic
resolution is drawn at the scale that settles, and at full scale too.

    --no-parts          leaves no feature out: quicker, and a shared pass stays one row
    --scale N           draws at N% whatever the line says
    --set NAME=VALUE    changes a setting (Shadows=0), repeatable
    --out DIR           keeps the captures, the log and the picture there
    --no-lock           starts at once, without waiting for heavy work on this machine to end

PYREAL_BIN names the client (the newest build in dist/, else target/release/pyreal), PYREAL_BASE_PACK
the base pack (the client's own) and PYREAL_TEST_DAT_DIR the End of Retail dats. The run has a
settings folder of its own: the player's is never read or written.
"""

import argparse
import csv
import os
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
# Frames: loading and settling, the frame in play, the passes apart, and one stretch's settling and rest.
WARM, PLAY, APART, SETTLE, PART = 240, 60, 40, 6, 18
# Parts between two stretches with everything on.
BASE_EVERY = 3

# Each pass's feature, by the start of the pass's name; the first that fits.
SURFACES, LIGHTING, UPSCALING = "Ground, trees and objects", "Lighting", "Upscaling and anti-aliasing"
FEATURES = [
    (SURFACES, ("gbuffer", "prepass", "hiz", "cull")),
    ("Grass and flowers", ("cover",)),
    ("Sun shadows", ("shadow-cull", "shadows")),
    ("Lamps", ("clusters", "lamp-shadows", "lamp light")),
    ("Ambient occlusion", ("gtao", "ao_")),
    ("Global illumination", ("probes",)),
    ("Reflections", ("mirror",)),
    ("Water and ice", ("ripples", "water", "ice")),
    ("Sky and clouds", ("atmosphere", "clouds")),
    (LIGHTING, ("lighting",)),
    ("Weather, wet ground and tracks", ("shelter", "roofs", "trails", "wet_ground", "puddles", "weather")),
    ("Spells, smoke, fire and see-through things", ("haze", "vapor", "translucent", "oit", "faded")),
    ("God rays", ("air",)),
    ("Bloom", ("bloom",)),
    ("Exposure and color", ("exposure", "tonemap")),
    (UPSCALING, ("resolve", "upscaling")),
    ("Interface and final picture", ("world_marks", "ui_blur", "composite")),
]
NO_AA = "Anti-aliasing (a plainer upscaler in its place)"
# Leaving a feature out: its name, the setting and the value that do it, and the shared pass it
# also works in, whose share of it is moved to the feature's row.
PARTS = [
    ("Grass and flowers", "GroundCoverDrawDistance", 1, "gbuffer"),
    ("Sun shadows", "Shadows", 0, "lighting"),
    ("Global illumination", "GlobalIllumination", 0, "lighting"),
    ("Ambient occlusion", "AmbientOcclusion", 0, "lighting"),
    ("Depth mapping", "DepthMapping", 0, "gbuffer"),
    ("Haze", "FogDensity", 1, "lighting"),
    ("Lamps past 50 m", "LightDrawDistance", 50, None),
    ("God rays", "GodRays", 0, None),
    ("Bloom", "Bloom", 0, None),
    ("Weather effects", "Weather", 0, None),
    ("Water detail above Low", "WaterDetail", 0, None),
    ("Foliage wind", "NoWind", 1, None),
    ("Wear patterns", "NoWearPatterns", 1, None),
    ("Ray-traced reflections", "NoRayTracedReflections", 1, None),
    ("Object detail above 100%", "ObjectDetail", 100, None),
    (NO_AA, "NoAntiAliasing", 1, None),
]
METHODS = {"0": "Original", "1": "Enhanced", "2": "Volumetric"}
DISTANCES = {3: "VeryLow", 5: "Low", 8: "Medium", 11: "High", 15: "VeryHigh", 25: "Extreme",
             48: "Distant", 80: "Far", 127: "Horizon"}


def fail(why):
    sys.exit(f"frame_cost.py: {why}")


# ---- the captures ----

def pairs(text):
    return {k: float(v) for k, v in (p.split("=") for p in text.split())}


def read(path):
    """A capture's head, `name: value`, and its rows."""
    lines = Path(path).read_text().splitlines()
    head = dict(l[2:].split(": ", 1) for l in lines if l.startswith("# ") and ": " in l)
    rows = list(csv.DictReader(l for l in lines if not l.startswith("#")))
    if not rows or "gpu_span" not in rows[0]:
        fail(f"{path} is from a client older than this script: it holds no pass times")
    out = []
    for r in rows:
        scale = r["render_scale"]
        out.append({"ms": float(r["frame_ms"]), "span": float(r["gpu_span"] or 0),
                    "total": float(r["gpu_total"] or 0), "steps": pairs(r["steps"]),
                    "scale": int(scale) if scale else None, "passes": pairs(r["gpu_passes"]),
                    "starts": pairs(r["gpu_starts"]),
                    "loop": {k: float(r[k]) for k in ("ui_queue", "ui", "world", "network", "packets")}})
    return head, out


def typical(values, of=statistics.median):
    """The median (or `of`) of the even frames and of the odd ones, averaged: some of the shadow
    maps are drawn every other frame."""
    halves = [h for h in (values[::2], values[1::2]) if h]
    return statistics.mean(map(of, halves)) if halves else 0.0


def undisturbed(values):
    """The quicker quarter's edge: other programs' work on the GPU only ever adds time."""
    return sorted(values)[len(values) // 4]


def at_speed(rows):
    """Each larger pass's time with the GPU at speed, ms."""
    times = {}
    for r in rows:
        for k, ms in r["passes"].items():
            times.setdefault(k, []).append(ms)
    quick = {k: undisturbed(v) for k, v in times.items()}
    return {k: ms for k, ms in quick.items() if ms >= 0.1}


def own_times(rows, speed):
    """Each pass's own time over frames whose passes ran apart, the upscaler's gap one of them. The
    waits let the GPU slow its clock, all passes alike, so each frame is brought back to `speed`
    (`at_speed`) by its passes' median slowdown, which one changed pass doesn't move."""
    frames = []
    for r in rows:
        slow = [r["passes"][k] / ms for k, ms in speed.items() if k in r["passes"]]
        slow = statistics.median(slow) if slow else 1.0
        spans = sorted((r["starts"][k], r["starts"][k] + ms, k) for k, ms in r["passes"].items())
        gaps = {a[2]: b[0] - a[1] for a, b in zip(spans, spans[1:])}
        frame = {k: ms / slow for k, ms in r["passes"].items()}
        # MetalFX runs between the resolve and the next pass with no timer of its own.
        rest = [g for k, g in gaps.items() if k != "resolve"]
        if "resolve" in gaps and rest:
            frame["upscaling"] = max(gaps["resolve"] - statistics.median(rest), 0.0)
        frames.append(frame)
    return {k: typical([f.get(k, 0.0) for f in frames]) for k in {k for f in frames for k in f}}


def feature_of(name):
    return next((f for f, starts in FEATURES if name.startswith(starts)), name)


def by_feature(own):
    out = {}
    for name, ms in own.items():
        out[feature_of(name)] = out.get(feature_of(name), 0.0) + ms
    return out


def med(rows, f):
    return statistics.median(f(r) for r in rows)


# ---- the run ----

def report_line(text):
    for line in text.splitlines():
        at = line.find("dereth report ")
        if at >= 0:
            return line[at:].strip()
    fail("no report line there (it starts \"dereth report\")")


def fields_of(line):
    """What the script needs of the line: its options, its size and its draw distance."""
    effects = re.search(r"; effects ([^;]*)", line)
    effects = dict(e.split("=") for e in effects[1].split(",") if "=" in e) if effects else {}
    size = re.search(r"; window (\d+x\d+)", line)
    far = re.search(r"; draw distance (\d+)", line)
    return effects, size[1] if size else "1920x1080", int(far[1]) if far else 48


def client():
    named = os.environ.get("PYREAL_BIN")
    if named:
        return Path(named)
    built = sorted(ROOT.glob("dist/*/Pyreal.app/Contents/MacOS/Pyreal"), key=lambda p: p.stat().st_mtime)
    for p in built[-1:] + [ROOT / "target/release/pyreal"]:
        if p.exists():
            return p
    fail("no client: build one (`cargo build --release -p pyreal-client`) or name it in PYREAL_BIN")


def plan(parts):
    """The stretches of a capture that leaves `parts` out one at a time: each one's part, none with
    everything on, its first frame and its length."""
    names = []
    for i, p in enumerate(parts):
        names += [p[0]] + ([""] if (i + 1) % BASE_EVERY == 0 or i + 1 == len(parts) else [])
    n = SETTLE + PART
    return [("", 0, APART)] + [(name, APART + i * n, n) for i, name in enumerate(names)]


def left_out(stretches, measure):
    """Each left-out part's stretch, with the stretches with everything on just before and after
    it, as `measure` has them of their first frame and length."""
    for i, (name, at, n) in enumerate(stretches):
        if name:
            before = next(s for s in reversed(stretches[:i]) if not s[0])
            after = next(s for s in stretches[i:] if not s[0])
            yield name, measure(at, n), [measure(a, m) for _, a, m in (before, after)]


def full(name):
    return name if "." in name else f"Fidelity.{name}"


def run(line, args, work):
    effects, size, far = fields_of(line)
    settings = {k: v for k, v in (s.split("=", 1) for s in args.set)}
    now = {**effects, **{k.removeprefix("Fidelity."): v for k, v in settings.items()}}
    method = METHODS.get(effects.get("EffectsMethod", "1"), "Enhanced")
    if method != "Enhanced":
        print(f"The line has Effects Method on {method}; a run with no interface draws Enhanced.", file=sys.stderr)
    if args.scale:
        now["RenderScale"] = settings["RenderScale"] = args.scale
    dynamic = str(now.get("RenderScale", "0")) == "1"
    folder = work / "settings"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "UserPreferences.ini").write_text(
        f"[Render]\nLandscapeDrawDistance={DISTANCES.get(far, 'Distant')}\n"
        "[Display]\nSyncToRefresh=False\n")
    (work / "report.txt").write_text(line + "\n")

    set_at = [(1, k, v) for k, v in settings.items()]
    frame = WARM
    captures = [(frame, PLAY, "")]
    frame += PLAY + 2
    lower = {"ObjectDetail": 100, "LightDrawDistance": 50}
    parts = [] if args.no_parts else [
        p for p in PARTS if str(now.get(p[1], "0")) != str(p[2])
        and int(now.get(p[1], 0)) >= lower.get(p[1], 0)]
    # Each is one capture, so the dynamic scale stays where it settled.
    whole, shared = plan(parts), plan([p for p in parts if p[3]])
    for stretches, how in ((whole, ":held"), (shared, ":apart")):
        for name, at, n in stretches:
            if name:
                _, key, value, _ = next(p for p in parts if p[0] == name)
                set_at += [(frame + at, key, value), (frame + at + n, key, now.get(key, 0))]
        length = stretches[-1][1] + stretches[-1][2]
        captures.append((frame, length, how))
        frame += length + 2
    if dynamic:
        set_at.append((frame, "RenderScale", 100))
        captures += [(frame + SETTLE * 4, PLAY, ""), (frame + SETTLE * 4 + PLAY + 2, APART, ":apart")]
        frame = captures[-1][0] + APART + 2

    dats = os.environ.get("PYREAL_TEST_DAT_DIR", str(Path.home() / "Developer/Asheron's Call/Data/End of Retail"))
    binary = client()
    cmd = [str(binary), "--headless", "--prefs", str(folder / "UserPreferences.ini"), "--no-ui",
           "--no-sound", "--size", size, "--report", str(work / "report.txt"),
           "--dat-dir", dats, "--frames", str(frame), "--capture-at", f"{WARM}:{work / 'view.png'}"]
    for f, k, v in set_at:
        cmd += ["--set-at", f"{f}:{full(k)}={v}"]
    for f, n, how in captures:
        cmd += ["--perf-capture-at", f"{f}:{n}{how}"]
    if not args.no_lock and shutil.which("cargo"):
        cmd = ["cargo", "xtask", "lock", "--quiet", "--"] + cmd
    env = {**os.environ, "PYREAL_SETTINGS_DIR": str(folder)}
    print(f"Drawing the place at {size} with {binary}. It waits for heavy work here to end; "
          "--no-lock starts at once." if cmd[0] == "cargo" else f"Drawing the place at {size} with {binary}.",
          file=sys.stderr, flush=True)
    log = work / "log.txt"
    with open(log, "w") as out:
        rc = subprocess.run(cmd, cwd=ROOT, env=env, stdout=out, stderr=subprocess.STDOUT).returncode
    files = [folder / f"perf-capture-frame{f:06}.csv" for f, _, _ in captures]
    if rc or not all(f.exists() for f in files):
        tail = "\n".join(log.read_text().splitlines()[-6:])
        fail(f"the client did not finish (exit {rc}); a build older than this script can't time its "
             f"passes apart. The end of {log}:\n{tail}")
    return [read(f) for f in files], whole, shared


# ---- the tables ----

def table(head, rows):
    widths = [max(len(str(r[i])) for r in [head] + rows) for i in range(len(head))]
    for k, r in enumerate([head] + rows):
        print("| " + " | ".join(str(c).ljust(w) if i == 0 else str(c).rjust(w)
                                for i, (c, w) in enumerate(zip(r, widths))) + " |")
        if k == 0:
            print("|" + "|".join(("-" * (w + 2)) if i == 0 else "-" * (w + 1) + ":"
                                 for i, w in enumerate(widths)) + "|")
    print()


def processor(rows):
    """The processor's time by part, ms, and all of it."""
    all_ = med(rows, lambda r: r["ms"] - r["steps"].get("gpu_wait", 0.0) - r["steps"].get("present", 0.0))
    step = lambda k: med(rows, lambda r: r["steps"].get(k, 0.0))
    loop = lambda k: med(rows, lambda r: r["loop"][k])
    parts = {"Handing the drawing to the GPU": max(step("render") - step("upload") - step("rays") - step("pipelines"), 0),
             "Sending changed objects and pictures to the GPU": step("upload"),
             "Ray tracing's upkeep": step("rays"),
             "Loading and placing the land": step("stream"),
             "Placing the world's objects": step("sync"),
             "Moving and animating the world": loop("world"),
             "Interface": loop("ui") + loop("ui_queue"),
             "Messages from the server": loop("network") + loop("packets")}
    parts["Everything else"] = max(all_ - sum(parts.values()), 0.0)
    return parts, all_


def frame_lines(rows, label):
    span, (_, cpu) = med(rows, lambda r: r["span"]), processor(rows)
    longest, which = max((span, "graphics card"), (cpu, "processor"))
    print(f"{label}: drawn at {rows[-1]['scale']}% scale. The graphics card takes {span:.1f} ms a frame and "
          f"the processor {cpu:.1f} ms. The {which} sets the frame rate, at most about "
          f"{1000 / max(longest, 0.01):.0f} FPS with nothing holding it back.")
    return span


def split(own, shares):
    """`own` by feature, with each part's share of a pass it shares moved to its own row."""
    rows = by_feature(own)
    for shared in {s for s, _ in shares}:
        mine = {n: share for (s, n), share in shares.items() if s == shared}
        most = max(sum(mine.values()), 1.0)
        for name, share in mine.items():
            ms = own.get(shared, 0.0) * share / most
            rows[feature_of(shared)] -= ms
            rows[name] = rows.get(name, 0.0) + ms
    return rows


def show(captures, whole, shared, seconds):
    (head, play), (_, held), (_, apart) = captures[:3]
    print(f"\n{head.get('gpu', 'GPU')}, {seconds:.0f} seconds\n")
    span = frame_lines(play, "As it plays")
    full_span = frame_lines(captures[3][1], "At full scale") if len(captures) > 3 else None
    print()

    # What the whole frame saves with each part left out, and how far alike stretches stray.
    frame_of = lambda at, n: typical([r["span"] for r in held[at + SETTLE:at + n]], undisturbed)
    alike = [frame_of(at, n) for name, at, n in whole if not name]
    noise = max(2 * statistics.stdev(alike), 0.2) if len(alike) > 1 else 0.0
    saves = {name: statistics.mean(on) - off for name, off, on in left_out(whole, frame_of)}

    speed = at_speed(apart)
    own_of = lambda at, n: own_times(apart[at + SETTLE:at + n], speed)
    bases = [own_of(at, n) for name, at, n in shared if not name]
    own = {k: statistics.mean(b.get(k, 0.0) for b in bases) for k in {k for b in bases for k in b}}
    shares = {}
    for name, off, on in left_out(shared, own_of):
        k = next(p[3] for p in PARTS if p[0] == name)
        stray = 3 * statistics.stdev(b.get(k, 0.0) for b in bases)
        ms = statistics.mean(b.get(k, 0.0) for b in on) - off.get(k, 0.0)
        if ms > max(stray, 0.02):
            shares[k, name] = ms / own[k]

    # Rows that add up to more than the frame, for what the GPU does at once in play, are brought to it.
    fit = lambda rows, whole: {k: ms * min(whole / max(sum(rows.values()), 1e-6), 1.0) for k, ms in rows.items()}
    alone = split(own, shares)
    total = sum(alone.values())
    rows, at_full = fit(alone, span), None
    if full_span is not None:
        # The parts were left out at the played scale: they take the same shares of a shared pass.
        full_rows = captures[4][1][SETTLE:]
        at_full = fit(split(own_times(full_rows, at_speed(full_rows)), shares), full_span)
    order = sorted((n for n in rows if rows[n] >= 0.005 * span), key=lambda n: -rows[n])
    lines = []
    small = [n for n in rows if n not in order]
    for name in order + ["Everything smaller", "Copies and waits between passes"]:
        pick = lambda r, w: (sum(r.get(n, 0.0) for n in small) if name == "Everything smaller"
                                else max(w - sum(r.values()), 0.0) if name.startswith("Copies") else r.get(name, 0.0))
        ms = pick(rows, span)
        shown = f"{name} (the rest)" if name in (LIGHTING, SURFACES) and shares else name
        if name.startswith("Copies") and max(ms, pick(at_full, full_span) if at_full else 0.0) < 0.05:
            continue
        row = [shown, f"{ms:.2f}", f"{100 * ms / span:.0f}%"]
        if at_full is not None:
            ms = pick(at_full, full_span)
            row += [f"{ms:.2f}", f"{100 * ms / full_span:.0f}%"]
        lines.append(row)
    head = ["Graphics card", "ms", "share"] + (["ms at 100%", "share"] if at_full is not None else [])
    table(head, lines)
    print(f"Timed one at a time the passes take {total:.1f} ms, against {span:.1f} ms for the whole frame in play"
          + (", where some run at once: the rows are scaled to it" if total > span else "") + ".\n")

    if saves:
        seen = {n: ms for n, ms in saves.items() if ms >= noise}
        table(["Left out", "saves ms", "of the frame"],
              [[n, f"{ms:.1f}", f"{100 * ms / span:.0f}%"] for n, ms in sorted(seen.items(), key=lambda c: -c[1])])
        print(f"One at a time, at the scale it plays at, in the whole frame; they don't add up. Give or take "
              f"{noise:.1f} ms.")
        if len(seen) < len(saves):
            print(f"Too small to tell: {', '.join(n for n in saves if n not in seen)}.")
        print()

    parts, cpu = processor(play)
    table(["Processor", "ms", "share"],
          [[n, f"{ms:.2f}", f"{100 * ms / cpu:.0f}%"] for n, ms in sorted(parts.items(), key=lambda p: -p[1]) if ms >= 0.01])
    print("The place is drawn with a plain character, and without the interface, other players or creatures.")


def main():
    ap = argparse.ArgumentParser(usage=__doc__, add_help=True)
    ap.add_argument("place")
    ap.add_argument("--no-parts", action="store_true")
    ap.add_argument("--no-lock", action="store_true")
    ap.add_argument("--scale", type=int)
    ap.add_argument("--set", action="append", default=[])
    ap.add_argument("--out", type=Path)
    args = ap.parse_args()
    is_file = len(args.place) < 1000 and Path(args.place).is_file()
    text = Path(args.place).read_text() if is_file else args.place
    if text.startswith("# Dereth performance capture"):
        _, rows = read(args.place)
        print()
        frame_lines(rows, "In the game")
    line = report_line(text)
    started = time.time()
    with tempfile.TemporaryDirectory(prefix="frame-cost-") as scratch:
        work = (args.out or Path(scratch)).resolve()
        captures, whole, shared = run(line, args, work)
        show(captures, whole, shared, time.time() - started)


if __name__ == "__main__":
    main()
