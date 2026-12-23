#!/usr/bin/env python3
"""Rank why walked journeys fail: walks.py WALKS_DIR plans.jsonl [--walker FILE] [--list] [--examples N].

WALKS_DIR is what walk.py wrote; plans.jsonl gives each journey's ends, and --walker the same
journeys planned as the character that walks (pyreal-nav-sweep --check --walker), which tells a walk
the planner believes in from one that got lost. Each walk counts once, under the first cause found.
"""
import collections
import json
import pathlib
import re
import sys

# The walk to a portal from 6 m short of it, longer than which something is in between.
STAND = 9.0
GOES_IN = {"dungeon", "portal", "drop", "apartments"}


def read(folder):
    """What a walk's events say: its rides by portal and recall, its failures and its points."""
    e = {"route": None, "leg": 0, "end": None, "events": []}
    ridden = 0
    last = None
    for line in open(folder / "events.jsonl", encoding="utf8"):
        x = json.loads(line)
        t, kind, text = x["t"], x["kind"], x.get("text") or ""
        if kind == "route" and e["route"] is None:
            e["route"], e["began"] = x["steps"], t
        elif e["route"] is None:
            continue
        elif kind == "navigated":
            e["end"] = x
        elif kind == "at":
            last = x
        elif kind == "log" and (m := re.search(r"walking to point (\d+) of", text)):
            e["leg"] = int(m[1])
        elif kind == "log" and "Went through" in text:
            ridden = t
        elif kind == "log" and "did not take you anywhere" in text:
            e["events"].append((t, "no use", text, e["leg"], last))
        elif kind == "log" and "is a route for a different area" in text:
            e["events"].append((t, "elsewhere", text, e["leg"], last))
        elif kind == "chat" and "or close this Door that way" in text:
            e["events"].append((t, "one-way door", text, e["leg"], last))
        elif kind == "chat" and "door is locked" in text:
            e["events"].append((t, "locked door", text, e["leg"], last))
        elif kind == "chat" and re.search(r"not powerful enough|must complete|too powerful|cannot use this portal|must have", text):
            e["events"].append((t, "refused", text, e["leg"], last))
        elif kind == "trace":
            if m := re.search(r"teleported the player to cell 0x(\w+)", text):
                e["events"].append((t, "teleport", m[1], e["leg"], last))
            elif m := re.search(r"journey \d+ failed: (\w+)", text):
                e["events"].append((t, "no way", m[1], e["leg"], last))
            elif "[nav] stuck" in text:
                e["events"].append((t, "stuck", text.split("] ", 1)[1], e["leg"], last))
            elif m := re.search(r'walked into portal "([^"]*)"', text):
                e["events"].append((t, "walked into", m[1], e["leg"], last))
    return e


def rides(route):
    return [s for s in route if s["step"].startswith(("Portal", "Recall", "Chat"))]


def wrong_floor(j, e):
    """Whether the walk ended under a place on the land, or on another floor of its building."""
    at = e["events"][-1][4] if e["end"] is None and e["events"] else e["end"]
    place = j["to"]["place"]
    return bool(at) and int(at["cell"], 16) & 0xFFFF >= 0x100 > int(place["cell"], 16) & 0xFFFF \
        and abs(at["at"][2] - place["at"][2]) > 3


def out_of_reach(leg):
    """Whether Navigate's stop before this portal has something between it and the portal."""
    s = leg.get("stand")
    return isinstance(s, str) or (s or 0) > STAND


def cause(w, j, e, plan):
    """(what went wrong first, detail)."""
    how, end = w["how"], e["end"]
    kind = j["to"]["kind"]
    if e["route"] is None or how in ("no_route", "no_plan", "not_started", "error"):
        return ("no route", w.get("why") or how)
    # Teleports come twice in the log; more of them than the route rides is a portal walked into.
    seen, t0 = [], -9
    for t, k, text, leg, last in e["events"]:
        if k == "teleport" and t - t0 > 1.5:
            seen.append((t, text, leg, last))
        if k == "teleport":
            t0 = t
    planned = len(rides(e["route"]))
    ended = end and end["t"]
    extra = [s for s in seen[planned:]]
    early = [s for s in extra if not ended or s[0] < ended - 0.5]
    on_place = e["leg"] == len(e["route"]) or e["leg"] == 0
    if early and on_place and early[0][3] and int(early[0][3]["cell"], 16) & 0xFFFF >= 0x100 \
            and int(early[0][3]["cell"][:4], 16) == int(j["to"]["place"]["cell"][:6], 16):
        return ("the wrong floor", "and walks into a portal there")
    if early:
        return ("walks into a portal", "the place lies on it" if on_place and near_end(e, early[0]) else "on the way")
    if how == "died":
        return ("died", "")
    if how == "arrived":
        if wrong_floor(j, e):
            return ("the wrong floor", "and counts as arrived")
        if extra:
            return ("arrives, and the portal it lies on takes the character",
                    "into a dungeon or through a portal picked" if kind in GOES_IN else kind)
        if w["seconds"] > 3 * j.get("seconds", 1e9) + 60:
            return ("arrives late", "")
        return ("arrives", "")
    which = "to the place" if e["leg"] == len(e["route"]) else "to a portal on the way"
    kinds = {x[1] for x in e["events"]}
    for k, says in (("one-way door", "a door that opens only from the other side"), ("locked door", "a locked door"),
                    ("elsewhere", "the route never starts")):
        if k in kinds:
            return (says, which)
    # The portal that did nothing, else the plan's first trouble.
    none = next((x[2] for x in e["events"] if x[1] == "no use"), None)
    before = {}
    for x in plan.get("legs", []):
        portal = x["leg"] == "portal"
        lost = "fails" in before or (not portal and "fails" in x)
        if none is None or (portal and re.search(re.escape(x["name"]) + " at point", none)):
            if lost:
                return ("the planner believes in a walk there is not", which)
            if none or (portal and out_of_reach(x)):
                return ("stops where the portal is out of reach", which)
        before = x
    if none:
        return ("stops where the portal is out of reach", which)
    first = next((x for x in e["events"] if x[1] in ("refused", "no way")), None)
    if first and first[1] == "refused":
        return ("a portal refuses the character", "")
    if first:
        return ("no way on foot, and pushes on without end", f"{which}: {first[2]}")
    if any(x[1] == "stuck" for x in e["events"]):
        return ("stuck without end", which)
    return ("not there in three times the plan's time", which)


def near_end(e, s):
    """Whether the character stood within 12 m of the route's last point."""
    at = s[3]
    if not at:
        return False
    cell = int(at["cell"], 16)
    if cell & 0xFFFF >= 0x100:
        return False
    x, y = (cell >> 24) * 192 + at["at"][0], ((cell >> 16) & 0xFF) * 192 + at["at"][1]
    to = e["route"][-1]["at"]
    return ((x - to[0]) ** 2 + (y - to[1]) ** 2) ** 0.5 < 12


def planned(path):
    """The plans of a file, by journey."""
    with open(path, encoding="utf8") as f:
        return {j["index"]: j for j in map(json.loads, f)}


def main():
    folder, plans = pathlib.Path(sys.argv[1]), sys.argv[2]
    examples = int(sys.argv[sys.argv.index("--examples") + 1]) if "--examples" in sys.argv else 4
    js = planned(plans)
    own = planned(sys.argv[sys.argv.index("--walker") + 1]) if "--walker" in sys.argv else {}
    count, eg = collections.Counter(), collections.defaultdict(list)
    n = 0
    folder = folder.resolve()
    for line in open(folder / "walks.jsonl", encoding="utf8"):
        w = json.loads(line)
        j = js.get(w["index"])
        if not j:
            continue
        n += 1
        c = cause(w, j, read(folder / str(w["index"])), own.get(w["index"], {}))
        count[c] += 1
        eg[c].append(w["index"])
        if "--list" in sys.argv:
            print(w["index"], c, "|", j["from"]["name"], "->", j["to"]["kind"], j["to"]["name"],
                  "|", w["how"], w["seconds"], "s, plan", j.get("seconds"))
    print(f"{n} walks")
    for c, k in count.most_common():
        print(f"{k:5} {100 * k / n:5.1f}%  {c[0]}: {c[1]}   {sorted(eg[c])[:examples]}")


main()
