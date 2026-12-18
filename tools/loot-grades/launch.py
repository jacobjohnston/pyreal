"""Grade map for the Launch (1999) world, graded on the value alone, by rarity.

Empyrean's Launch world rolls loot with the ac1999 rules (world/src/source_loot): each tier's band gives a range,
and rng::favored leans the roll toward a point set by the band and the creature's loot quality (q = quality * 0.25).
Distributions here are exact. Tiers 1-5 count equally; within a tier, every treasure profile counts equally.
Grades use the same rule as End of Retail (analyze_abs.py).
"""
import glob
import json
import math
import os
import re
import sys
from collections import defaultdict

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from analyze_abs import discrete  # noqa: E402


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


AC = os.path.join(AC_ROOT, "AC1999")
TR = AC + "/Server/Bin/Data/Treasure"
ROWS = AC + "/Server/Database/AC1999-World/3-Core/3 TreasureTable/SQL/Death"

quality = defaultdict(list)
for f in glob.glob(ROWS + "/*.sql"):
    for m in re.finditer(r"VALUES \((\d+), (\d+), ([\d.]+)", open(f).read()):
        quality[int(m.group(2))].append(float(m.group(3)) * 0.25)


def favored(lo, hi, favor, strength, q, specific=None):
    if lo == hi:
        return {lo: 1.0}
    width = hi - lo
    if favor == "low":
        point = lo + width * q
    elif favor == "mid":
        point = lo + round(width / 2.0) + width * q
    elif favor == "high":
        point = hi - width * q
    else:
        point = specific + width * q
    point = min(max(point, lo), hi)
    n = hi - lo + 1
    w = {v: (n * 1000.0) / (1.0 + strength * strength / n) ** abs(point - v) for v in range(lo, hi + 1)}
    tot = sum(w.values())
    return {v: x / tot for v, x in w.items()}


def real(lo, hi, favor, strength, q):
    return {v / 1000.0: p for v, p in favored(round(lo * 1000), round(hi * 1000), favor, strength, q).items()}


def chance(p, q):
    threshold = p * 100.0 * (1.0 + 2.0 * q)
    return min(100, max(0, math.ceil(threshold))) / 100.0


def pool(fn, tiers=range(1, 6)):
    """fn(tier, q) -> {value: p}. Tiers equal; profiles within a tier equal."""
    out = defaultdict(float)
    for t in tiers:
        qs = quality[t]
        for q in qs:
            for v, p in fn(t, q).items():
                out[v] += p / len(qs) / len(tiers)
    return out


bands = {f: json.load(open(f"{TR}/Mutations/{f}.json")) for f in ("melee-weapons", "missile-weapons", "armor")}
tiers = {t: json.load(open(f"{TR}/Tiers/tier-{t}.json")) for t in range(1, 6)}


def bonus_dist(b, key_lo, key_hi, key_ch, q):
    hi = b.get(key_hi, 0.0)
    if hi <= 0:
        return {0.0: 1.0}
    pc = chance(b.get(key_ch, 0.0), q)
    d = defaultdict(float)
    d[0.0] += 1 - pc
    for v, p in real(1 + b.get(key_lo, 0) / 100, 1 + hi / 100, "mid", 2.0, q).items():
        pct = round((round(v * 1000) / 1000 - 1) * 100, 1)
        d[pct if pct >= 0.5 else 0.0] += pc * p
    return d


res = {"rule": __doc__, "profiles_per_tier": {t: len(v) for t, v in sorted(quality.items())}}
melee, defense, attack, speed = {}, {}, {}, {}
for cat, bl in bands["melee-weapons"].items():
    melee[cat] = discrete(pool(lambda t, q: favored(bl[t - 1]["minDamageBonus"], bl[t - 1]["maxDamageBonus"], "mid", 2.0, q)))
    attack[cat] = discrete(pool(lambda t, q: bonus_dist(bl[t - 1], "minAttackSkillBonus", "maxAttackSkillBonus", "attackSkillBonusChance", q)))
    defense[cat] = discrete(pool(lambda t, q: bonus_dist(bl[t - 1], "minMeleeDefenseBonus", "maxMeleeDefenseBonus", "meleeDefenseBonusChance", q)))
res["melee_damage_bonus"] = melee
res["melee_attack_bonus_pct"] = attack
res["melee_defense_bonus_pct"] = defense


def speed_dist(b, q):
    if not (b.get("fastSpeedMod", 0) > 0 and b.get("slowSpeedMod", 0) > 0):
        return {0.0: 1.0}
    return {round((1 - v) * 100, 1): p for v, p in real(b["fastSpeedMod"], b["slowSpeedMod"], "high", 2.0, q).items()}


res["speed_pct_faster"] = discrete(pool(lambda t, q: speed_dist(bands["melee-weapons"]["swords"][t - 1], q)))
mb = bands["missile-weapons"]
res["bow_damage_mod_bonus_pct"] = discrete(pool(lambda t, q: {round(v * 100, 1): p for v, p in real(0.0, mb["bows"][t - 1]["maxDamageModBonus"], "mid", 2.0, q).items()} if mb["bows"][t - 1]["maxDamageModBonus"] > 0 else {0.0: 1.0}))
res["thrown_damage_bonus"] = discrete(pool(lambda t, q: favored(0, mb["thrown"][t - 1]["maxDamageBonus"], "mid", 2.0, q)))
res["missile_defense_bonus_pct"] = discrete(pool(lambda t, q: bonus_dist(mb["bows"][t - 1], "minMeleeDefenseBonus", "maxMeleeDefenseBonus", "meleeDefenseBonusChance", q)))
ab = bands["armor"]["armor"]
res["armor_level_pct_above_base"] = discrete(pool(lambda t, q: {round((v - 1) * 100, 1): p for v, p in real(ab[t - 1]["minArmorMult"], ab[t - 1]["maxArmorMult"], "mid", 1.4, q).items()}))
res["shield_level_pct_above_base"] = discrete(pool(lambda t, q: {round((v - 1) * 100, 1): p for v, p in real(ab[t - 1]["minShieldArmorMult"], ab[t - 1]["maxShieldArmorMult"], "mid", 1.4, q).items()}))
res["armor_burden_pct_lighter"] = discrete(pool(lambda t, q: {round((1 - v) * 100, 1): p for v, p in real(ab[t - 1]["minBurdenMod"], ab[t - 1]["maxBurdenMod"], "mid", 1.4, -q).items()}))


def spell_dist(t, q):
    c = tiers[t]
    d = favored(c["minSpellLevel"] - 1, c["maxSpellLevel"] - 1, "spec", c["preferredSpellLevelStrength"], q, specific=c["preferredSpellLevel"] - 1)
    return {v + 1: p for v, p in d.items()}


sw = defaultdict(float)
tw = {t: tiers[t]["chanceOfSpells"] for t in range(1, 6)}
for t in range(1, 6):
    for q in quality[t]:
        for v, p in spell_dist(t, q).items():
            sw[v] += p / len(quality[t]) * tw[t] / sum(tw.values())
res["spell_level"] = discrete(sw)  # tiers weighted by how often they roll a spell
json.dump(res, open(os.path.join(HERE, "data", "grade-map-launch.json"), "w"), indent=1, default=str)
print("wrote launch-grade-map.json", res["profiles_per_tier"])
