# Writes the recorded night the report tests read: one character's Keep Hunting run with a death,
# stuck spells, loot, two vendor trips and a stop at its 8 hour limit, its crash record, and a shop
# on another character the same night.
import sys, datetime
out = sys.argv[1]
OFF = -8 * 3600
tz = datetime.timezone(datetime.timedelta(seconds=OFF))
def t(h, m, s=0, ms=0, day=30):
    return datetime.datetime(2026, 11, day, h, m, s, ms * 1000, tzinfo=tz)
def fmt(d):
    return d.strftime('%Y-%m-%d %H:%M:%S.') + f'{d.microsecond // 1000:03d} -08:00'
lines = []
def L(d, kind, text):
    lines.append((d, kind, text))
start = t(22, 20)
L(t(22, 12), 'note', 'Auto-Buff was turned on.')
L(t(22, 12, 1), 'decision', 'Chose Auto-Buff (buffs): Strength Self is not on.')
L(start, 'note', 'Auto-Combat was turned on.')
L(start, 'note', 'Keep Hunting While I Am Away was turned on.')
L(t(22, 20, 0, 100), 'note', 'Keep Hunting While I Am Away: Hunting around 42.3N 33.5E.')
L(t(22, 20, 1), 'decision', 'Chose Auto-Combat (combat): Sclavus Bandit is 8 metres off, priority 1.')
hours = [5_600_000, 7_200_000, 6_900_000, 8_100_000, 3_600_000, 7_900_000, 7_500_000, 1_410_000]
kills_h = [150, 190, 180, 200, 90, 200, 190, 84]
xp = 0; kills = 0
end = start + datetime.timedelta(hours=7, minutes=52)
for h in range(8):
    slots = 6
    for k in range(slots):
        mins = h * 60 + (k + 1) * 10
        at = start + datetime.timedelta(minutes=mins)
        if at > end:
            at = end
        share = hours[h] // slots + (hours[h] % slots if k == slots - 1 else 0)
        kshare = kills_h[h] // slots + (kills_h[h] % slots if k == slots - 1 else 0)
        xp += share; kills += kshare
        if at == end:
            L(at, 'note', f'Keep Hunting While I Am Away: So far: {kills} kills, {xp} experience, 0 luminance.')
            break
        L(at, 'note', f'Keep Hunting While I Am Away: So far: {kills} kills, {xp} experience, 0 luminance.')
    else:
        continue
    break
assert xp == sum(hours), xp
assert kills == sum(kills_h)
# Loot: 27 items over the night.
for i, (hh, mm) in enumerate([(22, 41), (23, 5), (23, 50), (0, 30), (1, 15), (1, 59), (3, 40), (4, 25), (5, 10)]):
    day = 30 if hh >= 12 else 1
    L(t(hh, mm, 7, day=day if day == 30 else 30) if day == 30 else datetime.datetime(2026, 12, 1, hh, mm, 7, tzinfo=tz), 'note', f'Auto-Loot: Took {3} items from the Corpse of Sclavus Bandit.')
# Two vendor trips, 140 items for 212,400 pyreals.
d1 = datetime.datetime(2026, 12, 1, 0, 52, 30, tzinfo=tz)
d2 = datetime.datetime(2026, 12, 1, 4, 3, 10, tzinfo=tz)
L(d1, 'note', 'Auto-Sell: Sold 70 items to Thorsten the Blacksmith for 104200 pyreals.')
L(d2, 'note', 'Auto-Sell: Sold 70 items to Thorsten the Blacksmith for 108200 pyreals.')
L(d2 + datetime.timedelta(seconds=1), 'note', 'Auto-Sell: Thorsten the Blacksmith would not buy the Pyreal Mote.')
# Four stuck spells, three minutes in all.
for d, span, doing in [
    (datetime.datetime(2026, 11, 30, 23, 31, 0, tzinfo=tz), 'a minute', 'trying again'),
    (datetime.datetime(2026, 11, 30, 23, 32, 0, tzinfo=tz), 'a minute', 'backing up, turning and jumping to get unstuck'),
    (datetime.datetime(2026, 12, 1, 3, 12, 45, tzinfo=tz), '45 seconds', 'trying again'),
    (datetime.datetime(2026, 12, 1, 5, 2, 15, tzinfo=tz), '15 seconds', 'trying again'),
]:
    L(d, 'decision', f'Auto-Combat made no progress for {span}, so the watchdog is {doing}.')
# The death at 2:31 AM.
dd = datetime.datetime(2026, 12, 1, 2, 31, 4, tzinfo=tz)
sec = datetime.timedelta(seconds=1)
L(dd, 'note', 'Death recovery: Died around 42.3N 33.5E to a Sclavus Bandit.')
L(dd + sec, 'decision', 'Chose Death recovery (safety): The character died. Waiting to come back to life.')
L(dd + 9 * sec, 'note', 'Death recovery: Came back to life with 5 percent vitae.')
L(dd + 40 * sec, 'note', 'Death recovery: All 6 buffs are back on.')
L(dd + 41 * sec, 'decision', 'Death recovery: going back to where the character died.')
L(dd + 260 * sec, 'note', 'Death recovery: Went back by 1 recall and 2 portals, walking 140 metres, to where the character died.')
L(dd + 290 * sec, 'note', 'Corpse recovery: Took 12 items back from the corpse.')
L(dd + 330 * sec, 'note', 'Death recovery: Back where the hunt began 5 minutes after the death.')
L(datetime.datetime(2026, 12, 1, 5, 40, tzinfo=tz), 'note', 'Keep Hunting While I Am Away: Components used so far: Lead Scarabs 40, Prismatic Tapers 120.')
L(end - sec, 'decision', 'Auto-Combat: attacking Sclavus Bandit high at 85 percent.')
L(end, 'stop', 'Automation stopped because it reached your limit of 8 hours.')
# The last tally is written as the run ends, after the stop's line.
last = [l for l in lines if l[2].startswith('Keep Hunting While I Am Away: So far:') and l[0] == end]
lines = [l for l in lines if l not in last] + [(end, 'note', last[0][2])]
L(end + datetime.timedelta(minutes=5), 'stop', 'Logged out after the stop, as set.')
lines.sort(key=lambda l: l[0])
with open(f'{out}/automation/Ethangar.log', 'w') as f:
    # An earlier, short run the report passes over.
    f.write(f'{fmt(t(19, 0, day=30))}\tnote\tKeep Hunting While I Am Away was turned on.\n')
    f.write(f'{fmt(t(19, 1, day=30))}\tnote\tKeep Hunting While I Am Away: So far: 3 kills, 9000 experience, 0 luminance.\n')
    f.write(f'{fmt(t(19, 2, day=30))}\tstop\tStopped by you.\n')
    for d, k, x in lines:
        f.write(f'{fmt(d)}\t{k}\t{x}\n')
with open(f'{out}/automation/Ethangar.last-stop.txt', 'w') as f:
    f.write(f'{fmt(end)}\tstop\tAutomation stopped because it reached your limit of 8 hours.\n')
    for d, k, x in lines:
        if k == 'decision' and d <= end:
            f.write(f'{fmt(d)}\t{k}\t{x}\n')
with open(f'{out}/automation/Mira.log', 'w') as f:
    shop = [
        (t(21, 0), 'note', 'Shop was turned on.'),
        (t(21, 30), 'note', 'Shop: Sold 3 items to Kaelis for 2000 pyreals.'),
    ]
    sales = [(23, 10, 4, 5200), (0, 5, 2, 3000), (1, 40, 5, 7400), (2, 55, 3, 4100), (4, 20, 6, 8800), (5, 30, 3, 6100)]
    for hh, mm, n, p in sales:
        d = datetime.datetime(2026, 11, 30 if hh >= 12 else 1, hh, mm, tzinfo=tz) if hh >= 12 else datetime.datetime(2026, 12, 1, hh, mm, tzinfo=tz)
        shop.append((d, 'note', f'Shop: Sold {n} items to Borin for {p} pyreals.'))
    for hh, mm in [(23, 9), (1, 39), (4, 18)]:
        d = datetime.datetime(2026, 11, 30, hh, mm, tzinfo=tz) if hh >= 12 else datetime.datetime(2026, 12, 1, hh, mm, tzinfo=tz)
        shop.append((d, 'note', 'Shop: A trade with Borin started over because the offer changed.'))
    shop.sort(key=lambda l: l[0])
    for d, k, x in shop:
        f.write(f'{fmt(d)}\t{k}\t{x}\n')
