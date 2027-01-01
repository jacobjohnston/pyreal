#!/usr/bin/env python3
"""Builds the lists of what stands in each dungeon, which the dungeon maps mark.

    build.py <world.sql> <out.tsv> [--wiki <pages.jsonl>] [--only 01F8,00D0]

`world.sql` is an ACE world database: v0.9.296 for the end of retail, 16PY v0.8.8 for February
2005. `--wiki` is the community wiki's export, for dungeons' names. In the list a line `#01F8`
opens a dungeon, by its landblock, followed by its name and its entrance's coordinates. Each line
under it is the marks of one kind, name and note, by tabs, then every place it stands: the cell,
x, y and z, the turn of a door, and after `>` the cell, x and y it leads to. Every mark and note
comes from a rule here, none is written by hand.
"""

import argparse
import collections
import json
import math
import re

PORTAL, CREATURE, VENDOR, DOOR, CHEST = 7, 10, 12, 19, 20
PLATE, SWITCH, COW, PLAIN = 24, 26, 15, 1
ITEMS = {2, 3, 6, 8, 22, 35, 38, 44}  # Clothes, launchers, missiles, books, keys, casters.
CAST, INQ_QUEST_COUNT = "19", "30"
FEW = 3  # Something placed no more often than this in the world is notable.
SPLIT = re.compile(r"\(((?:'(?:[^'\\]|\\.|'')*'|[^()'])*)\)")
FIELD = re.compile(r"'(?:[^'\\]|\\.|'')*'|[^,]+")
JUNK = re.compile(r"Hide$|Head$|Spit$|^\?|Trophy|Pyreal")

COLUMNS = {
    "landblock_instance": "guid weenie_Class_Id obj_Cell_Id origin_X origin_Y origin_Z angles_W angles_Z",
    "landblock_instance_link": "parent_GUID child_GUID",
    "weenie": "class_Id type",
    "weenie_properties_string": "object_Id type value",
    "weenie_properties_int": "object_Id type value",
    "weenie_properties_bool": "object_Id type value",
    "weenie_properties_d_i_d": "object_Id type value",
    "weenie_properties_position": "object_Id position_Type obj_Cell_Id origin_X origin_Y origin_Z",
    "weenie_properties_create_list": "object_Id destination_Type weenie_Class_Id",
    "weenie_properties_generator": "object_Id weenie_Class_Id",
    "weenie_properties_emote": "id object_Id quest",
    "weenie_properties_emote_action": "emote_Id type message min spell_Id obj_Cell_Id origin_X origin_Y origin_Z",
    "weenie_properties_spell_book": "object_Id spell",
    "spell": "id position_Obj_Cell_ID position_Origin_X position_Origin_Y position_Origin_Z",
}


def read(path):
    """The rows of the tables above, each with the columns named there."""
    columns, rows, table = {}, collections.defaultdict(list), None
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            if m := re.match(r"CREATE TABLE `(\w+)`", line):
                table = m[1] if m[1] in COLUMNS else None
                columns.setdefault(table, [])
            elif table and line.startswith("  `") and "GENERATED ALWAYS" not in line:
                columns[table].append(line.split("`")[1].lower())
            elif (m := re.match(r"INSERT INTO `(\w+)`", line)) and m[1] in COLUMNS:
                at = [columns[m[1]].index(c.lower()) for c in COLUMNS[m[1]].split()]
                for row in SPLIT.findall(line, line.find("VALUES")):
                    fields = FIELD.findall(row)
                    rows[m[1]].append([fields[i] for i in at])
    return rows


def words(s):
    s = re.sub(r"\\(.)", r"\1", s[1:-1]).replace("''", "'") if s.startswith("'") else s
    return re.sub(r"\s+", " ", s).strip()


def spaced(s):
    return re.sub(r"(?<=[a-z])(?=[A-Z])", " ", s)


def number(s):
    return int(s) if s.isdigit() else 0


def off(value):
    return "\\0" in value or value in ("'\0'", "0", "b'0'", "False")


class World:
    def __init__(self, path):
        rows = read(path)
        self.type = {o: int(t) for o, t in rows["weenie"]}
        strings = collections.defaultdict(dict)
        for o, t, v in rows["weenie_properties_string"]:
            strings[t][o] = words(v)
        self.name, self.lock = strings["1"], strings["12"]
        self.keys = collections.defaultdict(list)
        for o, code in strings["13"].items():
            if self.name.get(o, "Key") != "Key" and self.name[o] not in self.keys[code.lower()]:
                self.keys[code.lower()].append(self.name[o])
        bools = {(o, t): not off(v) for o, t, v in rows["weenie_properties_bool"]}
        self.locked = {o for (o, t), on in bools.items() if t == "3" and on}
        self.peaceful = {o for (o, t), on in bools.items() if t == "19" and not on}
        self.level = {o: int(v) for o, t, v in rows["weenie_properties_int"] if t == "25"}
        self.carries, holders = collections.defaultdict(set), collections.defaultdict(set)
        for o, where, w in rows["weenie_properties_create_list"]:
            holders[w].add(o)
            if where not in ("2", "4"):  # Not what it wears or sells.
                self.carries[o].add(w)
        self.rare = {w for w, by in holders.items() if len(by) <= 2}
        self.makes = collections.defaultdict(set)
        for o, w in rows["weenie_properties_generator"]:
            self.makes[o].add(w)
        self.read_ways(rows)
        self.placed = [
            (g, w, int(c), (float(x), float(y), float(z)), math.degrees(-2 * math.atan2(float(qz), float(qw))))
            for g, w, c, x, y, z, qw, qz in rows["landblock_instance"]
        ]
        self.at = {p[0]: p for p in self.placed}
        self.times = collections.Counter(p[1] for p in self.placed)
        self.linked = collections.defaultdict(list)
        for parent, child in rows["landblock_instance_link"]:  # A door is its lever's parent.
            self.linked[parent].append(child)
            self.linked[child].append(parent)

    def read_ways(self, rows):
        """Where each portal, and each thing that casts a spell on whoever uses it, sends them."""
        spot = lambda c, x, y, z: (number(c), float(x), float(y), float(z))
        spells = {r[0]: spot(*r[1:]) for r in rows["spell"] if "NULL" not in r[1:] and number(r[1])}
        self.sends, self.kills, self.quest = collections.defaultdict(list), {}, set()
        for o, t, *p in rows["weenie_properties_position"]:
            if t == "2":
                self.sends[o].append(spot(*p))
        owner = {}
        for i, o, quest in rows["weenie_properties_emote"]:
            owner[i] = o
            if quest != "NULL":
                self.quest.add(o)
        for i, t, message, least, spell, *p in rows["weenie_properties_emote_action"]:
            o = owner.get(i)
            if m := re.match(r"'KillTask(\w+?)(?:@|')", message):
                if t == INQ_QUEST_COUNT and number(least) > 1:
                    self.kills[o] = (spaced(m[1]), int(least))
            if spell in spells and t == CAST:
                self.sends[o].append(spells[spell])
            if number(p[0]) and "NULL" not in p:
                self.sends[o].append(spot(*p))
        for o, spell in rows["weenie_properties_spell_book"]:
            if spell in spells and self.type.get(o) == SWITCH:
                self.sends[o].append(spells[spell])
        for o, t, v in rows["weenie_properties_d_i_d"]:
            if t in ("28", "55") and v in spells:
                self.sends[o].append(spells[v])

    def opener(self, w):
        keys = self.keys.get(self.lock.get(w, "").lower(), [])
        return f"{keys[0]} opens it." if keys else None


def coordinates(cell, x, y):
    """`42.2N, 33.8E` of a spot outdoors."""
    east = ((cell >> 24) * 192 + x) / 240 - 101.95
    north = ((cell >> 16 & 0xFF) * 192 + y) / 240 - 101.95
    return f"{abs(north):.1f}{'N' if north >= 0 else 'S'}, {abs(east):.1f}{'E' if east >= 0 else 'W'}"


def outdoors(place):
    """Whether something stands on the land or in a building on it: a dungeon lies south of it."""
    return place[2] & 0xFFFF < 0x100 or place[3][1] >= 0


def marks(world, block, inside, entrances, titles):
    here = [p for p in inside if p[2] >> 16 == block]
    counts = collections.Counter(world.name.get(p[1]) for p in here)
    out = []

    def add(kind, cell, spot, turn, name, note="", to=None):
        out.append((kind, cell & 0xFFFF, *spot, turn, name, note, to))

    ways_in = [e for e in entrances.get(block, []) if e[0][2] >> 16 != block]
    title = titles.get(block)
    if not title:
        named = [world.name.get(e[0][1], "") for e in ways_in]
        named = [re.sub(r"^Portal to (the )?|\s*Portal$", "", n) for n in named]
        title = next((n for n in named if n and n not in ("Surface", "Portal")), None)
    lands = next((e[0] for e in ways_in if outdoors(e[0])), None)
    if title:
        add("name", 0, (0, 0, 0), 0, title, coordinates(lands[2], *lands[3][:2]) if lands else "")
    arrivals = []
    for _, (cell, *spot) in ways_in:
        if all(math.dist(spot, a) > 3 for a in arrivals):
            arrivals.append(spot)
            add("arrive", cell, spot, 0, "You arrive here")

    for guid, w, cell, spot, turn in here:
        kind, name = world.type.get(w), world.name.get(w, "")
        if not name:
            continue
        few = world.times[w] <= FEW
        within = next((d for d in world.sends.get(w, []) if d[0] >> 16 == block), None)
        doors = [world.at[g] for g in world.linked[guid] if g in world.at]
        doors = [d for d in doors if world.type.get(d[1]) == DOOR]
        rare = sorted({world.name.get(i, "?") for i in world.carries[w] & world.rare})
        rare = [r for r in rare if not JUNK.search(r)]
        shut = w in world.locked
        if within and kind in (CREATURE, PORTAL, PLATE, SWITCH):
            kills = world.kills.get(w)
            note = f"Opens after {kills[1]} {kills[0]} kills." if kills else ""
            add("way", cell, spot, turn, name, note or ("Needs a quest." if w in world.quest else ""), within)
        elif kind == PORTAL:
            add("exit", cell, spot, turn, name)
        elif kind == DOOR:
            if shut and w in world.lock:
                add("lock", cell, spot, turn, "Locked door", world.opener(w) or "Pick the lock.")
            else:
                add("door", cell, spot, turn, "Door")
        elif kind in (PLATE, SWITCH) and doors:
            note = "Opens a door." if len(doors) == 1 else f"Opens {len(doors)} doors."
            to = (doors[0][2], *doors[0][3])
            add("plate" if kind == PLATE else "lever", cell, spot, turn, name, note, to)
        elif kind == SWITCH and re.search("trap|glyph|rune", name, re.I):
            add("trap", cell, spot, turn, name)
        elif kind == SWITCH and re.search("lever|button|switch", name, re.I):
            add("lever", cell, spot, turn, name)
        elif kind == CHEST:
            add("chest", cell, spot, turn, name, (world.opener(w) or "Locked.") if shut else "")
        elif kind == VENDOR:
            add("person", cell, spot, turn, name, "Vendor")
        elif kind == CREATURE and few and (w not in world.level or w in world.peaceful):
            add("person", cell, spot, turn, name)
        elif kind == CREATURE and w in world.level and few and (counts[name] == 1 or rare):
            carries = f" Carries {', '.join(rare)}." if rare else ""
            add("boss", cell, spot, turn, name, f"Level {world.level[w]}.{carries}")
        elif kind in (CREATURE, COW):
            add("spawn", cell, spot, turn, name)
        elif kind in ITEMS and world.times[w] <= 2 * FEW:
            add("item", cell, spot, turn, name)
        elif kind == PLAIN:
            made = sorted(m for m in world.makes[w] if world.type.get(m) == CREATURE and m in world.level)
            if made and any(world.name.get(m) == name for m in made) and few:
                add("boss", cell, spot, turn, name)
            elif made:
                add("spawn", cell, spot, turn, world.name.get(made[0], "?"))
    return out


def short(v):
    s = f"{v:.1f}".removesuffix(".0")
    return "0" if s == "-0" else s


def spot(kind, mark):
    """One place of a mark, as the list has it."""
    cell, x, y, z, turn, to = mark
    s = f"{cell:X} {short(x)} {short(y)} {z:.0f}"
    if kind in ("door", "lock"):
        s += f" {turn % 360:.0f}"
    if to:
        s += f">{to[0] & 0xFFFF:X} {short(to[1])} {short(to[2])}"
    return s


def main():
    args = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    args.add_argument("sql")
    args.add_argument("out")
    args.add_argument("--wiki")
    args.add_argument("--only")
    args = args.parse_args()
    world = World(args.sql)
    titles = {}
    if args.wiki:
        for line in open(args.wiki, encoding="utf-8"):
            if "Landblock" in line:
                page = json.loads(line)
                if m := re.search(r"Landblock\s*=\s*([0-9A-Fa-f]{4})\b", page.get("text") or ""):
                    titles.setdefault(int(m[1], 16), re.sub(r"\s*\(.*\)$", "", page["title"]))
    inside = collections.defaultdict(list)
    for p in world.placed:
        if p[2] & 0xFFFF >= 0x100:
            inside[p[2] >> 16].append(p)
    entrances = collections.defaultdict(list)
    for p in world.placed:
        for to in world.sends.get(p[1], []):
            if to[0] & 0xFFFF >= 0x100:
                entrances[to[0] >> 16].append((p, to))
    dungeons = {b for b, ps in inside.items() if any(not outdoors(p) for p in ps)}
    dungeons |= {b for b, es in entrances.items() if any(to[2] < 0 for _, to in es)}
    if args.only:
        dungeons &= {int(b, 16) for b in args.only.split(",")}
    kinds, lines = collections.Counter(), []
    for block in sorted(dungeons):
        title, where, groups = "", "", collections.defaultdict(list)
        for kind, cell, x, y, z, turn, name, note, to in marks(world, block, inside[block], entrances, titles):
            if kind == "name":
                title, where = name, note
                continue
            kinds[kind] += 1
            groups[kind, name, note].append(spot(kind, (cell, x, y, z, turn, to)))
        lines.append("\t".join([f"#{block:04X}", title, where]).rstrip("\t"))
        for (kind, name, note), spots in groups.items():
            lines.append("\t".join([kind, name, note, *spots]))
    with open(args.out, "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    print(f"{len(dungeons)} dungeons, {sum(kinds.values())} marks: {dict(kinds.most_common())}")


if __name__ == "__main__":
    main()
