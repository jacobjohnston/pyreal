#!/usr/bin/env python3
"""Rank why planned journeys fail or look wrong: plans.py plans.jsonl [--examples N] [--pick N] [--slow].

Reads what pyreal-nav-sweep --check wrote. A journey counts once under its worst trouble, and again
under every other it has. --pick N lists N journeys to walk, weighted to the odd ones.
"""
import collections
import json
import random
import sys

# Trouble, worst first.
ORDER = [
    "the sweep's own", "error", "no place to go", "no path", "walk fails", "portal it may not pass",
    "ends away from the place", "goes a long way round", "takes far longer than planned",
    "slow to plan", "fine",
]
LONG, LONG_MORE = 2.0, 1000.0
SLOW_MS = 2000.0
# The walk to a portal from 6 m short of it, longer than which something is in between.
STAND = 9.0
# Planning times count only when asked for: a busy machine makes them.
SLOW = "--slow" in sys.argv


def where(leg):
    return "outdoors" if leg["to"]["map"] and leg["from"]["map"] else "indoors"


def closed(leg):
    """Which end of a failed walk is closed in."""
    if leg["goal_opens"] == 0:
        above = leg.get("goal_above") or 0
        return "the goal is closed in, " + (
            "above the land" if above > 1.5 else "under the land" if above < -1.5 else "on the land")
    return "the start is closed in" if leg["start_opens"] == 0 else "both ends open"


def troubles(j):
    """Every (trouble, detail) of a journey."""
    out = []
    if j["result"] == "error":
        return [("error", j["why"])]
    if j["result"] == "no_goal":
        return [("no place to go", "")]
    if j["result"] == "no_path":
        why = j.get("why", "")
        if why.startswith("barred"):
            asks = why[8:]
            why = ("a quest or event portal is the only way" if "quest" in asks or "event" in asks
                   else "an Olthoi-only portal is the only way" if "olthoi-only" in asks
                   else "the character's level is outside the only portal's limits")
        elif why.startswith("a gap"):
            why = "a gap between the portals"
        return [("no path", why)]
    for k, leg in enumerate(j["legs"]):
        if leg["leg"] == "walk":
            if "fails" in leg and k == 0 and leg.get("start_opens") == 0:
                return [("the sweep's own", "it set out from a closed-in spot")]
            if "fails" in leg:
                why = leg["fails"]
                for word in ("a drop of", "0x", "CellId"):
                    if word in why:
                        why = {"a drop of": "only by a drop"}.get(word, "cells not joined")
                        break
                if "goal_opens" in leg:
                    why += ", " + closed(leg)
                out.append(("walk fails", f"{where(leg)}: {why}"))
            else:
                if leg.get("ends_off", 0) > 8:
                    out.append(("ends away from the place", where(leg)))
                if leg["length"] > LONG * leg["straight"] and leg["length"] - leg["straight"] > LONG_MORE:
                    out.append(("goes a long way round", where(leg)))
            if SLOW and leg.get("slowest_ms", 0) > SLOW_MS:
                out.append(("slow to plan", "a walk's window"))
        elif leg["leg"] == "portal" and leg["avoided"]:
            kinds = sorted({a.split()[0] for a in leg["asks"]})
            out.append(("portal it may not pass", ", ".join(kinds)))
        elif leg["leg"] == "portal" and leg["past_lock"]:
            out.append(("portal it may not pass", "past-lock"))
    if j.get("walked_seconds", 0) > 2 * j["seconds"] + 300:
        out.append(("takes far longer than planned", ""))
    if SLOW and j["ms"] > SLOW_MS:
        out.append(("slow to plan", "the journey"))
    return out or [("fine", "")]


def said(j):
    return (f"#{j['index']} {j['from']['name']} ({j['from']['kind']}, "
            f"{j['from']['place']['map'] or j['from']['place']['cell']}) to {j['to']['name']} "
            f"({j['to']['kind']}, {j['to']['place']['map']}), level {j['level']}")


def main():
    args = sys.argv[1:]
    def flag(name, default):
        return int(args[args.index(name) + 1]) if name in args else default
    examples, pick = flag("--examples", 2), flag("--pick", 0)
    js = sorted((json.loads(l) for l in open(args[0], encoding="utf8")), key=lambda j: j["index"])
    worst, every, seen = collections.Counter(), collections.Counter(), collections.defaultdict(list)
    for j in js:
        t = troubles(j)
        t.sort(key=lambda x: ORDER.index(x[0]))
        worst[t[0]] += 1
        for x in set(t):
            every[x] += 1
            seen[x].append(j)
    if pick:
        dice = random.Random(1)
        odd = [j["index"] for j in js if j["result"] == "planned" and troubles(j)[0][0] != "fine"]
        fine = [j["index"] for j in js if j["result"] == "planned" and troubles(j)[0][0] == "fine"]
        n = min(len(odd), pick * 2 // 3)
        print(*sorted(dice.sample(odd, n) + dice.sample(fine, min(len(fine), pick - n))))
        return
    print(f"{len(js)} journeys")
    for t, n in sorted(worst.items(), key=lambda x: (-x[1], x[0])):
        print(f"{n:5} {100 * n / len(js):5.1f}%  (in {every[t]:4})  {t[0]}: {t[1]}")
        for j in seen[t][:0 if t[0] == "fine" else examples]:
            print("              " + said(j))
    stands = [(j, l) for j in js for l in j.get("legs", []) if l.get("stand") is not None]
    bad = [(j, l) for j, l in stands if not isinstance(l["stand"], float) or l["stand"] > STAND]
    if stands:
        print(f"Navigate stops short of a portal {len(stands)} times, {len(bad)} of them "
              f"({100 * len(bad) / len(stands):.1f}%) with no clear step to it, in "
              f"{len({j['index'] for j, _ in bad})} journeys")
        for (name, cell), n in collections.Counter(
                (l["name"], l["from"]["cell"]) for _, l in bad).most_common(8):
            print(f"{n:5}  {name} at {cell}")
    ms = sorted(j["ms"] for j in js if "ms" in j)
    if ms:
        print(f"planning: half in {ms[len(ms) // 2]:.0f} ms, nine in ten in "
              f"{ms[len(ms) * 9 // 10]:.0f} ms, the longest {ms[-1]:.0f} ms")


main()
