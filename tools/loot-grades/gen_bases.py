"""Base (unmutated) weenie values of every random-loot item, per era.

Run: python3 -I gen_bases.py   (writes data/bases.json and data/summary.txt)

Sources:
  eor    loot lists  ACE-master/Source/ACE.Server/Factories/Tables/Wcids (C#, Legacy/ excluded)
         weenies     ~/Library/Caches/Empyrean/world-database/ACE-World-Database-v0.9.296.sql
  2005   loot lists  dereth/empyrean/crates/tables/src/era/infiltration/*_wcids*.rs (as logic/era.rs rolls them)
         weenies     ~/Library/Caches/Empyrean/world-database/ACE-World-16PY-db-v0.8.8.sql
  launch loot lists  AC1999/Server/Bin/Data/Treasure/Pools/*.json
         weenies     AC1999/Server/Database/AC1999-World/3-Core/9 WeenieDefaults/SQL/**/*.sql
"""
import glob
import json
import os
import re
import sys
from collections import Counter, defaultdict


def _ac_root():
    """The folder holding ACE-master, dereth and AC1999: AC_ROOT, else the first parent of this tool that has them."""
    import os as _os
    env = _os.environ.get("AC_ROOT")
    if env:
        return env
    p = _os.path.dirname(_os.path.abspath(__file__))
    while p != _os.path.dirname(p):
        if _os.path.isdir(_os.path.join(p, "ACE-master")):
            return p
        p = _os.path.dirname(p)
    raise SystemExit("set AC_ROOT to the folder holding ACE-master, dereth and AC1999")


AC_ROOT = _ac_root()


ROOT = AC_ROOT
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data")
DBDIR = os.path.expanduser("~/Library/Caches/Empyrean/world-database")
ACE = f"{ROOT}/ACE-master/Source"
WCIDS = f"{ACE}/ACE.Server/Factories/Tables/Wcids"
INFIL = f"{ROOT}/dereth/empyrean/crates/tables/src/era/infiltration"
POOLS = f"{ROOT}/AC1999/Server/Bin/Data/Treasure/Pools"
L_SQL = f"{ROOT}/AC1999/Server/Database/AC1999-World/3-Core/9 WeenieDefaults/SQL"
EOR_SQL = f"{DBDIR}/ACE-World-Database-v0.9.296.sql"
Y2005_SQL = f"{DBDIR}/ACE-World-16PY-db-v0.8.8.sql"

# Output field -> enum member name; ids are read from ACE's enums below, never hard-coded.
INT_FIELDS = {
    "damage": "Damage", "weapon_time": "WeaponTime", "burden": "EncumbranceVal",
    "armor_level": "ArmorLevel", "weapon_skill": "WeaponSkill", "weapon_type": "WeaponType",
    "valid_locations": "ValidLocations", "damage_type": "DamageType",
}
FLOAT_FIELDS = {
    "damage_mod": "DamageMod", "weapon_offense": "WeaponOffense", "weapon_defense": "WeaponDefense",
    "damage_variance": "DamageVariance",
    "armor_mod_vs_fire": "ArmorModVsFire", "armor_mod_vs_cold": "ArmorModVsCold",
    "armor_mod_vs_acid": "ArmorModVsAcid", "armor_mod_vs_electric": "ArmorModVsElectric",
    "armor_mod_vs_slash": "ArmorModVsSlash", "armor_mod_vs_pierce": "ArmorModVsPierce",
    "armor_mod_vs_bludgeon": "ArmorModVsBludgeon",
}
FIELD_ORDER = ["name", "kind"] + list(INT_FIELDS) + list(FLOAT_FIELDS)


def strip_cs_comments(src):
    src = re.sub(r"/\*.*?\*/", "", src, flags=re.S)
    return re.sub(r"//[^\n]*", "", src)


def enum_ids(path, names):
    src = strip_cs_comments(open(path, encoding="utf-8").read())
    out = {}
    for n in names:
        m = re.search(rf"\b{n}\s*=\s*(\d+)", src)
        if not m:
            sys.exit(f"{n} not found in {path}")
        out[n] = int(m.group(1))
    return out


PINT = enum_ids(f"{ACE}/ACE.Entity/Enum/Properties/PropertyInt.cs", INT_FIELDS.values())
PFLOAT = enum_ids(f"{ACE}/ACE.Entity/Enum/Properties/PropertyFloat.cs", FLOAT_FIELDS.values())
PSTRING_NAME = enum_ids(f"{ACE}/ACE.Entity/Enum/Properties/PropertyString.cs", ["Name"])["Name"]
INT_BY_ID = {PINT[v]: k for k, v in INT_FIELDS.items()}
FLOAT_BY_ID = {PFLOAT[v]: k for k, v in FLOAT_FIELDS.items()}


# ---- loot lists ------------------------------------------------------------------------------

def cs_wcn_enum():
    src = strip_cs_comments(open(f"{ACE}/ACE.Server/Factories/Enum/WeenieClassName.cs", encoding="utf-8").read())
    return {n: int(v) for n, v in re.findall(r"\b(\w+)\s*=\s*(\d+)", src)}


def rs_wcn_enum():
    src = open(f"{ROOT}/dereth/empyrean/crates/tables/src/enums/weenie_class_name.rs", encoding="utf-8").read()
    return {n: int(v) for n, v in re.findall(r"pub const (\w+): Self = Self\((-?\d+)\)", src)}


def cs_blocks(src):
    """Table name -> WeenieClassName members, for ChanceTable/List initialisers."""
    out = {}
    for m in re.finditer(r"(?:ChanceTable|List)<WeenieClassName>\s+(\w+)\s*=\s*new[^{]*\{(.*?)\};", src, re.S):
        out[m.group(1)] = re.findall(r"WeenieClassName\.(\w+)", m.group(2))
    return out


def eor_loot():
    """[(wcid_name, kind)] in table order."""
    rows = []
    for f in ["HeavyWeaponWcids", "LightWeaponWcids", "FinesseWeaponWcids", "TwoHandedWeaponWcids"]:
        src = strip_cs_comments(open(f"{WCIDS}/Weapons/{f}.cs", encoding="utf-8").read())
        blocks = cs_blocks(src)
        for t, kind in re.findall(r"\(\s*(\w+)\s*,\s*TreasureWeaponType\.(\w+)\s*\)", src):
            rows += [(n, kind) for n in blocks[t]]
    for f, kind in [("BowWcids_Aluvian", "Bow"), ("BowWcids_Gharundim", "Bow"), ("BowWcids_Sho", "Bow"),
                    ("CrossbowWcids", "Crossbow"), ("AtlatlWcids", "Atlatl"), ("CasterWcids", "Caster")]:
        src = strip_cs_comments(open(f"{WCIDS}/Weapons/{f}.cs", encoding="utf-8").read())
        for names in cs_blocks(src).values():
            rows += [(n, kind) for n in names]
    src = strip_cs_comments(open(f"{WCIDS}/ArmorWcids.cs", encoding="utf-8").read())
    blocks = cs_blocks(src)
    for t, kind in re.findall(r"BuildCombined\(\s*(\w+)\s*,\s*TreasureArmorType\.(\w+)\s*\)", src):
        rows += [(n, kind) for n in blocks[t]]
    src = strip_cs_comments(open(f"{WCIDS}/SocietyArmorWcids.cs", encoding="utf-8").read())
    for t, names in cs_blocks(src).items():
        if t.endswith("Wcids"):
            rows += [(n, t[:-5]) for n in names]
    for f, kind in [("ClothingWcids", "Clothing"), ("JewelryWcids", "Jewelry"), ("CloakWcids", "Cloak")]:
        src = strip_cs_comments(open(f"{WCIDS}/{f}.cs", encoding="utf-8").read())
        for names in cs_blocks(src).values():
            rows += [(n, kind) for n in names]
    return rows


def rs_statics(path):
    src = open(path, encoding="utf-8").read()
    out = {}
    for m in re.finditer(r"pub static (\w+): ChanceTable<WeenieClassName>[^\[]*\[(.*?)\]\);", src, re.S):
        out[m.group(1)] = re.findall(r"WeenieClassName::(\w+)", m.group(2))
    return out


# logic/era.rs: swords and daggers split by wcid, missiles have their own script for the plain base.
SWORD_MS = {f"{b}{e}" for b in ("swordshort", "simi", "yaoji") for e in ("", "acid", "electric", "fire", "frost")}
DIRKS = {f"dirk{e}" for e in ("", "acid", "electric", "fire", "frost")}
# armor tables roll_armor reaches (Diforsa, Olthoi, society, Haebrean... exist but are not rolled)
ARMOR_2005 = {"LEATHER_WCIDS": "Leather", "STUDDED_LEATHER_WCIDS": "StuddedLeather",
              "CHAINMAIL_WCIDS": "Chainmail", "COVENANT_WCIDS": "Covenant",
              "PLATEMAIL_WCIDS": "Platemail", "SCALEMAIL_WCIDS": "Scalemail", "YOROI_WCIDS": "Yoroi",
              "CELDON_WCIDS": "Celdon", "AMULI_WCIDS": "Amuli", "KOUJIA_WCIDS": "Koujia",
              "LORICA_WCIDS": "Lorica", "NARIYID_WCIDS": "Nariyid", "CHIRAN_WCIDS": "Chiran"}


def y2005_loot():
    rows = []
    melee = {"axe": "axe", "mace": "mace", "spear": "spear", "staff": "staff", "unarmed": "unarmed"}
    for f in sorted(glob.glob(f"{INFIL}/*_wcids*.rs")):
        base = os.path.basename(f)[:-3]
        stem = base.split("_wcids")[0]
        tables = rs_statics(f)
        if stem in melee:
            for names in tables.values():
                rows += [(n, melee[stem]) for n in names]
        elif stem == "sword":
            for names in tables.values():
                rows += [(n, "sword_ms" if n in SWORD_MS else "sword") for n in names]
        elif stem == "dagger":
            for names in tables.values():
                rows += [(n, "dagger" if n in DIRKS else "dagger_ms") for n in names]
        elif stem == "bow":
            for names in tables.values():
                rows += [(n, "bow_short" if n == "bowshort" else "bow") for n in names]
        elif stem == "crossbow":
            for names in tables.values():
                rows += [(n, "crossbow_light" if n == "crossbowlight" else "crossbow") for n in names]
        elif stem == "atlatl":
            for names in tables.values():
                rows += [(n, "atlatl_regular" if n == "atlatl" else "atlatl") for n in names]
        elif stem == "caster":
            for names in tables.values():
                rows += [(n, "caster") for n in names]
        elif stem == "armor":
            for t, kind in ARMOR_2005.items():
                rows += [(n, kind) for n in tables[t]]
        elif stem == "clothing":
            for t in ("CLOTHING_WCIDS_ALUVIAN", "CLOTHING_WCIDS_GHARUNDIM", "CLOTHING_WCIDS_SHO"):
                rows += [(n, "clothing") for n in tables[t]]
        elif stem == "jewelry":
            for names in tables.values():
                rows += [(n, "jewelry") for n in names]
    return rows


def launch_loot():
    rows = []
    for f in ["melee-weapons", "missile-weapons", "armor", "casters", "clothing", "jewelry"]:
        for cat in json.load(open(f"{POOLS}/{f}.json", encoding="utf-8")):
            for e in cat["entries"]:
                rows.append((e["wcid"], cat["category"]))
                rows += [(v, cat["category"]) for v in e.get("elementalVariants", [])]
    return rows


def resolve(rows, enum, era_missing):
    """{wcid: kind} keeping the first kind; records names missing from the enum and multi-kind wcids."""
    out, kinds = {}, defaultdict(list)
    for n, kind in rows:
        if isinstance(n, int):
            w = n
        elif n in enum:
            w = enum[n]
        else:
            era_missing.append(f"enum name {n} ({kind})")
            continue
        if kind not in kinds[w]:
            kinds[w].append(kind)
        out.setdefault(w, kind)
    return out, {w: k for w, k in kinds.items() if len(k) > 1}


# ---- weenie SQL ------------------------------------------------------------------------------

def sql_tuples(s):
    """Parse '(a,b,'c'),(d,...)' into lists of python values."""
    out, i, n = [], 0, len(s)
    while i < n:
        if s[i] != "(":
            i += 1
            continue
        i += 1
        row, cur = [], None
        while i < n:
            c = s[i]
            if c == "'":
                j, buf = i + 1, []
                while j < n:
                    if s[j] == "\\":
                        buf.append({"n": "\n", "r": "\r", "t": "\t", "0": "\0"}.get(s[j + 1], s[j + 1]))
                        j += 2
                    elif s[j] == "'" and j + 1 < n and s[j + 1] == "'":
                        buf.append("'")
                        j += 2
                    elif s[j] == "'":
                        break
                    else:
                        buf.append(s[j])
                        j += 1
                cur = "".join(buf)
                i = j + 1
            elif c == ",":
                row.append(cur)
                cur = None
                i += 1
            elif c == ")":
                row.append(cur)
                i += 1
                break
            elif c.isspace():
                i += 1
            else:
                j = i
                while j < n and s[j] not in ",)":
                    j += 1
                tok = s[i:j].strip()
                cur = tok
                i = j
        out.append(row)
    return out


def num(tok):
    if tok.lower().startswith("0x"):
        return int(tok, 16)
    if tok in ("True", "False"):
        return tok == "True"
    try:
        return int(tok)
    except ValueError:
        return float(tok)


INSERT_RE = re.compile(r"INSERT INTO `(weenie|weenie_properties_int|weenie_properties_float|weenie_properties_string)`\s*(\([^)]*\))?\s*VALUES\s*(.*);\s*$", re.S)


def collect(weenies, table, rows, has_id, want):
    for r in rows:
        if table == "weenie":
            w = int(r[0])
            if w in want:
                weenies.setdefault(w, {})["_class"] = r[1]
            continue
        if has_id:
            r = r[1:]
        w, typ, val = int(r[0]), int(r[1]), r[2]
        if w not in want:
            continue
        d = weenies.setdefault(w, {})
        if table == "weenie_properties_int" and typ in INT_BY_ID:
            d[INT_BY_ID[typ]] = int(val)
        elif table == "weenie_properties_float" and typ in FLOAT_BY_ID:
            d[FLOAT_BY_ID[typ]] = float(val)
        elif table == "weenie_properties_string" and typ == PSTRING_NAME:
            d["name"] = val


def load_dump(path, want):
    weenies = {}
    with open(path, encoding="utf-8", errors="replace") as fh:
        for line in fh:
            if not line.startswith("INSERT INTO `weenie"):
                continue
            m = INSERT_RE.match(line)
            if not m:
                continue
            table = m.group(1)
            rows = sql_tuples(m.group(3))
            if table != "weenie":
                rows = [[x if i == 4 or (table == "weenie_properties_string" and i == 3) else num(x)
                         for i, x in enumerate(r)] for r in rows]
            collect(weenies, table, rows, True, want)
    return weenies


def load_ac1999(want):
    weenies = {}
    for f in glob.glob(f"{L_SQL}/**/*.sql", recursive=True):
        m = re.match(r"(\d+)", os.path.basename(f))
        if not m or int(m.group(1)) not in want:
            continue
        src = open(f, encoding="utf-8", errors="replace").read()
        for stmt in src.split(";\n"):
            stmt = stmt.strip()
            mm = re.match(r"INSERT INTO `(weenie|weenie_properties_int|weenie_properties_float|weenie_properties_string)`\s*\([^)]*\)\s*VALUES\s*(.*)$", stmt, re.S)
            if not mm:
                continue
            table, body = mm.group(1), mm.group(2)
            # drop /* ... */ comments outside quoted strings
            body = re.sub(r"/\*.*?\*/", "", body) if table != "weenie_properties_string" else re.sub(r"\)\s*/\*.*?\*/", ")", body)
            rows = sql_tuples(body)
            if table != "weenie":
                rows = [[num(x) if not (table == "weenie_properties_string" and i == 2) else x
                         for i, x in enumerate(r)] for r in rows]
            collect(weenies, table, rows, False, want)
    return weenies


# ---- main ------------------------------------------------------------------------------------

def build(era, rows, enum, loader):
    missing = []
    kinds, multi = resolve(rows, enum, missing)
    weenies = loader(set(kinds))
    out = {}
    for w in sorted(kinds):
        if w not in weenies or "_class" not in weenies[w]:
            missing.append(f"wcid {w} ({kinds[w]}) has no weenie")
            continue
        d = dict(weenies[w])
        d.pop("_class", None)
        d["kind"] = kinds[w]
        out[str(w)] = {k: d[k] for k in FIELD_ORDER if k in d}
    return out, missing, multi


def main():
    result, missing, multi = {}, {}, {}
    result["eor"], missing["eor"], multi["eor"] = build("eor", eor_loot(), cs_wcn_enum(), lambda want: load_dump(EOR_SQL, want))
    result["2005"], missing["2005"], multi["2005"] = build("2005", y2005_loot(), rs_wcn_enum(), lambda want: load_dump(Y2005_SQL, want))
    result["launch"], missing["launch"], multi["launch"] = build("launch", launch_loot(), {}, load_ac1999)

    with open(f"{OUT}/bases.json", "w", encoding="utf-8") as fh:
        json.dump(result, fh, indent=1, sort_keys=False)

    lines = ["Base weenie values of random-loot items", "",
             f"eor     loot: {WCIDS} (Legacy/ excluded); weenies: {EOR_SQL}",
             f"2005    loot: {INFIL}/*_wcids*.rs; weenies: {Y2005_SQL}",
             f"launch  loot: {POOLS}/*.json; weenies: {L_SQL}",
             "Property ids (from ACE enums): " + ", ".join(f"{k}={v}" for k, v in {**PINT, **PFLOAT}.items()), ""]
    for era, data in result.items():
        c = Counter(v["kind"] for v in data.values())
        lines.append(f"== {era}: {len(data)} wcids")
        lines += [f"   {k:<18} {n}" for k, n in sorted(c.items())]
        lines.append(f"   missing ({len(missing[era])}):")
        lines += [f"     {m}" for m in missing[era]] or ["     none"]
        lines.append(f"   wcids in more than one kind (first kept) ({len(multi[era])}):")
        lines += [f"     {w} {result[era].get(str(w), {}).get('name', '?')}: {', '.join(k)}" for w, k in sorted(multi[era].items())] or ["     none"]
        lines.append("")
    lines.append("== spot checks")
    for label, pat in [("Tachi", r"^Tachi$"), ("Katar", r"^Katar$"), ("Yumi", r"^Yumi$"),
                       ("Leather coat/jerkin", r"^Leather (Coat|Jerkin)$"), ("Chainmail coat/hauberk", r"^(Chainmail Coat|Chainmail Hauberk)$"),
                       ("Tower shield", r"^Tower Shield$")]:
        for era, data in result.items():
            hits = [(w, v) for w, v in data.items() if re.match(pat, v.get("name", ""), re.I)]
            if not hits:
                lines.append(f"{label:<22} {era:<6} not in loot")
            for w, v in hits[:2]:
                lines.append(f"{label:<22} {era:<6} {w}: " + json.dumps(v))
    lines = [l.replace(AC_ROOT, "$AC_ROOT").replace(os.path.expanduser("~"), "~") for l in lines]
    with open(f"{OUT}/summary.txt", "w", encoding="utf-8") as fh:
        fh.write("\n".join(lines) + "\n")
    print("\n".join(lines))


if __name__ == "__main__":
    main()
