# The shop window: a player's shop over tells

**Provenance: design.** The shop window is this client's own addition, not the original's. Its
lines are plain tells, so any client or plugin can send and read them; this page is the format
for a shop that wants Pyreal buyers to see its stock in a window.

Pyreal's Shop sells by tell (`list`, `price`, `buy`, `buy <count>`). A buyer on Pyreal can open
the **Player Shop** window on another player (`/shop Name`, or `/shop` with the player selected),
which asks that player's shop for its stock and lists it with names, prices, counts and icons,
and a Buy button. The window reads two kinds of shop:

- a shop that answers the window's own lines, below; Pyreal's Shop does, and so can a plugin;
- a RynthSuite Trade Shop, read from its own price sheet ([below](#trade-shops)).

The window only shows what a shop says. Anyone can send lines in this shape, so a shop's trade
must keep its own checks whatever the window showed, and the buyer reads the trade window before
accepting.

## The lines

Every line is one tell, at most 330 characters of text so `/t Name, ` and the text fit one chat
line. A Pyreal client hides these lines from chat on both sides while the window is open; any
other client shows them as ordinary tells.

### The buyer's hello

The window opens with one tell to the shop:

```text
list [Pyreal shop window]
```

It is the plain `list` with a marker, so a shop that does not know the window answers its usual
`list`. A shop that knows it answers this buyer, and only this buyer, with page 1 of its stock in
compact lines.

### Compact lines

```text
[PS1] <stamp> <page>/<pages> <part>/<parts> <rows>
```

| Field | Meaning |
| --- | --- |
| `[PS1]` | the tag every compact line starts with, version 1 of the format |
| `<stamp>` | a short tag for the stock as listed, letters and digits, no spaces; a new stamp whenever any row changes |
| `<page>/<pages>` | this page and how many there are, from 1; at most 500 pages |
| `<part>/<parts>` | this line and how many lines the page takes, from 1; at most 50 |
| `<rows>` | the page's rows on this line joined by `\|`, or `-` when the stock is empty |

A page holds up to 40 items. A page longer than one line is split between rows into parts; a row
is never split.

Each row is five fields joined by `~`:

```text
<number>~<name>~<price><coin>~<count>~<icon>
```

| Field | Meaning |
| --- | --- |
| `<number>` | the item's number in the shop, which a buyer may name as `#<number>` |
| `<name>` | the item's name, with no `\|`, `~` or control characters, never empty |
| `<price><coin>` | the price of one unit, a whole number above 0, then `p` for pyreals or `n` for trade notes |
| `<count>` | how many units are for sale |
| `<icon>` | the item's icon id in hexadecimal, drawn from the buyer's own game data; `0` for none |

For example, a shop with a 14-stack of keys at 120 pyreals each and a sword at 2,000 in trade
notes answers the hello with:

```text
[PS1] 3f9a0c 1/1 1/1 1~Gold Sword~2000n~1~6002000|2~Sturdy Iron Key~120p~14~6001001
```

A line that is not in this shape is dropped whole. Lines from anyone but the shop the window was
opened on are never read.

### More pages

When every part of a page is in, the window asks for the next one:

```text
[PS1] page 2
```

The shop answers with that page's lines. When a line comes with a new stamp, the stock changed
under the buyer: the window drops what it had and asks for page 1 again. A page that has not come
45 seconds after it was asked is asked once more; after that the window shows what it has.

### Pacing

The window sends no more than one line every 2.5 seconds, inside a shop that answers one command
per buyer every 2 seconds. A shop should still limit what it sends: Pyreal's Shop sends at most 30
lines a minute in all, and the window's lines count toward that.

### Buy

The window's Buy button sends the same tell a player types:

```text
buy <count> <name>
```

or `buy <count> #<number>` when two rows share a name. The count is at most the row's count.
Everything after that is the shop's own sale: its answer, its trade and its checks.

## Trade shops

A shop that has not answered the hello after 6 seconds is asked once more in the words of a
RynthSuite Trade Shop:

```text
!list
```

A Trade Shop answers with its price sheet in up to four tells, each made of parts joined by
` | `. The window reads these parts and leaves every tell in chat:

| Part | Read as |
| --- | --- |
| `Price sheet (5):` | the sheet has 5 listings |
| `Price sheet: (empty)` | the sheet has none |
| `#3 Sturdy Iron Key (stack of 14): 120 py (pyreals or notes)` | listing 3, named with its stack, 120 pyreals; anything after the pyreals is not read |
| `...and 2 more. Ask !price <name> for one item.` | 2 listings past the sheet's last line |

Any other part, such as the rates line, is passed over. The sheet is whole when every listing it
counted is in, when the `...and N more` part comes, or when 4 seconds pass with no more of it.
Trade Shop rows have no icon and no count, since each listing sells whole, stack and all.

Buy sends that shop's own command for the listing:

```text
!buy #3
```

and the window tells the buyer to open a trade with the shop to pay. Refresh asks `!list` again
at once. If the shop answers a compact line at any point, the window reads it as a shop of the
first kind instead.

If neither kind answers within 10 seconds of the `!list`, the window says the shop sent no price
list, and the buyer can still talk to the shop in its own words.
