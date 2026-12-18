"""Exact distributions of ACE/Empyrean loot mutation scripts per loot tier.

Parses the mutation script text format (MutationCache.BuildMutation) and enumerates outcomes
exactly: each Mutation draws one rng shared by all its outcome groups (Mutation.TryMutate), so
groups are split on their common cumulative breakpoints. Random(a, b) on an int property is
spread evenly over the integers it can truncate to.
"""
import re
import sys
from collections import defaultdict
from fractions import Fraction

KEEP = None  # set of props to keep in states (None keeps all)

INT_PROPS = {"Damage", "WieldDifficulty", "ArmorLevel", "ElementalDamageBonus", "WieldSkillType"}


def parse(path):
    muts = []
    cur = None
    group = None
    total = Fraction(0)
    for raw in open(path, encoding="utf-8-sig"):
        line = raw.split("//")[0].rstrip()
        low = line.lower()
        if "mutation #" in low:
            continue
        if "tier chances" in low:
            chances = [float(x) for x in re.findall(r"[\d.]+", line.split(":", 1)[1])]
            cur = {"chances": chances, "groups": []}
            muts.append(cur)
            group = []
            cur["groups"].append(group)
            total = Fraction(0)
            continue
        if "- chance" in low:
            if total >= 1:
                group = []
                cur["groups"].append(group)
                total = Fraction(0)
            total += Fraction(re.search(r"([\d.]+)", line).group(1)) / 100
            group.append([total, []])
            continue
        if "=" not in line or cur is None:
            continue
        m = re.match(r"\s*(\w+)\s*(\+=|-=|\*=|/=|=)\s*(.+)$", line)
        if not m:
            continue
        group[-1][1].append((m.group(1), m.group(2), m.group(3).strip()))
    return muts


def apply(state, effects):
    """state: dict prop->value. Returns list of (prob, newstate) (Random expands)."""
    outs = [(1.0, dict(state))]
    for prop, op, arg in effects:
        nxt = []
        for p, st in outs:
            rm = re.match(r"Random\(\s*(-?[\d.]+)\s*,\s*(-?[\d.]+)\s*\)", arg)
            if rm:
                a, b = float(rm.group(1)), float(rm.group(2))
                if prop in INT_PROPS:
                    vals = list(range(int(a), int(b)))
                else:
                    vals = [a + (b - a) * (i + 0.5) / 10 for i in range(10)]
                choices = [(1.0 / len(vals), v) for v in vals]
            else:
                try:
                    v = float(arg)
                except ValueError:
                    v = arg
                choices = [(1.0, v)]
            for q, v in choices:
                s = dict(st)
                old = s.get(prop, 0)
                if op == "=":
                    s[prop] = v
                elif op == "+=":
                    s[prop] = old + v
                elif op == "-=":
                    s[prop] = old - v
                elif op == "*=":
                    s[prop] = old * v
                elif op == "/=":
                    s[prop] = old / v
                if prop in INT_PROPS and isinstance(s[prop], float):
                    s[prop] = int(s[prop])
                nxt.append((p * q, s))
        outs = nxt
    return outs


def run(path, tier, start=None):
    dist = {tuple(sorted((start or {}).items())): 1.0}
    for mut in parse(path):
        ch = mut["chances"]
        t = tier
        if len(ch) >= 6 and t > len(ch):
            t = len(ch)
        if t < 1 or t > len(ch) or ch[t - 1] <= 0:
            continue
        pmut = float(ch[t - 1]) if ch[t - 1] < 1 else 1.0
        # split [0,1) at every group's breakpoints
        cuts = sorted({Fraction(0), Fraction(1)} | {c for g in mut["groups"] for c, _ in g if c < 1})
        segs = []
        for lo, hi in zip(cuts, cuts[1:]):
            effs = []
            for g in mut["groups"]:
                for c, e in g:
                    if lo < c:
                        effs += e
                        break
            segs.append((float(hi - lo), effs))
        nd = defaultdict(float)
        for key, p in dist.items():
            st = dict(key)
            if pmut < 1:
                nd[key] += p * (1 - pmut)
            for w, effs in segs:
                for q, s in apply(st, effs):
                    if KEEP is not None:
                        s = {k: v for k, v in s.items() if k in KEEP}
                    nd[tuple(sorted(s.items()))] += p * pmut * w * q
        dist = nd
    return dist


def marginal(dist, prop):
    m = defaultdict(float)
    for key, p in dist.items():
        m[dict(key).get(prop)] += p
    return dict(m)


if __name__ == "__main__":
    path, prop = sys.argv[1], sys.argv[2]
    for t in range(1, 9):
        m = marginal(run(path, t), prop)
        print(t, {k: round(float(v), 4) for k, v in sorted(m.items(), key=lambda kv: (str(type(kv[0])), kv[0]))})
