# The automation's files

**Provenance: design** for Pyreal's own files; **wire or file format** for the other tools' files,
read from the files players published and RynthSuite's MIT-licensed source.

Pyreal's automation (the Automation window's features) keeps its settings in the settings folder,
beside `UserPreferences.ini`. This page says what each file holds, how the files of other tools are
brought in by Import Settings, and what Export Settings writes. The code is
`core/plugin-host/src/automation/files/`.

## Where the files are

```text
<settings>/
  automation/
    <world>/<character>.toml      one character's settings, the lists it uses, what it keeps
    <world>/damage-seed.toml      creatures' damage rows brought in from RynthSuite's seed
    defaults.toml                 what a character with no file of its own starts from
    lists/<kind>/<name>.toml      lists shared between characters
    loot/*.utl                    loot profiles, as VTClassic and the tools after it write them
    routes/*.nav                  routes, as VTank, UtilityBelt and RynthAi write them
    old/                          earlier test builds' files, once moved into this layout
    <character>.log               the automation log
  plugin-data/dereth.plugins/import/   the import folder (the same one `files.import` uses)
  export/                              where Export Settings writes
```

A world's or character's name becomes a file name with letters, digits, spaces, `-`, `_` and `'`
kept and anything else, path separators and dots among them, made `_`, at most 64 characters.

## Every TOML file starts with `format = 1`

The first line of every TOML file Pyreal writes is `format = 1`. A file of format 1 or older reads.
A file of a newer format is refused with a line in the log saying which file and that a newer Pyreal
wrote it; the defaults are used in its place and **the file is never written over**, so a newer
Pyreal's settings survive an older one. A file with no format line, or one that does not read as
TOML, is refused the same way. Each file holds at most 1 MB.

## A character's file

`automation/<world>/<character>.toml` has a table per feature, named after the file the feature's
settings were kept in before this layout (`auto-combat.toml` is `[auto_combat]`), with the same keys.
The keys that are lists live in the shared lists the `[lists]` table names.

```toml
format = 1

[lists]                      # which shared lists this character uses; "default" when unnamed
monsters = "Swamp"
buff-profiles = "default"

[auto_combat]                # range, height, power, weapon, weapons, caster, selected_first,
range = 30.0                 # spell_margin, give_up_seconds, and [auto_combat.stay_alive]

[auto_buff]                  # profile, rebuff_minutes, idle_minutes, skill_margin, max_level,
profile = "Fight"            # items, swap_to_caster, [auto_buff.recharge]

[[auto_buff.item]]           # items named for item buffs: by name, or by object id for an
name = "Iron Sword"          # item a profile named that this character doesn't hold
families = ["Blood Drinker", "Defender"]

[auto_heal]                  # health_below, stamina_below, mana_below, min_chance, skill_margin
[auto_loot]                  # profile (a file in loot/), fellows, chests, range, salvage, ...
[auto_sell]                  # junk, profile, free_slots, burden_percent, vendor, [[restock]]
[follow]                     # leader, lead, range, reach, assist, the vitals' lines, buffs
[buff_others]                # range, cooldown_minutes, line_max, friends_first, pk, levels, ...
[keep_hunting]               # Staying Safe: after_death (go_back, leave_corpse, stop), deaths,
                             # within_minutes, hours (0 for none), log_out_minutes (0 stays)
[hunt]                       # Where to Hunt: route (a file in routes/), radius (metres),
                             # revisit_minutes, centre = { cell, x, y, z } (none: where the
                             # character stands when Hunting an area goes on)

[items]                      # item lists brought in from a VTank profile
assist = [{ name = "Handy Healing Kit", kind = "kit" }]
use = [{ name = "Lockpick", uses = 3 }]

[kept.buff_others]           # what Buff Others keeps between logins: on, post, the window's
on = true                    # settings
post = "the Holtburg Lifestone"

[kept.shop]                  # what the Shop keeps: on, post, confirm_each_sale,
on = true                    # advertise_minutes

[kept.automation]            # every other switch on, the run paused, and each row's toggles
on = ["vitals", "combat", "combat_route"]
paused = false               # paused_why: the line said at the next login after a watchdog's stop

[kept.automation.toggles]    # a row's toggles pressed in, by their place on the row
vitals = [0, 2]              # Auto-Heal: Hold health and Hold mana
```

The Shop's ledger, a line for each sale, is `<world>/<character>.shop-ledger.txt` beside the
character's file. It is never exported.

Each feature reads its table as it read its own file, so every key each feature's notes and its
parser name (`buff_settings`, `heal_settings`, `combat_settings` and the rest in
`core/plugin-host/src/automation.rs` and `automation/`) is valid here. Keep Hunting While I Am
Away, Hunting a route and Hunting an area keep their switches in `[kept.automation]`. Route
Recording writes `routes/Recorded 1.nav` (the next free number), as VTank writes a route: a point
every 8 metres walked, circular when it ends near where it began, walked once otherwise.

`[auto_buff]` takes three lists besides its profiles: `extra`, families cast besides the profile's
(once each); `skip`, families never cast; and `[[item]]` rows, each naming a worn item by `name` or
`id` with the item buffs it takes (`families`), or `never = true` for none. An item not named takes
every item buff the profile has. A family this world's spells don't have is said in the row's
missing line and skipped.

`[auto_heal]`'s `[[item]]` rows, and `[items].assist` rows of kind `kit`, `health` and `stamina`,
name the kits, potions and food to use first: for a vital, where the pack holds any of the named
ones, only those are used for it; where it holds none, any that fits serves.

## What is kept between logins

`[kept.automation]` holds the switches the player turned on, by the key a world's `[bots]` table
names them by (`self_buff`, `vitals`, `loot`, `vendor_trip`, `follow`, `combat`, `combat_route`,
`combat_roam`, `combat_unattended`); `paused`, the run paused by the Pause button; and `toggles`, the
place on each row of the toggles pressed in; and `paused_why`, the line the log says when the run
comes back paused after the watchdog's stop. Buff Others' and the Shop's switches stay in their own
tables. At the next login of the character on that world, each switch is asked again through the
world's rules, then the toggles and the pause. A switch the world refuses stays off with the
refusal's line in the log, and stays in the file, so it comes back on a login the world allows it.

The file changes when the player turns a switch, presses a toggle, pauses or resumes. Turning
Auto-Combat off takes its ways of hunting with it. Stop All and the panic key leave every switch off
and the run not paused; the toggles stay. A stop of the watchdog's (deaths, the run's hours, the
world's session limit, a lag, a disconnect and the rest) leaves the switches as they were, Buff
Others' and the Shop's too, and sets `paused` with `paused_why`, such as "Automation is paused
because it stopped after 3 deaths in an hour."; the next login asks the switches again through the
world's rules and pauses with that line. Switching a feature on after a stop begins a new run: the
file then keeps what is on, not paused. Test Mode's switches are never kept, nor is a timed pause. A
file without `[kept.automation]` starts with everything off, as before.

A character with no file starts from `defaults.toml` and writes its own file the first time
something of its settings changes (a monster rule edited, Buff Others' post set, an import).

## Shared lists

`automation/lists/<kind>/<name>.toml`, each `format = 1` first, hold the lists a player builds once
and uses on many characters:

| Kind | Keys | From the feature |
|---|---|---|
| `monsters` | `[[monster]]`: `name` (empty for any other monster), `priority` (-1 to 9; -1 leaves it alone), `attack`, `damage`, `weapon`, `debuffs`, `debuff_over`, `height`, `power` | Auto-Combat |
| `buff-profiles` | `[[profiles]]` with `name` and `families`; `extra`; `skip` | Auto-Buff |
| `heal` | `methods` (an order of `kits`, `spells`, `potions`, `food`); `[[item]]` with `name`, `kind`, `spell` | Auto-Heal |
| `buff-others` | `[[profiles]]` with `name` and `families` | Buff Others |
| `shop` | `[[stock]]` with `name`, `price` (for one, in pyreals) and `coin` (`pyreals` or `notes`), and where known `class` (a stack's kind) or `item` (one item's id, in hex); a row with only a name and a price prices every carried item of that name | the Shop |

## Moving the earlier files

Test builds before this layout kept one file per feature directly in `automation/`
(`auto-buff.toml`, `auto-heal.toml`, `auto-loot.toml`, `auto-sell.toml`, `auto-combat.toml`,
`follow.toml`, `buff-others.toml`), the loot profile beside them, and Buff Others' state per
character in `<Name>.buff-others.txt`. At the first login after, these are moved once: the settings
files become `defaults.toml` and the default lists (any other `*.toml` there too, as a table of its
name), `.utl` files go to `loot/`, `.nav` files to `routes/`, and the character's Buff Others state
into its own file. The old files are kept in `old/`. A file that does not read is moved aside with a
line in the log.

## Importing

Import Settings, from the Automation window's Log tab, lists the files in the import folder. A file
picked is read and reported; **nothing changes until Import is clicked**. The report says what comes
in and how much, names everything left out with why, marks the monsters and spells this world
doesn't have ("Not in this world": they are kept, and used on a world that has them; monsters are
checked against the weakness tables, [weakness-table.md](weakness-table.md)), and says for
each feature the file sets what the world's rules allow, with the feature's chip. Settings for a
feature the world doesn't allow are saved all the same and the feature's switch stays greyed.

Import writes into the character's file and lists, in one step: Undo Import puts every file it
changed back as it was, byte for byte, and removes those it made. The source file is never changed.
A file is data: an import never runs code, never gives a plugin a permission and never switches a
feature on (a profile's `EnableCombat` and the like are left out, by name).

The import folder holds files of 4 MB at most, as for `files.import`. A file that does not read gives
a line saying the line where it stopped making sense; it can be picked again after 30 seconds, then
60, doubling each time it fails. Counts, line lengths and nesting are bounded in every reader.

| File | In Pyreal | Left out |
|---|---|---|
| `.usd`, a VTank settings profile (from VTank or the Tank's export) | `MyMonsters` to monster rules (VTank's -1 kept; `<DEFAULT>` is the rule for any other monster; the debuff columns by name; the damage type numbers 0 nether, 1 slash, 2 pierce, 3 bludgeon, 4 acid, 5 fire, 6 cold, 7 lightning, any other auto; the Tank's `Dereth…` columns win); `BuffedItems` to `[[auto_buff.item]]` (items by object id, named where the character holds them; spells by their families where the world knows them, else kept as `spell <id>`); `ExtraBuffSpells` and `AntiExtraBuffSpells` to `extra` and `skip`; `GemFoodItems` to Auto-Heal's items; `AssistItems` (0 kit, 1 health, 3 stamina, 6 charge, 8 stone) and `ItemUseSpecifiers` to `[items]`; `Settings` by VTank name (below) | Every option with nothing behind it, by name; a rule's Ring, Streak, pet, offhand and second vulnerability, counted; any other table |
| `settings.json` or a profile's `.json`, RynthAi's settings | `MonsterRules` (priority 0 or less becomes -1; `Default` is the rule for any other monster; `UseBolt` is attack); `DisabledBuffs` to `skip`; `BlockedBuffItems` to items never buffed; `ItemRules` kept buffed to items buffed; `ConsumableRules` to `[items]`; options by RynthAi name (below) | Every RynthAi-only option, by name; the rules' rings, arcs, kiting and match expressions, counted. The Trade Shop's table is never read |
| `monsters.json`, RynthAi's monster list | Monster rules, as above | As above |
| Pyreal settings (`.toml`, an export) | Each feature's table | Keys that are a character's own (`on`, `kept`, `lists`, `friends`, `ignore`) and any naming a key, token, password, ledger, buyer, tell or chat |
| `.utl`, a loot profile | Copied to `loot/` and named Auto-Loot's profile | Nothing; each rule naming a colour, a palette or a value computed from buffs is named, as it never matches here |
| `.nav`, a route | Copied to `routes/` | Nothing; Hunting a route walks its points, waits at its pauses and uses its portals, and passes over its recall, chat, vendor, NPC and jump points with a line in the log |
| `ub-mob-seed.json`, RynthSuite's damage seed | Each creature's elements, best first, kept in `<world>/damage-seed.toml` with the source (`seed: RynthSuite damage data (UtilityBelt)` or `(Mag-Tools)`) and each damage type's blows and damage total (`tallies`, `hits:damage` in the weakness table's order). Auto-Combat's weakness table reads it at login and after each import or undo as a seed beside the rows the character's own blows teach ([weakness-table.md](weakness-table.md)), and a creature known only from it says "From the damage records you imported." | Creatures with fewer than two elements; a newer seed version is refused |
| `.met`, `.af` metas | Not imported: they run in a meta plugin. `meta.parse` reads a `.af` (Metaf text) into the same form as a `.met` | |
| Mag-Tools' XML settings | Not read until players' real files are checked; its loot profiles are `.utl` | |
| Decal plugins (`.dll`) | Never: Windows programs that change the retail client's memory | |

The VTank options that set one of Pyreal's (map units are 240 metres; a value up to 1 is in map
units, a larger one in metres; a percent up to 1 is a share of 100):

| VTank | Pyreal |
|---|---|
| `AttackDistance` | `auto_combat.range`, metres |
| `DefaultMeleeAttackHeight` | `auto_combat.height`: 1 high, 2 medium, 3 low |
| `SpellDiffExcessThreshold-Hunt` | `auto_combat.spell_margin` |
| `TargetLock` | `auto_combat.selected_first` |
| `BlacklistMonsterTimeoutSeconds` | `auto_combat.give_up_seconds` |
| `SpellDiffExcessThreshold-Buff` | `auto_buff.skill_margin` |
| `RebuffTimeRemainingSeconds`, `IdleBuffTopoffTimeSeconds` | `auto_buff.rebuff_minutes`, `idle_minutes` |
| `RefillWornMana`, `RefillWornMana-Item-ManaPercent` | `auto_buff.recharge.on`, `below_percent` |
| `Recharge-Norm-HitP`, `-Stam`, `-Mana` | `auto_heal.health_below`, `stamina_below`, `mana_below` |
| `MinimumHealKitSuccessChance` | `auto_heal.min_chance` |
| `LootFellowCorpses`, `CorpseApproachRange-Max`, `CombineSalvage` | `auto_loot.fellows`, `range`, `combine_bags` |
| `NavCloseStopRange` | `follow.range` |

RynthAi's: `HealAt`, `RestamAt`, `GetManaAt`, `KitMinSuccessPct` to Auto-Heal's lines and chance;
`MonsterRange` (metres), `TargetLock`, `MeleeAttackHeight` (0 high, 1 medium, 2 low),
`BlacklistTimeoutSec` to Auto-Combat; `RebuffSecondsRemaining` to Auto-Buff; `LootOwnership` (1 or
2 loots fellows' kills), `CorpseApproachRangeMax`, `EnableCombineSalvage` to Auto-Loot;
`NavCloseStopRange` to Follow and Assist.

## Exporting

Export Settings writes to `export/`, never over a file there (a second `Mira.usd` is
`Mira (2).usd`):

- **A Virindi Tank settings profile** (`.usd`): a count line and eight tables in the Tank's layout
  (`AntiExtraBuffSpells`, `AssistItems`, `BuffedItems`, `ExtraBuffSpells`, `GemFoodItems`,
  `ItemUseSpecifiers`, `MyMonsters`, `Settings`), line ends `\r\n`. Items go by the object ids of
  the character's own items; monster rules carry the Tank's `Dereth…` columns for what VTank's
  numbers don't hold. The Shop's stock and Buff Others' profiles have no place in it.
- **Pyreal settings** (`.toml`): `format = 1`, an `[exported]` table, and each feature's table with
  the parts the player ticks (monster rules, Auto-Buff profiles, buffs added and left out, items to
  keep buffed, Auto-Heal's items, item lists, Buff Others profiles, Shop stock and prices, options).
  The Shop's stock starts unticked and carries only each item's name, count, price and coin. Another
  player imports it with the same window and report.

Which features are on is never exported, nor anything in `[kept]` or `[lists]`. An export is built
only from the feature tables, with the private keys of the import table above taken out at every
depth, so it never holds the Claude key (which is in the system keychain), the Shop's ledger,
buyers' names, tells or chat. Loot profiles and routes need no export: they are `.utl` and `.nav`
files other tools read.
