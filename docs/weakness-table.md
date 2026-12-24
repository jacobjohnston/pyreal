# The weakness table

**Provenance: design.** Auto-Combat's weakness table is this client's own addition.

For each creature, the table says what share of a blow of each damage type gets through its
resistance and the armour of the body parts a blow lands on, and what share of a war or void
spell gets through its resistance (armour does not stop a spell). Auto-Combat, for a monster rule
set to pick its damage, fights with the spell element, the listed weapon or the bomb that gets
through best, and casts the vulnerability of that type first when it is clearly better than the
rest. A rule's own damage type or weapon always wins, and with no row the fixed order (fire,
lightning, cold, acid, slash, pierce, bludgeon, nether) decides.

The game never sends a creature's resistances or natural armour to the client: an appraisal of a
creature carries its health, vitals and attributes, and of its resistances only whether an
enchantment has changed each one. So the numbers come from outside the session.

Armour a creature wears is hidden too. The server sends a worn piece as part of the creature's
look, never as an object of its own, so the client cannot assess it. The tables count the armour
a creature always wears (its create list's wielded pieces that are not rolled), chosen and added
to the body parts it covers as the server does. Rolled armour, wielded treasure and shields are
not counted.

## Where the rows come from

Auto-Combat asks, in order:

1. **The world's own table**, at the `https://` address its world list entry names as
   `weakness_table`, beside its policy (`plugin_policy`). The client fetches it at login and every
   ten minutes while playing, and uses a changed file at once. The last copy is kept in
   `<suite>/<ServerName>/weakness-world.tsv` (the suite folder is RynthSuite; see `docs/automation-files.md`). The Dereth client does not read the key.
2. **Pyreal's table for the world's era** (`launch`, `infiltration` or `eor`), made from the
   world databases of the stock creatures. Each table names its source.
3. **Rows learned in play**: the damage of each type the character's blows did to each creature,
   kept per world in `<suite>/<ServerName>/weakness-learned.tsv`. A type's share is the
   creature's damage per blow over the character's damage per blow of that type on every creature
   in the file, once five blows of the type have landed. These are used only for creatures neither
   table has, and are marked as learned wherever they show. A damage seed imported with Import
   Settings (`<world>/damage-seed.toml`, [automation-files.md](automation-files.md)) counts with
   them as a layer of its own, never written into the learned file and gone when the import is
   undone. A creature known only from it says "From the damage records you imported."
4. **Others of its kind**: the mean of a table's rows of the creature's species, when its
   appraisal said it.

A creature is found by its weenie class id when the row at that id bears its name, else by its
name (the mean of the rows of that name), so a world that numbers its creatures otherwise still
finds them. The world's folder is named as the players' files name it.

The same tables tell the report in `files/import.rs` which monster rules name a creature this world
doesn't have: a name that none of the world's table, Pyreal's table, the learned rows or the seed knows is
marked "Not in this world". With no table for the world, no monster is marked.

## The file

Plain text in UTF-8. Lines starting with `#` are comments. A header of `key = value` lines, then a
line `---`, then one line per creature with 19 values separated by tabs:

```text
format = 1
world = Stock creatures
era = eor
made = 2026-12-01
source = Where the creature data came from.
---
7	Drudge Skulker	3	0.801	0.693	0.605	1.353	1.353	0.693	1.379	0.924	0.86	0.75	0.66	1.42	1.42	0.75	1.42	1
```

The values are the weenie class id (`-` when unknown), the name, the species (the creature type
number, `-` when unknown), then eight blow shares and eight spell shares, each in the order slash,
pierce, bludgeon, fire, cold, acid, lightning, nether. A share is a number from 0 to 1000 (1 lets
the whole blow through, 0 none of it) or `-` when unknown. A file of a newer `format` is refused,
and a file that cannot be read leaves the last one in force.

A world can make its table from its own database with `weakness-tables` (`tools/README.md`): it
reads ACE's SQL form, the database and then any patches in order, and works each share as the
server does. `--server ace` follows ACE where Empyrean differs: a worn piece with no nether
armour value counts 0 against nether there and 1 on Empyrean. The creature data in a world's
table is the world's own.
