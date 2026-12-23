#!/usr/bin/env python3
"""Walk journeys in rynth-sim, several at once, and tell how each ended.

walk.py --sim BIN --server BIN --pack FILE --dats DIR --scenarios DIR --out DIR [--jobs N]
        [--plans FILE] [--undying] [--era ERA] [--later DIR] [--hold-while NAME] INDEX...

--pack must be the world the client's portal list was written from (core/navigation/data): the route
follower finds a portal by its name, and other builds of the Launch world name the town portals
"Portal to Holtburg" where the list has "Holtburg Portal".

DIR/party/journey-<index>.toml is what pyreal-nav-sweep --scenarios writes. A journey already
walked is passed over. Each leaves its folder with events.jsonl, and a line in OUT/walks.jsonl.
With --plans, what pyreal-nav-sweep wrote, a walk is given up after three times its plan's time.
With --undying nothing kills the walker, so what stops a walk is the walk's own.
"""
import argparse
import collections
import concurrent.futures as futures
import json
import math
import os
import pathlib
import re
import subprocess
import threading
import time


def running(name):
    return name and subprocess.run(["pgrep", "-x", name], capture_output=True).stdout


def world(cell, at):
    if cell & 0xFFFF >= 0x100:
        return at
    return [(cell >> 24) * 192 + at[0], ((cell >> 16) & 0xFF) * 192 + at[1], at[2]]


def summary(index, folder):
    """How the walk in `folder` went, from its events."""
    trail, log, end, route = [], [], None, None
    teleports, stuck, into, begun = [], [], [], False
    kinds = collections.Counter()
    for line in open(folder / "events.jsonl", encoding="utf8"):
        e = json.loads(line)
        kinds[e["kind"]] += 1
        if e["kind"] == "at":
            cell = int(e["cell"], 16)
            trail.append((e["t"], cell, world(cell, e["at"])))
        elif e["kind"] == "log":
            log.append((e["t"], e["text"]))
        elif e["kind"] == "route":
            route = e
        elif e["kind"] == "navigated":
            end = e
        elif e["kind"] == "begin":
            begun = True
        elif e["kind"] == "trace" and begun:
            text = e["text"]
            if m := re.search(r"teleported the player to cell 0x(\w+)", text):
                if not teleports or e["t"] - teleports[-1][0] > 1 or teleports[-1][1] != m[1]:
                    teleports.append([round(e["t"]), m[1]])
            elif "[nav] stuck" in text:
                stuck.append([round(e["t"]), text.split("] ", 1)[1][:160]])
            elif m := re.search(r'walked into portal "([^"]*)"', text):
                into.append([round(e["t"]), m[1]])
    out = {"index": index, "how": end["how"] if end else "never ended", "off": end and end["off"],
           "why": end and end["text"], "steps": route and len(route["steps"]),
           "seconds": trail and round(trail[-1][0] - trail[0][0])}
    out["teleports"], out["into"] = teleports, into
    out["stuck"], out["first_stuck"] = len(stuck), stuck and stuck[0]
    out["taken"] = [c for t, c in teleports if end and t >= end["t"] - 1]
    out["rides"] = route and sum(s["step"].startswith(("Portal", "Recall", "Chat")) for s in route["steps"])
    if trail:
        out["last"] = [f"{trail[-1][1]:08X}", *(round(v, 1) for v in trail[-1][2])]
    # Falls, and the longest it stayed within 12 m of one spot.
    falls, rest, spot = [], (0, None), None
    for (t0, c0, a), (t1, c1, b) in zip(trail, trail[1:]):
        if c0 >> 16 == c1 >> 16 and a[2] - b[2] > 9:
            falls.append([round(t1), round(a[2] - b[2], 1)])
        if spot is None or math.dist(spot[1][:2], b[:2]) > 12 or spot[2] >> 16 != c1 >> 16:
            spot = (t1, b, c1)
        elif t1 - spot[0] > rest[0]:
            rest = (round(t1 - spot[0]), [f"{c1:08X}", *(round(v, 1) for v in b)])
    out["falls"], out["rest"] = falls, rest
    out["log"] = [f"{t:.0f} {x}" for t, x in log[-6:]]
    return out


def main():
    p = argparse.ArgumentParser()
    for a in ("sim", "server", "pack", "dats", "scenarios", "out"):
        p.add_argument("--" + a, required=True)
    p.add_argument("--jobs", type=int, default=4)
    p.add_argument("--plans")
    p.add_argument("--undying", action="store_true")
    p.add_argument("--era", help="the era the server names: launch, infiltration or eor")
    p.add_argument("--later", help="the End of Retail files, for an older world's DIR")
    p.add_argument("--hold-while")
    p.add_argument("indices", type=int, nargs="+")
    a = p.parse_args()
    out = pathlib.Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    told = out / "walks.jsonl"
    done = {json.loads(l)["index"] for l in open(told, encoding="utf8")} if told.exists() else set()
    lock = threading.Lock()
    planned = {}
    if a.plans:
        for l in open(a.plans, encoding="utf8"):
            j = json.loads(l)
            planned[j["index"]] = j.get("seconds") or 0
    (out / "party").mkdir(exist_ok=True)

    def scenario(i):
        text = pathlib.Path(a.scenarios, "party", f"journey-{i}.toml").read_text(encoding="utf8")
        if a.plans:
            most = min(1800, round(3 * planned.get(i, 0) + 180))
            text = re.sub(r"max_wait = \d+", f"max_wait = {most}", text)
        # A few seconds more, in which a portal the place lies on takes the character.
        text += "\n[[player.step]]\nafter = 12\nact = []\n"
        if a.undying:
            text = text.replace("\n[[player]]", '\nconsole_after = ["set-accountaccess sim0 Sentinel"]\n\n[[player]]', 1)
            text = text.replace(
                "\n[[player.step]]", '\n[[player.step]]\nafter = 1\nact = ["say @neversaydie on"]\n\n[[player.step]]', 1)
        told = out / "party" / f"journey-{i}.toml"
        told.write_text(text, encoding="utf8")
        return str(told)

    def one(i):
        while running(a.hold_while):
            time.sleep(15)
        folder = out / str(i)
        began = time.time()
        r = subprocess.run(
            [a.sim, scenario(i), "--server", a.server, "--pack", a.pack,
             "--dats", a.dats, "--out", str(folder), "--quiet",
             *(["--era", a.era] if a.era else []),
             *(["--later", a.later] if a.later else [])],
            capture_output=True, text=True, env={**os.environ, "PYREAL_SIM_TRACE": "1"})
        try:
            s = summary(i, folder)
        except (OSError, ValueError) as e:
            s = {"index": i, "how": "error", "why": f"{e}: {r.stderr[-400:]}"}
        s["wall"] = round(time.time() - began)
        with lock, open(told, "a", encoding="utf8") as f:
            f.write(json.dumps(s) + "\n")
        print(json.dumps(s), flush=True)

    with futures.ThreadPoolExecutor(a.jobs) as pool:
        list(pool.map(one, [i for i in a.indices if i not in done]))


main()
