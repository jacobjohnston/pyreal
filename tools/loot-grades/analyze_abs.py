"""Grade map with no loot tier: each value graded against everything the End of Retail generator rolls.

Each loot tier that can roll the modifier counts equally (the world's real tier mix is unknown).
s = chance of this value or better across that pool. Plain s > 0.40, Fine <= 0.40, Superior <= 0.15,
Epic <= 0.05, Legendary <= 0.01 or the best value anywhere when that is already <= 0.05.
"""
import json
import os
import random
import sys
from collections import defaultdict

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import mutsim  # noqa: E402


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


M = os.path.join(AC_ROOT, "ACE-master/Source/ACE.Server/Entity/Mutations")
GR = ["Plain", "Fine", "Superior", "Epic", "Legendary"]
CUT = [None, 0.40, 0.15, 0.05, 0.01]
R = random.Random(7)
N = 200000


def grade(s, best):
    if s <= CUT[4] + 1e-9 or (best and s <= CUT[3] + 1e-9):
        return 4
    for g in (3, 2, 1):
        if s <= CUT[g] + 1e-9:
            return g
    return 0


def ladder(first):
    """Keep only grades a value can actually land in (drop one that starts where a higher one starts)."""
    out = {}
    for k in range(1, 5):
        v = first.get(k)
        if v is None:
            continue
        nxt = [first[j] for j in range(k + 1, 5) if first.get(j) is not None]
        if nxt and nxt[0] == v:
            continue
        out[GR[k]] = v
    return out


def discrete(dist, higher=True):
    vals = sorted((v for v in dist if v is not None), reverse=higher)
    tot = sum(dist[v] for v in vals)
    acc, g = 0.0, {}
    for i, v in enumerate(vals):
        acc += dist[v] / tot
        g[v] = grade(acc, i == 0)
    first = {}
    for v in reversed(vals):  # worst to best
        for k in range(1, g[v] + 1):
            first.setdefault(k, v)
    share = defaultdict(float)
    for v in vals:
        share[GR[g[v]]] += dist[v] / tot
    return {"range": [vals[-1], vals[0]] if higher else [vals[0], vals[-1]], **ladder(first),
            "share": {k: round(x, 4) for k, x in share.items()}}


def cont(xs, higher=True, nd=2):
    xs = sorted(xs, reverse=higher)
    n = len(xs)
    first = {k: round(xs[max(0, int(CUT[k] * n) - 1)], nd) for k in range(1, 5)}
    lo, hi = round(min(xs), nd), round(max(xs), nd)
    first = {k: v for k, v in first.items() if v != (lo if higher else hi)}  # the floor itself stays Plain
    return {"range": [lo, hi], **ladder(first)}


def pooled(rel, prop, higher=True, only=range(1, 9)):
    pool, tiers = defaultdict(float), []
    for t in only:
        m = mutsim.marginal(mutsim.run(os.path.join(M, rel), t), prop)
        m = {k: v for k, v in m.items() if k is not None}
        tot = sum(m.values())
        if tot <= 0:
            continue
        tiers.append(t)
        for k, v in m.items():
            pool[k] += v / tot
    out = discrete(pool, higher)
    out["tiers"] = [tiers[0], tiers[-1]]
    return out


def pooled_table(tbls, higher=True):
    pool = defaultdict(float)
    for tbl in tbls:
        for k, v in tbl:
            pool[k] += v
    return discrete(pool, higher)


res = {"rule": __doc__}
D = "MeleeWeapons/Damage_WieldDifficulty_DamageVariance/"
res["melee_damage"] = {f[:-4]: pooled(D + f, "Damage") for f in sorted(os.listdir(os.path.join(M, D))) if f.endswith(".txt")}
res["melee_variance"] = {f[:-4]: pooled(D + f, "DamageVariance", higher=False) for f in sorted(os.listdir(os.path.join(M, D))) if f.endswith(".txt")}
O = "MeleeWeapons/WeaponOffense_WeaponDefense/"
res["melee_offense"] = {f[:-4].replace("_offense_defense", ""): pooled(O + f, "WeaponOffense") for f in sorted(os.listdir(os.path.join(M, O)))}
res["melee_defense"] = {f[:-4].replace("_offense_defense", ""): pooled(O + f, "WeaponDefense") for f in sorted(os.listdir(os.path.join(M, O)))}
res["missile_damage_mod"] = {f[:-4]: pooled("MissileWeapons/" + f, "DamageMod", only=range(5, 9) if "_elemental" in f and "non" not in f else range(1, 9)) for f in sorted(os.listdir(os.path.join(M, "MissileWeapons"))) if f.endswith(".txt") and f != "weapon_defense.txt"}
res["missile_elemental_bonus"] = {f[:-4]: pooled("MissileWeapons/" + f, "ElementalDamageBonus") for f in sorted(os.listdir(os.path.join(M, "MissileWeapons"))) if f.endswith("_elemental.txt") and "non" not in f}
res["missile_defense"] = pooled("MissileWeapons/weapon_defense.txt", "WeaponDefense")
res["caster_mana_conversion"] = pooled("Casters/caster.txt", "ManaConversionMod")
res["caster_elemental"] = pooled("Casters/caster_elemental.txt", "ElementalDamageMod")
res["caster_defense"] = pooled("Casters/weapon_defense.txt", "WeaponDefense")
res["armor_level"] = {f[:-4]: pooled("ArmorLevel/" + f, "ArmorLevel") for f in ("armor_level_non_extremity.txt", "armor_level_extremity.txt", "shield_level.txt")}

T16 = [(1.005, .1), (1.010, .2), (1.015, .4), (1.020, .2), (1.025, .1)]
T78 = [(1.005, .05), (1.010, .1), (1.015, .15), (1.020, .2), (1.025, .2), (1.030, .15), (1.035, .1), (1.040, .05)]
res["missile_magic_defense"] = pooled_table([T16] * 6 + [T78] * 2)

QCPT = [0.5, 0.6, 0.7, 0.8, 0.9, 1.0, 1.0, 1.0]
QC = {1: [1.0] + [0] * 11, 2: [0.75, 1.0] + [0] * 10, 3: [0.2, 0.5, 0.8, 1.0] + [0] * 8,
      4: [0, 0.1, 0.3, 0.7, 0.9, 1.0] + [0] * 6, 5: [0, 0, 0.1, 0.3, 0.7, 0.9, 1.0] + [0] * 5,
      6: [0, 0, 0, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0] + [0] * 3, 7: [0, 0, 0, 0, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0, 0, 0],
      8: [0, 0, 0, 0, 0, 0, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0]}


def qroll(t, interval=False):
    if R.random() >= QCPT[t - 1]:
        return 0
    ch, u = QC[t], R.random()
    for i, c in enumerate(ch):
        if u < c:
            if not interval:
                return i + 1
            prev = ch[i - 1] if i > 0 else 0
            return (1 / len(ch)) * ((u - prev) / (c - prev) + i)
    return 0


sp, bw, ba = [], [], []
for t in range(1, 9):
    for _ in range(N // 8):
        q = qroll(t)
        sp.append(0.0 if q == 0 else 100 * (q * 0.025 + R.uniform(-0.025, 0.025)))
        bw.append(100 * qroll(t, True) * 0.5)
        ba.append(100 * qroll(t, True) * 0.75)
res["speed_pct_faster"] = cont(sp, nd=1)
res["burden_pct_lighter_weapon"] = cont(bw, nd=1)
res["burden_pct_lighter_armor"] = cont(ba, nd=1)

ARP = [0, .01, .05, .08, .25, .40, .40, .40]
ARQ = {2: [(1, 1)], 3: [(1, .5), (2, .5)], 4: [(1, .25), (2, .5), (3, .25)], 5: [(2, .25), (3, .5), (4, .25)],
       6: [(2, .25), (3, .35), (4, .3), (5, .1)]}
xs = []
for t in range(1, 9):
    for _ in range(N // 8):
        if t < 2 or R.random() >= ARP[t - 1]:
            xs.append(0.0)
            continue
        u, acc = R.random(), 0
        for q, c in ARQ[min(t, 6)]:
            acc += c
            if u < acc:
                break
        xs.append(q * 0.15 + R.uniform(-0.05, 0.15))
res["armor_vs_element_bonus"] = cont(xs)
res["armor_vs_element_bonus"]["chance_any"] = round(sum(1 for x in xs if x > 0) / len(xs), 4)

WORK = {1: [(1, .05), (2, .15), (3, .3), (4, .3), (5, .2)], 2: [(2, .05), (3, .15), (4, .3), (5, .3), (6, .2)],
        3: [(3, .05), (4, .15), (5, .3), (6, .3), (7, .2)], 4: [(3, .01), (4, .05), (5, .15), (6, .3), (7, .29), (8, .2)],
        5: [(3, .01), (4, .03), (5, .05), (6, .25), (7, .46), (8, .15), (9, .05)],
        6: [(4, .01), (5, .04), (6, .25), (7, .25), (8, .25), (9, .15), (10, .05)]}
res["workmanship"] = pooled_table([WORK[min(t, 6)] for t in range(1, 9)])
SPELL = {1: [(1, .25), (2, .5), (3, .25)], 2: [(3, .25), (4, .5), (5, .25)], 3: [(4, .25), (5, .5), (6, .25)],
         4: [(5, .75), (6, .25)], 5: [(5, .3), (6, .5), (7, .2)], 6: [(6, .6), (7, .4)],
         7: [(6, .25), (7, .5), (8, .25)], 8: [(6, .15), (7, .5), (8, .35)]}
res["spell_level"] = pooled_table(SPELL.values())
CLEVEL = {1: [(1, 1)], 2: [(1, 1)], 3: [(1, .97), (2, .03)], 4: [(1, .9), (2, .1)], 5: [(1, .85), (2, .15)],
          6: [(1, .8), (2, .2)], 7: [(1, .15), (2, .6), (3, .25)], 8: [(1, .02), (2, .46), (3, .42), (4, .1)]}
res["cantrip_level"] = pooled_table(CLEVEL.values())
CLOAK = {1: [(1, 1)], 2: [(1, .99), (2, .01)], 3: [(1, .44), (2, .55), (3, .01)], 4: [(1, .44), (2, .55), (3, .01)],
         5: [(1, .04), (2, .4), (3, .55), (4, .01)], 6: [(1, .04), (2, .3), (3, .65), (4, .01)],
         7: [(2, .45), (3, .5), (4, .04), (5, .01)], 8: [(2, .45), (3, .5), (4, .04), (5, .01)]}
res["cloak_max_level"] = pooled_table(CLOAK.values())
AETH = [[(1, .6), (2, .4)], [(1, .55), (2, .345), (3, .1), (4, .005)],
        [(1, .55), (2, .34475), (3, .1), (4, .005), (5, .00025)], [(1, .02), (2, .55), (3, .4195), (4, .01), (5, .0005)]]
res["aetheria_max_level"] = pooled_table(AETH)
res["gear_rating_armor"] = pooled_table([[(0, 1)]] * 7 + [[(0, .75), (1, .25 * .95), (2, .25 * .05)]])
res["gear_rating_clothing_jewelry"] = pooled_table([[(0, 1)]] * 7 + [[(0, .75), (1, .25 * .7), (2, .25 * .25), (3, .25 * .05)]])
res["spellcraft_band_position"] = cont([R.uniform(0.9, 1.1) for _ in range(N)], nd=3)
res["max_mana_multiplier"] = cont([R.uniform(6, 15) for _ in range(N)], nd=1)

json.dump(res, open(os.path.join(HERE, "data", "grade-map-eor.json"), "w"), indent=1, default=str)
print("wrote grade-map.json")
