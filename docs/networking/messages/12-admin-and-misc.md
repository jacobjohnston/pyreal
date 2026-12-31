# Administration, progression and data patching

Character progression, the personal query commands, the administrative messages, and the data-patch
exchange that keeps the client's [containers](../../formats/01-dat-container.md) up to date.

**Provenance:** from the wire format, which public readers document.

**Readers:** `pyreal_protocol::admin`. Pinned by the seven tests in
`core/protocol/src/admin.rs` — notably `the_ddd_end_message_is_f7ea_both_ways`,
`the_query_plugin_messages_carry_payloads`, `the_iteration_set_is_run_length_encoded`,
`the_tagged_iteration_list_puts_the_type_first` and `the_interrogation_exchange_round_trips`.

## 1. Progression

Four training actions, two dwords each and twelve bytes with the sub-type: raise a vital (`0x0044`),
raise an attribute (`0x0045`), raise a skill (`0x0046`), and change a skill's advancement class
(`0x0047`).

## 2. Personal queries

| opcode | what it is |
|---|---|
| `0x01C2` query age | Target zero means self. |
| `0x01C3` age response | A target name — **empty means self** — and an age **already formatted by the server**. |
| `0x01C4` query birth | **There is no dedicated response**: the server answers with an ordinary system-text message. |
| `0x01E9` request ping, `0x01EA` return ping | Measures the round trip **in the game-event layer**, not the transport's own echo. |
| `0x0216`–`0x0218` consent list | Clear, display, remove. |
| `0x0219` add permission | |
| `0x021A` remove permission | **`0x021A`, not `0x0220`.** The client writes those bytes and at least one server agrees; the catalogue's value is a documentation error. |
| `0x0140` abuse report | The reported character, a status that is always 1, and the complaint. |

## 3. The plugin-audit messages

**The catalogue gives all three of these empty payloads. All three carry one.**

| opcode | direction | body |
|---|---|---|
| `0x02AE` query plugin list | S2C | **a context dword** |
| `0x02AF` plugin list response | C2S | the context echoed, plus the list |
| `0x02B1` query plugin | S2C | **a context dword and a name** |
| `0x02B2` plugin response | C2S | context, success, name, author, email, web page |
| `0x02B3` plugin response | S2C | **five consecutive strings** |

The fifth string of the last one has no name in the client, and the handler is a stub that drops all
five — **but the cursor must still be advanced past them**, or everything after the message in the
same batch is read from the wrong place. "The handler ignores it" is not the same as "it is not
there".

## 4. Administrative

| opcode | direction | notes |
|---|---|---|
| `0xF7CA` receive account data, `0xF7CB` receive player data | S2C | A context dword and a packed list of rows, each a name and an id. The client parses both and **does nothing**: the panel that consumed them was removed before this build. |
| `0xF7CC` get server version | C2S, **control queue** | Four bytes, no ordered header. The response arrives as text. |
| `0xF7D9` restore character | C2S, **control queue** | An id and two strings that the client always sends empty. |
| `0xEA60` environs | S2C | One dword. Values 0 to 6, and 9999, set a landscape override; **101 to 124 (`0x65`–`0x7C`) play a one-shot interface sound instead** and leave the landscape alone; anything else is ignored. |

## 5. Data patching

The patch exchange is framed by the archive machinery rather than the message machinery, and — as
everywhere else — **it is not word-aligned**, so nothing in this half of the family pads.

```text
server -> 0xF7E5  interrogation
client -> 0xF7E6  interrogation response
server -> 0xF7E7  begin
server -> 0xF7E2  data          (repeated)
client -> 0xF7E3  request data  (as needed)
server -> 0xF7E4  error         (on a failed request)
  both -> 0xF7EA  end
server -> 0xF7EB  patching pending, wait
```

**The correction that matters here**: the catalogue calls `0xF7EB` the client-to-server
end-of-patching message. **It is not.** The end message is **`0xF7EA` in both directions**, and
`0xF7EB` is a separate **received-only** "patching pending" message. The client never sends `0xF7EB`
at all.

### 5.1 The structures

An **iteration set** is a count followed by a run-length list: a positive value counts one iteration,
a negative value counts one fewer than its magnitude, and the list is read until the accumulated
count is reached. It is the same encoding as the [iteration file](../../formats/01-dat-container.md)
in the containers themselves.

A **tagged iteration list** puts **the type dword first**, then the id dword, then the set. The two
halves are easy to swap — and the switch on the *second* dword is what settles which is which.

The **interrogation** carries the server's region, a language rule, a product id and the supported
languages. **Bit 2 of the product id asks the client to open the high-res container.**

The **response** carries the client's language, two lists of tagged iteration sets and a flag word.
The second list is empty in every observed session, and at least one server reads only the first and
skips the rest.

The **begin** message carries the total bytes to expect — the client subtracts what it already
received during interrogation before showing a figure — and a list of revision blocks, each naming a
container, an iteration, the ids to download and the ids to purge.

A **data** message carries the container's type and id, the resource's type and id, the iteration, a
compression byte, a version, a declared size and the payload. The declared size includes the version
dword, which is the same convention the containers use.

### 5.2 The overlay extension (this client and Empyrean only)

This client never writes the data files a player installed. What a server patches goes into that
world's **overlay** (see [the container page](../../formats/01-dat-container.md#12-world-overlays)), and
the iterations it reports are the installed files' and the overlay's together, so an ordinary
server's patch logic works unchanged. A server that knows the extension can do more:

- **The capability.** The response's flag word, which the retail client sends as 0, has bit 0 set,
  and after it comes a packed list of the base files the client holds: each a type dword, an id
  dword (the tagged list's pair) and the file's 32-byte fingerprint (the SHA-256 of its header and
  directory: its layout). Bit 1 says the client also takes a base named by its records and checks
  its own files against them, so its files may be laid out otherwise than the world's. A server
  that reads only the first list sees a retail message.
- **`0xF7EC` overlay manifest** (server to client, queue 5, before `0xF7E7`; outside the client's
  `0xF7E2`–`0xF7EB` range, so a retail client never dispatches it): the world's name (a string), the
  bytes the patch will send, then a packed list of files, each with its tagged pair, its base file's
  name (a string), fingerprint and iteration count, a dword whose bit 0 says the overlay carries the
  world's own iteration list (reported as it is) rather than revisions over the base's and whose
  bit 1 says the base's 32-byte records digest follows it (sent only to a client that set bit 1 of
  its flag word; see
  [the container page](../../formats/01-dat-container.md#12-world-overlays)), the revisions (a
  packed list of dwords), the records (a packed list of id, iteration, inflated size and SHA-256)
  and the deletions (a packed list of id, mask and iteration; a mask of 0 is the one record).
- **What the client does with it.** It refuses the world's overlay, writes nothing and ends the
  patch at once when a file's base is not the one it holds (neither the fingerprint named nor, when
  named, the records), when the world is on its blocklist, or when its overlay folder holds another
  world's overlay. Otherwise it refuses any record whose inflated bytes do not have the manifest's
  SHA-256, and applies the single-record deletions only the manifest can say (a cell purge takes a
  whole landblock).
- **What the server does.** It refuses, with the reason, a client holding another base: one whose
  fingerprint is neither the one the overlay was written over nor the server's own file's, unless
  the client checks records and the overlay names them, when the client checks for itself. The
  manifest names each base by the client's own fingerprint when that is one of these. A cell
  revision downloads its records in the patch itself instead of purging them for the client to ask
  for one by one, and purges only the overlay's whole-landblock deletions.
- **The patch as one TCP stream.** Bit 3 of the flag word asks for it; the client sets it whenever it
  keeps an overlay, unless it runs with `--no-bulk-patch`, and a server that knows no stream ignores
  it. A server that offers one sends **`0xF7ED`** (server to client, queue 5, after `0xF7E7`) in
  place of the records' `0xF7E2`s: a port (dword), a 16-byte single-use token, the record count
  (dword) and the bytes (qword). The client connects over TCP to that port at the game server's own
  address and sends `DBLK`, the version (a dword, 1) and the token; the server answers with each
  record as a `0xF7E2` body (without its opcode) behind a dword length, then a length of 0.
  **`0xF7EE`** (client to server, queue 5) declines: a packed list of the records still wanted
  (type dword, id dword, record id), which the server sends as `0xF7E2`s; an empty list declines
  the whole offer. The client declines, with what is pending, a stream it cannot open or one that
  breaks, stalls or ends early.
- **The manifest in the stream.** Bit 11 of the flag word says the client takes the world's manifest
  from the stream; it is set only beside bit 3, and with bit 6, which joins a manifest from parts.
  To such a client a server sends, ahead of `0xF7E7`, only a `0xF7EC` that names the world and no
  files, and its `0xF7ED` ends with one more dword, the stream's version, **2**. An offer that ends
  without it is of version 1, the stream above, and its manifest comes over the game connection. The
  hello names the offer's version. Each frame of a version 2 stream is a dword length and a whole
  message, its opcode and its body: `0xF7EC` first, in parts, all ahead of the first `0xF7E2`; then
  a length of 0. Any other opcode is an error. A client whose stream ends before the manifest is
  whole declines at once, and ends its `0xF7EE` (the first, when it splits the list) with a dword
  of 1: the server then sends the manifest over the game connection. The dword is left out
  otherwise. The client declines whole an offer of a version it does not know.

## 6. Py: Pyreal's and Empyrean's own messages

Messages only this client and Empyrean read, all under one opcode, `0x59500000` ("PY" in the
high word; bytes `00 00 50 59`). No retail, ACE or upstream opcode has a high word, so none can
reach it, and a retail client never dispatches it. Each message is the opcode, a `u16`
sub-opcode, `u16` flags (0; a reader ignores bits it doesn't know), then its body, which starts
at offset 8 and so keeps its alignment. A reader drops a sub-opcode it doesn't know, and a
message read as another names the sub-opcode as an invalid value. Neither side sends one the
other has not asked for. Older builds sent the same bodies under their own opcodes,
`0xF7F8`–`0xF7FE`, which upstream's numbering was nearing; this client no longer sends or reads
those.

| Sub | Message | Direction | Extension |
|---|---|---|---|
| `0x0000` | Py_Version | both | always |
| `0x0001` | Py_Extensions | both | the handshake |
| `0x0002` | Py_AiFellows | server to client | `ai_fellows` |
| `0x0003` | Py_Waypoint | server to client | `advocate_offers` |
| `0x0004` | Py_JournalEntry | server to client | `advocate_offers` |
| `0x0005` | Py_QuestTimers | server to client | `quest_timers` |
| `0x0006` | Py_AutomationStatus | client to server | `automation_status` |
| `0x0007` | Py_CharacterLooks | server to client | `character_looks` |
| `0x0008` | Py_Healths | server to client | `health_bars` |
| `0x0009` | Py_HealthWatch | client to server | `health_bars` |
| `0x000A` | Py_DamageDealt | server to client | `damage_dealt` |
| `0x000B` | Py_LootAll | client to server | `loot_all` |
| `0x000C` | Py_LootAllResult | server to client | `loot_all` |

- **`0x0000` version** (client to server on queue 5, answered on queue 9): the Py protocol the
  sender speaks and the oldest it still speaks (dwords; a reader ignores bytes after them). This
  client speaks version 1, the oldest it speaks. The client sends it once its account is in, before
  entering the world, right before the handshake. A server answers with its own before answering the
  handshake. When the client's version is below the server's oldest the world needs a newer client:
  the client uses no extension and character select says so. When the server's version is below the
  client's oldest the client uses no extension and says nothing. Otherwise both speak the lower
  version. The client takes the handshake's answer only after a version it speaks.
- **`0x0001` handshake** (client to server on queue 5, answered on queue 9): a packed list of
  extension names (strings). The client sends the ones it knows right after its version; a server
  that knows the message answers with those of them it has, and keeps them for the connection. A
  retail server drops both unread, and the client then uses none. Empyrean has `ai_fellows`,
  `advocate_offers`, `quest_timers`, `automation_status`, `character_looks`, `health_bars`,
  `damage_dealt` and `loot_all`. The bytes of both messages that both sides test against are
  `core/protocol/tests/fixtures/py_messages.txt`, the same file in both repositories.
- **`0x0002` AI fellows** (`ai_fellows`; server to client, queue 9): the AI Players in the
  player's company (in their fellowship, or following them), all of them each time and sent when
  that changes: a packed list of the guid (dword), name (string), mode (string: `aggressive`,
  `defensive`, `assist`, `heal` or `passive`) and whether it is in the fellowship (dword, 0 or 1).
  The player sets a mode with the chat command `@aifellow <name|guid|all> <mode>`, which any
  client can type; a fellowship's leader sets those in it, any player those following them.
- **`0x0003` waypoint** (`advocate_offers`; server to client, queue 9): a waypoint an Advocate
  offered and the player accepted in the game's Yes/No dialog: who offered it (guid dword, name
  string), a label (string), and the spot as a cell (dword) and x, y and z in its landblock
  (floats).
- **`0x0004` journal entry** (`advocate_offers`; server to client, queue 9): a note an Advocate
  offered and the player accepted: who offered it (guid dword, name string), a title and the text
  (strings), and when the note has a place a dword 1 and its north and east coordinates (floats).
  A client without the extension is sent an accepted waypoint or note as a chat line. The client
  keeps it as a journal page tagged Advocate; the journal itself is the client's own file and is
  never sent to the server.
- **`0x0005` quest timers** (`quest_timers`; server to client, queue 9): the character's quest
  registry and when each quest may be solved again. The server's unix time when sent (dword), then
  whether this is the whole list (dword, 1) or only changes (0), a packed list of quests, and a
  packed list of the names of quests erased (strings; empty in a whole list). Each quest is its
  registry name and the quest table's message (strings, the message empty when none), the times
  solved (dword), the most solves allowed (int, -1 for no limit), the seconds between solves after
  `quest_mindelta_rate` (dword), the last solve and when it may be solved again (dwords, unix
  seconds; 0 when it may be now, `0xFFFFFFFF` when never, as for a quest at its most solves or
  missing from the quest table). The whole list comes once the character is in the world, then a
  change whenever a quest is solved, set or erased. The client puts each time on its own clock by
  the difference from the server's, and shows the running ones in the Journal's Timers tab.
- **`0x0006` automation status** (`automation_status`; client to server, queue 5, in the world):
  the automation features Pyreal is running and whether the player is at the keyboard. Flags
  (dword: bit 0 set when the player has given input within the world's `attended_minutes`; a
  reader ignores bits it doesn't know), then a packed list of the features running, by their
  `[bots]` policy keys (strings of lower-case letters, digits and underscores, 1 to 32 bytes, at
  most 32 of them, none twice; empty when nothing runs). A reader ignores bytes after the list, so
  later fields go there. The client sends it only to a world that answered the handshake with
  `automation_status`: when the features running change, or the keyboard while one runs, and
  never sooner than 10 seconds after the last, so the last state arrives at most 10 seconds late.
  A client that has run nothing sends nothing, and a world takes silence as nothing running.
  Empyrean logs each feature starting and stopping per character, drops (and counts) a message
  that does not read, breaks those rules or comes within 5 seconds of the last, keeping the
  session, and shows it to staff with `@automation [character]` (Sentinel and up). It is the
  client's own word: a modified client can lie. The bytes both sides test against are
  `core/protocol/tests/fixtures/automation_status.txt`, the same file in both repositories.
- **`0x0007` character looks** (`character_looks`; server to client, queue 9, at character
  select): how each listed character looks, sent right after the handshake's answer and again
  after a character list the server sends later. A packed list of the guid (dword, as in
  `0xF658`), the setup and motion table (full data ids, the motion table 0 when none), the
  heritage group and level (dwords), the scale (float) and the object description packed as in
  `0xF745`. A character the server cannot describe is left out. A reader ignores bytes after the
  list. The client keeps each look as it keeps the one seen in the world, so character select
  shows a character never played on this computer. Retail's `0xF658` names the characters only,
  and retail's character select showed no model, so a world without the extension leaves those
  characters bare until each has entered the world once.
- **`0x0008` healths** (`health_bars`; server to client, queue 9, in the world): the health of
  the creatures, players and pets the client knows, each as a share of its most from 0 to 1, as
  `0x01C0` gives the selected one. Flags (dword: bit 0 set for a full snapshot; a reader ignores
  bits it doesn't know), then a packed list of the guid (dword) and share (float). A reader
  ignores bytes after the list. A snapshot lists every live creature the client knows that it
  could select, full or not, once the player is in the world and again after the watch is turned
  back on or another character enters. After it, about every half second, come those whose share
  moved by at least 0.01 or came back to full, and those sent again (CreateObject) below full; one
  never named is at full. It reveals only what selecting shows: never current or most health,
  which only an assess gives. The client keeps every share, forgets one when its object is sent
  again or deleted, and draws every bar over a creature live, and bars over players too; on a
  world without the extension only the selection's bar is live.
- **`0x0009` health watch** (`health_bars`; client to server, queue 5, in the world): a dword, 0
  to stop `0x0008` and anything else to start it again with a snapshot. A reader ignores bytes
  after it. The watch is on once the extension is agreed and stays as last set for the
  connection, so the client sends 0 once in the world when its health bars are off (Awareness
  Off, or a world policy that turns them off) and 1 when they come back on.
- **`0x000A` damage dealt** (`damage_dealt`; server to client, queue 9): the hits since the last
  one, at most 64 a message. A packed list of 24-byte hits: the attacker (guid dword, 0 when
  none), the target (guid dword), the vital (byte: 1 health, 2 stamina, 3 mana), the source (byte:
  0 other, 1 melee, 2 missile, 3 spell, 4 drain, 5 damage over time, 6 nether damage over time),
  flags (word: 0x1 critical, 0x2 killing blow, 0x4 sneak attack, 0x8 overpower, 0x10 periodic),
  the amount the vital went down by (dword), the damage type as retail numbers it (dword) and the
  spell (dword, 0 when none). A reader ignores bytes after the list. A player is sent the hits
  they and their combat pet dealt or took. The client stands each number on its target by id, so
  one spell's projectiles on two creatures of one name land on each, shows stamina and mana
  damage and damage over time, and puts "Killed" over the killing blow's amount. It then reads
  chat only for evades, resists and healing; on a world without the extension it reads every
  combat line as before.
- **`0x000B` loot all** (`loot_all`; client to server, queue 5, in the world): take everything
  the player may take from the corpse or chest they have open, in one walk and one pickup. A
  request id, the container's guid and flags (dwords; no flag bits yet), then a packed list of
  item guids: those to take, or all when it is empty. A reader ignores bytes after the list. The
  client sends one when the player presses Loot All, leaving out items it already knows it can
  take only once; on a world without the extension it moves the items one at a time.
- **`0x000C` loot all result** (`loot_all`; server to client, queue 9): the answer to one loot
  all, once its items are taken. The request id and the container's guid (dwords), how it ended
  (dword: 0 done, 1 an item had no room in the packs, 2 an item was too heavy, 3 the container
  was not open to this player or closed partway, 4 the player was busy, 5 the walk or the pickup
  was cut short), a packed list of the moves made (the item, where it went and how many, dwords)
  and a packed list of the items left (the item and the error a single take would have given,
  dwords, and the server's text, a string, empty when the client's own text for the error says
  it). A reader ignores bytes after the second list. The items move by the server's usual
  per-item messages, never ahead of them. The client says why each item it can take only once
  was left, shows the other refusals' text (a few at most, each once) unless the pack was full or
  too heavy, says how the run ended, asks again a few times after a busy answer, and gives up
  after 30 seconds without one.

## 7. Where reimplementations differ

| topic | the client | common reimplementations |
|---|---|---|
| `0xF7EB` | Received only. | Listed as the client's end-of-patching message. |
| The end message | `0xF7EA` both ways. | Often only one direction. |
| The plugin-audit payloads | All three carry one. | Documented as empty. |
| The remove-permission opcode | `0x021A`. | The catalogue says `0x0220`. |
| The tagged iteration list | Type first. | Easy to reverse; the values happen to be small either way. |
| The second iteration list | Sent, empty. | Frequently skipped, which is harmless. |
