#!/usr/bin/env python3
"""Times what each graphics setting costs: every setting at its top, then one lowered at a time.

    sweep.py plan                         the spots, the settings and each run's segments
    sweep.py run OUT [SPOT...] [--reps N] [--only live|start|presets]
                                          runs the client headless at each spot into OUT
    sweep.py analyse OUT                  OUT/results.md and OUT/results.json from the runs

One client process per spot draws a fixed camera for WARM frames, then segments of SETTLE frames
(dropped) and MEASURE frames (kept). Each segment is the baseline with one setting changed, set
with `--set-at` as the options page sets it, and a baseline segment comes every few segments so
drift shows. Settings read at start (Terrain Draw Distance, High-Res Textures, Detailed Faces, Ground Coloring)
get a process each beside a baseline process. Frame times come from `--frame-times`.

PYREAL_BIN names the client (target/release/pyreal by default), PYREAL_BASE_PACK the base pack,
PYREAL_TEST_DAT_DIR the End of Retail dats. LOCK=0 runs without `cargo xtask lock --quiet`.
WARM, SETTLE and MEASURE change the frame counts, SIZE the picture (1920x1080).
"""

import json
import math
import os
import statistics
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
SIZE = os.environ.get("SIZE", "1920x1080")
WARM, SETTLE, MEASURE = (int(os.environ.get(k, d)) for k, d in
                         (("WARM", 300), ("SETTLE", 100), ("MEASURE", 400)))
BASE_EVERY = 3

# Fixed cameras, clocks and weather. The report lines' own graphics options are left out.
SPOTS = {
    "town": ("Arwic inside its walls: houses, a tavern deck, the wall and a large tree, midday, clear",
             "dereth report 1; loc 0xC6A9000A [40.000000 40.000000 48.200000] 1 0 0 0; camera "
             "0xC6A9 [40 40 50] yaw -0.785 pitch -0.12 cell 0xC6A9000A; fov 90 vertical 58.343605 "
             "aspect 1; mode free; time 0.510 Midsong, set here; clock 308435017.861634; "
             "weather clear"),
    "forest": ("The forest road west of Holtburg (0xA9B3), midday, clear",
               "dereth report 1; loc 0xA9B30003 [23.700842 69.461266 94.005005] -0.022741 0.000000 "
               "-0.000000 -0.999741; camera 0xA9B3 [24.016647 76.39939 96.377655] yaw -3.187079 "
               "pitch -0.12499998 cell 0xA9B3000C; fov 90 vertical 60.661198 aspect 1; "
               "mode orbit; time 0.517 Midsong, set here; clock 309410438.47; weather clear"),
    "vista": ("From high over Holtburg across the river, forests and far mountains, midday, clear",
              "dereth report 1; loc 0xA9B40013 [70.085790 52.064514 123.200000] 1 0 0 0; camera "
              "0xA9B4 [70.08579 52.064514 125.0] yaw -5.9559546 pitch -0.1 cell 0xA9B40013; fov 90 "
              "vertical 58.343605 aspect 1; mode free; time 0.510 Midsong, set here; "
              "clock 308435017.861634; weather clear"),
    "dungeon": ("A torch-lit hall of the brick dungeon 0x019E",
                "dereth report 1; loc 0x019E010B [10.038635 -20.833729 0.005000] 0.217536 "
                "0.000000 0.000000 -0.976052; camera 0x019E [7.6468143 -15.8 2.4043806] yaw "
                "-2.6980135 pitch -0.15999985 cell 0x019E010B; fov 90 vertical 79.07219 aspect 1; "
                "mode orbit; time 0.350 Dawnsong-and-Half, set here; clock 308433803.2299568; "
                "weather clear"),
    "waterfall": ("The falls below Ithaenc Cathedral (0xF418) from the pool's east end, morning",
                  "dereth report 1; loc 0xF4180020 [80.010513 189.696381 99.904999] 0.546106 "
                  "0.000000 0.000000 -0.837716; camera 0xF418 [195.0 188.0 112.0] yaw -3.86 "
                  "pitch -0.25 cell 0xF4190019; fov 90 vertical 58.343605 aspect 1; mode free; "
                  "time 0.340 Dawnsong-and-Half, set here; clock 309710529.104641; weather clear"),
}
SPOTS["storm"] = ("Arwic as in town, in a storm: rain, wet ground, lightning",
                  SPOTS["town"][1].replace("weather clear", "weather storm"))


# Every setting at its top named level. Fidelity values are the stored numbers `--set-at` takes.
BASE = {
    "Fidelity.RenderScale": 100,
    "Fidelity.DynamicResolution": 60,
    "Fidelity.NoAntiAliasing": 0,
    "Fidelity.Shadows": 1,
    "Fidelity.ShadowDistance": 500,
    "Fidelity.GlobalIllumination": 1,
    "Fidelity.AmbientOcclusion": 1,
    "Fidelity.LightDrawDistance": 500,
    "Fidelity.NoFlameFlicker": 0,
    "Fidelity.CloudDetail": 2,          # High (Low 0, Medium 1, High 2, Off 3)
    "Fidelity.GodRays": 3,              # High (Off 0, Low 1, Medium 2, High 3)
    "Fidelity.Bloom": 3,                # High (Off 0, Low 1, Medium 2, High 3)
    "Fidelity.Weather": 1,
    "Fidelity.FogDensity": 40,          # Thin, the default; no preset sets it
    "Fidelity.ObjectDetail": 300,       # Ultra, the top named level (the slider reaches 400)
    "Render.LandscapeDrawDistance": "Horizon",
    "Fidelity.GroundCoverDrawDistance": 500,
    "Fidelity.GrassHeight": 170,        # Very Tall
    "Fidelity.DepthMapping": 3,         # High
    "Fidelity.WaterDetail": 2,          # High
    "Fidelity.DistantLandmarks": 2,     # All Buildings (Off 0, Landmarks 1)
    "Fidelity.LandscapeSmoothing": 3,   # High (Off 0, Medium 1, Low 2, High 3)
    "Fidelity.NoWind": 0,
    "Fidelity.NoSilkCobwebs": 0,
    "Fidelity.NoHighResTextures": 0,
}
# Settings read only at start, set in the profile.
START_BASE = {"Display.DetailedFaces": "True", "Display.GroundColoring": "Classic",
              "Display.PortalStyle": "Enhanced"}

# (setting, key, [(label, value)] from the top down). The first group is set while running.
LIVE = [
    ("Render Scale", "Fidelity.RenderScale",
     [("77%", 77), ("67%", 67), ("58%", 58), ("50%", 50), ("Dynamic 60 FPS", 1)]),
    ("Anti-Aliasing", "Fidelity.NoAntiAliasing", [("Off", 1)]),
    ("Sun Shadows", "Fidelity.Shadows", [("Off", 0)]),
    ("Shadow Distance", "Fidelity.ShadowDistance",
     [("Long 320 m", 320), ("Medium 200 m", 200), ("Short 120 m", 120)]),
    ("Global Illumination", "Fidelity.GlobalIllumination", [("Off", 0)]),
    ("Ambient Occlusion", "Fidelity.AmbientOcclusion", [("Off", 0)]),
    ("Light Draw Distance", "Fidelity.LightDrawDistance",
     [("Long", 300), ("Medium", 150), ("Short", 100), ("Very Short", 50)]),
    ("Flame Flicker", "Fidelity.NoFlameFlicker", [("Off", 1)]),
    ("Cloud Detail", "Fidelity.CloudDetail", [("Medium", 1), ("Low", 0), ("Off", 3)]),
    ("God Rays", "Fidelity.GodRays", [("Medium", 2), ("Low", 1), ("Off", 0)]),
    ("Bloom", "Fidelity.Bloom", [("Medium", 2), ("Low", 1), ("Off", 0)]),
    ("Weather Effects", "Fidelity.Weather", [("Off", 0)]),
    ("Object Detail", "Fidelity.ObjectDetail",
     [("High 200%", 200), ("Medium 150%", 150), ("Low 75%", 75)]),
    ("Ground Cover", "Fidelity.GroundCoverDrawDistance",
     [("Long", 300), ("Medium", 100), ("Short", 50), ("Off", 1)]),
    ("Grass Height", "Fidelity.GrassHeight", [("Medium", 100), ("Short", 65)]),
    ("Depth Mapping", "Fidelity.DepthMapping", [("Medium", 2), ("Low", 1), ("Off", 0)]),
    ("Water Detail", "Fidelity.WaterDetail", [("Medium", 1), ("Low", 0)]),
    ("Distant Landmarks", "Fidelity.DistantLandmarks", [("Landmarks", 1), ("Off", 0)]),
    ("Landscape Smoothing", "Fidelity.LandscapeSmoothing",
     [("Medium", 1), ("Low", 2), ("Off", 0)]),
    ("Foliage Wind", "Fidelity.NoWind", [("Off", 1)]),
    ("Silk Cobwebs", "Fidelity.NoSilkCobwebs", [("Off", 1)]),
    ("Object Detail (above the top)", "Fidelity.ObjectDetail", [("400%", 400)]),
]
START = [
    ("Terrain Draw Distance", "Render.LandscapeDrawDistance",
     [("Far 80", "Far"), ("Distant 48", "Distant"), ("Extreme 25", "Extreme"),
      ("Very High 15", "VeryHigh"), ("High 11", "High"), ("Low 5", "Low")]),
    ("High-Res Textures", "Fidelity.NoHighResTextures", [("Off", 1)]),
    ("Detailed Faces", "Display.DetailedFaces", [("Off", "False")]),
    ("Ground Coloring", "Display.GroundColoring", [("Throne of Destiny", "Throne of Destiny")]),
]


def segments():
    """The live process's segments: (setting, level, {key: value}), a baseline every few."""
    out, n = [("baseline", "", {})], 0
    for setting, key, levels in LIVE:
        for label, value in levels:
            out.append((setting, label, {key: value}))
            n += 1
            if n % BASE_EVERY == 0:
                out.append(("baseline", "", {}))
    if out[-1][0] != "baseline":
        out.append(("baseline", "", {}))
    return out


def set_at(frame, key, value):
    return ["--set-at", f"{frame}:{key}={value}"]


def profile(start_over=None):
    """A profile with every setting at its top, the start-only ones from `start_over`."""
    sections = {}
    for key, value in {**START_BASE, **(start_over or {})}.items():
        if key.startswith(("Fidelity.", "Render.")):
            continue
        sec, name = key.split(".", 1)
        sections.setdefault(sec, []).append(f"{name}={value}")
    far = (start_over or {}).get("Render.LandscapeDrawDistance", BASE["Render.LandscapeDrawDistance"])
    sections.setdefault("Render", []).append(f"LandscapeDrawDistance={far}")
    sections.setdefault("Display", []).append("SyncToRefresh=False")
    hr = (start_over or {}).get("Fidelity.NoHighResTextures", BASE["Fidelity.NoHighResTextures"])
    sections.setdefault("Fidelity", []).extend(["VSync=False", f"NoHighResTextures={'True' if hr else 'False'}"])
    return "".join(f"[{s}]\n" + "\n".join(v) + "\n" for s, v in sections.items())


def client(out_dir, spot, frames, extra, prefs):
    out_dir.mkdir(parents=True, exist_ok=True)
    settings = out_dir / "settings"
    settings.mkdir(exist_ok=True)
    (settings / "UserPreferences.ini").write_text(prefs)
    (out_dir / "report.txt").write_text(SPOTS[spot][1] + "\n")
    bin_ = os.environ.get("PYREAL_BIN", str(ROOT / "target/release/pyreal"))
    dats = os.environ.get("PYREAL_TEST_DAT_DIR",
                          str(Path.home() / "Developer/Asheron's Call/Data/End of Retail"))
    cmd = [bin_, "--headless", "--no-ui", "--no-character", "--no-sound", "--frames", str(frames),
           "--size", SIZE, "--report", str(out_dir / "report.txt"), "--dat-dir", dats,
           "--frame-times", str(out_dir / "times.tsv")]
    for key, value in BASE.items():
        if key.startswith("Fidelity.") and key != "Fidelity.NoHighResTextures":
            cmd += set_at(1, key, value)
    cmd += extra
    if os.environ.get("LOCK", "1") != "0":
        cmd = ["cargo", "xtask", "lock", "--quiet", "--"] + cmd
    env = {**os.environ, "PYREAL_SETTINGS_DIR": str(settings)}
    load = os.getloadavg()[0] if hasattr(os, "getloadavg") else -1.0
    started = time.time()
    with open(out_dir / "log.txt", "w") as log:
        rc = subprocess.run(cmd, cwd=ROOT, env=env, stdout=log, stderr=subprocess.STDOUT).returncode
    print(f"{out_dir.name}: exit {rc}, {time.time() - started:.0f} s, load {load:.1f}", flush=True)
    (out_dir / "load.txt").write_text(f"{load:.2f} {os.getloadavg()[0] if hasattr(os, 'getloadavg') else -1:.2f}\n")
    return rc


def run_live(out, spot, rep):
    segs, extra, prev = segments(), [], dict(BASE)
    plan = []
    for i, (setting, level, over) in enumerate(segs):
        first = WARM + i * (SETTLE + MEASURE) + 1
        want = {**BASE, **over}
        for key, value in want.items():
            if prev.get(key) != value:
                extra += set_at(first, key, value)
        prev = want
        plan.append({"setting": setting, "level": level, "over": over,
                     "from": first + SETTLE, "to": first + SETTLE + MEASURE - 1})
    d = out / f"{spot}-live-{rep}"
    extra += ["--capture-at", f"{WARM}:{d / 'view.png'}"]
    rc = client(d, spot, WARM + len(segs) * (SETTLE + MEASURE), extra, profile())
    (d / "plan.json").write_text(json.dumps({"spot": spot, "rep": rep, "rc": rc, "segments": plan},
                                            indent=1))


def run_start(out, spot, rep):
    configs = [("baseline", "", {})]
    for setting, key, levels in START:
        configs += [(setting, label, {key: value}) for label, value in levels]
    configs.append(("baseline", "", {}))
    for j, (setting, level, over) in enumerate(configs):
        d = out / f"{spot}-start-{rep}-{j}"
        rc = client(d, spot, WARM + MEASURE, [], profile(over))
        plan = [{"setting": setting, "level": level, "over": over,
                 "from": WARM + 1, "to": WARM + MEASURE}]
        (d / "plan.json").write_text(json.dumps({"spot": spot, "rep": rep, "rc": rc,
                                                 "segments": plan}, indent=1))


# Each preset as `PRESET_VALUES` in options/fidelity.rs sets it; options no preset sets at their defaults.
_PRESET_KEYS = ["Fidelity.Shadows", "Fidelity.GlobalIllumination", "Fidelity.AmbientOcclusion",
                "Fidelity.Weather", "Fidelity.NoAntiAliasing", "Fidelity.DepthMapping", "Fidelity.GodRays",
                "Fidelity.CloudDetail", "Fidelity.WaterDetail", "Fidelity.NoWind", "Fidelity.NoSilkCobwebs",
                "Fidelity.LandscapeSmoothing", "Fidelity.GroundCoverDrawDistance",
                "Fidelity.LightDrawDistance", "Fidelity.ShadowDistance", "Fidelity.ObjectDetail",
                "Fidelity.RenderScale"]
PRESETS = {
    "Low": ([0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 1, 0, 1, 100, 120, 75, 1],
            {"Render.LandscapeDrawDistance": "High", "Fidelity.NoHighResTextures": 1,
             "Display.DetailedFaces": "False", "Display.PortalStyle": "Original"}),
    "Medium": ([1, 1, 1, 1, 0, 2, 1, 1, 1, 0, 0, 3, 100, 150, 200, 150, 1],
               {"Render.LandscapeDrawDistance": "VeryHigh"}),
    "High": ([1, 1, 1, 1, 0, 2, 1, 2, 2, 0, 0, 3, 300, 300, 320, 200, 1],
             {"Render.LandscapeDrawDistance": "Distant"}),
    "Ultra": ([1, 1, 1, 1, 0, 2, 1, 2, 2, 0, 0, 3, 500, 500, 500, 300, 100],
              {"Render.LandscapeDrawDistance": "Horizon"}),
}
PLAYER_DEFAULTS = {"Fidelity.GrassHeight": 100, "Fidelity.DynamicResolution": 60}


def run_presets(out, spot, rep):
    """Each whole preset in its own process, between two all-top processes."""
    configs = [("baseline", "", [], {})]
    for name, (values, start) in PRESETS.items():
        sets = dict(zip(_PRESET_KEYS, values), **PLAYER_DEFAULTS)
        configs.append(("Preset", name, [a for k, v in sets.items() for a in set_at(1, k, v)], start))
    configs.append(("baseline", "", [], {}))
    for j, (setting, level, extra, start) in enumerate(configs):
        d = out / f"{spot}-preset-{rep}-{j}"
        rc = client(d, spot, WARM + MEASURE, extra, profile(start))
        plan = [{"setting": setting, "level": level, "over": start,
                 "from": WARM + 1, "to": WARM + MEASURE}]
        (d / "plan.json").write_text(json.dumps({"spot": spot, "rep": rep, "rc": rc,
                                                 "segments": plan}, indent=1))


def stats(rows):
    """Median, p95, p99 and 1% low of frame periods and median GPU span, ms."""
    period = sorted(r[0] for r in rows)
    gpu = sorted(r[1] for r in rows if r[1] > 0)
    pick = lambda v, p: v[min(len(v) - 1, round((len(v) - 1) * p))]
    worst = period[-max(1, len(period) // 100):]
    return {"n": len(period), "period": statistics.median(period), "p95": pick(period, 0.95),
            "p99": pick(period, 0.99), "low1": sum(worst) / len(worst),
            "gpu": statistics.median(gpu) if gpu else 0.0,
            "gpu95": pick(gpu, 0.95) if gpu else 0.0}


def sane_gpu(seg):
    """The GPU span, or None where the timestamps went wrong (a pass turned off reads garbage)."""
    return seg["gpu"] if 0 < seg["gpu"] < 2 * seg["period"] else None


def mean(v):
    v = [x for x in v if x is not None]
    return sum(v) / len(v) if v else None


def compare(segs, base):
    """`segs` against the baseline segments `base`: ms saved and fps gained (positive is cheaper)."""
    b = {k: mean([x[k] for x in base]) for k in ("period", "p99", "low1")}
    bg = mean([sane_gpu(x) for x in base])
    out = []
    for x in segs:
        g = sane_gpu(x)
        out.append({"spot": x["spot"], "rep": x["rep"], "setting": x["setting"], "level": x["level"],
                    "period": x["period"], "base": b["period"],
                    "saved_ms": b["period"] - x["period"],
                    "fps_gain": 1000 / x["period"] - 1000 / b["period"],
                    "p99_saved_ms": b["p99"] - x["p99"],
                    "low1_fps_gain": 1000 / x["low1"] - 1000 / b["low1"],
                    "gpu_saved_ms": (bg - g) if (g is not None and bg is not None) else None})
    return out


def analyse(out):
    runs = {}
    for plan_file in sorted(out.glob("*/plan.json")):
        plan = json.loads(plan_file.read_text())
        times = plan_file.parent / "times.tsv"
        if plan["rc"] != 0 or not times.exists():
            print(f"skipped {plan_file.parent.name}: exit {plan['rc']}")
            continue
        rows = {}
        for line in times.read_text().splitlines()[1:]:
            f, p, g = line.split("\t")
            rows[int(f)] = (float(p), float(g))
        segs = []
        for s in plan["segments"]:
            got = [rows[f] for f in range(s["from"], s["to"] + 1) if f in rows]
            if got:
                segs.append({"spot": plan["spot"], "rep": plan["rep"], "setting": s["setting"],
                             "level": s["level"], **stats(got)})
        runs[plan_file.parent.name] = segs
    deltas, baselines = [], []
    for name, segs in runs.items():
        if "-live-" not in name:
            continue
        idx = [i for i, x in enumerate(segs) if x["setting"] == "baseline"]
        baselines += [segs[i] for i in idx]
        for i, x in enumerate(segs):
            if x["setting"] == "baseline":
                continue
            near = [segs[j] for j in ([max([j for j in idx if j < i], default=None),
                                       min([j for j in idx if j > i], default=None)])
                    if j is not None]
            got = compare([x], near)
            got[0]["base_gap"] = abs(near[0]["period"] - near[-1]["period"])
            deltas += got
    groups = {}
    for name, segs in runs.items():
        if "-start-" in name or "-preset-" in name:
            spot, kind, rep = name.split("-")[:3]
            groups.setdefault((spot, kind, rep), []).extend(segs)
    for segs in groups.values():
        base = [x for x in segs if x["setting"] == "baseline"]
        if not base:
            continue
        baselines += base
        deltas += compare([x for x in segs if x["setting"] != "baseline"], base)
    # A step whose neighbouring baselines drift apart far past the spot's usual gap is flagged.
    for spot in {d["spot"] for d in deltas}:
        gaps = [d["base_gap"] for d in deltas if d["spot"] == spot and "base_gap" in d]
        usual = statistics.median(gaps) if gaps else 0.0
        for d in deltas:
            if d["spot"] == spot and "base_gap" in d:
                d["drifted"] = d["base_gap"] > max(0.3, 3 * usual)
    (out / "results.json").write_text(json.dumps({"segments": runs, "deltas": deltas}, indent=1))
    print(f"{len(deltas)} comparisons from {len(runs)} runs in {out / 'results.json'}")
    report(out, deltas, baselines)


def report(out, deltas, baselines):
    """results.md: each spot's baseline and noise, then each step's saving, reps averaged."""
    lines = [f"# Setting costs at {SIZE}", ""]
    for spot in SPOTS:
        base = [b for b in baselines if b["spot"] == spot]
        if not base:
            continue
        per = [b["period"] for b in base]
        sd = statistics.pstdev(per) if len(per) > 1 else 0.0
        lines += [f"## {spot}: {SPOTS[spot][0]}", "",
                  f"Baseline over {len(base)} segments: period {statistics.median(per):.2f} ms "
                  f"({1000 / statistics.median(per):.1f} fps), spread (sd) {sd:.2f} ms, range "
                  f"{min(per):.2f} to {max(per):.2f}; p99 {mean([b['p99'] for b in base]):.2f} ms; "
                  f"1% low {1000 / mean([b['low1'] for b in base]):.1f} fps; "
                  f"GPU {mean([sane_gpu(b) for b in base]) or 0:.2f} ms.", "",
                  "| Setting | Level | Saved ms | fps gained | 1% low fps gained | p99 saved ms | GPU saved ms | rep spread ms |",
                  "|---|---|---|---|---|---|---|---|"]
        keys = []
        for d in deltas:
            if d["spot"] == spot and (d["setting"], d["level"]) not in keys:
                keys.append((d["setting"], d["level"]))
        for setting, level in keys:
            ds = [d for d in deltas if d["spot"] == spot and d["setting"] == setting and d["level"] == level]
            clean = [d for d in ds if not d.get("drifted")]
            flag = f" (drifted in {len(ds) - len(clean)} of {len(ds)})" if len(clean) < len(ds) else ""
            ds = clean or ds
            saved = [d["saved_ms"] for d in ds]
            g = mean([d["gpu_saved_ms"] for d in ds])
            lines.append(f"| {setting} | {level}{flag} | {mean(saved):+.2f} | {mean([d['fps_gain'] for d in ds]):+.1f} | "
                         f"{mean([d['low1_fps_gain'] for d in ds]):+.1f} | {mean([d['p99_saved_ms'] for d in ds]):+.2f} | "
                         f"{'' if g is None else f'{g:+.2f}'} | {(max(saved) - min(saved)) / 2:.2f} |")
        lines.append("")
    (out / "results.md").write_text("\n".join(lines))
    print(f"wrote {out / 'results.md'}")


def main(argv):
    if not argv or argv[0] == "plan":
        for name, (what, line) in SPOTS.items():
            print(f"{name}: {what}\n  {line}")
        segs = segments()
        print(f"live: {len(segs)} segments, {WARM + len(segs) * (SETTLE + MEASURE)} frames")
        for s in segs:
            print(f"  {s[0]} {s[1]}")
        print("start-only:", ", ".join(f"{s} {l}" for s, _, ls in START for l, _ in ls))
        return 0
    if argv[0] == "analyse":
        analyse(Path(argv[1]))
        return 0
    if argv[0] != "run":
        print(__doc__)
        return 2
    out, rest = Path(argv[1]), argv[2:]
    reps, only = 1, None
    if "--reps" in rest:
        i = rest.index("--reps"); reps = int(rest[i + 1]); del rest[i:i + 2]
    if "--only" in rest:
        i = rest.index("--only"); only = rest[i + 1]; del rest[i:i + 2]
    spots = rest or list(SPOTS)
    for rep in range(1, reps + 1):
        for spot in spots:
            if only == "presets":
                run_presets(out, spot, rep)
                continue
            if only != "start":
                run_live(out, spot, rep)
            if only != "live":
                run_start(out, spot, rep)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
