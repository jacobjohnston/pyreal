# Keep and Junk marks on a DreamWeave mule

**Provenance: design.** The file is Pyreal's own. The code is
[`mule_marks.rs`](../pyreal/client/crates/horizon/src/ui/panels/dreamweave/mule_marks.rs).

The items on an account's DreamWeave mule can be marked Keep or Junk. The player marks them with
the two buttons in the Shop window while the mule is open, or with the Mark as Keep and Mark as Junk
keys. Another program can mark them too, by writing the same text file. Pyreal shows its green check
or red trash can on those items in the Shop window and in the Mule page's inventory.

## The files

Both are in the settings folder, the one `UserPreferences.ini` is in (`%APPDATA%\Pyreal`,
`~/Library/Application Support/Pyreal` or `~/.config/pyreal`).

| File | Who writes it | What it holds |
|---|---|---|
| `horizon-dreamweave-mule-<server>-<account>.json` | Pyreal | What the mule held when it was last open: `items`, and `details` with each item's assessment |
| `horizon-dreamweave-mule-marks-<server>-<account>.txt` | Pyreal and other programs | The marks |

Take the first file's name, put `marks-` after `mule-`, and end it in `.txt`. The marks belong to
the account, so each of its characters sees them. A mule another player shares with the account
never shows them and cannot be marked.

## The format

UTF-8 text, one item to a line: the word `junk` or `keep`, the item's id, its class number and its
name, with one space between.

```text
# Lines that start with # and empty lines are passed over.
junk 80000011 2426 Black Opal
keep 8000001f 20983 Salvage (73)
```

| Part | In the JSON's `items` | Notes |
|---|---|---|
| Id | `id` | **Hexadecimal here, decimal in the JSON.** `2147483665` there is `80000011` here |
| Class number | `wcid` | Decimal in both |
| Name | `name` | The rest of the line. The count DreamWeave adds, such as `(295 in vault)`, may stay or go |

A mark covers the whole row, however many of the item the row stands for. When an id has more than
one line, the last counts.

The file may be up to 1 MB. A line that is not a mark is passed over, and the others still count. A
file that is too large or cannot be read changes nothing: the marks read before stay, and the player
cannot change them until it reads again. Pyreal's log says so once.

## When it is read and written

Pyreal reads the file when the character comes into the world, when the mule is opened, and within
2 seconds of a change while the game runs. No restart is needed. After the mule opens, its items
take about half a second to show their marks.

Pyreal writes it only when the player marks an item or takes a mark off. It reads the file again
first, takes out the lines about that item, adds the new one at the end and leaves every other line
as it was. So another program should:

- Read the file right before writing it, and keep the lines it does not mean to change. A line may
  be the player's.
- Write a temporary file in the same folder and rename it over the old one, so Pyreal never reads
  half a file.

## Item ids change

DreamWeave gives the mule's items new ids after the mule has not been used for about 10 minutes, or
when the server restarts. So:

- **Read the JSON again right before writing marks**, and use the ids in it. Pyreal saves the file
  within seconds of a change while the mule is open.
- Pyreal remembers what each marked item's assessment said and finds the item again under its new
  id. Leave the old lines in the file. They keep working. When several fit one item, the line with
  its present id counts, else the last.
- After ids change, a mark shows once Pyreal has assessed the item again. It does this by itself
  while the mule is open, a few items a second, starting with those that may be marked.
- The order the server lists an item's spells in does not matter. Neither do spells cast on the
  item for a time, or the lines about the character looking at it, such as "This item cannot be
  activated."
- An id can come back for another item. A line whose item's assessment Pyreal remembers does not
  mark another item that has the id now, even one of the same class and name. To mark the new item,
  add a line for the id at the end, also when it is the same as the old one. The old line's item
  then goes unmarked, since the file has one mark for an id, so add a line for its new id too.
- Pyreal can only remember an item it has assessed. Items with an entry in the JSON's `details` are.

## What ends a mark

- The player takes it off in the Shop window, its line is taken out, or the file is deleted.
- The id is still in use and the line's class number or name is not that item's.
- The id now belongs to another item and the marked item is no longer on the mule.
- The item is no longer on the mule. The line does no harm and may stay. If the same item comes
  back with the same assessment, it has its mark again.
- An update of Pyreal or the server words the item's assessment another way. Mark the item again.

An item whose class number, name and assessment are the same as a marked item's counts as marked
too. Its value and burden may differ, and so may what "Item ids change" says does not matter.

## What a mark does

On the mule, nothing but show. Pyreal does not buy, sell, move or salvage an item for its mark
there, and neither Add Junk, Tidy, Deposit nor the automation reads the file. Nothing about it is
sent to the server.

When the player takes a marked item from the mule, Pyreal gives it the same mark in the character's
own marks once it is in a pack. From then on it is like any item the player marked there:

- Add Junk lists a Junk item in a shop, and Auto-Sell sells it if it is set to sell Junk.
- Pyreal asks before a Keep item is sold, salvaged, traded, given or dropped.
- Deposit leaves both in the pack.
- The player can take the mark off, and it stays off.

An item that already has a mark in the pack keeps that one. If the item is taken before Pyreal has
found it again under a new id, it comes without a mark.
