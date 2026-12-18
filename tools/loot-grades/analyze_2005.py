"""Grade map for the February 2005 (Infiltration) world, graded on the value alone, by rarity.

Empyrean's 2005 world (LootRules::Infiltration) rolls melee damage, attack and defense, missile damage, caster
elemental damage and armor level with the Infiltration scripts (entity/mutations/scripts/*/Infiltration). Damage,
attack, defense and armor level are added to the item's own values, so those are graded on what was added.
Mana conversion, caster and missile weapon defense, speed, burden, workmanship and element protection use the End of
Retail rules. The scripts have six tiers (a higher tier rolls as tier 6), so tiers 1-6 count equally.
Same grading rule as analyze_abs.py.
"""
import io
import json
import os
import random
import sys
from collections import defaultdict
from contextlib import redirect_stdout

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

with redirect_stdout(io.StringIO()):
    from analyze_abs import discrete, cont, pooled_table, QC, QCPT, ARP, ARQ, WORK  # noqa: E402

E = os.path.join(AC_ROOT, "dereth/empyrean/crates/world/src/entity/mutations/scripts")
T6 = range(1, 7)
R = random.Random(11)
N = 150000


def pooled(rel, prop, higher=True, only=T6, need=None, zero=False):
    """Pool a script property over tiers; `need` restricts to tiers where that property rolls."""
    pool = defaultdict(float)
    used = []
    for t in only:
        d = mutsim.run(os.path.join(E, rel), t)
        if need and not any(dict(k).get(need) is not None for k in d):
            continue
        m = defaultdict(float)
        for k, p in d.items():
            v = dict(k).get(prop)
            if v is None and zero:
                v = 0.0
            if v is not None:
                m[round(v, 4) if isinstance(v, float) else v] += p
        tot = sum(m.values())
        if tot <= 0:
            continue
        used.append(t)
        for v, p in m.items():
            pool[v] += p / tot
    out = discrete(pool, higher)
    out["tiers"] = [used[0], used[-1]]
    return out


D = "MeleeWeapons/Damage_WieldDifficulty_DamageVariance/Infiltration/"
O = "MeleeWeapons/WeaponOffense_WeaponDefense/Infiltration/"
res = {"rule": __doc__}
kinds = sorted(f[:-4] for f in os.listdir(os.path.join(E, D)) if f.endswith(".txt"))
res["melee_damage_above_base"] = {k: pooled(D + k + ".txt", "Damage", zero=True) for k in kinds}
res["melee_variance_when_rolled"] = {k: pooled(D + k + ".txt", "DamageVariance", higher=False) for k in kinds}
ok = sorted(f[:-len("_offense_defense.txt")] for f in os.listdir(os.path.join(E, O)))
res["melee_attack_above_base"] = {k: pooled(O + k + "_offense_defense.txt", "WeaponOffense", zero=True) for k in ok}
res["melee_defense_above_base"] = {k: pooled(O + k + "_offense_defense.txt", "WeaponDefense", zero=True) for k in ok}
res["melee_missile_magic_defense"] = pooled(O + "sword_offense_defense.txt", "WeaponMissileDefense")
M = "MissileWeapons/Infiltration/"
mfiles = sorted(f[:-4] for f in os.listdir(os.path.join(E, M)))
res["missile_damage_mod"] = {k: pooled(M + k + ".txt", "DamageMod", need="ElementalDamageBonus" if k.endswith("_elemental") and "non" not in k else None) for k in mfiles}
res["missile_elemental_bonus"] = {k: pooled(M + k + ".txt", "ElementalDamageBonus") for k in mfiles if k.endswith("_elemental") and "non" not in k}
res["missile_defense"] = pooled("MissileWeapons/weapon_defense.txt", "WeaponDefense")
res["caster_mana_conversion"] = pooled("Casters/caster.txt", "ManaConversionMod")
res["caster_elemental"] = pooled("Casters/Infiltration/caster_elemental.txt", "ElementalDamageMod")
res["caster_defense"] = pooled("Casters/weapon_defense.txt", "WeaponDefense")
res["armor_level_above_base"] = pooled("ArmorLevel/Infiltration/armor_level.txt", "ArmorLevel", zero=True)
res["shield_level_above_base"] = pooled("ArmorLevel/Infiltration/shield_level.txt", "ArmorLevel", zero=True)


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


sp, bw, ba, xs = [], [], [], []
for t in T6:
    for _ in range(N // 6):
        q = qroll(t)
        sp.append(0.0 if q == 0 else 100 * (q * 0.025 + R.uniform(-0.025, 0.025)))
        bw.append(100 * qroll(t, True) * 0.5)
        ba.append(100 * qroll(t, True) * 0.75)
        if t < 2 or R.random() >= ARP[t - 1]:
            xs.append(0.0)
            continue
        u, acc = R.random(), 0
        for qq, c in ARQ[min(t, 6)]:
            acc += c
            if u < acc:
                break
        xs.append(qq * 0.15 + R.uniform(-0.05, 0.15))
res["speed_pct_faster"] = cont(sp, nd=1)
res["burden_pct_lighter_weapon"] = cont(bw, nd=1)
res["burden_pct_lighter_armor"] = cont(ba, nd=1)
res["armor_vs_element_bonus"] = cont(xs)
res["armor_vs_element_bonus"]["chance_any"] = round(sum(1 for x in xs if x > 0) / len(xs), 4)
res["workmanship"] = pooled_table([WORK[t] for t in T6])
SPELL = {1: [(1, .40), (2, .58), (3, .02)], 2: [(3, .58), (4, .38), (5, .04)], 3: [(4, .65), (5, .30), (6, .05)],
         4: [(4, .10), (5, .80), (6, .10)], 5: [(5, .75), (6, .25)], 6: [(5, .20), (6, .80)]}
res["spell_level"] = pooled_table(SPELL.values())
json.dump(res, open(os.path.join(HERE, "data", "grade-map-2005.json"), "w"), indent=1, default=str)
print("wrote grade-map-2005.json")
