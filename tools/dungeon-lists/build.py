#!/usr/bin/env python3
"""Builds the lists of what stands in each dungeon, which the dungeon maps mark.

    build.py <world.sql> <out.tsv> [--wiki <pages.jsonl>] [--only 01F8,00D0]

`world.sql` is an ACE world database: v0.9.296 for the end of retail, 16PY v0.8.8 for February
2005. `--wiki` is the community wiki's export, for dungeons' names. In the list a line `#01F8`
opens a dungeon, by its landblock, followed by its name and its entrance's coordinates. Each line
under it is the marks of one kind, name and note, by tabs, then every place it stands: the cell,
x, y and z, the turn of a door, and after `>` the cell, x and y it leads to. Every mark and note
comes from a rule here, none is written by hand. An item is worth a mark where it can be had in few
places of the world ([`World.found`]), whether it lies there, is carried or is in a chest.
"""

import argparse
import collections
import json
import math
import re

PORTAL, CREATURE, VENDOR, DOOR, CHEST = 7, 10, 12, 19, 20
PLATE, SWITCH, COW, PLAIN = 24, 26, 15, 1
HOTSPOT, CONTAINER, LIFESTONE, ALTAR = 13, 21, 25, 27
KEY, BOOK = 22, 8
# Clothes, launchers, missiles, books, food, keys, scrolls, casters, gems, crafting tools, stacks.
ITEMS = {2, 3, 6, 8, 18, 22, 34, 35, 38, 44, 51}
CAST, INQ_QUEST_COUNT = "19", "30"
DEATH, GIVEN, USED, ACTIVATED = "3", "6", "7", "8"  # When an emote plays.
GIVE, START, STOP, STAMP = "3", "23", "24", ("22", "70")  # What it does.
FEW = 3  # Something placed no more often than this in the world is notable.
SCARCE = 6  # An item to be had in no more places than this is too.
TOGETHER = 20.0  # Creatures, and parts of a harmful floor, this near each other are one, in metres.
NO_PICK = 5000  # No lockpick opens a lock this hard.
SPLIT = re.compile(r"\(((?:'(?:[^'\\]|\\.|'')*'|[^()'])*)\)")
FIELD = re.compile(r"'(?:[^'\\]|\\.|'')*'|[^,]+")
SHUT = "It can't be picked, and no key opens it."
UNNAMED = {"", "Surface", "Portal", "Portal Gem", "Exit", "Gateway", "Red", "Green", "Blue", "Yellow"}  # Of a way that says nothing of where it goes.
JUNK = re.compile(r"Hide$|Spit$|^\?|Trophy|Pyreal|Place ?Holder|(Gold|Red|Green|Silver) Letter$")
HELPER = re.compile(r"stop ?gap|controller|booter|reset|trigger|\bgen(erator)?\b|hotspot|linkspot|marker|placeholder|template|event|invisible", re.I)
BARRIER = re.compile(r"\b(door|wall|walls|gate|barrier|barricade|rubble|boulder|web|webs|blockage|portcullis)\b", re.I)
HARM = {1: "Slashing", 2: "Piercing", 4: "Bludgeoning", 8: "Cold", 16: "Fire", 32: "Acid", 64: "Lightning", 1024: "Nether"}
HEALS = {128: "health", 256: "stamina", 512: "mana"}
RESTORE = {"Heal": "health", "Revitalize": "stamina", "Mana Boost": "mana", "Replenish": "health"}
GOOD = re.compile(r"^(Strength|Endurance|Coordination|Quickness|Focus|Willpower|Armor|Regeneration|Rejuvenation|Mana Renewal|\w+ Protection) Other")

COLUMNS = {
    "landblock_instance": "guid weenie_Class_Id obj_Cell_Id origin_X origin_Y origin_Z angles_W angles_Z",
    "landblock_instance_link": "parent_GUID child_GUID",
    "weenie": "class_Id type",
    "weenie_properties_string": "object_Id type value",
    "weenie_properties_int": "object_Id type value",
    "weenie_properties_bool": "object_Id type value",
    "weenie_properties_d_i_d": "object_Id type value",
    "weenie_properties_position": "object_Id position_Type obj_Cell_Id origin_X origin_Y origin_Z",
    "weenie_properties_create_list": "object_Id destination_Type weenie_Class_Id shade",
    "weenie_properties_generator": "object_Id weenie_Class_Id probability",
    "weenie_properties_emote": "id object_Id quest category weenie_Class_Id",
    "weenie_properties_emote_action": "emote_Id type message min spell_Id weenie_Class_Id obj_Cell_Id origin_X origin_Y origin_Z",
    "weenie_properties_spell_book": "object_Id spell",
    "spell": "id name position_Obj_Cell_ID position_Origin_X position_Origin_Y position_Origin_Z",
    "cook_book": "recipe_Id source_W_C_I_D target_W_C_I_D",
    "recipe": "id success_W_C_I_D",
    "quest": "name min_Delta",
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
        self.stuck = {o for (o, t), on in bools.items() if t == "1" and on}
        ints = collections.defaultdict(dict)
        for o, t, v in rows["weenie_properties_int"]:
            ints[t][o] = int(v)
        self.level, self.pick, self.physics, self.radar = ints["25"], ints["38"], ints["93"], ints["133"]
        self.hurt, self.harm = ints["44"], ints["45"]
        self.least, self.most, self.limits = ints["86"], ints["87"], ints["111"]
        self.flagged, self.picked, self.event = strings["37"], strings["33"], strings["34"]
        self.every = {words(n).lower(): number(d) for n, d in rows["quest"]}
        self.carries, self.holders = collections.defaultdict(dict), collections.defaultdict(set)
        for o, where, w, chance in rows["weenie_properties_create_list"]:
            if number(where) & 6 == 0 and w != "0":  # Not what it wears or sells.
                sure = number(where) & 8 == 0 or float(chance) >= 1 or float(chance) <= 0
                self.carries[o][w] = self.carries[o].get(w, False) or sure
                self.holders[w].add(o)
        self.makes, self.makers = collections.defaultdict(set), collections.defaultdict(set)
        self.always = set()  # What makes what each time.
        for o, w, chance in rows["weenie_properties_generator"]:
            self.makes[o].add(w)
            if float(chance) < 0:
                self.always.add((o, w))
            self.makers[w].add(o)
        made = {r[0]: r[1] for r in rows["recipe"]}
        self.tools = collections.defaultdict(set)
        for r, source, target in rows["cook_book"]:
            self.tools[target].add((source, made.get(r, "0")))
        self.read_ways(rows)
        self.placed = [
            (g, w, int(c), (float(x), float(y), float(z)), math.degrees(-2 * math.atan2(float(qz), float(qw))))
            for g, w, c, x, y, z, qw, qz in rows["landblock_instance"]
        ]
        self.at = {p[0]: p for p in self.placed}
        self.times = collections.Counter(p[1] for p in self.placed)
        self.spots = {p[1]: p[2:4] for p in self.placed}
        self.blocks = collections.defaultdict(set)
        for p in self.placed:
            self.blocks[p[1]].add(p[2] >> 16)
        self.had = {}
        self.linked = collections.defaultdict(list)
        for parent, child in rows["landblock_instance_link"]:  # A door is its lever's parent.
            self.linked[parent].append(child)
            self.linked[child].append(parent)

    def read_ways(self, rows):
        """Where each portal, and each thing that casts a spell on whoever uses it, sends them."""
        spot = lambda c, x, y, z: (number(c), float(x), float(y), float(z))
        self.spell = {r[0]: words(r[1]) for r in rows["spell"]}
        spells = {r[0]: spot(*r[2:]) for r in rows["spell"] if "NULL" not in r[2:] and number(r[2])}
        self.sends, self.kills, self.quest = collections.defaultdict(list), {}, set()
        for o, t, *p in rows["weenie_properties_position"]:
            if t == "2":
                self.sends[o].append(spot(*p))
        self.takes, self.takers = collections.defaultdict(set), collections.defaultdict(set)
        self.gives, self.casts = collections.defaultdict(set), collections.defaultdict(list)
        self.events = collections.defaultdict(set)  # What using or killing it starts and stops.
        self.quests = collections.defaultdict(set)  # Who gives each quest.
        owner, when = {}, {}
        for i, o, quest, category, item in rows["weenie_properties_emote"]:
            owner[i], when[i] = o, category
            if quest != "NULL":
                self.quest.add(o)
            if category == GIVEN and item != "NULL":
                self.takes[o].add(item)
                self.takers[item].add(o)
        for i, t, message, least, spell, item, *p in rows["weenie_properties_emote_action"]:
            o = owner.get(i)
            if t == GIVE and item != "NULL":
                self.gives[o].add(item)
            if t in STAMP and when.get(i) in (GIVEN, USED) and self.type.get(o) in (CREATURE, VENDOR):
                self.quests[words(message).lower()].add(o)
            if t == CAST and spell in self.spell and spell not in spells and self.type.get(o) in (SWITCH, PLATE):
                self.casts[o].append(self.spell[spell])
            if t in (START, STOP) and when.get(i) in (DEATH, USED, ACTIVATED):
                self.events[o].add((t, words(message).lower()))
            if m := re.match(r"'KillTask(\w+?)(?:@|')", message):
                if t == INQ_QUEST_COUNT and number(least) > 1:
                    self.kills[o] = (spaced(m[1]), int(least))
            if spell in spells and t == CAST:
                self.sends[o].append(spells[spell])
            if number(p[0]) and "NULL" not in p:
                self.sends[o].append(spot(*p))
        for o, t, v in rows["weenie_properties_d_i_d"]:
            if t == "28" and v in self.spell:
                self.casts[o].append(self.spell[v])
        for o, spell in rows["weenie_properties_spell_book"]:
            if spell in self.spell and self.type.get(o) in (SWITCH, PLATE):
                self.casts[o].append(self.spell[spell])
            if spell in spells and self.type.get(o) == SWITCH:
                self.sends[o].append(spells[spell])
        for o, t, v in rows["weenie_properties_d_i_d"]:
            if t in ("28", "55") and v in spells:
                self.sends[o].append(spells[v])
        self.inward = collections.defaultdict(set)
        for o, spots in self.sends.items():
            for to in spots:
                if to[0] & 0xFFFF >= 0x100:
                    self.inward[to[0] >> 16].add(o)

    def opener(self, w):
        """What opens the lock of `w`. The master key's code is on locks no player's key opens."""
        code, hard = self.lock.get(w, "").lower(), self.pick.get(w, 0)
        keys = [] if code == "masterkey" else self.keys.get(code, [])
        says = f"{either(keys)} opens it." if keys else ""
        if len(keys) > 2:
            says = f"Any of {len(keys)} keys opens it, such as {keys[0]}."
        if 0 < hard < NO_PICK:
            return f"{says} Lockpick difficulty {hard}.".strip()
        return says or SHUT

    def item(self, w):
        """Whether `w` is something a player can have."""
        kind = self.type.get(w)
        return (kind == PLAIN or kind in ITEMS) and (w not in self.stuck or kind == BOOK) and bool(self.name.get(w))

    def wanted(self, w):
        """Whether `w` is for something: someone takes it, a quest times it, or it is a key."""
        return w in self.takers or w in self.picked or self.type.get(w) == KEY

    def stands(self, w, deep=3):
        """The landblocks where `w` stands or is made."""
        blocks = set(self.blocks.get(w, ()))
        for g in self.makers.get(w, ()) if deep else ():
            blocks |= self.stands(g, deep - 1)
        return blocks

    def found(self, w):
        """How many landblocks `w` can be had in: lying there, carried or in a chest."""
        if w not in self.had:
            self.had[w] = len(set().union(self.stands(w), *(self.stands(h) for h in self.holders.get(w, ()))))
        return self.had[w]

    def scarce(self, items):
        """Those of `items` worth a word."""
        few = [w for w in items if self.item(w) and self.found(w) <= SCARCE and not JUNK.search(self.name[w])]
        few = [w for w in few if self.wanted(w) or self.found(w) <= 2]
        return sorted(few, key=lambda w: (not self.wanted(w), self.name[w]))

    def carried(self, w):
        """What `w` carries that is worth a word."""
        few = self.scarce(self.carries.get(w, ()))
        few = [i for i in few if self.wanted(i) or len(self.holders[i]) <= 2]
        sure = [i for i in few if self.carries[w][i]]
        out = [f"{verb} {listed([self.name[i] for i in some], 5)}." for verb, some in
               (("Carries", sure), ("Sometimes carries", [i for i in few if i not in sure])) if some]
        return " ".join(out + [self.again(few)]).strip()

    def again(self, items):
        """How often the one item of `items` can be taken."""
        waits = {self.every.get(self.picked.get(w, "").lower(), 0) for w in items}
        names = {self.name[w] for w in items}
        return f"You can take one every {span(max(waits))}." if len(names) == 1 and max(waits) > 60 else ""

    def trades(self, w):
        """What someone, or something one uses, takes and gives."""
        takes = [i for i in self.takes.get(w, ()) if self.item(i) and not JUNK.search(self.name[i])]
        given = {self.name[i] for i in takes}  # What it doesn't want it gives back.
        gives = [i for i in self.scarce(self.gives.get(w, ())) if self.name[i] not in given]
        out = []
        if takes:
            names = list(dict.fromkeys(self.name[i] for i in sorted(takes, key=lambda i: (self.found(i), self.name[i]))))
            more = [*names[:2], f"{len(names) - 2} others"] if len(names) > 3 else names
            out.append(f"Takes any one of {', '.join(more[:-1])} or {more[-1]}." if names[1:] else f"Takes {names[0]}.")
        if gives:
            verb = "Rewards include" if len(given) > 1 else "Gives"
            out.append(f"{verb} {listed(self.name[i] for i in gives)}.")
        return " ".join(out)

    def brought(self, guid):
        """The creatures that come when what stands as `guid` is used or stepped on."""
        made = {m for g in self.linked[guid] if g in self.at for m in self.makes.get(self.at[g][1], ())}
        return sorted({self.name[m] for m in made if self.type.get(m) == CREATURE and m in self.level and self.name.get(m)})

    def helper(self, w):
        """Whether `w` is part of how the server works, which no player sees."""
        kind = self.type.get(w)
        if kind == CREATURE and w not in self.peaceful:
            return False
        unseen = kind in (CREATURE, COW) and self.physics.get(w, 0) & 0x14 == 0x14 and not self.radar.get(w)
        return bool(HELPER.search(self.name.get(w, ""))) or unseen

    def gems(self, block):
        """The things a player can have that send whoever uses them to the dungeon `block`."""
        return sorted({self.name[w] for w in self.inward.get(block, ()) if self.item(w) and self.name[w] not in UNNAMED and not JUNK.search(self.name[w])})

    def leads(self, name, to, title):
        """Where a portal of `name` goes: a spot outdoors, or a dungeon by its title."""
        block, cell = to[0] >> 16, to[0] & 0xFFFF
        if cell < 0x100:
            return f"Leads to {coordinates(*to[:3])}."
        there = title(block)
        return f"Leads to {there}." if there and there.lower() not in name.lower() else ""

    def needs(self, w):
        """What the portal `w` asks of whoever takes it."""
        least, most = self.least.get(w, 0), self.most.get(w, 0)
        out = []
        if least > 1 or 0 < most < 275:
            out.append(f"Only levels {max(least, 1)} to {most} can enter." if 0 < most < 275
                       else f"Only level {least} or higher can enter.")
        if w in self.flagged:
            out.append(self.asked(self.flagged[w].lower()))
        return " ".join(out)

    def asked(self, quest):
        """That a way needs `quest`, and who gives it where one who stands in one place does."""
        givers = [o for o in self.quests.get(quest, ()) if self.times[o] == 1 and self.name.get(o)]
        if len(givers) != 1:
            return "You need a quest first."
        return f"You need a quest from {self.where(givers[0])} first."

    def where(self, w):
        """The name of `w`, and where it stands if that is one place outdoors."""
        cell, spot = self.spots.get(w, (0xFFFF, (0, -1)))
        alone = self.times[w] == 1 and (cell & 0xFFFF < 0x100 or spot[1] >= 0)
        return f"{self.name[w]} at {coordinates(cell, *spot[:2])}" if alone else self.name[w]


def either(names):
    """`A`, `A or B`, or `A or 4 others`."""
    names = list(dict.fromkeys(names))
    return " or ".join(names) if len(names) < 3 else f"{names[0]} or {len(names) - 1} others"


def listed(names, most=3):
    """`A, B and C` of the different `names`, the rest counted."""
    names = list(dict.fromkeys(names))
    if len(names) > most:
        names = [*names[: most - 1], f"{len(names) - most + 1} more"]
    return " and ".join(filter(None, [", ".join(names[:-1]), names[-1]]))


def span(seconds):
    """`20 hours` of a wait."""
    for name, size in (("day", 86400), ("hour", 3600), ("minute", 60)):
        n = round(seconds / size)
        if n >= 2 or seconds % size == 0 and n or size == 60:
            return f"{n} {name}s" if n != 1 else name


def coordinates(cell, x, y):
    """`42.2N, 33.8E` of a spot outdoors."""
    east = ((cell >> 24) * 192 + x) / 240 - 101.95
    north = ((cell >> 16 & 0xFF) * 192 + y) / 240 - 101.95
    return f"{abs(north):.1f}{'N' if north >= 0 else 'S'}, {abs(east):.1f}{'E' if east >= 0 else 'W'}"


def outdoors(place):
    """Whether something stands on the land or in a building on it: a dungeon lies south of it."""
    return place[2] & 0xFFFF < 0x100 or place[3][1] >= 0


def called(world, block, entrances, titles):
    """A dungeon's name: the wiki's, or what its entrance is called."""
    if block in titles:
        return titles[block]
    named = [world.name.get(e[0][1], "") for e in entrances.get(block, []) if e[0][2] >> 16 != block]
    named = [re.sub(r"^Portal to (the )?|\s*Portal$", "", n) for n in named]
    return next((n for n in named if n and n not in UNNAMED), None)


def asks(world, portals):
    """What getting in by `portals`, all the ways in, asks for."""
    needs = list(dict.fromkeys(world.needs(w) for w in portals))
    out = [] if len(needs) > 2 or "" in needs else [" Or: ".join(needs)]
    if all(world.limits.get(w, 0) & 0x20 for w in portals):
        out.append("You can't tie or recall to its entrance portal.")
    return " ".join(out)


def together(places):
    """`places` by groups of those near each other, each with the one nearest its middle first."""
    groups, left = [], list(places)
    while left:
        group = [left.pop()]
        for of in group:
            near = [p for p in left if math.dist(p[3], of[3]) <= TOGETHER]
            group += near
            left = [p for p in left if p not in near]
        middle = [sum(p[3][i] for p in group) / len(group) for i in range(3)]
        groups.append(sorted(group, key=lambda p: math.dist(p[3], middle)))
    return groups


def marks(world, block, inside, entrances, titles):
    here = [p for p in inside if p[2] >> 16 == block]
    counts = collections.Counter(world.name.get(p[1]) for p in here)
    events = collections.defaultdict(set)  # What each event of the dungeon brings.
    for p in here:
        if p[1] in world.event:
            events[world.event[p[1]].lower()] |= world.makes.get(p[1], set()) | {p[1]}
    out = []

    def add(kind, cell, spot, turn, name, note="", to=None):
        out.append((kind, cell & 0xFFFF, *spot, turn, name, note, to))

    def brings(w, doing):
        """What using or killing `w` opens or brings."""
        says = []
        for does, event in sorted(world.events.get(w, ())):
            names = [world.name[m] for m in events.get(event, ()) if world.name.get(m) and not world.helper(m)]
            portal = any(world.type.get(m) == PORTAL for m in events.get(event, ()))
            if does == START and portal:
                says.append(f"{doing} opens a portal.")
            elif does == STOP and names and any(BARRIER.search(n) for n in names):
                says.append(f"{doing} clears the way past the {listed(sorted(names))}.")
        return " ".join(dict.fromkeys(says))

    ways_in = [e for e in entrances.get(block, []) if e[0][2] >> 16 != block]
    title = called(world, block, entrances, titles)
    lands = next((e[0] for e in ways_in if outdoors(e[0])), None)
    if title:
        add("name", 0, (0, 0, 0), 0, title, coordinates(lands[2], *lands[3][:2]) if lands else "")
    doorways = [e for e in ways_in if world.type.get(e[0][1]) == PORTAL]
    portals = [e[0][1] for e in [e for e in doorways if outdoors(e[0])] or doorways]
    through = {titles.get(e[0][2] >> 16) for e in ways_in if not outdoors(e[0])}
    through = sorted(t for t in through if t and t != title)
    reached = f"Reached from {either(through)}." if through and not lands and len(through) < 3 else ""
    if not ways_in and len(gems := world.gems(block)) in (1, 2):
        reached = f"Use the {either(gems)} to get in."
    if need := " ".join(filter(None, [reached, asks(world, portals) if portals else ""])):
        add("need", 0, (0, 0, 0), 0, need)
    arrivals = []
    for _, (cell, *spot) in ways_in:
        if all(math.dist(spot, a) > 3 for a in arrivals):
            arrivals.append(spot)
            add("arrive", cell, spot, 0, "You arrive here")

    def level(w):
        return f"Level {world.level[w]}." if w in world.level else ""

    def says(*parts):
        return " ".join(filter(None, parts))

    def item(w, cell, spot, others=()):
        more = [world.name[o] for o in others if world.name[o] != world.name[w]]
        takers = {world.where(t) for t in world.takers.get(w, ()) if world.name.get(t)}
        for_ = f"Give it to {min(takers)}." if len(takers) == 1 else ""
        note = f"Or {listed(more)}." if more else says(for_, world.again([w]))
        add("item", cell, spot, 0, world.name[w], note)

    def use(w, cell, spot, turn):
        tools = {s: m for s, m in world.tools.get(w, ()) if world.name.get(s) and world.found(s) <= SCARCE}
        makes = {world.name[m] for m in tools.values() if world.name.get(m)}
        tools = tools if len(tools) <= 3 else {}
        get = f" to get {min(makes)}" if len(makes) == 1 else ""
        uses = f"Use {either(world.name[t] for t in sorted(tools))} on it{get}." if tools else ""
        note = says(world.trades(w), uses, brings(w, "Using it"))
        if note or world.type.get(w) == ALTAR:
            add("use", cell, spot, turn, world.name[w], note)

    groups = collections.defaultdict(list)  # What is marked by groups: carriers and harmful floors.
    for p in here:
        guid, w, cell, spot, turn = p
        kind, name = world.type.get(w), world.name.get(w, "")
        if not name:
            continue
        few = world.times[w] <= FEW
        within = next((d for d in world.sends.get(w, []) if d[0] >> 16 == block), None)
        doors = [world.at[g] for g in world.linked[guid] if g in world.at]
        doors = [d for d in doors if world.type.get(d[1]) == DOOR]
        shut = w in world.locked
        casts = world.casts.get(w, [])
        good = next((n for c in casts if (n := restores(c))), None)
        if within and kind in (CREATURE, PORTAL, PLATE, SWITCH):
            kills = world.kills.get(w)
            note = f"Opens after {kills[1]} {kills[0]} kills." if kills else ""
            needs = world.needs(w) if kind == PORTAL else ""
            add("way", cell, spot, turn, name, note or needs or ("You need a quest first." if w in world.quest else ""), within)
        elif kind == PORTAL:
            to = next(iter(world.sends.get(w, [])), None)
            leads = world.leads(name, to, lambda b: called(world, b, entrances, titles)) if to else ""
            add("exit", cell, spot, turn, name, says(leads, world.needs(w)))
        elif kind == DOOR:
            if shut and (w in world.lock or w in world.pick):
                add("lock", cell, spot, turn, "Locked door", world.opener(w))
            else:
                add("door", cell, spot, turn, "Door")
        elif kind in (PLATE, SWITCH) and doors:
            note = "Opens a door." if len(doors) == 1 else f"Opens {len(doors)} doors."
            for door in doors:
                add("plate" if kind == PLATE else "lever", cell, spot, turn, name, note, (door[2], *door[3]))
        elif kind == SWITCH and good:
            add("pool", cell, spot, turn, name, good)
        elif kind in (PLATE, SWITCH) and (brought := world.brought(guid)):
            step = "Stepping on it" if kind == PLATE else "Using it"
            add("plate" if kind == PLATE else "lever", cell, spot, turn, name, f"{step} spawns {listed(brought)}.")
        elif kind in (PLATE, SWITCH) and (casts or kind == SWITCH and re.search("trap|glyph|rune", name, re.I)):
            add("trap", cell, spot, turn, name, f"Casts {listed(casts, 3)}." if casts else "")
        elif kind == SWITCH and re.search("lever|button|switch", name, re.I):
            add("lever", cell, spot, turn, name, says(brings(w, "Using it"), world.trades(w)))
        elif kind == HOTSPOT or kind == PLAIN and any(world.type.get(m) == HOTSPOT for m in world.makes.get(w, ())):
            floor = w if kind == HOTSPOT else min(m for m in world.makes[w] if world.type.get(m) == HOTSPOT)
            hurt, harm = world.hurt.get(floor, 0), world.harm.get(floor, 0)
            if hurt < 0 and harm in HEALS:
                groups["pool", world.name.get(floor) or name, f"Restores {HEALS[harm]} while you stand in it."].append(p)
            elif hurt > 0 and (harm in HARM or harm in HEALS):
                does = f"{HARM[harm]} Damage" if harm in HARM else f"{HEALS[harm].title()} Drain"
                loss = "You take damage" if harm in HARM else f"You lose {HEALS[harm]}"
                groups["hazard", does, f"{loss} while you stand here."].append(p)
        elif kind == LIFESTONE:
            add("lifestone", cell, spot, turn, name)
        elif kind in (CHEST, CONTAINER):
            inside_it = world.scarce({*world.carries.get(w, ()), *world.makes.get(w, ())})
            sure = all((w, i) in world.always or world.carries.get(w, {}).get(i) for i in inside_it)
            verb = "Holds" if sure else "Can hold"
            holds = f"{verb} {listed((world.name[i] for i in inside_it), 5)}." if inside_it else ""
            if kind == CHEST or holds:
                add("chest", cell, spot, turn, name, says(holds, world.opener(w) if shut else ""))
        elif kind == VENDOR:
            add("person", cell, spot, turn, name, says("Vendor.", world.trades(w)))
        elif kind == CREATURE and BARRIER.search(name) and w not in world.peaceful and not world.helper(w):
            add("lock", cell, spot, turn, name, "Attack it to break through.")
        elif kind == CREATURE and w not in world.level and w not in world.peaceful:
            add("use", cell, spot, turn, name, says("Attack it to break it.", world.carried(w).replace("Carries", "Holds"), brings(w, "Breaking it")))
        elif kind == CREATURE and re.search("rolling .*ball", name, re.I):
            groups["trap", name, "It rolls through here."].append(p)
        elif kind in (CREATURE, COW) and world.helper(w):
            continue
        elif kind == CREATURE and (w not in world.level or w in world.peaceful):
            if few or world.trades(w) or world.radar.get(w) == 4:
                add("person", cell, spot, turn, name, says(world.trades(w), brings(w, "Talking to them")))
            else:
                add("spawn", cell, spot, turn, name)
        elif kind in (CREATURE, COW):
            carries, ends = world.carried(w), brings(w, "Killing it")
            if few and (counts[name] == 1 or carries) or ends:
                add("boss", cell, spot, turn, name, says(level(w), carries, ends))
            elif carries:
                groups["spawn", name, says(level(w), carries)].append(p)
            else:
                add("spawn", cell, spot, turn, name)
        elif world.item(w):
            few = world.found(w) <= SCARCE
            alone = world.found(w) <= 2 and w not in world.stuck
            if w in world.picked or few and (world.wanted(w) or kind in ITEMS) or alone:
                item(w, cell, spot)
        elif kind == PLAIN and (made := world.makes.get(w)):
            made = sorted(m for m in made if world.name.get(m) and not world.helper(m))
            beasts = [m for m in made if world.type.get(m) == CREATURE and m in world.level]
            things = world.scarce(made)
            # One found nowhere else that has something to take is marked beside the others.
            own = [m for m in beasts if len(beasts) > 1 and len(world.stands(m)) == 1 and world.carried(m)]
            own = list({world.name[m]: m for m in own}.values())
            for m in own if len(own) <= 2 else ():
                add("boss", cell, spot, turn, world.name[m], says(level(m), world.carried(m), brings(m, "Killing it")))
                beasts = [o for o in beasts if world.name[o] != world.name[m]]
            if beasts:
                names = list(dict.fromkeys(world.name[m] for m in sorted(beasts, key=lambda m: len(world.stands(m)))))
                carries = says(*dict.fromkeys(world.carried(m) for m in beasts)) if len(names) == 1 else ""
                alone = few and len(names) == 1 and (names[0] == name or len(world.stands(beasts[0])) == 1)
                if alone and (carries or counts[name] == 1):
                    add("boss", cell, spot, turn, names[0], says(level(beasts[0]), carries, brings(beasts[0], "Killing it")))
                elif carries:
                    groups["spawn", names[0], says(level(beasts[0]), carries)].append(p)
                else:
                    add("spawn", cell, spot, turn, names[0], f"Or {listed(names[1:])}." if names[1:] else "")
            elif things:
                item(things[0], cell, spot, things[1:])
            else:
                for m in [m for m in made if not world.item(m)][:1]:
                    use(m, cell, spot, turn)
        elif kind == ALTAR or not world.helper(w) and not world.item(w):
            use(w, cell, spot, turn)
    for (kind, name, note), places in groups.items():
        rooms = together(places)
        for room in rooms:
            # A group of those with something to take is marked once, and each of them says so too.
            first = "boss" if kind == "spawn" and len(rooms) <= SCARCE else kind
            add(first, room[0][2], room[0][3], room[0][4], name, note)
            if kind == "spawn":
                for p in room[1:]:
                    add("spawn", p[2], p[3], p[4], name, note)
    return out


def restores(spell):
    """What a pool that casts `spell` is good for."""
    for start, what in RESTORE.items():
        if spell.startswith(start + " "):
            return f"Use it to restore {what}."
    return f"Use it for {spell}." if GOOD.search(spell) else None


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
    titles, lies = {}, {}
    if args.wiki:
        for line in open(args.wiki, encoding="utf-8"):
            if "Landblock" in line:
                page = json.loads(line)
                text = page.get("text") or ""
                if m := re.search(r"Landblock\s*=\s*([0-9A-Fa-f]{4})\b", text):
                    titles.setdefault(int(m[1], 16), re.sub(r"\s*\(.*\)$", "", page["title"]))
                    if at := re.search(r"Coordinates\s*=\s*([\d.]+) ?([NS]),? *([\d.]+) ?([EW])", text):
                        lies.setdefault(int(m[1], 16), f"{at[1]}{at[2]}, {at[3]}{at[4]}")
    inside = collections.defaultdict(list)
    for p in world.placed:
        if p[2] & 0xFFFF >= 0x100:
            inside[p[2] >> 16].append(p)
    entrances = collections.defaultdict(list)
    for p in world.placed:
        # A portal that comes and goes stands where what makes it does.
        for w in [p[1], *(m for m in sorted(world.makes.get(p[1], ())) if world.type.get(m) == PORTAL)]:
            for to in world.sends.get(w, []):
                if to[0] & 0xFFFF >= 0x100:
                    entrances[to[0] >> 16].append(((p[0], w, *p[2:]), to))
    dungeons = {b for b, ps in inside.items() if any(not outdoors(p) for p in ps)}
    dungeons |= {b for b, es in entrances.items() if any(to[2] < 0 for _, to in es)}
    dungeons |= {b for b in titles if inside.get(b)}  # A cave under the land or open to it.
    if args.only:
        dungeons &= {int(b, 16) for b in args.only.split(",")}
    kinds, lines = collections.Counter(), []
    for block in sorted(dungeons):
        title, where, groups = "", "", collections.defaultdict(list)
        for kind, cell, x, y, z, turn, name, note, to in marks(world, block, inside[block], entrances, titles):
            if kind == "name":
                title, where = name, note or lies.get(block, "")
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
