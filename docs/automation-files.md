# The automation's files

**Provenance: design** for Pyreal's own files; **wire or file format** for the other tools' files,
read from the files players published and RynthSuite's MIT-licensed source.

Pyreal's automation (the features RynthAi's windows run) keeps its settings in a folder of its own,
RynthSuite, one folder to each server. This page says what each file holds and how the engine reads
the files of other tools. Import in the RynthSuite window's Profile file menu brings in a RynthAi or
VTank settings profile ([Importing](#importing)). The code is
`core/plugin-host/src/automation/files/`.

## Where the files are

```text
C:\Games\Pyreal\RynthSuite\                the suite folder (see below)
  defaults.toml                 what a character with no file of its own starts from
  old/                          earlier test builds' files, once moved into this layout
  AutoTrade/                    AutoTrade's profiles and auto-accept list for every server
  <ServerName>/                 the server's name; its folders are all made at login
    Character/<character>.toml  one character's settings, the lists it uses, what it keeps
    Character/<character> damage.txt  what its attack spells did to each monster, for the kill shot
    Character/<character>/TradeShopSales.log  the Trade Shop's sales, one line each, as RynthAi writes them
    Character/Profiles/         named settings profiles, shared between characters
    Character/Lists/<kind>/     lists shared between characters (monsters, heal)
    Meta/                       *.met, *.af: metas, as VTank and RynthAi write them
    Nav/                        *.nav: routes, as VTank, UtilityBelt and RynthAi write them
    Layout/                     named layouts of the HUD and the RynthAi panel
    Loot/                       *.utl: loot profiles, as VTClassic and the tools after it write them
    Buffs/<name>.toml           the buff profiles (the `buff-profiles` list)
    AutoTrade/                  AutoTrade's profiles (<Partner Name>.utl, default.utl) and
                                autoAcceptList.json; <character>/ inside it holds one
                                character's own
    AutoVendor/                 AutoVendor's *.utl profiles (see "AutoVendor's profiles" below)
    <folder>/Deleted/           what a file menu's Move to Deleted moved, beside each kind
    damage-seed.toml, weakness-*.tsv   the server's creature damage rows
<settings>/
  automation/<character>.log    the automation log
  plugin-data/dereth.plugins/import/   the import folder `files.import` uses
```

**Where the suite folder is.** The first of these that can be made: the folder the environment
variable `PYREAL_RYNTHSUITE_DIR` names; `RynthSuite` beside the settings folder (the settings folder
`C:\Games\Pyreal\dev-settings` has `C:\Games\Pyreal\RynthSuite`); `RynthSuite` inside the
settings folder. The server's folders are made when a character logs in. `<ServerName>` is the
world's name as the server gave it.

**From the earlier `automation/` folder.** Builds before this kept the same files in the settings
folder's `automation/` (`<world>/<character>.toml`, `routes/`, `loot/`, `metas/`, `lists/<kind>/`,
`profiles/`, `layouts/`, `defaults.toml`). At login, once for each thing, they are **copied** into
the suite: the old folder is never changed, a file already in the suite is never written over, and
a kind that already has files in the server's folder is left alone. `.migrated` in the suite folder
(what the servers share: `defaults.toml`) and in a server's folder (that server's routes, loot
profiles, metas, profiles, layouts and lists, and each character's settings file) says what was
copied, so a file you delete later is not brought back. The automation
log says what was copied.

A world's or character's name becomes a file name with letters, digits, spaces, `-`, `_` and `'`
kept and anything else, path separators and dots among them, made `_`, at most 64 characters.

**AutoVendor's profiles.** At a vendor, AutoVendor reads `<Vendor Name>.utl`, else `default.utl`,
from these folders of the suite, in this order: `<ServerName>/AutoVendor/<character>/`,
`<ServerName>/AutoVendor/`, `AutoVendor/<ServerName>/`, `AutoVendor/`. The vendor's own file in any
of them comes before a `default.utl`. The last two are laid out as RynthAi's `AutoVendor` folder, so
that folder can be copied into the suite whole. Its settings are the character's `[auto_vendor]`,
which a RynthAi profile's Import sets.

## Every TOML file starts with `format = 1`

The first line of every TOML file Pyreal writes is `format = 1`. A file of format 1 or older reads.
A file of a newer format is refused with a line in the log saying which file and that a newer Pyreal
wrote it; the defaults are used in its place and **the file is never written over**, so a newer
Pyreal's settings survive an older one. A file with no format line, or one that does not read as
TOML and has no backup copy, is refused the same way. Each file holds at most 1 MB.

Each save keeps the file it writes over as `<file>.bak`, and the first save of a day keeps
`<file>.yyyy-MM-dd.bak`, the last seven days of them, as RynthAi does. A file cut off, emptied or
no longer TOML goes back to its `.bak` at the next login, with a line in chat, and the damaged
one is kept as `<file>.damaged`.

The files a world teaches or RynthAi shares, which are not TOML (`weakness-learned.tsv`,
`loot_per_day.json` and the Timed Commands lists), start afresh when they do not read. A copy of the
file that did not read is kept first, as `<name>.damaged` beside it.

## A character's file

`<ServerName>/Character/<character>.toml` has a table per feature, named after the file the feature's
settings were kept in before this layout (`auto-combat.toml` is `[auto_combat]`), with the same keys.
The keys that are lists live in the shared lists the `[lists]` table names.

```toml
format = 1

[lists]                      # which shared lists this character uses; "default" when unnamed
monsters = "Swamp"
buff-profiles = "default"

[auto_combat]                # range, height, power, weapon, weapons, caster, selected_first,
range = 30.0                 # level_skills, give_up_seconds,
                             # [auto_combat.kite] (metres 20, tag_first true: how far a
                             # pull-away drags a monster, and whether it is hit first) and
                             # [auto_combat.summons] (summon false, range 5 metres, monsters 1,
                             # refill true, element "fire" and the like or none for the
                             # monster's weakness, essences: names; none is every combat
                             # essence carried); a monster rule's kite ("pull", "off"; unsaid
                             # follows the rule for anything else, whose unsaid is off),
                             # pet_damage (an element), expression (VTank's monster expression:
                             # the rule is used only while it holds, before any name rule;
                             # with no name it is matched by it alone), custom_debuffs (spell
                             # names; a base name casts the best of it known) and
                             # off_hand_item (a shield or off-hand weapon by name, over
                             # off_hand);
                             # disengage (0: 3 metres past range), ring_range (5; 0 casts no
                             # ring), ring_targets (4), blast_range and wall_range (0: no limit
                             # of their own), blast_targets and wall_targets (2); a
                             # [[auto_combat.monster]] with match = "part" covers every monster
                             # whose name holds its name, and power_mode = "high",
                             # "reckless", "variable" or "reckless-variable" picks its power;
                             # power may be "auto" (80 with use_recklessness and Recklessness
                             # trained, else 100); missile_power and missile_height where shots
                             # differ; variable_power_min (50) and variable_power_max (100);
                             # dirty_fighting (off), dirty_fighting_order ("HML") and
                             # dirty_fighting_then (none: the attack height);
                             # keep_weapon_under_percent (25; 0 swaps at any health);
                             # switch_wait_ms (750: a swap after a switch from a live monster
                             # waits this long; 0 never waits);
                             # spell_delay_ms (1500: the least time between two spells in a
                             # fight, 300 at most for a new target's first) and
                             # peace_when_idle (on)

[auto_buff]                  # profile, rebuff_minutes, idle_minutes, refresh_minutes,
profile = "Fight"            # level_skills, max_level, items, cast_over_item_buffs,
                             # swap_to_caster, recast_dispelled (on: a dispelled buff goes
                             # back on in a fight), skip_unusable (on: no weapon buffs for
                             # arms the character lacks; /ra buff skipped lists them),
                             # cast_interval_ms (400, 100 to 1500), stuck_cast_break_ms
                             # (8000, 0 to 20000: how long any spell of automation's may go
                             # unanswered; 0 breaks none), use_buff_items (on:
                             # Asheron's Benediction, the Lesser one and Blackmoor's Favor),
                             # fellowship_buffs (off), [auto_buff.recharge]

[[auto_buff.item]]           # items named for item buffs: by name, or by object id for an
name = "Iron Sword"          # item a profile named that this character doesn't hold
families = ["Blood Drinker", "Defender"]

[auto_heal]                  # health_below, stamina_below, mana_below, min_chance,
                             # stamina_kit_min_chance (70), kits_in_magic (on: kits are used in
                             # the magic stance too)
                             # health_others_below, stamina_others_below, mana_others_below
                             # (Heal, Re-stam, Infuse Others; 50, 10 and 10, 0 off),
                             # heal_others (off), others_range (30 metres), infuse_own_mana_above (50),
                             # health_others_to, stamina_others_to, mana_others_to (0 off),
                             # recovery_retry_ms (1000)
[auto_loot]                  # profile (a file in Loot/) and the looter's rynth_ keys (below)
[auto_sell]                  # read no more: Auto-Sell keeps its defaults (below)
[follow]                     # leader, lead, range, reach, assist, the vitals' lines, buffs
[keep_hunting]               # Staying Safe: after_death (go_back, leave_corpse, stop),
                             # log_out_minutes (0 stays), stop_after_deaths in an hour and
                             # stop_after_hours (both 0, no limit);
                             # recall_after_death (off, spell, item), recall_spell (48),
                             # recall_item, recall_low_components, low_tapers (10),
                             # low_scarabs (2), start_on_login
[hunt]                       # Where to Hunt: route (a file in Nav/), radius (metres, 0 to
                             # 2000, 0 anywhere), range (metres, 192), roam, pick (nearest,
                             # pack or experience), on_login (Hunt On Login: Auto-Combat and
                             # Hunting an area go on at login, in a dungeon the Dungeon
                             # Patrol), centre =
                             # { cell, x, y, z } (none: where the character stands when Hunting
                             # an area goes on), arrive (how near a route's point is reached,
                             # metres, 1.5). How a route is walked (RynthAi's Steering):
                             # stop_turn 20, resume_turn 10, dead_zone 4 (degrees), sweep 2.5
                             # (times the reach), lookahead 4 (metres), turn_rate 270 (degrees
                             # a second), post_portal 4 (seconds), closest_waypoint true,
                             # boost_nav false. Doors: open_doors false, door_range 5 (yards),
                             # doors_on_path false, unlock_doors false. Dungeon patrol: coverage
                             # (patrol, loops, everything, sweep or explore), dead_ends 10
                             # (cells), look_in 10 and sight 20 (metres). patrol false: the
                             # Patrol key sets it while its patrol runs. Camp: camp_empty 20,
                             # camp_fight 25 (0: Monster Range alone) and camp_loot 6 (metres
                             # from its spot), camp_fellows true. Camp is off at every login

[fellowship]                 # manage (off) and open_on_create (on): with both, a closed
                             # fellowship that a meta creates is opened. No one is invited

[items]                      # item lists: the Items window's consumables, and those brought
                             # in from a VTank or RynthAi profile; kind is kit, health,
                             # stamina, mana, stone, charge, lockpick or general
assist = [{ name = "Handy Healing Kit", kind = "kit" }]
use = [{ name = "Lockpick", uses = 3 }]
filled = true                # the lists were filled from the pack, or changed by hand: a character
                             # with neither list and without this gets both from its pack at login

[kept.automation]            # every other switch on, the run paused, and each row's toggles
on = ["vitals", "combat", "combat_route"]
paused = false               # paused_why: the line said at the next login after a watchdog's stop

[kept.automation.toggles]    # a row's toggles pressed in, by their place on the row
vitals = [0, 2]              # Auto-Heal: Hold health and Hold mana

[kept.item_buffs]            # each buff Auto-Buff cast on a worn item: the item, the spell, and
casts = [[2147483661, 4407, 903600]]    # the character's played seconds it lasts until
```

An older file's `[buff_others]`, `[shop]`, `[kept.buff_others]` and `[kept.shop]` tables, its
`deaths`, `within_minutes` and `hours` in `[keep_hunting]`, `revisit_minutes` in `[hunt]` and
every key of `[auto_sell]` are passed over, and the file loads as before. An area's spots are visited again after 10 minutes, and
Auto-Sell sells junk and the loot profile's Sell items when 2 slots are left, at the nearest
vendor.

Each feature reads its table as it read its own file, so every key each feature's notes and its
parser name (`buff_settings`, `heal_settings`, `combat_settings` and the rest in
`core/plugin-host/src/automation.rs` and `automation/`) is valid here. Keep Hunting While I Am
Away, Hunting a route and Hunting an area keep their switches in `[kept.automation]`. Route
Recording writes `Nav/Recorded 1.nav` (the next free number), as VTank writes a route: a point
every 8 metres walked, circular when it ends near where it began, walked once otherwise.

Hunting a route walks it as RynthAi does. It runs on through the points, turning as it goes,
and aims toward the next point as it nears a corner. A point gone by within `sweep` times the reach
counts as reached. It stands to turn when off by more than `stop_turn`, and lines up exactly on a
jump's point. Back from a fight or a loot well away from the route, it goes on from the nearest
point (a route walked once skips no step). A portal point that names a portal uses that portal
only. A route whose points are all somewhere else (another dungeon, or far off) stops and says so.

A dungeon patrol leaves out dead ends. A room counts as one when it and all that lies beyond it,
away from the dungeon's loops (or its longest way, where it has none), is `dead_ends` dungeon cells
or fewer and holds no room `look_in` across. `loops` leaves out every dead end, `everything` and
`explore` none, and `sweep` walks the same rooms as `patrol` only close enough to see each within
`sight`.

With `open_doors` on, a walk uses a shut door it comes within `door_range` of (with
`doors_on_path`, only one on its way). A door that stays shut is left alone for half a minute and
the walk goes on. With it off, a door is opened once a walk is stopped at it.

The Navigation window (`navigation`, RynthAi's Navigation tab) edits one route file in `Nav/` at
a time. Opening or saving one makes it the route Where to Hunt follows (`[hunt] route`), so the
next login opens it again; its edits reach Hunting a route at once and the file when it is saved.
It writes the file as VTank does, every waypoint's fields as they were read: a portal's exit and
whether it is tied, an older portal's object id and a person's object class are kept though the
window does not edit them. Rename writes the new file and removes the old one; Delete removes the
file and leaves its steps open, unsaved. Its recorder takes a point every 5 metres by default (1
to 50, typed), a portal step with a wait of 1.5 seconds for each portal gone through, and nothing
while a jump added to it is in the air. The breadcrumb trail and the route made from a dungeon's
rooms are kept in memory only, until saved as a route.

`[auto_buff]` takes three lists besides its profiles: `extra`, families cast besides the profile's
(once each); `skip`, families never cast; and `[[item]]` rows, each naming a worn item by `name` or
`id` with the item buffs it takes (`families`), or `never = true` for none. An item not named takes
every item buff the profile has. A family this world's spells don't have is said in the row's
missing line and skipped.

`[auto_heal]`'s `[[item]]` rows, and `[items].assist` rows of kind `kit`, `health`, `stamina` and
`mana`, name the kits, potions and food to use first: for a vital, where the pack holds any of the
named ones, only those are used for it; where it holds none, any that fits serves.

The Items window (RynthAi's Items panel) edits these lists in place, each change in force at once:

- Its Weapons list is `[auto_combat].weapons`, in order. A rule set to Auto picks from the weapons
  it names that are carried; a list naming none carried (only shields or items gone) leaves every
  weapon carried to pick. A list that starts with a caster makes the character a mage, who picks
  among the listed casters by the monster's weakness. The first caster listed is the one
  Auto-Combat debuffs with where `caster` names none, and the first shield listed is put on
  beside a one-handed weapon unless `off_hand` is `"none"`. A shield's No buff is an `[[auto_buff.item]]` row with
  `never = true`.
- A caster to hold for buffs and heals comes from the list first, in its order. A caster not on
  the list is held only when the list names none and `unlisted_casters` is on (the default), the
  ones with no wield requirement first.
- Its Consumable Items are `[items].assist`, and its pet essences `[auto_combat.summons].essences`.
  Rows of kind `stone` and `charge` are what Recharge Items refills worn items from; with none, it
  uses `[auto_buff.recharge].sources`. `lockpick` and `general` rows are kept and used by nothing
  yet.
- Its Mana section is `[auto_buff.recharge]`'s `on` and `below_percent`. RynthAi's mana stone
  tapping has nothing behind it in Pyreal and is shown greyed.

## What is kept between logins

`[kept.automation]` holds the switches the player turned on, by the key a world's `[bots]` table
names them by (`self_buff`, `vitals`, `loot`, `vendor_trip`, `follow`, `combat`, `combat_route`,
`combat_roam`, `combat_unattended`); `paused`, the run paused by the Pause button; and `toggles`, the
place on each row of the toggles pressed in; and `paused_why`, the line the log says when the run
comes back paused after the watchdog's stop. At the next login of the character on that world, each switch is asked again through the
world's rules, then the toggles, and the run waits paused for Start; with `start_on_login` in
`[keep_hunting]` (Start Macro On Login) it runs instead, after the player's own pause and a lost
link as well, but not after a safety stop. Hunt On Login and Patrol On Login start the run
themselves. A switch the world refuses stays off with the
refusal's line in the log, and stays in the file, so it comes back on a login the world allows it.

The file changes when the player turns a switch, presses a toggle, pauses or resumes. Turning
Auto-Combat off takes Keep Hunting While I Am Away with it, and no other switch. A pause stays,
whatever is switched meanwhile, until the player resumes. Stop All and the panic key leave every switch off
and the run not paused; the toggles stay. A stop of the watchdog's (deaths, the run's hours, the
world's session limit, a lag, a disconnect and the rest) leaves the switches as they were, the meta's
among them, and sets `paused` with `paused_why`, such as "Automation is paused
because it stopped after 3 deaths in an hour (Stop Macro After Deaths)."; the next login asks the switches again through the
world's rules and pauses with that line, whatever `start_on_login` says, unless the link was all that
ended it. Start, `/ra start` and `/vt start` turn on what such a stop
turned off, a patrol and the meta with its state among it, both before and after a new login. Until
then the window shows those features as switched on, and one the player turns off or on in between
is left out or runs at once. A dungeon hunt or exploration begun by a command is not begun again. A
timed pause is never kept. A
file without `[kept.automation]` starts with everything off, as before.

Auto-Loot's settings are `[auto_loot]` (`profile`, one of the files in `Loot/`, left out for the
Keep marks only, and the looter's keys below), keeping the table's other keys. Salvaging follows the
loot profile. Each change is in force at once, without a new login, and is refused, with nothing
written, on a world that does not allow the feature. A loot profile's salvage combining goes with
the profile.

### The looter

Auto-Loot is a port of RynthAi's looter. An older file's `looter` and the keys of Pyreal's own
looter, which is gone (`fellows`, `all_corpses`, `loot_from`, `chests`, `combine_bags`, `tidy`,
`range`, `reserve`, `learn_spells`, `boost`, `rares_only`, `own_corpse` and its waits), are passed
over. It reads `profile` and these keys, with RynthAi's defaults; distances are in yards, as
RynthAi's are:

- Corpses: `rynth_loot_from` (`my kills`, `fellowship` or `all corpses`), `rynth_loot_mode`
  (`profile` or `rares`), `rynth_only_rare_corpses`, `rynth_own_corpse`, `rynth_boost`,
  `rynth_stop_when_pack_full`, `rynth_peace_before_open`, `rynth_range_min_yards`,
  `rynth_range_max_yards`.
- Waits, in milliseconds: `rynth_open_retry_ms`, `rynth_corpse_timeout_ms`,
  `rynth_empty_corpse_ms`, `rynth_content_settle_ms`, `rynth_assess_window_ms`,
  `rynth_retry_timeout_ms`.
- Items: `rynth_read_unknown_scrolls`, `rynth_combine_salvage`, `rynth_combine_during_salvage`,
  `rynth_mana_tapping`, `rynth_mana_tap_min`, `rynth_mana_stones_keep`, `rynth_unbox_aetheria`,
  `rynth_auto_stack`, `rynth_auto_cram`, and Pyreal's own `rynth_loot_like_kept` (off: a Keep mark
  on a carried item takes items like it only with no profile) and `rynth_mark_sell_junk` (off: what
  a Sell rule picks up is not marked Junk).
- Salvage by command, both off: `rynth_salvage_carried` and `rynth_salvage_main_only`.
- Elsewhere: `rynth_ground_loot`, `rynth_loot_names` (names separated by `|`, `*` for part of a
  name), `rynth_loot_name_radius_yards`, `rynth_chest_relock_seconds`.
- With Looting off: `rynth_pickup_chests` (on: a chest you open is looted
  by the loot profile) and `rynth_pickup_leave_open` (on: and it is not shut after).

Chat has `/ra loot why`, `/ra loot mode`, `/ra lootname`, `/ra groundloot`,
`/ra itemtool chest`, `/ra aetheria`, `/ra autocram`, `/ra autostack` and `/ra scribe` (level VIII
scrolls; its two options are kept under `[scribe]`).

On its own the looter salvages only what it picked up by a Salvage rule. `/ub autosalvage` (or
`/ra autosalvage`) lists the carried items a Salvage rule takes, appraising those it needs to, and
`/ub autosalvage force` salvages them while `rynth_salvage_carried` is on. Only the player and the
client's meta runner may use the force form. By command it also keeps anything not appraised, rare,
attuned, bonded, tinkered, imbued, inscribed, without a material, or that a Keep rule may match,
besides what looted salvage keeps. `/ub opt get|set AutoSalvage.OnlyFromMainPack` is
`rynth_salvage_main_only`. `/ra salvstate` says how salvaging stands.

### Pyreal's own loot profile requirements

A `.utl` rule may use five requirement types VTank has not. Three are: 7000 a scroll of a spell the
character doesn't know, 7001 a scroll of a spell it doesn't know and can learn now, 7002 a quill, ink
or glyph an unknown level VIII spell in a trained school needs. Each has one line, `1` (the item must
be so) or `0` (it must not), written with its length like every version 1 requirement:

```text
Keep for later
                        (the custom expression line)
0;1;7000                priority, action Keep, type 7000
3                       the body's length
1
```

VTank and RynthAi use no type from 7000 up. A reader that skips an unknown type by its length, as
Pyreal's does, reads past them. VTank and RynthAi don't match them, so a profile using them is
meant for Pyreal. The level VIII recipes are the Research tab's (`core/automation/src/scribe/`);
7002 counts no carried items, so a rule wanting a cap uses Keep #.

Two more read DreamWeave's item mods, which that server sends only as text in an item's Use
string (`core/presentation/src/item_mods.rs`). Each has two lines: a pattern the mod's name must
match, then a number. 7003 asks for a mod whose roll, the percentage in its brackets, is at
least the number, and a number of 0 asks only that the mod is there. 7004 asks the same of the
first number of what the mod does, and also reads the bonuses of the same block (a jewelry
aspect's share, a cloak's armor). Both wait for the item's appraisal and match nothing on other
servers.

```text
Great Precision
                        (the custom expression line)
0;1;7003                priority, action Keep, type 7003
15                      the body's length
^Precision$
90
```

`docs/examples/loot/Level 45 Learner.utl` is an example profile for a character near level 45 that
is still learning spells: rares, scrolls to read and to keep, its spell components, consumables
and money with Keep # caps, salvage of the tinkering materials a levelling character uses, and
weapons, armor and jewelry worth selling at that level. Its rule names say what each does.
`docs/examples/loot/Level 65 Mage.utl` is one for a level 65 mage: rares, scrolls of unknown spells
read when they can be learned and kept when they can't yet, level VIII components, scarabs for
levels IV to VIII, Prismatic Tapers and cheap components, mana potions first among the
consumables, casters with 8% or more elemental damage to try, Steel, Opal and Green Garnet
salvage, and the dearer weapons, casters, armor and jewelry to sell.

### The Loot Editor

The Loot Editor window (`loot-editor`, or RynthAi's dashboard's Loot row) edits the profiles in
`Loot/` in game. Its Rules page lists a profile's rules, first to last, with each one's switch,
place, action, requirements in words and how many of the items carried it decides now. Rules are
added, inserted, copied, moved (by arrow or by a typed place) and removed there. A rule's page sets
its name, action, Keep # count and switch, and each requirement. A property, a class, a skill, a
material or a set is chosen from a list that can be typed to filter it, or typed as a number. Its
Your Items page tries the profile as edited on the items carried and in the open corpse or chest.
A rule's page shows, requirement by requirement, how the item selected fares.

The editor writes a standard `.utl` that VTank, RynthAi and VTClassic's other readers read:

- A rule or a block the editor did not change is written back line for line. A requirement it has no
  editor for (the colours, 14 to 17, and any type it does not know) is shown read only and kept as
  it is.
- A file is written in the text it was read in: UTF-8, with its byte order mark if it had one, or
  Latin-1. Before it is written, the profile must read back as one Auto-Loot can use.
- Lengths are written in characters, as VTank counts them, and read in characters or in bytes. Where
  a length fits neither (RynthAi writes salvage combining with none), the lines say where it ends. Rules
  past the count at the top of the file are read too, as RynthAi reads them.
- The file a save replaces is kept beside it as `<name>.bak`. A save over a file that changed on
  disk since it was opened asks first.
- A switched-off rule keeps VTank's switch (type 9999, `true`). A version 0 profile is written as
  version 1 once it needs a line version 0 has no room for.
- Move to Deleted moves the file into `Loot/Deleted/` (as `<name> (2).utl` and on when the name is
  taken). Nothing is deleted. A Save As over a file of the same name asks first and moves the old
  one there too.
- Use for Auto-Loot makes the profile Auto-Loot's, as `[auto_loot] profile`. Saving the profile in
  use puts it in force at once, renaming it follows it, and moving it to Deleted leaves Auto-Loot on
  the Keep marks only.

A character with no file starts from `defaults.toml` and writes its own file the first time
something of its settings changes (a monster rule edited, a profile chosen).

## Shared lists

`Character/Lists/<kind>/<name>.toml` (the buff profiles' in `Buffs/`), each `format = 1` first, hold the lists a player builds once
and uses on many characters:

| Kind | Keys | From the feature |
|---|---|---|
| `monsters` | `[[monster]]`: `name` (empty for any other monster), `priority` (-1 to 999; -1 leaves it alone), `attack`, `damage`, `weapon`, `debuffs`, `debuff_over`, `height`, `power`, `power_mode`, `second_vulnerability`, `off_hand`, `off_hand_item`, `expression`, `kite`, `pet_damage`, `custom_debuffs` | Auto-Combat |
| `buff-profiles` | `[[profiles]]` with `name` and `families`; `extra`; `skip` | Auto-Buff |
| `heal` | `methods` (an order of `kits`, `spells`, `potions`, `food`); `[[item]]` with `name`, `kind`, `spell` | Auto-Heal |

## Named profiles and layouts

The RynthAi panel's Loaded files drawer has a row for each kind of file, each with a list and a
file menu (Save, Save As, New, Rename, Move to Deleted, Open folder, Reload, and Import for a profile). The code is
`core/plugin-host/src/automation/files/named.rs`.

**Profiles.** `Character/Profiles/<name>.toml` is a whole settings profile: `format = 1`, then
every feature's table of the character's file with the lists it uses written in (`monsters`,
`buff_profiles`, `heal` and the rest, as `[lists]` names them), so the file stands on its own. It
leaves out what a character keeps for itself: `[kept]` (the switches, the pause), `[lists]`,
`[files]`, `[meta_schedule]` (the Meta Manager) and which meta is on. The character's file says the profile it has in use:

```toml
[files]
profile = "Main"
layout = "Wide"
```

That is per character and comes back at the next login. Choosing a profile in the list first saves
the one in use (a change since it was saved is not lost), or, with none in use, keeps a copy of the
settings in `Profiles/Deleted`, then puts the chosen profile's tables in
the character's file, keeping `[kept]`, `[files]`, `[meta_schedule]` and the meta that is on, and points `[lists]` at
lists named after the profile (`Character/Lists/<kind>/<profile>.toml`), so two profiles never write over each
other's lists. The engine then reads the character's file again as an import does: the features
that were on stay on, and nothing is torn down partway through an action. Save writes the settings
in force to the profile in use; Save As writes them under a new name, which is then in use; New
makes a profile of the settings as they are without monster rules or items (what RynthAi's New does),
then in use; Rename renames the file and the character's `[files]` line; Move to Deleted moves the
file and leaves the settings as they are, under no profile; Reload asks first, then reads the
profile in use again, so a change since it was saved is gone. A character with no profile in use
works as before, from its own file; profiles are only made when the player makes one.

**Layouts.** `Layout/<name>.toml` holds `format = 1`, a `[hud]` table of each moved HUD
element's placement as `[dx, dy, scale]`, and a `[panel]` table of the RynthAi panel's settings by
their names in `rynthai-panel.txt` (drawers, size, opacity, pins, where it stands). Loading one puts
both in force and writes them to the HUD's and the panel's own files; an element it doesn't name goes
back where it starts. The layout in use is the character's `[files] layout`.

**Routes, loot profiles and metas.** Save As copies the file in use under a new name (with its own
extension) and uses the copy; Rename and Move to Deleted act on the file in use and keep the
character's choice pointing at it (or at none). Save and New are greyed with why: routes are kept as
they are recorded, and Pyreal has no loot or meta editor. Reload reads the folder again.
A route that was read only in part is kept whole as `<name>.nav.bak` before an edit is written over it.

**Buff profiles** are entries of the `buff-profiles` list, not files: Save, Save As, New, Rename and
Move to Deleted are greyed with why; Open folder opens `Buffs/` and Reload reads the
character's settings again.

**The rules for every file menu.** A name is trimmed and quotes and a known extension dropped, and
then kept to letters, digits, spaces, `-`, `_` and `'`, at most 64 characters; nothing else, no path
separator or dot, ever reaches a path, so a name never leaves its folder. A file copied in by hand
keeps the name it has, and is found by it. Every write goes to a file
beside the one written and is then renamed over it, so a file is never left half written. A file of
a newer format is never written over, loaded or renamed. One that does not read is never written
over either: a profile is not saved while a list it needs is damaged, nor loaded over a damaged
character file or list. Save As over another file asks first, and
that file's old copy is kept in `Deleted/` before it is replaced. Nothing is ever deleted for good:
Move to Deleted moves the file to `Deleted/<name>.<yyyy-MM-dd_HHmmss>.<ext>` beside it (with
` (2)`, ` (3)` after the time if one of that name is there already), as RynthAi does; it is moved
back out by hand. A rename that only changes letters' case goes by a temporary name, so it works on
Windows' and macOS's folders, where case alone doesn't make another file. Open folder opens the
folder in the system's file window (Explorer, Finder, or the desktop's own through `xdg-open`).

**From RynthAi and VTank.** Import in the Profile file menu picks a RynthAi profile (`.json`) or a
VTank one (`.usd`), makes a profile named after the file and loads it as choosing one does, the
settings before it kept the same way. A name in use gets a number (`Mira 2`). The Import row is
greyed where the system has no file picker.

## Moving the earlier files

Test builds before this layout kept one file per feature directly in `automation/` (copied into the suite folder first, as above)
(`auto-buff.toml`, `auto-heal.toml`, `auto-loot.toml`, `auto-sell.toml`, `auto-combat.toml`,
`follow.toml`, `buff-others.toml`) and the loot profile beside them. At the first login after,
these are moved once: the settings files become `defaults.toml` and the default lists (any other
`*.toml` there too, as a table of its name), `.utl` files go to `Loot/` and `.nav` files to `Nav/`.
The old files are kept in `old/`. A file that does not read is moved aside with a
line in the log.

## Importing

The Profile file menu's Import is `files/profile.rs`; the readers are the files beside it.

- A RynthAi profile holds every setting, so it is laid over the character's settings as New leaves
  them, its lists in place of the old ones. A VTank profile and RynthAi's `monsters.json` hold some of
  them, so the rest stay as they are: a VTank monster rule or item takes the place of one of the same
  name, and `monsters.json` takes the place of every monster rule.
- The feature switches come in as saved. The macro is then stopped, unless it was running with all of
  them on already, and the chat says to start it when ready. A meta is never turned on. Settings that
  act by themselves later, such as Hunt On Login and Start Macro on Login, come in as saved.
- A route, loot profile or meta the file had loaded is chosen when its folder has a file of that name.
- RynthAi's ring and line thickness, waypoint labels, guide line and Show Line of Sight are kept as
  this computer's settings, where Pyreal keeps its own.
- The chat says what came in and names what did not, by reason. A file that is neither kind, is
  broken, or holds more than a profile can (1 MB) changes nothing, and the chat says so.
- Items are named in both kinds of file by number: a number the character carries becomes the item's
  name, and any other is left out by name or counted. A VTank item to keep buffed is kept by its
  number.

A file is data: an import never runs code and never gives a plugin a permission. The source file is
never changed. `files/import.rs` also has a report and an undo for the other files below; no window
calls those.

The import folder holds files of 4 MB at most, as for `files.import`. A file that does not read gives
a line saying the line where it stopped making sense; it can be picked again after 30 seconds, then
60, doubling each time it fails. Counts, line lengths and nesting are bounded in every reader.

| File | In Pyreal | Left out |
|---|---|---|
| `.usd`, a VTank settings profile (from VTank or the Tank's export) | `MyMonsters` to monster rules (VTank's -1 kept; `<DEFAULT>` is the rule for any other monster; the debuff columns by name; the damage type numbers 0 nether, 1 slash, 2 pierce, 3 bludgeon, 4 acid, 5 fire, 6 cold, 7 lightning, any other auto; the Tank's `Dereth…` columns win; Arc, else Streak, else a bolt, and Ring beside it, to `shapes`; `PetDamageType` 1 slash, 2 pierce, 3 bludgeon, 4 fire, 5 cold, 6 lightning, 7 acid, 8 nether, any other the pet's own; `SecondaryVuln` 1 to 7 of the damage types, 98 none; `WeaponToUse` and `SecondaryEquip` an item carried); `BuffedItems` to `[[auto_buff.item]]` (items by object id, named where the character holds them; spells by their families, and one the world doesn't have left out by name); `ExtraBuffSpells` and `AntiExtraBuffSpells` to `extra` and `skip`; `GemFoodItems` to Auto-Heal's items; `AssistItems` (0 kit, 1 health, 2 mana, 3 stamina, 6 charge, 8 stone) and `ItemUseSpecifiers` to `[items]`; `Settings` by VTank name (below) | Every option with nothing behind it, by name; a rule's weapon and off hand item the character isn't carrying, counted; any other table |
| `settings.json` or a profile's `.json`, RynthAi's settings | `MonsterRules` (priority 0 or less becomes -1 and the most is 999; `PreferredDamage` becomes `style`; `Default` is the rule for any other monster, and a named rule that leaves its weapon, off hand or style unsaid is fought with that rule's; each other rule covers every monster whose name holds its own, the first in the list deciding, and one with no name and no `MatchExpression` is left out. The shape boxes say whether and how it is attacked, as RynthAi picks: arc, else streak, else bolt, with blast, ring and wall beside them; a rule with none on becomes `spells = false`, so nothing is cast at it while a melee or missile weapon still swings. `WeaponId` becomes the weapon's name from `ItemRules` or the pack, the Default row's being Auto-Combat's `weapon`; the Default row's `OffhandId` and else `OffhandDefault` set `off_hand`; a rule's `AttackPower` becomes `power_mode`, its `ExVuln` `second_vulnerability`, its `OffhandId` 1 to 4 its own `off_hand` and any other `OffhandId` the item's name as `off_hand_item`, its `MatchExpression` `expression`, its `Kite` (`PullAway`, `Off`) `kite`, its `PetDamage` (`PAuto` none, `Electric` lightning) `pet_damage` and its `CustomDebuffs` (comma separated) `custom_debuffs`); `SummonPets`, `CustomPetRange`, `PetMinMonsters` and `PetAutoRefill` to `[auto_combat.summons]`, and `ConsumableRules` of type `Pet` to its `essences`; `KitePullMeters` and `KiteTagFirst` to `[auto_combat.kite]`; `DisabledBuffs` to `skip` ("Bludgeoning Bane" as "Bludgeon Bane"); `ItemRules` in order, weapons and shields alike, to Auto-Combat's `weapons` list, and a shield marked No buff to an item never buffed; `ConsumableRules` to `[items].assist` (`HealthKit`, `StaminaKit` and `ManaKit` as `kit`, `HealthPotion` as `health`, `StaminaPotion` and `Stamina` as `stamina`, `ManaPotion` as `mana`, `ManaStone` as `stone`, `Lockpick` as `lockpick`, any other as `general`); options by RynthAi name (below) | Every RynthAi-only option, by name; rules with neither a name nor an expression, weapons and off-hand items the file and the pack don't name, a rule's own ammunition, rings and walls whose range is 0 and an `ExVuln` that names no vulnerability (Nether has none), counted; an extra buff spell or a blacklisted buff family the world doesn't have, by name; Custom Buff Items, by name. The Trade Shop's ledger and buyers are never read |
| `monsters.json`, RynthAi's monster list | Monster rules, as above | As above |
| Pyreal settings (`.toml`) | Each feature's table | Keys that are a character's own (`on`, `kept`, `lists`, `friends`, `ignore`) and any naming a key, token, password, ledger, buyer, tell or chat |
| `.utl`, a loot profile | Copied to `Loot/` and named Auto-Loot's profile | Nothing; each rule naming a colour, a palette or a value computed from buffs is named, as it never matches here |
| `.nav`, a route | Copied to `Nav/` | Nothing; Hunting a route walks its points, waits at its pauses, uses its portals, casts its recalls, says its chat lines (other bots' commands are not sent), opens its vendors, talks to its NPCs, and walks to each jump point to jump there. A route walked once starts at its first point; any other starts at the nearest point to walk to |
| `ub-mob-seed.json`, RynthSuite's damage seed | Each creature's elements, best first, kept in `<world>/damage-seed.toml` with the source (`seed: RynthSuite damage data (UtilityBelt)` or `(Mag-Tools)`) and each damage type's blows and damage total (`tallies`, `hits:damage` in the weakness table's order). Auto-Combat's weakness table reads it at login and after each import or undo as a seed beside the rows the character's own blows teach ([weakness-table.md](weakness-table.md)), and a creature known only from it says "From the damage records you imported." | Creatures with fewer than two elements; a newer seed version is refused |
| `.met`, `.af` metas | Copied to `Meta/`, never turned on | Nothing until the player chooses it in RynthAi's Loaded files and turns it on |
| Mag-Tools' XML settings | Not read until players' real files are checked; its loot profiles are `.utl` | |
| Decal plugins (`.dll`) | Never: Windows programs that change the retail client's memory | |

The VTank options that set one of Pyreal's (map units are 240 metres; a value up to 1 is in map
units, a larger one in metres; a percent up to 1 is a share of 100):

| VTank | Pyreal |
|---|---|
| `AttackDistance` | `auto_combat.range`, metres |
| `DefaultMeleeAttackHeight` | `auto_combat.height`: 1 low, 2 medium, 3 high |
| `SpellDiffExcessThreshold-Hunt` | `auto_combat.spell_margin` (kept; `level_skills` picks the spell) |
| `SpellDiffExcessThreshold-Buff` | `auto_buff.skill_margin` (kept; `level_skills` picks the spell) |
| `RebuffTimeRemainingSeconds`, `IdleBuffTopoffTimeSeconds`, `IdleBuffTopoff` | `auto_buff.rebuff_minutes`, `idle_minutes` (0 while it is off, with `idle_margin_minutes` kept) |
| `RefillWornMana`, `RefillWornMana-Item-ManaPercent` | `auto_buff.recharge.on`, `below_percent` |
| `Recharge-Norm-HitP`, `-Stam`, `-Mana` | `auto_heal.health_below`, `stamina_below`, `mana_below` |
| `Recharge-NoTarg-HitP`, `-Stam`, `-Mana` | `auto_heal.health_idle_below`, `stamina_idle_below`, `mana_idle_below` |
| `MinimumHealKitSuccessChance` | `auto_heal.min_chance` |
| `LootAllCorpses`, `LootFellowCorpses`, `CorpseApproachRange-Max`, `CombineSalvage` | `auto_loot.rynth_loot_from` (`all corpses`, `fellowship` or `my kills`), `rynth_range_max_yards` (made yards), `rynth_combine_salvage` |
| `NavCloseStopRange` | `follow.range` and `hunt.arrive` |
| `StopMacroOnDeath` | `keep_hunting.after_death`: on is `stop` |
| `ApproachDistance`, `RingDistance`, `MinimumRingTargets` | `auto_combat.approach`, `ring_range` (metres), `ring_targets` |
| `TargetLock`, `IdlePeaceMode`, `UseRecklessness` | `auto_combat.target_lock`, `peace_when_idle`, `use_recklessness` |
| `TargetSelectMethod` | `auto_combat.ranking`: 1 `nearest`, 2 `least_turning`; 3 is left out |
| `DebuffEachFirst` | `auto_combat.debuff_all`: 1 off, 3 on; 2 is left out |
| `BlacklistMonsterAttemptCount`, `BlacklistMonsterTimeoutSeconds` | `auto_combat.tries`, `unreached_seconds` |
| `AutoAttackPower` | On: `auto_combat.power` and `missile_power` are `auto`. Off leaves them |
| `UseArcs` | `auto_combat.sight.missile_arcs`: any number but 0 is on |
| `SummonPets`, `PetCustomRange` | `auto_combat.summons.summon`, `range` (metres) |
| `CastDispelSelf`, `UseDispelItems`, `UseKitsInMagicMode`, `GoToPeaceModeToUseKits` | `auto_heal.cast_dispel_self`, `use_dispel_items`, `kits_in_magic`, `peace_for_kits` |
| `DoHelp`, `Recharge-Helper-HitP`, `-Stam`, `-Mana` | `auto_heal.heal_others`, `health_others_below`, `stamina_others_below`, `mana_others_below` |
| `CorpseApproachRange-Min`, `AutoCram`, `AutoStack`, `ReadUnknownScrolls`, `LootOnlyRareCorpses`, `LootPriorityBoost` | `auto_loot.rynth_range_min_yards` (made yards), `rynth_auto_cram`, `rynth_auto_stack`, `rynth_read_unknown_scrolls`, `rynth_only_rare_corpses`, `rynth_boost` |
| `ManaStoneLootCount`, `ManaTankMinimumMana`, `ManaChargesWhenOff` | `auto_loot.rynth_mana_stones_keep`, `rynth_mana_tap_min`, `rynth_mana_tap_macro_off` |
| `AutoFellowManagement` | `fellowship.manage` |
| `OpenDoors`, `DoorOpenRange`, `NavPriorityBoost` | `hunt.open_doors`, `door_range` (metres), `boost_nav` |
| `EnableCombat`, `EnableLooting`, `EnableNav`, `EnableBuffing` | The feature's switch |

RynthAi's combat and navigation ranges are metres, though its window calls them yards; only its
corpse and door ranges are yards.

RynthAi's: `HealAt`, `RestamAt`, `GetManaAt`, `KitMinSuccessPct`, `TopOffHP`, `TopOffStam`,
`TopOffMana`, `EmergencyHealAt`, `StaminaToHealthAt`, `StaminaToHealthMinStamina` and `RestamTo` to
Auto-Heal's lines and chance; `StaminaKitMinSuccessPct` to `stamina_kit_min_chance` and
`UseKitsInMagicMode` to `kits_in_magic`; `HealOthersAt`, `RestamOthersAt` and `InfuseOthersAt` to
`health_others_below`, `stamina_others_below` and `mana_others_below`, only from a profile that
has `HealOthersOn` (an older RynthAi saved the lines and never acted on them), with `HealOthersOn`
to `heal_others`, `HealOthersRange` to `others_range`, `InfuseOthersMinOwnMana` to
`infuse_own_mana_above` and `HealOthersTo`, `RestamOthersTo` and `InfuseOthersTo` to the `_others_to` lines;
`RecoveryRetryMs` to `recovery_retry_ms` (under 1000 is 1000); `RebuffSecondsRemaining` to `auto_buff.rebuff_minutes`,
`RebuffTopOffSecondsRemaining` to `refresh_minutes`, `RebuffWhenIdle` (with
`RebuffIdleMarginMinutes`) to `idle_minutes` (off is 0) and `CastBuffsOverItemBuffs` to
`cast_over_item_buffs`;
`MonsterRange`, `MonsterDisengageRange`, `RingRange`, `MinRingTargets`, `BlastRange`, `WallRange`
(all metres), `MinBlastTargets` and `MinWallTargets` (each only with its range set, as RynthAi reads
them), `TargetLock`, `TargetSelection` (0 weakest, 1 nearest, 2 farthest, 3 least_turning), `OffhandDefault`,
`FightSelectedTarget`, `MeleeAttackHeight` and `MissileAttackHeight` (0 low, 1 medium, 2 high),
`MeleeAttackPower` and `MissileAttackPower` (less than 0 is `auto`), `WeaponSwapMinHealthPct`,
`UseRecklessness`,
`VariablePowerMin`, `VariablePowerMax`, `DfHeightRotation`, `DfHeightOrder`, `DfDefaultHeight`,
`TargetNoProgressTimeoutSec` (0 is off), `DebuffAllBeforeAttacking` to `debuff_all`,
`WeaponSwapMinGainPct` to `swap_gain_percent`, `WeaponSwapSettleMs` to `switch_wait_ms`, `SlayerMatchesElement` to `slayer_element`, `WieldUnlistedWandWhenNoneListed` to `unlisted_casters`, `BlacklistAttempts` to `tries`, `BlacklistCastSettleMs`
to `attack_settle_ms`, `BlacklistTimeoutSec` to `unreached_seconds`, `PetElement` to
`[auto_combat.summons].element` (empty is the monster's own choice), and `EnableRaycasting`,
`UseArcs`, `MeleeThroughWalls`, `BowArcVelocity`, `CrossbowArcVelocity`, `AtlatlArcVelocity`,
`MagicArcVelocity` (its old default 25 is 40) and `MissileArcClearance` to `[auto_combat.sight]` to Auto-Combat; `RebuffSecondsRemaining` to Auto-Buff; `LootOwnership` (Loot From:
0 my kills, 1 fellowship, 2 all corpses, as `rynth_loot_from`), `CorpseApproachRangeMax`
(yards, as `rynth_range_max_yards`), `EnableCombineSalvage` (`rynth_combine_salvage`) to Auto-Loot; `FollowNavMin` (metres) to Follow and
Assist's `range` and Where to Hunt's `arrive`; `StopMacroOnDeath`, `DeathRecallMode` (1 a spell, 2 an
item), `DeathRecallSpellId`, `DeathRecallItem`, `LowCompsRecall`, `LowCompsTaperMin` and
`LowCompsScarabMin` to Staying Safe; `NavStopTurnAngle`, `NavResumeTurnAngle`, `NavDeadZone`,
`NavSweepMult`, `NavLookaheadYards`, `NavTurnRateDegPerSec`, `PostPortalDelaySec`,
`NavResumeNearest`, `BoostNavPriority`, `OpenDoors`, `OpenDoorRange`, `OpenDoorsOnPathOnly`,
`AutoUnlockDoors`, `DunPatrolCoverage`, `DunPatrolSkipDeadEnds`, `DunPatrolLookInSize` and
`DunPatrolSightYd` to Where to Hunt; `PeaceModeWhenIdle` and `AttackSpellIntervalMs` to Auto-Combat's
`peace_when_idle` and `spell_delay_ms`; `RecastDispelledInFight`, `SkipUnusableBuffs`,
`SpellCastIntervalMs`, `StuckCastBreakMs` and `UseFellowshipBuffs` to Auto-Buff's `recast_dispelled`,
`skip_unusable`, `cast_interval_ms`, `stuck_cast_break_ms` and `fellowship_buffs`; `AutoFellowMgmt` and `OpenFellowOnCreate` to
`fellowship.manage` and `open_on_create`; `LootChestsMacroOff` and
`LootChestsMacroOffLeaveOpen` to `auto_loot.rynth_pickup_chests` and `rynth_pickup_leave_open`; `RearmAfterVitals` and `CastDispelSelf` to Auto-Heal's
`weapons_back` and `cast_dispel_self`; `ApproachRange` to Auto-Combat's `approach` (its yards are
metres); `SalvageWithoutPanel` to `auto_loot.rynth_salvage_without_panel`; the looter's other rows
(`CorpseApproachRangeMin`, `WalkToCorpseMin`, `LootMode`, `LootByNames`, the six loot timers and the
rest) to their `rynth_` keys in Auto-Loot; `OutdoorHuntRange`, `OutdoorHuntRadius`, `OutdoorHuntPick`
and `OutdoorHuntRoam`, and `CampEmptyRadiusYd`, `CampFightRadiusYd`, `CampLootReachYd` (their yards
are metres) and `CampFellowsCount`, to Where to Hunt; `EscapeHazards`, `StopMacroOnNoComponents` and
`StopMacroWhenPackFull` to Staying Safe; the Hitting the Environment settings to
`[auto_combat.environment]`. `EmergencyHealOn` and `StaminaToHealthOn` off make their lines 0.
`UseBuffItems`, `UseDispelItems`, `UnboxAetheriaWhenIdle`, `LootChestsMacroOff`, `HuntOnLogin`,
`PatrolOnLogin` and `StartMacroOnLogin` (`keep_hunting.start_on_login`) come in as saved, on or off,
as do the mana tapping, crafting (`AutoConfirmCraft` and the kits), AutoVendor, AutoTrade and chat
switches, `GiveQueueIntervalMs` (its old default 150 is 0, and 2000 is the most), and `LosDebugLog`.
`EnableCombat`, `EnableLooting`, `EnableNavigation`, `EnableBuffing` and `KeepHuntingAfterDeath` are
the features' switches. `StopMacroOnDeath`, `LeaveGameOnDeath` and `TravelToOwnCorpse` together are
`keep_hunting.after_death` (either of the first two is `stop`, else `go_back` or `leave_corpse`), and
Leave Game also sets `log_out_minutes` and `close_game`. `MonsterNameBlacklist` becomes monster rules
that leave each name alone, ahead of the others. `ExtraBuffSpellIds` goes to `auto_buff.extra` and
`BlacklistedBuffFamilies` to `skip`. `TradeShop`'s rates, listings and advertising go to
`[trade_shop]`, `BuffBot` to `[buff_bot]`, and `NavOverlay`'s recording and breadcrumb settings to
`[routes]`. RynthAi's window, map, radar and chat settings are named in one line. Options RynthAi saves
and never reads itself (the Tier 2 tuning and the like) are passed over without a mention.

## Command words

Players coming from Virindi Tank or RynthAi can type their command words in chat, and the client's
automation answers the common ones. A plugin that claims one of these verbs answers it instead.

| Typed | Does |
|---|---|
| `/vt start`, `/ra start`, `/ra resume` | carries on after a stop or a pause |
| `/vt stop`, `/ra stop` | stops until started again; what is switched on stays on |
| `/vt pause [seconds]`, `/ra pause [seconds]` | pauses for that long (60 seconds when none is given, at most an hour) |
| `/ra panic` | switches everything off and asks for peace mode |
| `/ra hunt` (`start`, `stop`, `status`, `range <m>`, `radius <m, 0 for anywhere>`, `pick nearest\|pack\|xp`, `login on\|off`) | the outdoor hunt, started where the character stands and stopped as the Hunt key does, and its settings; alone it turns the hunt on or off, and a setting with no value is said |
| `/ra hunt fence <x> <y> <radius> [walk]`, `/ra hunt fence here <radius> [walk]`, `/ra hunt fence off` | keeps the outdoor hunt's picks and roaming inside a circle (global metres, or round where the character stands) and its walks and fights inside `walk` metres (15 past the radius when none is given). A monster within 10 metres of the character is fought all the same. Lifted in a dungeon or 300 metres past the walk radius; not kept over a relog |
| `/ra camp` (alone, `on`, `off`, `status`, `mark [name]`, `forget [spot]`, `radius [m]`, `panel`) | Camp: takes a free spot in the dungeon, walks there once and holds it; alone it turns on, or off again. `mark` keeps the place the character stands on as a spot, `forget` drops one by its name in the list (alone, the nearest), `radius` says or sets the Empty Radius and `panel` opens the Camp window. The spots are kept in the server's `CampSpots/<landblock>.txt`. A meta's embedded route named `Camp`, with no route of that name, is `/ra camp on` |
| `/vt opt set <hunt option> <value>` | sets one of the hunt's options by name, as `automation.set_option` does |
| `/vt opt set <option> <value>`, `/mt opt set …` | switches `EnableCombat`, `EnableLooting`, `EnableBuffing` or `EnableNav`, or sets one of the settings in the table below |
| `/vt opt get <option>` | says whether one of the four switches is on |
| `/ub meta\|combat\|sloot on\|off\|status` | the same for `EnableMeta`, `EnableCombat` and `EnableLooting`; `/ub meta load <name>` and `/ub meta state <state>` too |
| `/ra follow`, `/ub follow` (alone, `on`, `leader`, `off`, `status`, `<name>`), `/ub followp <name>` | Follow: alone it turns on for the fellowship's leader, or off; a name, whole or in part, is a player nearby. The player's choice is kept as `[follow]`'s `leader`; a meta's lasts until Follow goes off. Hunting a route waits while someone is followed and goes on after; hunting an area ends |
| `/vt reverseroute [true\|false]`, `/vt reverseroutequery` | the route walked the other way round from where it had come to; the file stays as it is, and a route newly loaded is its own way round |
| `/ra nav restart` | the route starts over at its first step |
| `/ra find`, `/ra ginv`, `/ra translate`, `/ra mobwhere`, `/ra xp`, `/ub xp`, `/ra why` | answered by their windows, wherever the line is sent from |
| `/ra navprio`, `/ra lootprio`, `/ra navlootprio` (alone, `on` or `off`) | Boost Nav Priority, Boost Loot Priority or both, saved; alone, the other way |
| `/ra help` | the words answered |
| `/vt meta load <name>` | chooses the meta of that name in `Meta/` and turns it on |
| `/vt setmetastate <state>` | sends the chosen meta to that state |
| `/vt nav load <name>` | with a meta on, the route file `Nav/<name>.nav` becomes the meta's route; otherwise it becomes Where to Hunt's route, as the window chooses it |
| `/ra dunnav <north> <east>` | walks to map coordinates in the dungeon the character is in, on the floor it stands on; south and west take a minus |
| `/vt loot load <name>` (`lootprofile`, `looting`) | Auto-Loot loots by `Loot/<name>.utl` |
| `/vt forcebuff`, `/vt cancelforcebuff`, `/vt cancelbuff` | Auto-Buff casts every buff again (once it is on), or leaves off doing that; the chat says when it starts, ends or is canceled, and names components that have run out |
| `/vt setattackbar <0 to 1>` | Auto-Combat's power, set (not automatic) |
| `/ra tradeshop` (`on`, `off`, `status`, `list`, `add <price> [name]`, `remove <#>`, `price <#> <pyreals>`, `accept`, `decline`, `mode1`, `mode2`, `confirm on\|off`, `keys <pyreals>`, `rates`, `advertise on\|off\|now\|channel <name>\|every <minutes>\|prefix <text>`, `show`, `hide`) | RynthAi's Trade Shop and its window. Its settings and listings are the character file's `[trade_shop]`; the shop's switch is never kept. A meta or a route can't turn the shop on, accept a sale or turn Confirm Each Sale off |
| `/ub autotrade`, `/ra autotrade` (`on`, `off`, `stop`, `status`, `<file>.utl`, `autoaccept add\|addg\|adds\|remove\|removeg\|removes <name>`, `autoaccept list`), `/ub opt set AutoTrade.<Enabled\|TestMode\|Think\|OnlyFromMainPack\|AutoAccept> true\|false` | RynthAi's AutoTrade: fills the open trade window by a loot profile in `AutoTrade/`. A meta or a route can't turn auto accept on or add an auto-accept name |
| `/rsort` (alone, `on`, `off`, `now`, `tidy`, `clean`, `unpack [pack]`, `back`, `add <pack>`, `status`), `/ub packsort` | RynthSort and its window; `on quiet` and `off quiet` say nothing. Its rules and settings are RynthSort's own file, `RynthSort/characters/<server>_<character>.json` in the RynthSuite folder, so the same file serves RynthSuite and Pyreal |
| `/ro` (alone, `quests`, `guide`, `killtasks`, `contracts`, `character`, `skills`, `attributes`, `progress`, `fellowship`, `timers`, `void`, `trackers`, `legendary`, `markers`, `wiki on\|off`, `about`, `status`, `help`) | RynthOracle and its windows. Its settings, each character's tracked quests and rewards, and the saved quest guide are RynthOracle's own files in the RynthSuite folder, so the same files serve RynthSuite and Pyreal |
| `/rv` (`show`, `radar`, `slopes`, `water`, `traps`, `light …`, `mark …`, `gains …`, `help`) | RynthVision and its window. Its settings are in Pyreal's settings file, and its markers in `RynthVision/rynthvision-markers.txt` in the suite's folder |

A value is read as VTank writes it: `true`, `on`, `yes` or a number not 0 is on; a distance up to 1
is in map units (240 metres each), more is metres; a percent under 1 is a share of 100; seconds are
carried as minutes. A meta's settings are in force at once and are not written to the character's
files.

| VTank option | Sets |
|---|---|
| `AttackDistance` | Auto-Combat's range |
| `ApproachDistance` | Auto-Combat's Approach Range, kept for metas to read and set. As in RynthAi, the fighting doesn't use it |
| `CastDispelSelf`, `UseDispelItems` | Auto-Heal's Cast Dispel Self and Use Dispel Items |
| `DefaultMeleeAttackHeight` | Auto-Combat's attack height (1 low, 2 medium, 3 high) |
| `SummonPets`, `PetMonsterDensity` | Auto-Combat's pet summoning, and how many monsters bring a pet out |
| `AutoAttackPower` | Auto-Combat's power: automatic, or set |
| `IdlePeaceMode` | Auto-Combat's Peace Mode When Idle |
| `LootPriorityBoost`, `LootFellowCorpses`, `LootAllCorpses`, `CombineSalvage`, `ReadUnknownScrolls`, `CorpseApproachRange-Max` | Auto-Loot's Boost Loot, Loot From (the two switches together), combined salvage bags, learning scrolls and range (made yards) |
| `AutoStack`, `AutoCram`, `LootOnlyRareCorpses` | Auto-Loot's Auto Stack and Auto Cram, and its Loot Only Rare Corpses |
| `NavCloseStopRange` | the nav reach |
| `OpenDoors`, `NavPriorityBoost` | opening doors while navigating, and a route going ahead of fighting and looting |
| `Recharge-Norm-HitP`, `-Stam`, `-Mana`, `Recharge-NoTarg-HitP`, `-Stam`, `-Mana` | Auto-Heal's lines, in a fight and idle |
| `RebuffTimeRemainingSeconds`, `IdleBuffTopoffTimeSeconds`, `IdleBuffTopoff` | Auto-Buff's rebuff line, its idle top up, and whether it tops up early while idle |
| `EnableMeta` | the meta's own switch (off turns the meta off) |

Asked of an option Pyreal has nothing for, the answer says so and why: `DoorOpenRange`,
`DoorIDRange`, `StopMacroOnDeath` (Staying Safe sets that), and every other VTank option.
UtilityBelt's `/ub opt set vtank.patchexpressionengine` needs nothing here and is taken as done.

The words that act on the world go through the plugin interface, as any plugin's actions, and the
world's policy decides them. They do the same typed, from a command button, a timed command, a
route's chat point or a meta; one the player sends counts as the player's own press. A word sent
while the Metas plugin is stopped is refused, and never run once it is back.

| Word | Does |
|---|---|
| `/mt use[i\|l][p] <name> [on <name>]`, `/ub use…`, `/mt select…` | uses (or selects) what the character holds (`i`), what lies about (`l`), or either, the held first then the nearest; `p` matches part of the name; `closestnpc`, `closestvendor`, `closestportal` name the nearest of their kind |
| `/mt give[p] <item> to <name>`, `/ub give[p] [count] <item> to <name>`, `givexp`, `givepp`, `givea[p]`, `giveax[p]` | gives the item to the nearest of that name; `a` gives every match, and `x` (or `pp`) finds the one given to by part of the name |
| `/mt face <degrees>`, `/mt face 42.1N, 33.6E`, `/ub face …` | turns to the heading, or towards the place |
| `/mt combatstate`, `/ub combatstate peace\|melee\|missile\|magic` | peace, or the combat mode what is wielded calls for |
| `/ub fellow create <name>\|open\|close\|quit\|disband\|recruit[p] <name>\|dismiss[p] <name>\|leader[p] <name>`, `/mt fellow …` | the fellowship's own requests |
| `/ra fellow [status\|leader\|count\|names\|name\|open\|locked\|sharexp\|ismember <name>]`, `/ub fellow status` | says what the fellowship is |
| `/mt loot[p] <item>` | takes the item from the open corpse or chest, waiting up to 8 seconds for it to open and be known |
| `/mt drop[p] <item>`, `/mt cast[p] <spell> [on <name>]` | drops the item; casts the spell by id or name |
| `/ub jump[s][w\|x\|z\|c] [heading] [ms]`, the same with `/vt`, `/mt [s]jump… <ms>`, `/vt jump <heading> <true\|false> [ms]`, `/vt tapjump` | a jump: `s` walks, `w` forward, `x` back, `z` and `c` to the side |
| `/ub portal[p] <name>`, `/ub closestportal` | uses the nearest portal, or townsperson, of that name |
| `/ub delay <ms> <command>` | sends the command once the time is over; Stop All or a stop drops it |
| `/ub count item <name> [think]`, `/ub count player <meters> [think]` | says how many; `think` tells it to yourself, for a meta to hear |
| `/ub prepclick yes [seconds]`, `/ub prepclick no` | says Yes to the next yes-or-no question asked within the time (15 seconds, 5 to 300); `no` undoes it |
| `/ub mexec <expression>`, `/vt mexec …` | runs the expression with the meta's variables; typed, the result is printed |
| `/ub myquests`, `/ub clearallvars`, `/vt echo <text>` | asks the server for the quest list; clears the meta's variables; prints the text |
| `/ub close` | uses the open corpse or chest again, which closes it |
| `/mt exit`, `/mt quit`, `/mt logout` | closes the client, or logs out, as `session.quit` and `session.logout` do |

Answered as not available here, with why: `/vt deletemonster`, `/vt addnavpt`,
`/vt settings`, `/vt equipitemsfor`, `/ub click`, `/mt click`, `/mt send`,
`/ub clearbugged`, `/ub bc`, `/ub ig`. A meta's line the client doesn't answer, or one the world
refused, is written once to the automation log (`Meta: …`) by the client's meta runner, and printed
by any other plugin's meta. None is sent to the world.

Any other typed `/vt`, `/ra`, `/mt` or `/ub` line is told as not answered, with `/ra help` to list
the words, and none is sent to the world.

## Recalls

With `recall_after_death` chosen and automation running, a death is followed by a recall once the
character has been back for 5 seconds: the spell (cast from the magic stance) is tried every 4
seconds, or the item (found by its name, exactly or else by part of it) every 6 seconds, at most 5
times in a minute, until portal space or a new landblock has lasted 3 seconds. The watchdog's
recall step uses the same recall; with none chosen it passes over that step.

With `recall_low_components` on, a run in which tapers (all kinds together) fall to `low_tapers`,
or any one kind of scarab but Diamond falls to `low_scarabs`, is stopped and recalls to the
lifestone. Each kind does that once: a run started again with it still low goes on, and chat says
so once, until the kind has been over its line and falls again. A recall the game refuses (too busy with a cast, say) is tried again every 8
seconds, at most 5 times in a minute, until it lands. A kind counts only once it has been seen in the pack since login, and a
line of 0 is off.

The stops of Pyreal's own are in `[keep_hunting]` too, each key there only where it differs from its
default. Each stop starts off. It fires once the run has seen it not hold, so a run that begins over
the line goes on.

| Stop | Switch | Line | Recall after it |
| --- | --- | --- | --- |
| Too encumbered | `stop_encumbered` | `encumbered_at` (100 percent) | `encumbered_recall` |
| Healing kits low | `stop_low_kits` | `low_kits` (2) | `low_kits_recall` |
| Ammunition low for 15 seconds | `stop_low_ammo` | `low_ammo` (50) | `low_ammo_recall` |
| High vitae | `stop_vitae` | `vitae_at` (10 percent) | `vitae_recall` |
| The route's end, or a dungeon explored | `stop_route_end` | | `route_end_recall` |
| `components_stop` | | | `no_components_recall` |
| `recall_low_components` | | | `low_components_recall` (`lifestone`) |
| `pack_full_stops` | | | `pack_full_recall` |
| The time limit, or no progress | | | `other_stop_recall` |

A recall is `none` (the default but for low components), `lifestone` (the `/lifestone` command), or a
spell's number: `1635` Lifestone Recall, `48` Primary Portal Recall, `2647` Secondary Portal Recall,
`2645` Portal Recall. It is tried until it lands, at most 5 times in a minute, once for a stop. A
spell takes up a wand from the pack and goes to magic mode first. Stop, Pause, Panic or a new run
calls it off.
