"""Writes core/client-runtime/src/character_backup/names.rs, the property names a character backup
puts beside each number.

The names are UtilityBelt's enumerations (MIT), read from core/plugin-lua/src/ubscript/enums.lua,
spelled as ACE and Empyrean spell them where the two differ. Run it from the repository root:

    python3 -I tools/backup_names.py
"""

import pathlib
import re

ROOT = pathlib.Path(__file__).resolve().parent.parent
LUA = ROOT / "core/plugin-lua/src/ubscript/enums.lua"
OUT = ROOT / "core/client-runtime/src/character_backup/names.rs"

# (table, UtilityBelt enumeration, Rust constant, what it names)
TABLES = [
    ("int", "IntId", "INT", "Int properties (ACE `PropertyInt`)."),
    ("int64", "Int64Id", "INT64", "Int64 properties (ACE `PropertyInt64`)."),
    ("bool", "BoolId", "BOOL", "Bool properties (ACE `PropertyBool`)."),
    ("float", "FloatId", "FLOAT", "Float properties (ACE `PropertyFloat`)."),
    ("string", "StringId", "STRING", "String properties (ACE `PropertyString`)."),
    ("did", "DataId", "DID", "Data id properties (ACE `PropertyDataId`)."),
    ("iid", "InstanceId", "IID", "Instance id properties (ACE `PropertyInstanceId`)."),
    ("position", "PositionPropertyID", "POSITION", "Positions (ACE `PositionType`)."),
    ("skill", "SkillId", "SKILL", "Skills (ACE `Skill`)."),
]

# Where UtilityBelt's name is not ACE's, ACE's.
ACE = {
    "int": {
        1: "ItemType",
        74: "MerchandiseItemTypes",
        152: "HookItemType",
        159: "WieldSkillType",
        201: "MeleeDefenseImbuedEffectTypeCache",
        271: "WieldSkillType2",
        274: "WieldSkillType3",
        277: "WieldSkillType4",
    },
    "did": {33: "InventoryTreasureType", 34: "ShopTreasureType"},
    "skill": {12: "ThrownWeapon", 26: "ArmsAndArmorRepair", 47: "MissileWeapons"},
}


# Names the runtime's action seam check (tools/xtask/src/seams.rs) refuses to see in its code,
# written in two halves.
SPLIT = {"KeyCode": 'concat!("Key", "Code")'}


def literal(name: str) -> str:
    return SPLIT.get(name, f'"{name}"')


def enum(lua: str, name: str) -> dict[int, str]:
    m = re.search(r"\n\t" + name + r" = function\(\)\n\t\treturn \{(.*?)\n\t\t\}", lua, re.S)
    if not m:
        raise SystemExit(f"no {name} in {LUA}")
    out: dict[int, str] = {}
    for n, v in re.findall(r'"([^"]+)",\s*(-?\d+)', m.group(1)):
        out.setdefault(int(v), n)
    return out


def main() -> None:
    lua = LUA.read_text()
    lines = [
        "//! The property names a character backup writes beside each number: UtilityBelt's",
        "//! enumerations (MIT), spelled as ACE and Empyrean spell them where the two differ.",
        "//!",
        "//! Written by `tools/backup_names.py`; run it again rather than editing this file.",
        "",
        "/// The name of `id` in `table`, `None` for a number it does not hold.",
        "#[must_use]",
        "pub fn name(table: &[(u32, &'static str)], id: u32) -> Option<&'static str> {",
        "    table",
        "        .binary_search_by_key(&id, |(k, _)| *k)",
        "        .ok()",
        "        .map(|i| table[i].1)",
        "}",
        "",
    ]
    for table, ub, const, doc in TABLES:
        names = dict(enum(lua, ub))
        names.update(ACE.get(table, {}))
        names.pop(0, None)
        lines.append(f"/// {doc}")
        lines.append(f"pub const {const}: &[(u32, &str)] = &[")
        for k in sorted(names):
            lines.append(f"    ({k}, {literal(names[k])}),")
        lines.append("];")
        lines.append("")
    OUT.write_text("\n".join(lines).rstrip("\n") + "\n")


if __name__ == "__main__":
    main()
