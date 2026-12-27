# Character backups

**Provenance: design.** The property names are UtilityBelt's enumerations (MIT), spelled as ACE
and Empyrean spell them where the two differ.

Pyreal writes a record of the character in the world, and of everything it carries, each time the
character logs in, every minute it stays, and each time it leaves. The client makes it alone, from
what the server has told it, so it works on any server: a player keeps it as a backup, and an
import tool for another server can read it. The code is `core/client-runtime/src/character_backup/`.

## When a record is made

| Occasion | When |
|---|---|
| `log-in` | 10 seconds after the character comes into the world ([`SETTLE`]), once the descriptions of what it carries have arrived. |
| `periodic` | Every minute after that ([`PERIOD`]) while the character stays, so a crash or a power cut loses no more. The first comes up to 20 seconds sooner, by the character's id, so clients started together don't write together. One that would say nothing new is not written, and the record before it stays. |
| `log-out` | As the character leaves, before the client clears its world: the server's answer to Log Out, the return to the character list, a lost connection, the next character's entry finding this one still there, the front end ending the session, or the client closing (Exit Game, or closing the window). |

A `log-in` or `periodic` record waits while the character is in portal space and for 5 seconds after
([`CALM`]).

The game never waits for a record. Its thread only copies what the record needs, at most 8 items a
frame ([`gather.rs`]), so a character with 700 items is copied over about two seconds. Once
everything is copied, each item is looked at again, 64 a frame, to see that it is where it was
copied and as many. What changed is copied again and the look starts over, so a record has each
item once, where it was at the end of the copy, though items moved meanwhile. If something changes
all the time, the copy is taken as it is after 50 rounds: each item is still there once, and only
the count in a stack may be a moment old. The JSON, the zip and the file are made on a thread of
their own ([`writer.rs`]), which rests often so a computer with few cores has them for the game.

The log-out record is copied whole in the same step that clears the world, so it holds the world as
it was. It drops a periodic record still being copied, and is written after one still being
written. The client waits for every write under way before it closes, so a record made as the
client quits is not lost. Each record replaces the character's last: the file is written whole to a
temporary file and renamed into place, so the old record stays until the new one is complete.

[`SETTLE`]: ../core/client-runtime/src/character_backup/mod.rs
[`PERIOD`]: ../core/client-runtime/src/character_backup/mod.rs
[`CALM`]: ../core/client-runtime/src/character_backup/mod.rs
[`gather.rs`]: ../core/client-runtime/src/character_backup/gather.rs
[`writer.rs`]: ../core/client-runtime/src/character_backup/writer.rs

## Where the record goes

```text
<settings folder>/Character Backups/
  <world name> (<host> <port>)/      the world's name from its WorldInfo, then its address
    <character>.zip                  the character's newest record, as <character>.json
```

The settings folder is the one `UserPreferences.ini` is in (`%APPDATA%\Pyreal`,
`~/Library/Application Support/Pyreal` or `~/.config/pyreal`). A world that sends no name is filed
under `<host> <port>`, and two worlds' characters never share a folder. Each character has one
record, its newest. The zip holds the one JSON file, deflated, and opens in every system's own
archive tool. A record of 400 assessed items is about 3.4 MB of JSON and 100 KB zipped.

## The setting

**Character Backup**, on the Settings window's Interface page under Automatically Identify Loot, on by
default (`character-backup` in Horizon's settings file). Off, nothing is written.

## Assessed items and the rest

The server tells the client an item's full properties only when it is assessed
(`Item_SetAppraiseInfo`): every property it shows, its spells, and its armor, weapon and hook
profiles. Pyreal keeps assessments between sessions (the `assessments-…bin` files beside the
settings), and a record uses those and the ones made this session. It asks the server for none.
The items of an account's own storage on a server whose window keeps them (DreamWeave's mule)
have their assessments kept for the whole account, in `assessments-account-<world>-<account>.bin`.

An item with an assessment is recorded whole. An item without one is recorded by its name and
where it is, with none of its details. Each item's `assessment.state` says which:

| `state` | Meaning |
|---|---|
| `full` | Assessed: everything below is there. |
| `failed` | The assessment came back failed (the 1999 rules' assess skills); name and place only. |
| `none` | Never assessed; name and place only. |

## The record

A JSON object, UTF-8, pretty-printed. Every number is a JSON number (ids in decimal); a value the
client does not know is `null`. A reader should ignore fields it does not know: a later
`format_version` only adds them, and raises the number when a field's meaning changes.

```json
{
  "format": "pyreal-character-backup",
  "format_version": 1,
  "written_at": "2026-12-11T18:22:33Z",
  "written_at_unix": 1765477353,
  "utc_offset_seconds": -28800,
  "occasion": { "kind": "log-out", "left_by": "logged-off" },
  "client": { "name": "Pyreal", "version": "0.5.0" },
  "world": { "name": "Empyrean", "host": "127.0.0.1", "port": 9000, "era": "eor", "wire": "later" },
  "account": "player",
  "character": { "…": "below" },
  "counts": { "items": 212, "assessed": 208, "name_only": 4 },
  "items": [ { "…": "below" } ],
  "server_data": { "dreamweave_mule": { "…": "below" } }
}
```

`server_data` is there only on a server whose own window keeps something of the character, and
only while Show DreamWeave Interface is on.

`occasion.left_by` (log-out only) is one of `logged-off`, `character-select`, `disconnected`,
`next-character`, `session-ended` and `exit`. `world.era` is `launch`, `infiltration` or `eor`;
`world.wire` is `1999` for a server that speaks the November 1999 client's wire.

### `character`

| Field | What it holds | ACE / Empyrean |
|---|---|---|
| `id`, `name`, `weenie_class_id`, `weenie_type` | The character's object id in that world, its name, class and weenie type (10 for a player) | `biota.id`, `weenie_class_id`, `weenie_type` |
| `summary` | `level`, `total_experience`, `unassigned_experience`, `skill_credits`, `heritage_group`, `gender`, `luminance`, copied from `properties` for reading at a glance | |
| `attributes` | `id` (1 Strength to 6 Self), `name`, `init_level`, `level_from_cp`, `cp_spent`, and `base` (the first two added) | `biota_properties_attribute` |
| `vitals` | `id` (1 MaxHealth, 3 MaxStamina, 5 MaxMana), `name`, `init_level`, `level_from_cp`, `cp_spent`, `current_level` | `biota_properties_attribute_2nd` |
| `skills` | `id`, `name`, `sac` (0 Inactive, 1 Untrained, 2 Trained, 3 Specialized), `training` (the same in words), `init_level`, `level_from_pp`, `pp`, `resistance_at_last_check` | `biota_properties_skill` |
| `properties` | The character's property tables (below) | `biota_properties_*` |
| `spell_book` | `id`, `name`, `probability` | `biota_properties_spell_book` |
| `enchantments` | Each one on the character: `list` (`multiplicative`, `additive`, `cooldown`, `vitae`), `spell_id`, `name`, `layer`, `category`, `power_level`, `duration` (negative for one that does not run out), `seconds_remaining`, `caster`, `degrade_modifier`, `degrade_limit`, `stat_mod_type`, `stat_mod_key`, `stat_mod_value`, `spell_set_id` | `biota_properties_enchantment_registry` |
| `spell_bars` | The spell bars in order, each a list of `{ id, name }` | `character_properties_spell_bar` |
| `shortcuts` | `index`, `object_id`, `spell_id` | `character_properties_shortcut_bar` |
| `desired_components` | `weenie_class_id`, `amount` | `character_properties_fill_comp_book` |
| `spell_filters` | The spell book's filter bits | `character.spellbook_filters` |
| `options` | `options1` and `options2` as words, `named` (each option by name, true or false), `timestamp_format`, and `gameplay_options_hex` (the window layout blob in its wire form, as hex) | `character.character_options_1`, `_2`, `gameplay_options` |
| `titles` | `current` and `known` title ids | `character_properties_title_book` |
| `friends` | `id`, `name` | `character_properties_friend_list` |
| `squelches` | `accounts` by name; `characters` with `id`, `name`, `message_types` | `character_properties_squelch` |
| `allegiance` | `monarch`, `patron`, `self` and `vassals` (each `id`, `name`, `rank`, `level`, `heritage_group`, `gender`, `loyalty`, `leadership`, `cp_tithed`, `cp_cached` where known), `total_members`, `total_vassals`; `null` with no allegiance | |
| `fellowship` | `name`, `leader`, `share_xp`, `even_xp_split`, `open`, `locked`, `members` (`id`, `name`, `level`); `null` outside one | |
| `house` | `house_type`, `buy_time`, `rent_time`, `maintenance_free`, `position`; `null` with no house | |
| `contracts` | `contract_id`, `stage`, `seconds_until_done`, `seconds_until_repeats` | `character_properties_contract_registry` |
| `quests` | Always `null`: a server keeps its quest flags and timers to itself and never sends them | `character_properties_quest_registry` |

### `items`

Every item the character carries, once each: what is worn and wielded, then the main pack in its
order, then each side pack followed by what is in it. Every item has `id`, `name`, `place`,
`container`, `placement` and `assessment`; only an assessed one has the rest.

| Field | What it holds | ACE / Empyrean |
|---|---|---|
| `id`, `name` | The item's object id in that world, and its name | `biota.id` |
| `place` | `equipped`, `main_pack`, `side_pack` (a pack itself) or `in_side_pack` | |
| `container`, `placement` | The pack it is in and its place in that pack's order, from 0 | `ContainerId` (IID 2), `PlacementPosition` (Int 65) |
| `assessment` | `state` (above); assessed, also `assessed_at_unix`, `from_earlier_visit` (kept from an earlier session) and `changed_since` (it changed after its assessment) | |
| `weenie_class_id` | Its class | `weenie_class_id` |
| `wielder`, `equipped_location` | Who wields it and the slots it is worn in | `Wielder` (IID 3), `CurrentWieldedLocation` (Int 10) |
| `description` | The public description as the server sent it, field by field | |
| `properties` | The item's property tables (below) | `biota_properties_*` |
| `spells` | `{ id, name }` for each spell it casts | `biota_properties_spell_book` |
| `armor` | The eight `mod_vs_…` protections (assessed armor) | `ArmorModVs…` floats |
| `weapon` | `damage_type`, `weapon_time`, `weapon_skill` and its name, `damage`, `damage_variance`, `damage_mod`, `weapon_length`, `max_velocity`, `weapon_offense` (assessed weapons) | |
| `hook` | `bitfield`, `valid_locations`, `ammo_type` (assessed hooks) | |
| `base_armor` | Head to foot, nine values (assessed clothing) | |
| `enchantment_bits` | `armor`, `weapon`, `resist`: which of its values are enchanted | |

### Property tables

`properties` holds eight lists, `int`, `int64`, `bool`, `float`, `string`, `did`, `iid` and
`position`, each of `{ "id": 5, "name": "EncumbranceVal", "value": 120 }`. `name` is ACE's name
for the number (`PropertyInt`, `PropertyInt64`, `PropertyBool`, `PropertyFloat`, `PropertyString`,
`PropertyDataId`, `PropertyInstanceId`, `PositionType`), `null` for a number it has no name for. A
position's value is `{ cell, x, y, z, qw, qx, qy, qz }`. The ids are the same numbers ACE stores in
`biota_properties_int.type` and its siblings, so an import tool maps them one for one.

For an item the tables are, in order and each over the last: the assessment's tables, what the
description says (Int 1 ItemType, 5 EncumbranceVal, 19 Value, 12 StackSize, 92 Structure, DID 8
Icon, IID 2 Container, String 1 Name and the rest the description carries), and any property the
server sent the client since. For the character they are the description and the tables of the
character's own description (`PlayerDescription`), which hold every property the server shows its
player.

### `server_data`

What a server's own window in Pyreal keeps of the character, by name. Each item a part lists by
`id` in its `items` also has `assessment` and, when the client has them, the fields of a carried
item above. An item no longer in the world has its kept assessment's properties, from the
account's storage's file, with no `description`.

`dreamweave_mule` is DreamWeave's mule, as the DreamWeave window's Mule page keeps it. DreamWeave
keeps one mule per account, so every character of the account has the same mule here, as it was
when the record was made.

| Field | What it holds |
|---|---|
| `version` | The layout of Pyreal's mule file, `1` |
| `saved_at`, `seen_at` | When the mule was last kept, and when its storage last showed what it holds, in Unix seconds |
| `items` | `{ id, name, plural_name, count, icon, obj_type, wcid }` for each row the storage showed, in its order (`wcid` 0 in a file kept before it was added); `null` until it is opened once |
| `used`, `cap` | Slots used and slots the mule has, as DreamWeave last said |
| `salvage` | Whether partial salvage bags are combined (`/mule autosalvage`) |
| `access` | `{ name, level }` for each character the mule is shared with; `level` is `DepositOnly` or `Withdraw` |
| `log` | `/mule log`'s rows: `at` (Unix seconds), `who`, `action`, `what`, `count` |
| `form` | The monster whose body the mule wears, from the last Beast Effigy worn in Pyreal |
| `area` | Where DreamWeave lets the mule open its storage, once it has said |
| `status`, `status_seen` | What `/mule status` last said, and when: `form` (`Mule Vendor` with no form), `level`, `to_next`, `next_level`, `bonus_slots`, `bonus_listings`, `highest_level`, `kills`, `duel_wins` |
| `character` | The character the record is of |
| `shared_with_character` | `{ name, level }` for each mule another account shares with this character |

## What a record cannot hold

- **Quests and their timers.** The server never sends them.
- **What the server keeps to itself.** Properties a server never shows the client, such as an
  item's loot tier or a creature's emotes, are not in any record. A server's own additions in the
  8000s and 9000s have no name unless the client is sent them.
- **The details of unassessed items.** They are recorded by name only, even though the client has
  their public description.
- **Items not carried.** House storage, chests and other characters' items are left out. A
  DreamWeave mule's items are in `server_data` as its storage last showed them.
- **Ids from the world.** Object ids belong to the world that gave them; a server reading a record
  gives the character and its items ids of its own, as Empyrean's character files do.
- **The 1999 wire.** A server speaking it sends less: fewer properties, no spell bars or options as
  later clients have them, and assessments that may fail on a low assess skill. The record has
  what it sent, with the rest empty or `null`.

## The names table

`core/client-runtime/src/character_backup/names.rs` is written by `tools/backup_names.py` from
UtilityBelt's enumerations in `core/plugin-lua/src/ubscript/enums.lua`, with ACE's spelling where
the two differ (Int 1 `ItemType`, the `WieldSkillType`s, Skill 12 `ThrownWeapon`, Skill 47
`MissileWeapons` and a few more). Run it again after the enumerations change.
